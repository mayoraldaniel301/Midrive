//! Endpoints de archivos. Fase 2: todos exigen sesión (AuthUser) y solo
//! operan sobre archivos del propio usuario: pedir el id de otro usuario
//! devuelve 404, igual que si no existiera.
//! Subidas y descargas por streaming, nunca cargando el archivo en RAM.

use crate::{
    auth::AuthUser,
    db::{self, FileInfo, FileRecord},
    error::{ApiError, ApiResult},
    storage,
};
use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{
        header::{
            ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
        },
        HeaderMap, StatusCode,
    },
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::time::Instant;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub data_dir: PathBuf,
    pub started_at: Instant,
    pub blobs_dir: PathBuf,    // ya canonicalizada
    pub uploads_tmp: PathBuf,  // temporales de subidas por trozos (Fase 4)
    pub thumbs_dir: PathBuf,   // caché de miniaturas (Fase 6 · Parte 2)
    pub versions_dir: PathBuf, // versiones históricas de archivos de texto (Parte 3)
    pub thumb_cache_max_bytes: i64,
    pub allow_registration: bool,
    pub cookie_secure: bool,
    pub public_url: Option<String>,
    pub storage: std::sync::Arc<dyn crate::storage_backend::StorageBackend>,
    pub terabox: Option<std::sync::Arc<crate::terabox::TeraBoxBackend>>,
    pub terabox_enabled: bool,
    pub terabox_mode: String,
    pub quota_per_user_bytes: Option<i64>,
    pub trash_retention_days: i64,
    pub min_free_bytes: i64,
    pub login_guard: std::sync::Arc<crate::auth::LoginGuard>,
}

fn now() -> String {
    crate::timeutil::now_rfc3339()
}

/// Marca el estado en TeraBox de cada archivo (pending/synced/moved/error).
pub(crate) async fn annotate_cloud(state: &AppState, owner: &str, infos: &mut [FileInfo]) {
    if state.terabox.is_none() {
        return;
    }
    if let Ok(map) = db::cloud_states_map(&state.pool, owner).await {
        for info in infos.iter_mut() {
            if let Some(s) = map.get(&info.id) {
                info.cloud_state = Some(s.clone());
            }
        }
    }
}

fn not_found(what: &str) -> ApiError {
    ApiError::NotFound(format!("{what} no encontrado"))
}

/// Busca SOLO entre los archivos del usuario; los ajenos dan 404.
async fn get_owned_or_404(state: &AppState, id: &str, owner: &str) -> ApiResult<FileRecord> {
    db::get_owned(&state.pool, id, owner)
        .await?
        .ok_or_else(|| not_found("archivo/carpeta"))
}

/// parent_id vacío => raíz (None). Si viene uno, debe ser una carpeta
/// DEL USUARIO (la carpeta de otro -> 404).
pub(crate) async fn resolve_parent(
    state: &AppState,
    raw: Option<String>,
    owner: &str,
) -> ApiResult<Option<String>> {
    match raw {
        None => Ok(None),
        Some(s) if s.trim().is_empty() => Ok(None),
        Some(pid) => {
            let rec = get_owned_or_404(state, &pid, owner).await?;
            if !rec.is_dir {
                return Err(ApiError::BadRequest("parent_id no es una carpeta".into()));
            }
            Ok(Some(pid))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn new_record(
    name: String,
    is_dir: bool,
    size: i64,
    mime: Option<String>,
    parent_id: Option<String>,
    owner: &str,
    storage_path: Option<String>,
    sha256: Option<String>,
) -> FileRecord {
    let ts = now();
    FileRecord {
        id: Uuid::new_v4().to_string(),
        name,
        is_dir,
        size,
        mime,
        parent_id,
        owner: owner.to_string(),
        storage_path,
        sha256,
        created_at: ts.clone(),
        updated_at: ts,
        deleted_at: None,
        deleted_batch: None,
        integrity_status: None,
        integrity_checked_at: None,
        color_tag: None,
        note: None,
    }
}

fn format_bytes(n: i64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", units[i])
}

/// Guarda del SSD (Fase 6 · Parte 2): si el espacio libre del volumen de
/// datos quedaría por debajo de min_free_bytes tras esta subida, 507.
pub(crate) async fn check_disk_space(state: &AppState, additional_bytes: i64) -> ApiResult<()> {
    if state.min_free_bytes <= 0 {
        return Ok(());
    }
    let vol = fs2::statvfs(&state.blobs_dir)
        .map_err(|e| ApiError::Any(anyhow::Error::msg(format!("no se pudo leer el disco: {e}"))))?;
    let free = vol.free_space() as i64;
    if free < state.min_free_bytes + additional_bytes {
        return Err(ApiError::InsufficientStorage(format!(
            "queda poco espacio en el disco ({} libres; reserva mínima {} y esta subida necesita {})",
            format_bytes(free),
            format_bytes(state.min_free_bytes),
            format_bytes(additional_bytes),
        )));
    }
    Ok(())
}

/// Cuota (Fase 6): bytes de TODOS los archivos del usuario (la papelera
/// ocupa disco y cuenta) + lo que se quiere añadir no puede superar la cuota.
pub(crate) async fn check_quota(
    state: &AppState,
    owner: &str,
    additional_bytes: i64,
) -> ApiResult<()> {
    let user_quota =
        sqlx::query_scalar::<_, Option<i64>>("SELECT quota_bytes FROM users WHERE id = ?1")
            .bind(owner)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    if let Some(quota) = user_quota.or(state.quota_per_user_bytes) {
        let (live, trash) = db::usage_sums(&state.pool, owner).await?;
        let used = live
            + trash
            + crate::features::thumbs_bytes_for(state, owner)
            + db::version_bytes(&state.pool, owner).await?;
        if used + additional_bytes > quota {
            return Err(ApiError::QuotaExceeded(format!(
                "tu cuota es {} y ya usas {}; no caben {} más",
                format_bytes(quota),
                format_bytes(used),
                format_bytes(additional_bytes),
            )));
        }
    }
    Ok(())
}

/// Frescura de la última copia: (aviso >7 días, edad en días completos).
/// Sin copia registrada no hay aviso (la UI ya muestra «No registrada»).
pub(crate) fn backup_freshness(
    last: Option<&str>,
    now: time::OffsetDateTime,
) -> (bool, Option<i64>) {
    let Some(last) = last else {
        return (false, None);
    };
    let Some(parsed) = crate::timeutil::parse(last) else {
        return (false, None);
    };
    let age = (now - parsed).whole_days();
    (age > 7, Some(age.max(0)))
}

// ---- GET /api/health (público) ---------------------------------------------

pub async fn health(State(state): State<AppState>) -> Json<serde_json::Value> {
    let db_ok = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    let (disk_total, disk_free) = match fs2::statvfs(&state.blobs_dir) {
        Ok(v) => (v.total_space(), v.free_space()),
        Err(_) => (0, 0),
    };
    let last_backup_at = std::fs::read_to_string(state.data_dir.join("backup-status.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("completed_at")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        });
    let (backup_stale, backup_age_days) =
        backup_freshness(last_backup_at.as_deref(), time::OffsetDateTime::now_utc());
    Json(json!({
        "status": "ok",
        "service": "midrive",
        "phase": 2,
        "version": env!("CARGO_PKG_VERSION"),
        "db": if db_ok { "ok" } else { "error" },
        "disk_total_bytes": disk_total,
        "disk_free_bytes": disk_free,
        "uptime_seconds": state.started_at.elapsed().as_secs(),
        "last_backup_at": last_backup_at,
        "backup_stale": backup_stale,
        "backup_age_days": backup_age_days,
    }))
}

// ---- Uso de almacenamiento (solo lectura, rediseño Fase 6-Parte 1) ----------

/// GET /api/usage — bytes de tus archivos + capacidad del volumen de datos.
pub async fn usage(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (live, trash) = db::usage_sums(&state.pool, &user.id).await?;
    let thumbs = crate::features::thumbs_bytes_for(&state, &user.id);
    let versions = db::version_bytes(&state.pool, &user.id).await?;
    let vol = fs2::statvfs(&state.blobs_dir)
        .map_err(|e| ApiError::Any(anyhow::Error::msg(format!("no se pudo leer el disco: {e}"))))?;
    let quota_bytes =
        sqlx::query_scalar::<_, Option<i64>>("SELECT quota_bytes FROM users WHERE id = ?1")
            .bind(&user.id)
            .fetch_optional(&state.pool)
            .await?
            .flatten()
            .or(state.quota_per_user_bytes);
    Ok(Json(json!({
        "used_bytes": live + trash + thumbs + versions,
        "live_bytes": live,
        "trash_bytes": trash,
        "thumbs_bytes": thumbs,
        "versions_bytes": versions,
        "quota_bytes": quota_bytes,
        "min_free_bytes": state.min_free_bytes,
        "disk_total_bytes": vol.total_space(),
        "disk_free_bytes": vol.free_space(),
        "low_disk": state.min_free_bytes > 0 && vol.free_space() < state.min_free_bytes.max(0) as u64,
    })))
}

// ---- Carpetas --------------------------------------------------------------

#[derive(Deserialize)]
pub struct CreateFolderReq {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// POST /api/folders {name, parent_id?} -> 201 FileInfo
pub async fn create_folder(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateFolderReq>,
) -> ApiResult<(StatusCode, Json<FileInfo>)> {
    let name = storage::sanitize_name(&req.name)?;
    let parent_id = resolve_parent(&state, req.parent_id, &user.id).await?;
    let rec = new_record(name, true, 0, None, parent_id, &user.id, None, None);
    db::insert(&state.pool, &rec).await?;
    Ok((StatusCode::CREATED, Json(FileInfo::from(&rec))))
}

// ---- Listar ----------------------------------------------------------------

#[derive(Deserialize)]
pub struct ListQuery {
    pub parent_id: Option<String>,
}

/// GET /api/files?parent_id=<uuid>   (sin parent_id = raíz). Solo lo tuyo.
pub async fn list_files(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<FileInfo>>> {
    let parent_id = resolve_parent(&state, q.parent_id, &user.id).await?;
    let files = db::list(&state.pool, parent_id.as_deref(), &user.id).await?;
    let mut infos: Vec<FileInfo> = files.iter().map(FileInfo::from).collect();
    annotate_cloud(&state, &user.id, &mut infos).await;
    Ok(Json(infos))
}

// ---- Subir (streaming a disco) ---------------------------------------------

/// POST /api/files  multipart/form-data con campos:
///   file      (obligatorio, binario)
///   parent_id (opcional, uuid de una carpeta Tuya)
/// Escribe chunk a chunk en un temporal mientras calcula tamaño y SHA-256.
pub async fn upload(
    State(state): State<AppState>,
    user: AuthUser,
    mut multipart: Multipart,
) -> ApiResult<(StatusCode, Json<FileInfo>)> {
    let id = Uuid::new_v4().to_string();
    let tmp_path = state.blobs_dir.join(format!(".tmp-{id}"));

    let mut parent_raw: Option<String> = None;
    let mut orig_name: Option<String> = None;
    let mut mime: Option<String> = None;
    let mut size: i64 = 0;
    let mut hasher = Sha256::new();
    let mut saved_file = false;

    // Limpieza del temporal en CUALQUIER error a partir de su creación.
    async fn cleanup(tmp_path: &std::path::Path) {
        let _ = tokio::fs::remove_file(tmp_path).await;
    }

    // Cuota/espacio durante el streaming: se comprueba cada ~1 MiB recibidos,
    // no solo al final, para no escribir gigabytes que luego se rechazan.
    let mut next_check: i64 = 1024 * 1024;
    loop {
        let mut field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                cleanup(&tmp_path).await;
                return Err(ApiError::BadRequest(format!("multipart inválido: {e}")));
            }
        };
        match field.name().unwrap_or("") {
            "parent_id" => match field.text().await {
                Ok(text) => parent_raw = Some(text.trim().to_string()),
                Err(e) => {
                    cleanup(&tmp_path).await;
                    return Err(ApiError::BadRequest(format!(
                        "campo parent_id inválido: {e}"
                    )));
                }
            },
            "file" => {
                orig_name = field.file_name().map(|s| s.to_string());
                mime = field.content_type().map(|s| s.to_string());
                let mut out = match tokio::fs::File::create(&tmp_path).await {
                    Ok(f) => f,
                    Err(e) => {
                        cleanup(&tmp_path).await;
                        return Err(e.into());
                    }
                };
                loop {
                    match field.chunk().await {
                        Ok(Some(chunk)) => {
                            size += chunk.len() as i64;
                            hasher.update(&chunk);
                            if size >= next_check {
                                next_check += 1024 * 1024;
                                if let Err(e) = check_quota(&state, &user.id, size).await {
                                    drop(out);
                                    cleanup(&tmp_path).await;
                                    return Err(e);
                                }
                                if let Err(e) = check_disk_space(&state, size).await {
                                    drop(out);
                                    cleanup(&tmp_path).await;
                                    return Err(e);
                                }
                            }
                            if let Err(e) = out.write_all(&chunk).await {
                                drop(out);
                                cleanup(&tmp_path).await;
                                return Err(e.into());
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            drop(out);
                            cleanup(&tmp_path).await;
                            return Err(ApiError::BadRequest(format!("error leyendo subida: {e}")));
                        }
                    }
                }
                if let Err(e) = out.flush().await {
                    drop(out);
                    cleanup(&tmp_path).await;
                    return Err(e.into());
                }
                drop(out);
                saved_file = true;
            }
            _ => {
                // Campo desconocido: se drena para no romper la conexión.
                let _ = field.bytes().await;
            }
        }
    }

    if !saved_file {
        cleanup(&tmp_path).await;
        return Err(ApiError::BadRequest(
            "falta el campo 'file' en el formulario".into(),
        ));
    }
    let raw_name = match orig_name {
        Some(n) => n,
        None => {
            cleanup(&tmp_path).await;
            return Err(ApiError::BadRequest(
                "el campo 'file' no trae nombre de archivo".into(),
            ));
        }
    };
    let name = match storage::sanitize_name(&raw_name) {
        Ok(n) => n,
        Err(e) => {
            cleanup(&tmp_path).await;
            return Err(e);
        }
    };
    // La carpeta destino tiene que ser tuya (si es de otro -> 404).
    let parent_id = match resolve_parent(&state, parent_raw, &user.id).await {
        Ok(p) => p,
        Err(e) => {
            cleanup(&tmp_path).await;
            return Err(e);
        }
    };

    // Cuota y espacio libre del SSD: con el tamaño conocido, antes de guardar.
    if let Err(e) = check_quota(&state, &user.id, size).await {
        cleanup(&tmp_path).await;
        return Err(e);
    }
    if let Err(e) = check_disk_space(&state, size).await {
        cleanup(&tmp_path).await;
        return Err(e);
    }

    // El blob queda con nombre = id (UUID del servidor, nunca del cliente).
    let sha256 = format!("{:x}", hasher.finalize());
    let final_path = storage::blob_path(&state.blobs_dir, &id);
    if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
        cleanup(&tmp_path).await;
        return Err(ApiError::Io(e));
    }

    // El id del registro es el mismo UUID que el nombre del blob en disco.
    let mut rec = new_record(
        name,
        false,
        size,
        mime,
        parent_id,
        &user.id,
        Some(id.clone()),
        Some(sha256),
    );
    rec.id = id;
    if let Err(e) = db::insert(&state.pool, &rec).await {
        let _ = tokio::fs::remove_file(&final_path).await;
        return Err(e);
    }
    crate::features::log_activity(&state, &user.id, &user.username, "upload", &rec.name).await;
    crate::terabox::enqueue_for_upload(&state, &rec.id, &user.id).await;
    Ok((StatusCode::CREATED, Json(FileInfo::from(&rec))))
}

// ---- Descargar (streaming desde disco) -------------------------------------

#[derive(Deserialize)]
pub struct DownloadQuery {
    /// ?inline=1 sirve el archivo para previsualizarlo en el navegador
    /// (imágenes, PDF...) en vez de descargarlo. Se usará en la Fase 3.
    pub inline: Option<String>,
}

/// Construye el Content-Disposition con fallback ASCII + RFC 5987 (UTF-8).
pub(crate) fn content_disposition(inline: bool, filename: &str) -> String {
    let kind = if inline { "inline" } else { "attachment" };
    let ascii: String = filename
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || !c.is_ascii() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let encoded: String = filename
        .bytes()
        .map(|b| {
            // attr-char de RFC 5987 sin percent-encodear.
            if b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'&'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
            {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// Resultado de interpretar la cabecera Range de un archivo de `size` bytes.
enum RangeOutcome {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

/// Interpreta un Range simple: "bytes=a-b", "bytes=a-" o "bytes=-n" (sufijo).
/// Sintaxis rara o multi-rango -> Full (el RFC permite ignorar la cabecera).
/// Rango válido en forma pero fuera del archivo -> Unsatisfiable (416),
/// que es lo que el navegador necesita para seek en <video>/<audio>.
fn parse_range(header: &str, size: u64) -> RangeOutcome {
    let Some(spec) = header.strip_prefix("bytes=") else {
        return RangeOutcome::Full;
    };
    if spec.contains(',') {
        return RangeOutcome::Full; // multi-rango: no soportado, servir entero
    }
    let Some((a, b)) = spec.split_once('-') else {
        return RangeOutcome::Full;
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() {
        // bytes=-n: los últimos n bytes.
        let Ok(n) = b.parse::<u64>() else {
            return RangeOutcome::Full;
        };
        if n == 0 || size == 0 {
            return RangeOutcome::Unsatisfiable;
        }
        return RangeOutcome::Partial {
            start: size.saturating_sub(n),
            end: size - 1,
        };
    }
    let Ok(start) = a.parse::<u64>() else {
        return RangeOutcome::Full;
    };
    if start >= size {
        return RangeOutcome::Unsatisfiable;
    }
    if b.is_empty() {
        return RangeOutcome::Partial {
            start,
            end: size - 1,
        };
    }
    let Ok(end) = b.parse::<u64>() else {
        return RangeOutcome::Full;
    };
    if end < start {
        return RangeOutcome::Unsatisfiable;
    }
    RangeOutcome::Partial {
        start,
        end: end.min(size - 1),
    }
}

/// GET /api/files/{id}/download   (?inline=1 para previsualizar).
/// El id de otro usuario -> 404. Soporta Range (206/416): imprescindible
/// para que el navegador pueda avanzar/retroceder en vídeo y audio.
pub async fn download(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<DownloadQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let rec = get_owned_or_404(&state, &id, &user.id).await?;
    if rec.is_dir {
        return Err(ApiError::BadRequest(
            "una carpeta no se puede descargar".into(),
        ));
    }
    let inline = matches!(q.inline.as_deref(), Some("1") | Some("true"));
    serve_download(&state, &rec, &headers, inline).await
}

/// Sirve el contenido de un registro ya autorizado (sesión propia o enlace
/// público de shares, Fase 6), con Range (206/416) y anti-traversal.
pub(crate) async fn serve_download(
    state: &AppState,
    rec: &FileRecord,
    headers: &HeaderMap,
    inline: bool,
) -> ApiResult<Response> {
    if rec.storage_path.is_none() {
        return Err(ApiError::BadRequest("el archivo no tiene contenido".into()));
    }
    // El tamaño manda en la BD (el stream viene de la capa de almacenamiento:
    // SSD o nube descifrando si fue movido por overflow).
    let len = rec.size.max(0) as u64;

    let mime = rec
        .mime
        .clone()
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| {
            mime_guess::from_path(&rec.name)
                .first_or_octet_stream()
                .to_string()
        });
    let disposition = content_disposition(inline, &rec.name);

    let range_hdr = headers
        .get(RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let outcome = match &range_hdr {
        Some(h) => parse_range(h, len),
        None => RangeOutcome::Full,
    };

    match outcome {
        RangeOutcome::Unsatisfiable => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(ACCEPT_RANGES, "bytes")
            .header(CONTENT_RANGE, format!("bytes */{len}"))
            .body(Body::empty())
            .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string()))),
        RangeOutcome::Partial { start, end } => {
            let stream =
                crate::storage_backend::open_read_range(state, rec, start, end - start + 1).await?;
            let body = Body::from_stream(stream);
            Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(CONTENT_TYPE, mime)
                .header(CONTENT_LENGTH, end - start + 1)
                .header(CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
                .header(ACCEPT_RANGES, "bytes")
                .header(CONTENT_DISPOSITION, disposition)
                .body(body)
                .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
        }
        RangeOutcome::Full => {
            let stream = crate::storage_backend::open_read_range(state, rec, 0, u64::MAX).await?;
            let body = Body::from_stream(stream);
            Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, mime)
                .header(CONTENT_LENGTH, len)
                .header(ACCEPT_RANGES, "bytes")
                .header(CONTENT_DISPOSITION, disposition)
                .body(body)
                .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
        }
    }
}

// ---- Búsqueda, ruta de ancestros, carpetas, config pública (Fase 3) --------

/// GET /api/config (público): lo que la web necesita saber antes de login.
pub async fn public_config(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "allow_registration": state.allow_registration,
        "public_url": state.public_url,
    }))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub mime: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub min_size: Option<i64>,
    pub max_size: Option<i64>,
    pub content: Option<String>,
}

/// GET /api/search?q=text — busca por nombre en todo lo tuyo (máx. 200).
pub async fn search(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<Vec<FileInfo>>> {
    if q.q.as_deref().unwrap_or("").trim().is_empty()
        && q.name.as_deref().unwrap_or("").trim().is_empty()
        && q.mime.as_deref().unwrap_or("").trim().is_empty()
        && q.content.as_deref().unwrap_or("").trim().is_empty()
        && q.from.is_none()
        && q.to.is_none()
        && q.min_size.is_none()
        && q.max_size.is_none()
    {
        return Ok(Json(Vec::new()));
    }
    let name = q.name.as_deref().or(q.q.as_deref());
    let mut found = db::search_advanced(
        &state.pool,
        &user.id,
        name,
        q.mime.as_deref(),
        q.from.as_deref(),
        q.to.as_deref(),
        q.min_size,
        q.max_size,
    )
    .await?;
    if let Some(content) = q.content.as_deref().filter(|v| !v.trim().is_empty()) {
        let needle = content.to_lowercase();
        found.retain(|record| {
            if record.is_dir || record.mime.as_deref().unwrap_or("").starts_with("image/") {
                return false;
            }
            record
                .storage_path
                .as_deref()
                .and_then(|path| std::fs::read(state.blobs_dir.join(path)).ok())
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .map(|text| text.to_lowercase().contains(&needle))
                .unwrap_or(false)
        });
    }
    let mut infos: Vec<FileInfo> = found.iter().map(FileInfo::from).collect();
    annotate_cloud(&state, &user.id, &mut infos).await;
    Ok(Json(infos))
}

#[derive(Deserialize)]
pub struct MetadataReq {
    pub color_tag: Option<String>,
    pub note: Option<String>,
}

pub async fn update_metadata(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<MetadataReq>,
) -> ApiResult<Json<FileInfo>> {
    let color = req
        .color_tag
        .as_deref()
        .filter(|v| ["red", "orange", "yellow", "green", "blue", "purple"].contains(v));
    if req.color_tag.is_some() && color.is_none() {
        return Err(ApiError::BadRequest("etiqueta de color no válida".into()));
    }
    let _ = get_owned_or_404(&state, &id, &user.id).await?;
    db::update_file_metadata(&state.pool, &id, &user.id, color, req.note.as_deref()).await?;
    Ok(Json(FileInfo::from(
        &get_owned_or_404(&state, &id, &user.id).await?,
    )))
}

pub(crate) async fn require_admin(state: &AppState, user: &AuthUser) -> ApiResult<()> {
    if db::user_is_admin(&state.pool, &user.id).await? {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "se requiere una cuenta administradora".into(),
        ))
    }
}

#[derive(Deserialize)]
pub struct QuotaReq {
    pub quota_bytes: Option<i64>,
}

pub async fn admin_list_users(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<db::UserAdminRecord>>> {
    require_admin(&state, &user).await?;
    Ok(Json(db::admin_users(&state.pool).await?))
}

pub async fn admin_set_quota(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<QuotaReq>,
) -> ApiResult<StatusCode> {
    require_admin(&state, &user).await?;
    if req.quota_bytes.is_some_and(|value| value <= 0) {
        return Err(ApiError::BadRequest("la cuota debe ser positiva".into()));
    }
    if !db::set_user_quota(&state.pool, &id, req.quota_bytes).await? {
        return Err(ApiError::NotFound("usuario no encontrado".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct PathItem {
    pub id: String,
    pub name: String,
    pub is_dir: bool,
}

/// GET /api/files/{id}/path — cadena raíz→…→archivo, para las migas de pan
/// al saltar a un resultado de búsqueda. Solo archivos tuyos (404 si no).
pub async fn file_path(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<PathItem>>> {
    let mut rec = get_owned_or_404(&state, &id, &user.id).await?;
    let mut chain = Vec::new();
    // Tope de profundidad por si la BD tuviera un ciclo imposible.
    for _ in 0..1000 {
        chain.push(PathItem {
            id: rec.id.clone(),
            name: rec.name.clone(),
            is_dir: rec.is_dir,
        });
        match rec.parent_id.clone() {
            None => break,
            Some(pid) => rec = get_owned_or_404(&state, &pid, &user.id).await?,
        }
    }
    chain.reverse();
    Ok(Json(chain))
}

/// GET /api/folders — todas tus carpetas (para el selector "mover a…").
pub async fn list_folders(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<FileInfo>>> {
    let folders = db::list_all_folders(&state.pool, &user.id).await?;
    Ok(Json(folders.iter().map(FileInfo::from).collect()))
}

// ---- Renombrar -------------------------------------------------------------

#[derive(Deserialize, Serialize)]
pub struct RenameReq {
    pub name: String,
}

/// PATCH /api/files/{id}  {name}   (solo si es tuyo; si no, 404)
pub async fn rename(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<RenameReq>,
) -> ApiResult<Json<FileInfo>> {
    let _ = get_owned_or_404(&state, &id, &user.id).await?;
    let name = storage::sanitize_name(&req.name)?;
    db::update_name(&state.pool, &id, &name, &now()).await?;
    let rec = get_owned_or_404(&state, &id, &user.id).await?;
    Ok(Json(FileInfo::from(&rec)))
}

// ---- Mover -----------------------------------------------------------------

#[derive(Deserialize)]
pub struct MoveReq {
    /// null o ausente = mover a la raíz.
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// POST /api/files/{id}/move  {parent_id: <uuid|null>}
/// Tanto el archivo como la carpeta destino deben ser tuyos.
pub async fn move_file(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<MoveReq>,
) -> ApiResult<Json<FileInfo>> {
    let rec = get_owned_or_404(&state, &id, &user.id).await?;
    let target = resolve_parent(&state, req.parent_id, &user.id).await?;

    if let Some(target_id) = &target {
        if rec.is_dir {
            // Impedir meter una carpeta dentro de sí misma o de un descendiente.
            let mut cur: Option<String> = Some(target_id.clone());
            while let Some(cid) = cur {
                if cid == rec.id {
                    return Err(ApiError::BadRequest(
                        "no se puede mover una carpeta dentro de sí misma".into(),
                    ));
                }
                cur = get_owned_or_404(&state, &cid, &user.id).await?.parent_id;
            }
        }
    }
    db::update_parent(&state.pool, &id, target.as_deref(), &now()).await?;
    let rec = get_owned_or_404(&state, &id, &user.id).await?;
    Ok(Json(FileInfo::from(&rec)))
}

// ---- Borrar (carpetas: recursivo) ------------------------------------------

/// DELETE /api/files/{id}  -> 204. Fase 6: borrado SUAVE a la papelera
/// (lote nuevo por operación; restaurar revive solo ese lote). El borrado
/// definitivo vive en /api/trash/{id}. Solo si es tuyo; otro -> 404.
pub async fn delete_file(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let rec = get_owned_or_404(&state, &id, &user.id).await?;
    let subtree = db::subtree(&state.pool, &id).await?;
    let ids: Vec<String> = subtree.iter().map(|r| r.id.clone()).collect();
    let batch = Uuid::new_v4().to_string();
    db::soft_trash(&state.pool, &ids, &batch, &now()).await?;
    crate::features::log_activity(&state, &user.id, &user.username, "trash", &rec.name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::backup_freshness;
    #[test]
    fn backup_stale_after_seven_days() {
        let now = crate::timeutil::parse("2026-01-15T12:00:00+00:00").unwrap();
        assert_eq!(
            backup_freshness(Some("2026-01-01T12:00:00+00:00"), now),
            (true, Some(14))
        );
        assert_eq!(
            backup_freshness(Some("2026-01-10T12:00:00+00:00"), now),
            (false, Some(5))
        );
        assert_eq!(
            backup_freshness(Some("2026-01-08T12:00:00+00:00"), now),
            (false, Some(7))
        );
        assert_eq!(backup_freshness(None, now), (false, None));
    }
}
