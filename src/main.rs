//! MiDrive — Fase 2: API básica + usuarios y sesiones.
//! Arrancar con `cargo run` desde esta carpeta. Ver README.md.

mod auth;
mod config;
mod db;
mod error;
mod features;
mod folder_shares;
mod handlers;
mod integrity;
mod photos;
mod shares;
mod storage;
mod storage_backend;
mod terabox;
mod timeutil;
mod trash;
mod uploads;
mod web;

use axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderName, HeaderValue, Request},
    middleware::{self, Next},
    response::Response,
    routing::{get, patch, post, put},
    Router,
};
use handlers::AppState;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::compression::predicate::Predicate;

/// Guarda CSRF (además de SameSite=Strict en la cookie): en peticiones que
/// cambian datos, si trae Origin debe coincidir con el Host (mismo origen),
/// con public_url (tras Tailscale Serve) o con el origen de desarrollo de
/// Vite (:5173, cuyo proxy reenvía al puerto real). Sin Origin (curl/apps)
/// se permite: un cross-site browser siempre manda Origin en POST/fetch.
async fn csrf_guard(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    use axum::http::{header::ORIGIN, Method};
    let method = req.method();
    if method == Method::GET || method == Method::HEAD || method == Method::OPTIONS {
        return next.run(req).await;
    }
    if let Some(origin) = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()) {
        let origin = origin.trim();
        let origin_auth = origin
            .split("://")
            .nth(1)
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("");
        let host_ok = req
            .headers()
            .get(axum::http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(|h| h.eq_ignore_ascii_case(origin_auth))
            .unwrap_or(false);
        let public_ok = state
            .public_url
            .as_deref()
            .map(|u| u.trim_end_matches('/') == origin)
            .unwrap_or(false);
        let dev_ok = origin == "http://localhost:5173" || origin == "http://127.0.0.1:5173";
        if !host_ok && !public_ok && !dev_ok {
            use axum::response::IntoResponse;
            return crate::error::ApiError::Forbidden(
                "origen de la petición no permitido (CSRF)".into(),
            )
            .into_response();
        }
    }
    next.run(req).await
}

/// Cabeceras de seguridad en TODAS las respuestas (API y web).
/// CSP estricta para una SPA propia: solo 'self' (los estilos en línea
/// —splash y atributos style de React— piden 'unsafe-inline' en style-src;
/// los scripts son siempre archivos propios, sin inline).
/// worker-src 'self' es el service worker de la PWA.
async fn security_headers(req: Request<axum::body::Body>, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; \
             style-src 'self' 'unsafe-inline'; \
             img-src 'self' data: blob:; media-src 'self' blob:; \
             frame-src 'self'; object-src 'none'; base-uri 'self'; \
             form-action 'self'; frame-ancestors 'none'; \
             connect-src 'self'; worker-src 'self'; font-src 'self' data:; manifest-src 'self'",
        ),
    );
    h.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    // Cámara solo propia (botón Foto); el resto de sensores, desactivados.
    h.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static(
            "camera=(self), microphone=(), geolocation=(), payment=(), usb=()",
        ),
    );
    res
}

/// Poda de logs: borra los de hace más de `retention_days` y, si el total
/// supera `max_total`, los más antiguos hasta entrar en el límite.
fn prune_logs(dir: &std::path::Path, retention_days: i64, max_total: i64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("midrive.log"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    files.sort_by_key(|(t, _, _)| *t);
    let cutoff = std::time::SystemTime::now()
        - std::time::Duration::from_secs((retention_days.max(0) as u64) * 86400);
    let mut total: u64 = files.iter().map(|(_, s, _)| *s).sum();
    for (mtime, size, path) in &files {
        let too_old = *mtime < cutoff;
        let over_cap = max_total > 0 && total > max_total as u64;
        if (too_old || over_cap) && std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = config::load()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.as_slice() == ["terabox", "check"] {
        let (total, used, key_ready) = terabox::check_account(&cfg.terabox).await?;
        println!("TeraBox: conexión y token válidos");
        println!(
            "Cuota remota: {} usados de {} ({} libres)",
            human_bytes(used),
            human_bytes(total),
            human_bytes(total.saturating_sub(used).max(0))
        );
        println!(
            "Cifrado local listo: {}",
            if key_ready {
                "sí"
            } else {
                "no — configura passphrase y key_salt"
            }
        );
        println!("Modo de comprobación: solo lectura; no sube, borra ni renueva tokens");
        if !key_ready {
            anyhow::bail!("el token funciona, pero el cifrado no está listo");
        }
        return Ok(());
    }
    if !args.is_empty() {
        anyhow::bail!("uso: midrive [terabox check]");
    }
    tokio::fs::create_dir_all(&cfg.data_dir).await?;
    tokio::fs::create_dir_all(cfg.blobs_dir()).await?;
    tokio::fs::create_dir_all(cfg.data_dir.join("tmp-uploads")).await?;
    tokio::fs::create_dir_all(cfg.data_dir.join("thumbs")).await?;
    tokio::fs::create_dir_all(cfg.data_dir.join("logs")).await?;

    // Logs a data_dir\logs (rotación diaria) además de la consola.
    // RUST_LOG ajusta el nivel (p. ej. RUST_LOG=debug). Nunca se loguean
    // contraseñas ni tokens (los errores de TeraBox van depurados).
    prune_logs(
        &cfg.data_dir.join("logs"),
        cfg.log_retention_days,
        cfg.log_max_total_bytes,
    );
    let log_dir = cfg.data_dir.join("logs");
    let file_appender = tracing_appender::rolling::daily(&log_dir, "midrive.log");
    let (non_blocking, log_guard) = tracing_appender::non_blocking(file_appender);
    {
        use tracing_subscriber::layer::SubscriberExt;
        use tracing_subscriber::util::SubscriberInitExt;
        let filter =
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer())
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(non_blocking),
            )
            .init();
    }
    let _log_guard = log_guard; // vive hasta el final de main (flush al salir)

    // Temporales de subidas clásicas interrumpidas (.tmp-* en blobs): fuera.
    if let Ok(entries) = std::fs::read_dir(cfg.blobs_dir()) {
        let mut removed = 0usize;
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(".tmp-")
                && std::fs::remove_file(e.path()).is_ok()
            {
                removed += 1;
            }
        }
        if removed > 0 {
            tracing::info!(
                "limpieza inicial: {removed} temporal(es) de subida huérfano(s) eliminado(s)"
            );
        }
    }
    // Canonicalizar blobs para poder comparar rutas en anti-traversal.
    let blobs_dir = cfg.blobs_dir().canonicalize()?;
    let uploads_tmp = cfg.data_dir.join("tmp-uploads").canonicalize()?;
    let thumbs_dir = cfg.data_dir.join("thumbs").canonicalize()?;
    let versions_path = cfg.data_dir.join("versions");
    std::fs::create_dir_all(&versions_path)?;
    let versions_dir = versions_path.canonicalize()?;

    let pool = db::init_pool(&cfg.db_path()).await?;
    // TeraBox opcional: sin secretos utilizables queda desactivado de facto.
    let terabox_backend = if cfg.terabox.enabled {
        match terabox::TeraBoxBackend::new(
            pool.clone(),
            blobs_dir.clone(),
            uploads_tmp.clone(),
            &cfg.terabox,
        )
        .await
        {
            Some(tb) => {
                tracing::info!("TeraBox activado (modo {})", cfg.terabox.mode);
                Some(tb)
            }
            None => {
                tracing::warn!(
                    "TeraBox activado en config pero sin secretos disponibles; queda desactivado"
                );
                None
            }
        }
    } else {
        None
    };
    let state = AppState {
        pool,
        data_dir: cfg.data_dir.clone(),
        started_at: std::time::Instant::now(),
        blobs_dir: blobs_dir.clone(),
        uploads_tmp,
        thumbs_dir,
        versions_dir,
        thumb_cache_max_bytes: cfg.thumb_cache_max_bytes,
        storage: std::sync::Arc::new(storage_backend::LocalBackend {
            blobs_dir: blobs_dir.clone(),
        }),
        terabox: terabox_backend.clone(),
        terabox_enabled: cfg.terabox.enabled,
        terabox_mode: cfg.terabox.mode.clone(),
        allow_registration: cfg.allow_registration,
        cookie_secure: cfg.cookie_secure,
        public_url: cfg.public_url.clone(),
        quota_per_user_bytes: cfg.quota_per_user_bytes,
        trash_retention_days: cfg.trash_retention_days,
        min_free_bytes: cfg.min_free_bytes,
        login_guard: Arc::new(auth::LoginGuard::new()),
    };
    // Subidas por trozos abandonadas hace más de 7 días: fuera.
    uploads::cleanup_stale(&state).await;
    // Papelera caducada (trash_retention_days): fuera al arrancar.
    trash::purge_all(&state).await;
    if let Some(tb) = &state.terabox {
        let worker_tb = tb.clone();
        let worker_pool = state.pool.clone();
        let worker_blobs = state.blobs_dir.clone();
        let worker_mode = state.terabox_mode.clone();
        let worker_min_free = state.min_free_bytes;
        tokio::spawn(terabox::run_worker(
            worker_tb,
            worker_pool,
            worker_blobs,
            worker_mode,
            worker_min_free,
        ));
    }
    // Caché de miniaturas por encima de su límite: poda al arrancar.
    features::prune_thumbs(&state).await;
    if cfg.integrity_check_interval_hours > 0 {
        let st = state.clone();
        let hours = cfg.integrity_check_interval_hours;
        tokio::spawn(integrity::run_scheduled(st, hours));
    }
    if !cfg.allow_registration {
        tracing::info!("registro de nuevos usuarios DESACTIVADO (allow_registration=false)");
    }

    // Rutas de archivos: todas exigen sesión (extractor AuthUser en cada
    // handler) y operan solo sobre archivos del usuario logueado.
    let files = Router::new()
        .route(
            "/files",
            get(handlers::list_files)
                .post(handlers::upload)
                .layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/folders",
            get(handlers::list_folders).post(handlers::create_folder),
        )
        .route("/usage", get(handlers::usage))
        .route("/usage/by-type", get(features::usage_by_type))
        .route("/settings/terabox", get(terabox::status_handler))
        .route("/settings/integrity", get(integrity::status_handler))
        .route("/settings/integrity/run", post(integrity::run_handler))
        .route("/me/2fa", get(auth::twofa_status))
        .route("/me/2fa/setup", post(auth::twofa_setup))
        .route("/me/2fa/enable", post(auth::twofa_enable))
        .route("/me/2fa/disable", post(auth::twofa_disable))
        .route("/me/2fa/recovery", post(auth::twofa_recovery))
        .route("/terabox/resync", post(terabox::resync_handler))
        .route("/terabox/restore", post(terabox::restore_handler))
        .route("/favorites", get(features::list_favorites))
        .route("/recents", get(features::list_recents))
        .route("/duplicates", get(features::list_duplicates))
        .route("/daily", get(features::daily_summary))
        .route("/backup/test-restore", post(features::test_restore_backup))
        .route("/backup/schedule", post(features::schedule_backup))
        .route("/files/{id}/export-folder", post(features::export_folder))
        .route("/activity", get(features::list_activity))
        .route("/me/password", post(features::change_password))
        .route("/me/sessions", get(features::list_sessions))
        .route(
            "/me/sessions/{id}",
            axum::routing::delete(features::revoke_session),
        )
        .route("/files/{id}/favorite", post(features::toggle_favorite))
        .route("/files/{id}/download-zip", get(features::download_zip))
        .route("/files/{id}/thumbnail", get(features::thumbnail))
        .route(
            "/files/{id}/content",
            axum::routing::put(features::save_text_content)
                .layer(DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .route("/files/{id}/versions", get(features::list_file_versions))
        .route(
            "/files/{id}/versions/{version_id}/restore",
            post(features::restore_file_version),
        )
        .route("/photos", get(photos::list_photos))
        .route(
            "/albums",
            get(photos::list_albums).post(photos::create_album),
        )
        .route("/albums/{id}", axum::routing::delete(photos::delete_album))
        .route(
            "/albums/{id}/photos",
            get(photos::album_photos).post(photos::add_album_items),
        )
        .route(
            "/albums/{id}/photos/{file_id}",
            axum::routing::delete(photos::remove_album_item),
        )
        .route(
            "/files/{id}/folder-share",
            post(folder_shares::create_folder_share),
        )
        .route(
            "/files/{id}/folder-shares",
            get(folder_shares::list_folder_shares),
        )
        .route(
            "/files/{id}/folder-shares/{share_id}",
            axum::routing::delete(folder_shares::revoke_folder_share),
        )
        .route("/albums/{id}/shares", post(photos::create_album_share))
        .route(
            "/albums/{id}/shares/{share_id}",
            axum::routing::delete(photos::revoke_album_share),
        )
        .route("/search", get(handlers::search))
        .route(
            "/files/{id}/metadata",
            axum::routing::put(handlers::update_metadata),
        )
        .route("/admin/users", get(handlers::admin_list_users))
        .route(
            "/admin/users/{id}/quota",
            axum::routing::put(handlers::admin_set_quota),
        )
        .route(
            "/files/{id}",
            patch(handlers::rename).delete(handlers::delete_file),
        )
        .route("/files/{id}/move", post(handlers::move_file))
        .route("/files/{id}/download", get(handlers::download))
        .route("/files/{id}/path", get(handlers::file_path))
        // Papelera (Fase 6): borrar_archivo manda aquí; restore revive el lote.
        .route("/trash", get(trash::list_trash).delete(trash::empty_trash))
        .route(
            "/trash/{id}",
            axum::routing::delete(trash::permanent_delete),
        )
        .route("/files/{id}/restore", post(trash::restore_file))
        // Enlaces para compartir (Fase 6)
        .route(
            "/files/{id}/shares",
            get(shares::list_shares).post(shares::create_share),
        )
        .route("/shares/{id}", axum::routing::delete(shares::revoke_share))
        // Subidas reanudables por trozos (Fase 4)
        .route("/uploads", post(uploads::init_upload))
        .route(
            "/uploads/{id}",
            get(uploads::upload_status).delete(uploads::abort_upload),
        )
        .route(
            "/uploads/{id}/chunks/{index}",
            put(uploads::put_chunk).layer(DefaultBodyLimit::disable()),
        )
        .route("/uploads/{id}/finish", post(uploads::finish_upload));

    let api = Router::new()
        // Públicas
        .route("/health", get(handlers::health))
        .route("/config", get(handlers::public_config))
        .route("/register", post(auth::register))
        .route("/login", post(auth::login))
        .route("/login/2fa", post(auth::login_2fa))
        .route("/logout", post(auth::logout))
        // Enlaces públicos (sin login): solo el archivo del token.
        .route("/public/shares/{token}", get(shares::public_meta))
        .route("/public/shares/{token}/unlock", post(shares::unlock_share))
        .route(
            "/public/shares/{token}/download",
            get(shares::public_download),
        )
        .route("/public/albums/{token}", get(photos::public_album_meta))
        .route(
            "/public/albums/{token}/unlock",
            post(photos::public_album_unlock),
        )
        .route(
            "/public/albums/{token}/photos",
            get(photos::public_album_photos),
        )
        .route(
            "/public/albums/{token}/files/{file_id}",
            get(photos::public_album_download),
        )
        .route(
            "/public/folders/{token}",
            get(folder_shares::public_folder_meta),
        )
        .route(
            "/public/folders/{token}/unlock",
            post(folder_shares::public_folder_unlock),
        )
        .route(
            "/public/folders/{token}/files",
            get(folder_shares::public_folder_files),
        )
        .route(
            "/public/folders/{token}/files/{file_id}",
            get(folder_shares::public_folder_download),
        )
        // Protegidas
        .route("/me", get(auth::me))
        .merge(files)
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .with_state(state);
    // Límite de cuerpo por defecto de axum (2 MiB) para JSON; solo las
    // subidas en streaming (multipart y trozos) lo tienen desactivado,
    // y el editor de texto un máximo propio algo mayor (ver rutas).

    // Web (Fase 3): frontend/dist compilado, con fallback SPA en web::spa.
    // En desarrollo se usa Vite (npm run dev en :5173) con proxy a /api.
    let app = Router::new()
        .nest("/api", api)
        .fallback(web::spa)
        // Solo MIME textuales: las imágenes se excluyen por defecto y
        // vídeo/ZIP tampoco se comprimen (ya están codificados/son streaming).
        .layer(
            tower_http::compression::CompressionLayer::new()
                .br(true)
                .gzip(true)
                .compress_when(
                    tower_http::compression::predicate::DefaultPredicate::new()
                        .and(
                            tower_http::compression::predicate::NotForContentType::const_new(
                                "video/",
                            ),
                        )
                        .and(
                            tower_http::compression::predicate::NotForContentType::const_new(
                                "image/svg+xml",
                            ),
                        )
                        .and(
                            tower_http::compression::predicate::NotForContentType::const_new(
                                "application/zip",
                            ),
                        ),
                ),
        )
        .layer(middleware::from_fn(security_headers));

    let addr = format!("{}:{}", cfg.bind_addr, cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await.map_err(|e| {
        anyhow::anyhow!(
            "No se pudo escuchar en {addr} ({e}). \
             ¿El puerto está ocupado (p. ej. Steam u otro programa)? \
             Cámbialo en config.toml (port = ...) y reinicia."
        )
    })?;
    tracing::info!("MiDrive escuchando en http://{addr}");
    // into_make_service_with_connect_info: el login necesita la IP del
    // cliente para limitar intentos de fuerza bruta.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!(
            "apagado limpio iniciado: esperando a que terminen las peticiones en curso…"
        );
    })
    .await?;
    Ok(())
}

fn human_bytes(bytes: i64) -> String {
    let mut value = bytes.max(0) as f64;
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < units.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", units[unit])
}

#[cfg(test)]
mod tests {
    use super::human_bytes;

    #[test]
    fn human_bytes_is_safe_for_negative_and_large_values() {
        assert_eq!(human_bytes(-1), "0.00 B");
        assert_eq!(human_bytes(1024), "1.00 KiB");
        assert_eq!(human_bytes(1024 * 1024), "1.00 MiB");
    }
}
