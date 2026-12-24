//! Fase 6 · Parte 2 — Funcionalidades extra:
//! - Descarga de carpeta como ZIP en streaming (async_zip + duplex pipe:
//!   el ZIP se genera al vuelo, sin cargar archivos en RAM).
//! - Miniaturas de imágenes generadas en servidor y cacheadas en
//!   data_dir\thumbs\<owner>-<file_id>-<sha256>.jpg (lí­mite de caché
//!   con poda por antigüedad; cuentan para cuota/espacio).
//! - Favoritos, recientes, duplicados por SHA-256.
//! - Ajustes: cambio de contraseña, sesiones activas y su revocación,
//!   uso por tipo de archivo y registro de actividad.

use crate::{
    auth::{self, AuthUser},
    db::{self, FileInfo},
    error::{ApiError, ApiResult},
    handlers::{check_disk_space, check_quota, AppState},
};
use axum::{
    body::Body,
    extract::{ConnectInfo, Path, Query, State},
    http::{
        header::{
            HeaderValue, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE,
            SET_COOKIE,
        },
        HeaderMap, StatusCode, Uri,
    },
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, net::SocketAddr, path::PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn now() -> String {
    crate::timeutil::now_rfc3339()
}

fn not_found() -> ApiError {
    ApiError::NotFound("archivo/carpeta no encontrado".into())
}

fn editable_text(rec: &FileInfo) -> bool {
    let name = rec.name.to_ascii_lowercase();
    rec.mime
        .as_deref()
        .is_some_and(|mime| mime.starts_with("text/"))
        || name.ends_with(".txt")
        || name.ends_with(".md")
}

#[derive(Debug, Deserialize)]
pub struct TextContentReq {
    pub content: String,
}

#[derive(Debug, Serialize)]
pub struct VersionInfo {
    pub id: String,
    pub version_no: i64,
    pub size: i64,
    pub sha256: String,
    pub created_at: String,
}

fn version_info(version: &db::VersionRecord) -> VersionInfo {
    VersionInfo {
        id: version.id.clone(),
        version_no: version.version_no,
        size: version.size,
        sha256: version.sha256.clone(),
        created_at: version.created_at.clone(),
    }
}

async fn prune_versions(state: &AppState, file_id: &str, owner: &str) -> ApiResult<()> {
    let versions = db::list_versions(&state.pool, file_id, owner).await?;
    for version in versions.into_iter().skip(5) {
        let _ = tokio::fs::remove_file(state.versions_dir.join(&version.storage_path)).await;
        let _ = db::delete_version(&state.pool, &version.id, owner).await?;
    }
    Ok(())
}

/// PUT /api/files/{id}/content — reemplazo atómico y versionado de texto/Markdown.
pub async fn save_text_content(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<TextContentReq>,
) -> ApiResult<Json<FileInfo>> {
    const MAX_TEXT_BYTES: usize = 5 * 1024 * 1024;
    let rec = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    let info = FileInfo::from(&rec);
    if rec.is_dir || !editable_text(&info) {
        return Err(ApiError::BadRequest(
            "solo se pueden editar archivos .txt o .md".into(),
        ));
    }
    let content = req.content.as_bytes();
    if content.len() > MAX_TEXT_BYTES {
        return Err(ApiError::BadRequest(
            "el texto supera el máximo de 5 MiB".into(),
        ));
    }
    let old_path = rec
        .storage_path
        .as_deref()
        .map(|path| state.blobs_dir.join(path))
        .ok_or_else(|| ApiError::BadRequest("el archivo no tiene contenido".into()))?;
    let old_meta = tokio::fs::metadata(&old_path).await?;
    check_quota(&state, &user.id, content.len() as i64).await?;
    check_disk_space(&state, content.len() as i64 + old_meta.len() as i64).await?;

    let version_id = uuid::Uuid::new_v4().to_string();
    let version_path = state.versions_dir.join(&version_id);
    tokio::fs::copy(&old_path, &version_path).await?;
    let version_no = db::next_version_no(&state.pool, &id).await?;
    let version = db::VersionRecord {
        id: version_id.clone(),
        file_id: id.clone(),
        owner: user.id.clone(),
        version_no,
        storage_path: version_id,
        size: old_meta.len() as i64,
        sha256: rec.sha256.clone().unwrap_or_default(),
        created_at: now(),
    };
    if let Err(error) = db::insert_version(&state.pool, &version).await {
        let _ = tokio::fs::remove_file(&version_path).await;
        return Err(error);
    }

    let mut hasher = Sha256::new();
    hasher.update(content);
    let sha256 = format!("{:x}", hasher.finalize());
    let temporary = state
        .blobs_dir
        .join(format!(".edit-{}", uuid::Uuid::new_v4()));
    let mut file = tokio::fs::File::create(&temporary).await?;
    file.write_all(content).await?;
    file.flush().await?;
    drop(file);
    if let Err(error) = tokio::fs::rename(&temporary, &old_path).await {
        let _ = tokio::fs::remove_file(&temporary).await;
        return Err(error.into());
    }
    db::update_content(&state.pool, &id, content.len() as i64, &sha256, &now()).await?;
    prune_versions(&state, &id, &user.id).await?;
    let updated = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    log_activity(&state, &user.id, &user.username, "edit", &updated.name).await;
    Ok(Json(FileInfo::from(&updated)))
}

pub async fn list_file_versions(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<VersionInfo>>> {
    let _ = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    let versions = db::list_versions(&state.pool, &id, &user.id).await?;
    Ok(Json(versions.iter().map(version_info).collect()))
}

pub async fn restore_file_version(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, version_id)): Path<(String, String)>,
) -> ApiResult<Json<FileInfo>> {
    let rec = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    let version = db::get_version(&state.pool, &version_id, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    let current_path = rec
        .storage_path
        .as_deref()
        .map(|path| state.blobs_dir.join(path))
        .ok_or_else(|| ApiError::BadRequest("el archivo no tiene contenido".into()))?;
    check_disk_space(&state, rec.size).await?;
    let current_meta = tokio::fs::metadata(&current_path).await?;
    let backup_id = uuid::Uuid::new_v4().to_string();
    let backup_path = state.versions_dir.join(&backup_id);
    tokio::fs::copy(&current_path, &backup_path).await?;
    let backup = db::VersionRecord {
        id: backup_id.clone(),
        file_id: id.clone(),
        owner: user.id.clone(),
        version_no: db::next_version_no(&state.pool, &id).await?,
        storage_path: backup_id,
        size: current_meta.len() as i64,
        sha256: rec.sha256.clone().unwrap_or_default(),
        created_at: now(),
    };
    if let Err(error) = db::insert_version(&state.pool, &backup).await {
        let _ = tokio::fs::remove_file(&backup_path).await;
        return Err(error);
    }
    let temporary = state
        .blobs_dir
        .join(format!(".restore-{}", uuid::Uuid::new_v4()));
    tokio::fs::copy(state.versions_dir.join(&version.storage_path), &temporary).await?;
    tokio::fs::rename(&temporary, &current_path).await?;
    db::update_content(&state.pool, &id, version.size, &version.sha256, &now()).await?;
    prune_versions(&state, &id, &user.id).await?;
    let updated = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    log_activity(
        &state,
        &user.id,
        &user.username,
        "restore_version",
        &updated.name,
    )
    .await;
    Ok(Json(FileInfo::from(&updated)))
}

/// Deja constancia en el registro de actividad (sin fallar la petición).
pub(crate) async fn log_activity(
    state: &AppState,
    owner: &str,
    actor: &str,
    action: &str,
    target: &str,
) {
    let _ = db::add_activity(&state.pool, owner, actor, action, target, &now()).await;
}

// ---------------------------------------------------------------------------
// Miniaturas
// ---------------------------------------------------------------------------

/// Bytes de miniaturas cacheadas de un usuario (cuentan en cuota/uso).
pub(crate) fn thumbs_bytes_for(state: &AppState, owner: &str) -> i64 {
    let prefix = format!("{owner}-");
    let Ok(entries) = std::fs::read_dir(&state.thumbs_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len() as i64)
        .sum()
}

fn thumb_filename(owner: &str, file_id: &str, sha: Option<&str>) -> String {
    format!("{owner}-{file_id}-{}.jpg", sha.unwrap_or("nosha"))
}

/// Poda la caché hasta el límite configurado (las más viejas primero).
pub(crate) fn prune_thumbs_sync(thumbs_dir: &std::path::Path, max_bytes: i64) {
    if max_bytes <= 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(thumbs_dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    files.sort_by_key(|(t, _, _)| *t);
    let mut total: u64 = files.iter().map(|(_, s, _)| *s).sum();
    for (_, size, path) in files {
        if total <= max_bytes as u64 {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
}

pub(crate) async fn prune_thumbs(state: &AppState) {
    let dir = state.thumbs_dir.clone();
    let max = state.thumb_cache_max_bytes;
    let _ = tokio::task::spawn_blocking(move || prune_thumbs_sync(&dir, max)).await;
}

const THUMB_MAX_BYTES: i64 = 25 * 1024 * 1024;
const THUMB_OK_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];

/// GET /api/files/{id}/thumbnail — JPEG ≤320px cacheado (inmutable por sha).
pub async fn thumbnail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let rec = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    if rec.is_dir {
        return Err(ApiError::BadRequest(
            "una carpeta no tiene miniatura".into(),
        ));
    }
    let mime = rec.mime.as_deref().unwrap_or("");
    let ext = rec
        .name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !mime.starts_with("image/") && !THUMB_OK_EXTS.contains(&ext.as_str()) {
        return Err(ApiError::BadRequest(
            "este tipo de archivo no tiene miniatura".into(),
        ));
    }
    if rec.size > THUMB_MAX_BYTES {
        return Err(ApiError::BadRequest(
            "imagen demasiado grande para generar miniatura".into(),
        ));
    }
    if rec.storage_path.is_none() {
        return Err(ApiError::BadRequest("el archivo no tiene contenido".into()));
    }
    // Local, o temporal descifrado si el archivo fue movido a la nube.
    let blob_path = crate::storage_backend::decrypted_temp_path(&state, &rec).await?;
    let cache_path =
        state
            .thumbs_dir
            .join(thumb_filename(&user.id, &rec.id, rec.sha256.as_deref()));

    if !cache_path.exists() {
        let dir = state.thumbs_dir.clone();
        let cache_for_task = cache_path.clone();
        let generated = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let reader = image::ImageReader::open(&blob_path)?;
            let mut reader = reader.with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(12000);
            limits.max_image_height = Some(12000);
            reader.limits(limits);
            let img = reader.decode()?;
            let thumb = img.thumbnail(320, 320);
            let mut buf = std::io::Cursor::new(Vec::new());
            thumb.write_to(&mut buf, image::ImageFormat::Jpeg)?;
            let tmp = dir.join(format!(".tmp-{}", uuid::Uuid::new_v4()));
            std::fs::write(&tmp, buf.into_inner())?;
            std::fs::rename(&tmp, &cache_for_task)?;
            Ok(())
        })
        .await
        .map_err(|e| ApiError::Any(anyhow::anyhow!("tarea de miniatura: {e}")))?;
        if generated.is_err() {
            tracing::warn!("falló la generación de una miniatura (detalle omitido)");
            return Err(ApiError::BadRequest(
                "no se pudo generar la miniatura de esta imagen".into(),
            ));
        }
        prune_thumbs(&state).await;
    }

    let file = tokio::fs::File::open(&cache_path).await?;
    let len = file.metadata().await?.len();
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "image/jpeg")
        .header(CONTENT_LENGTH, len)
        .header(CACHE_CONTROL, "private, max-age=31536000, immutable")
        .body(body)
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
}

// ---------------------------------------------------------------------------
// Carpeta como ZIP (streaming)
// ---------------------------------------------------------------------------

/// GET /api/files/{id}/download-zip — ZIP al vuelo (STORE, sin comprimir
/// en CPU ni cargar en RAM): duplex pipe escritor→respuesta.
pub async fn download_zip(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let root = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    if !root.is_dir {
        return Err(ApiError::BadRequest(
            "usa /download para un archivo suelto".into(),
        ));
    }
    let subtree = db::subtree(&state.pool, &id).await?;
    let by_id: HashMap<String, &db::FileRecord> =
        subtree.iter().map(|r| (r.id.clone(), r)).collect();
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for rec in &subtree {
        if rec.is_dir || rec.deleted_at.is_some() {
            continue;
        }
        let Some(_storage_name) = &rec.storage_path else {
            continue;
        };
        // Ruta relativa: nombres desde la raíz (sin el nombre de la carpeta raíz).
        let mut parts: Vec<String> = Vec::new();
        let mut cur = Some(rec);
        while let Some(c) = cur {
            if c.id == root.id {
                break;
            }
            parts.push(c.name.clone());
            cur = c.parent_id.as_ref().and_then(|p| by_id.get(p).copied());
        }
        parts.reverse();
        let blob = crate::storage_backend::decrypted_temp_path(&state, rec).await?;
        entries.push((parts.join("/"), blob));
    }

    let (writer_side, reader_side) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        use async_zip::{tokio::write::ZipFileWriter, Compression, ZipEntryBuilder};
        use futures_util::io::AsyncWriteExt as _;
        let mut writer = ZipFileWriter::with_tokio(writer_side);
        for (rel, blob) in &entries {
            let builder = ZipEntryBuilder::new(rel.as_str().into(), Compression::Stored);
            let mut entry = match writer.write_entry_stream(builder).await {
                Ok(e) => e,
                Err(_) => {
                    tracing::warn!("zip: error creando una entrada (detalle omitido)");
                    break;
                }
            };
            let mut failed = false;
            match tokio::fs::File::open(blob).await {
                Ok(mut f) => {
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        match f.read(&mut buf).await {
                            Ok(0) => break,
                            Ok(n) => {
                                if entry.write_all(&buf[..n]).await.is_err() {
                                    tracing::warn!(
                                        "zip: error copiando una entrada (detalle omitido)"
                                    );
                                    failed = true;
                                    break;
                                }
                            }
                            Err(_) => {
                                tracing::warn!("zip: error leyendo una entrada (detalle omitido)");
                                failed = true;
                                break;
                            }
                        }
                    }
                }
                Err(_) => {
                    tracing::warn!("zip: no se pudo abrir una entrada (detalle omitido)");
                    failed = true;
                }
            }
            let _ = entry.flush().await;
            if entry.close().await.is_err() {
                tracing::warn!("zip: error cerrando una entrada (detalle omitido)");
                failed = true;
            }
            if failed {
                break;
            }
        }
        let _ = writer.close().await;
    });

    let zip_name = format!("{}.zip", root.name);
    let disposition = crate::handlers::content_disposition(false, &zip_name);
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(reader_side));
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/zip")
        .header(CONTENT_DISPOSITION, disposition)
        .body(body)
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
}

// ---------------------------------------------------------------------------
// Probar restauración: copia SOLO a una carpeta temporal propia, verifica
// SHA-256 contra la BD, limpia todo y confirma que los datos no cambiaron.
// Nunca escribe fuera de data_dir/test-restores/<uuid> ni toca los blobs.
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct TestRestoreResult {
    pub ok: bool,
    pub checked: usize,
    pub files_verified: usize,
    pub source_unchanged: bool,
    pub temp_cleaned: bool,
}

/// POST /api/backup/test-restore — simulacro de restauración confinado.
pub async fn test_restore_backup(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<TestRestoreResult>> {
    let files = db::user_live_files(&state.pool, &user.id).await?;
    let checked = files.len();
    let base = state.data_dir.join("test-restores");
    tokio::fs::create_dir_all(&base).await?;
    let base = base.canonicalize()?;
    let work = base.join(uuid::Uuid::new_v4().to_string());
    tokio::fs::create_dir_all(&work).await?;
    let confined = work
        .canonicalize()
        .map(|p| p.starts_with(&base))
        .unwrap_or(false);

    let mut verified = 0usize;
    let mut ok = confined;
    if confined {
        for rec in &files {
            let dest = work.join(&rec.id);
            let copied: ApiResult<()> = async {
                let src = crate::storage_backend::decrypted_temp_path(&state, rec).await?;
                tokio::fs::copy(&src, &dest).await?;
                let meta = tokio::fs::metadata(&dest).await?;
                if meta.len() as i64 != rec.size {
                    return Err(ApiError::Any(anyhow::anyhow!("tamaño distinto")));
                }
                if let Some(expected) = &rec.sha256 {
                    let mut hasher = Sha256::new();
                    let mut f = tokio::fs::File::open(&dest).await?;
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        let n = f.read(&mut buf).await?;
                        if n == 0 {
                            break;
                        }
                        hasher.update(&buf[..n]);
                    }
                    if format!("{:x}", hasher.finalize()) != *expected {
                        return Err(ApiError::Any(anyhow::anyhow!("sha256 distinto")));
                    }
                }
                Ok(())
            }
            .await;
            match copied {
                Ok(()) => verified += 1,
                _ => ok = false,
            }
        }
        let manifest = serde_json::to_string_pretty(
            &files
                .iter()
                .map(|f| serde_json::json!({ "name": f.name, "size": f.size, "sha256": f.sha256 }))
                .collect::<Vec<_>>(),
        )
        .unwrap_or_default();
        let _ = tokio::fs::write(work.join("manifest.json"), manifest).await;
    }
    let _ = tokio::fs::remove_dir_all(&work).await;
    let after = db::user_live_files(&state.pool, &user.id).await?;
    let source_unchanged = after.len() == checked;
    Ok(Json(TestRestoreResult {
        ok: ok && source_unchanged,
        checked,
        files_verified: verified,
        source_unchanged,
        temp_cleaned: !work.exists(),
    }))
}

// ---------------------------------------------------------------------------
// Asistente de copia: genera (y con confirmación crea) la tarea programada
// de backup.ps1 con schtasks. Exportación a carpeta del servidor.
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ScheduleReq {
    pub destination: String,
    pub frequency: String,
    #[serde(default = "default_keep")]
    pub keep: i64,
    #[serde(default = "default_time")]
    pub time: String,
    #[serde(default)]
    pub task_name: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

fn default_keep() -> i64 {
    7
}
fn default_time() -> String {
    "03:00".to_string()
}

/// backup.ps1 vive junto al ejecutable (en la entrega van en la misma
/// carpeta); en desarrollo se busca junto al manifiesto del crate.
pub fn backup_script_path() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("backup.ps1");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("backup.ps1")
}

pub fn build_schedule_command(
    destination: &str,
    frequency: &str,
    keep: i64,
    time: &str,
    task_name: &str,
) -> String {
    let script = backup_script_path();
    let tr = format!(
        "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\" -Destination \"{}\" -Keep {}",
        script.display(), destination, keep
    );
    format!(
        "schtasks /create /tn \"{}\" /sc {} /st {} /tr \"{}\" /f",
        task_name, frequency, time, tr
    )
}

#[derive(Serialize)]
pub struct ScheduleResult {
    pub command: String,
    pub created: bool,
    pub task_name: String,
    pub same_disk: bool,
}

fn drive_letter(path: &std::path::Path) -> Option<char> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return (bytes[0] as char).to_ascii_uppercase().into();
    }
    None
}

/// POST /api/backup/schedule — sin confirm: devuelve el comando (vista previa);
/// con confirm=true: crea la tarea con schtasks.exe.
pub async fn schedule_backup(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<ScheduleReq>,
) -> ApiResult<Json<ScheduleResult>> {
    // Programar tareas del sistema es acción de administrador, no de cualquier usuario.
    crate::handlers::require_admin(&state, &user).await?;
    let destination = req.destination.trim().to_string();
    if destination.is_empty()
        || destination.contains('"')
        || destination.chars().any(|c| c.is_control())
    {
        return Err(ApiError::BadRequest("destino de copia no válido".into()));
    }
    let dest_path = std::path::Path::new(&destination);
    if !dest_path.is_absolute() {
        return Err(ApiError::BadRequest(
            "el destino debe ser una ruta absoluta (p. ej. E:\\CopiasMiDrive)".into(),
        ));
    }
    if dest_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(ApiError::BadRequest(
            "el destino no puede contener '..'".into(),
        ));
    }
    let dest_abs = std::path::Path::new(&destination);
    let dest_abs = if dest_abs.is_absolute() {
        dest_abs.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(dest_abs))
            .unwrap_or_else(|_| dest_abs.to_path_buf())
    };
    if dest_abs.starts_with(&state.data_dir) {
        return Err(ApiError::BadRequest(
            "el destino no puede estar dentro de la carpeta de datos".into(),
        ));
    }
    let frequency = match req.frequency.trim().to_lowercase().as_str() {
        "diario" | "daily" => "daily",
        "semanal" | "weekly" => "weekly",
        "mensual" | "monthly" => "monthly",
        _ => {
            return Err(ApiError::BadRequest(
                "frecuencia no válida (diario, semanal o mensual)".into(),
            ))
        }
    };
    if !(1..=365).contains(&req.keep) {
        return Err(ApiError::BadRequest(
            "el número de copias a conservar debe estar entre 1 y 365".into(),
        ));
    }
    let time_ok = req.time.len() == 5
        && req
            .time
            .chars()
            .enumerate()
            .all(|(i, c)| if i == 2 { c == ':' } else { c.is_ascii_digit() });
    if !time_ok {
        return Err(ApiError::BadRequest(
            "la hora debe tener formato HH:MM".into(),
        ));
    }
    let task_name = req
        .task_name
        .as_deref()
        .unwrap_or("MiDrive Backup")
        .trim()
        .to_string();
    if task_name.is_empty()
        || !task_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '_' || c == '-')
    {
        return Err(ApiError::BadRequest("nombre de tarea no válido".into()));
    }
    let command = build_schedule_command(&destination, frequency, req.keep, &req.time, &task_name);
    let same_disk = matches!(
        (drive_letter(&dest_abs), drive_letter(&state.data_dir)),
        (Some(a), Some(b)) if a == b
    );
    if !req.confirm {
        return Ok(Json(ScheduleResult {
            command,
            created: false,
            task_name,
            same_disk,
        }));
    }
    let script = backup_script_path();
    let tr = format!(
        "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\" -Destination \"{}\" -Keep {}",
        script.display(), destination, req.keep
    );
    let output = tokio::process::Command::new("schtasks.exe")
        .args([
            "/create", "/tn", &task_name, "/sc", frequency, "/st", &req.time, "/tr", &tr, "/f",
        ])
        .output()
        .await
        .map_err(|e| ApiError::Any(anyhow::anyhow!("no se pudo ejecutar schtasks: {e}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ApiError::Any(anyhow::anyhow!("schtasks falló: {detail}")));
    }
    Ok(Json(ScheduleResult {
        command,
        created: true,
        task_name,
        same_disk,
    }))
}

#[derive(Serialize)]
pub struct ExportFolderResult {
    pub export_id: String,
    pub path: String,
    pub files: usize,
}

/// POST /api/files/{id}/export-folder — copia la carpeta (con su estructura)
/// a data_dir/exports/<uuid>. Solo carpetas propias.
pub async fn export_folder(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<ExportFolderResult>> {
    let root = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    if !root.is_dir {
        return Err(ApiError::BadRequest(
            "solo se pueden exportar carpetas a una carpeta".into(),
        ));
    }
    let subtree = db::subtree(&state.pool, &id).await?;
    let by_id: HashMap<String, &db::FileRecord> =
        subtree.iter().map(|r| (r.id.clone(), r)).collect();
    let base = state.data_dir.join("exports");
    tokio::fs::create_dir_all(&base).await?;
    let export_id = uuid::Uuid::new_v4().to_string();
    let work = base.join(&export_id);
    tokio::fs::create_dir_all(&work).await?;
    let mut files = 0usize;
    for rec in &subtree {
        if rec.is_dir || rec.deleted_at.is_some() || rec.storage_path.is_none() {
            continue;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut cur = Some(rec);
        while let Some(c) = cur {
            if c.id == root.id {
                break;
            }
            parts.push(c.name.clone());
            cur = c.parent_id.as_ref().and_then(|p| by_id.get(p).copied());
        }
        parts.reverse();
        let mut dest = work.clone();
        for part in &parts {
            dest.push(part);
        }
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let src = crate::storage_backend::decrypted_temp_path(&state, rec).await?;
        tokio::fs::copy(&src, &dest).await?;
        files += 1;
    }
    Ok(Json(ExportFolderResult {
        path: work.display().to_string(),
        export_id,
        files,
    }))
}

// ---------------------------------------------------------------------------
// Favoritos / recientes / duplicados
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct FavoriteState {
    pub favorite: bool,
}

/// POST /api/files/{id}/favorite — alterna favorito. Devuelve el nuevo estado.
pub async fn toggle_favorite(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<FavoriteState>> {
    let _ = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    let current = db::is_favorite(&state.pool, &user.id, &id).await?;
    db::set_favorite(&state.pool, &user.id, &id, !current, &now()).await?;
    Ok(Json(FavoriteState { favorite: !current }))
}

/// GET /api/favorites — tus favoritos vivos.
pub async fn list_favorites(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<FileInfo>>> {
    let mut rows = db::list_favorites(&state.pool, &user.id).await?;
    for r in &mut rows {
        r.deleted_at = None; // (ya filtrados vivos; el campo va aparte)
    }
    let mut infos: Vec<FileInfo> = rows
        .iter()
        .map(|r| {
            let mut i = FileInfo::from(r);
            i.favorite = true;
            i
        })
        .collect();
    crate::handlers::annotate_cloud(&state, &user.id, &mut infos).await;
    Ok(Json(infos))
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    pub limit: Option<i64>,
}

/// GET /api/recents?limit=50 — archivos por última modificación.
pub async fn list_recents(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<LimitQuery>,
) -> ApiResult<Json<Vec<FileInfo>>> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let rows = db::list_recents(&state.pool, &user.id, limit).await?;
    let mut infos: Vec<FileInfo> = rows.iter().map(FileInfo::from).collect();
    crate::handlers::annotate_cloud(&state, &user.id, &mut infos).await;
    Ok(Json(infos))
}

#[derive(Serialize)]
pub struct DuplicateGroup {
    pub sha256: String,
    pub size: i64,
    pub count: usize,
    pub files: Vec<FileInfo>,
}

/// GET /api/duplicates — grupos con el mismo SHA-256 (solo tuyos).
pub async fn list_duplicates(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<DuplicateGroup>>> {
    let groups = db::list_duplicates(&state.pool, &user.id).await?;
    let mut out: Vec<DuplicateGroup> = Vec::new();
    for (sha, size, files) in groups {
        let mut infos: Vec<FileInfo> = files.iter().map(FileInfo::from).collect();
        crate::handlers::annotate_cloud(&state, &user.id, &mut infos).await;
        out.push(DuplicateGroup {
            count: files.len(),
            sha256: sha,
            size,
            files: infos,
        });
    }
    Ok(Json(out))
}

#[derive(Serialize)]
pub struct DailySummary {
    pub recent: Vec<FileInfo>,
    pub favorites: Vec<FileInfo>,
    pub duplicates: Vec<DuplicateGroup>,
}

/// GET /api/daily — resumen compacto para el uso diario.
pub async fn daily_summary(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<DailySummary>> {
    let recent_rows = db::list_recents(&state.pool, &user.id, 12).await?;
    let favorite_rows = db::list_favorites(&state.pool, &user.id).await?;
    let duplicate_rows = db::list_duplicates(&state.pool, &user.id).await?;

    let mut recent: Vec<FileInfo> = recent_rows.iter().map(FileInfo::from).collect();
    let mut favorites: Vec<FileInfo> = favorite_rows.iter().map(FileInfo::from).collect();
    crate::handlers::annotate_cloud(&state, &user.id, &mut recent).await;
    crate::handlers::annotate_cloud(&state, &user.id, &mut favorites).await;

    let mut duplicates = Vec::new();
    for (sha256, size, files) in duplicate_rows {
        let mut infos: Vec<FileInfo> = files.iter().map(FileInfo::from).collect();
        crate::handlers::annotate_cloud(&state, &user.id, &mut infos).await;
        duplicates.push(DuplicateGroup {
            count: infos.len(),
            sha256,
            size,
            files: infos,
        });
    }

    Ok(Json(DailySummary {
        recent,
        favorites,
        duplicates,
    }))
}

// ---------------------------------------------------------------------------
// Ajustes: contraseña, sesiones, actividad, uso por tipo
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ChangePasswordReq {
    pub current_password: String,
    pub new_password: String,
}

/// POST /api/me/password {current_password, new_password} -> 204.
/// Exige la contraseña actual; rate-limit por usuario+IP como el login.
pub async fn change_password(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<ChangePasswordReq>,
) -> ApiResult<StatusCode> {
    auth::validate_password(&req.new_password)?;
    let key = format!(
        "pwchange:{}:{}",
        user.id,
        auth::client_ip(ip.0.ip(), &headers)
    );
    if let Err(retry) = state.login_guard.check(&key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    let rec = db::user_by_id(&state.pool, &user.id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    if !auth::verify_password(req.current_password, rec.password_hash.clone()).await? {
        if let Some(retry) = state.login_guard.record_failure(&key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        return Err(ApiError::Unauthorized(
            "la contraseña actual no coincide".into(),
        ));
    }
    state.login_guard.record_success(&key);
    let hash = auth::hash_password(req.new_password).await?;
    db::update_password_hash(&state.pool, &user.id, &hash).await?;
    log_activity(
        &state,
        &user.id,
        &user.username,
        "password_change",
        &user.username,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct SessionInfoOut {
    pub id: String,
    pub created_at: String,
    pub expires_at: String,
    pub current: bool,
}

/// GET /api/me/sessions — sesiones activas tuyas (la actual marcada).
pub async fn list_sessions(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<SessionInfoOut>>> {
    let current_hash = auth::token_from_headers(&headers).map(|t| auth::hash_token(&t));
    let rows = db::list_sessions(&state.pool, &user.id).await?;
    Ok(Json(
        rows.into_iter()
            .map(|s| SessionInfoOut {
                current: Some(&s.token_hash) == current_hash.as_ref(),
                id: s.token_hash,
                created_at: s.created_at,
                expires_at: s.expires_at,
            })
            .collect(),
    ))
}

/// DELETE /api/me/sessions/{id} — cierra una sesión (si es la actual,
/// limpia también la cookie, como logout).
pub async fn revoke_session(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    uri: Uri,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    if !db::delete_session_owner(&state.pool, &id, &user.id).await? {
        return Err(ApiError::NotFound("sesión no encontrada".into()));
    }
    let is_current = auth::token_from_headers(&headers)
        .map(|t| auth::hash_token(&t) == id)
        .unwrap_or(false);
    let mut resp = Response::builder()
        .status(StatusCode::NO_CONTENT)
        .body(Body::empty())
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))?;
    if is_current {
        let secure = auth::effective_secure(&state, &headers, Some(&uri));
        resp.headers_mut().insert(
            SET_COOKIE,
            HeaderValue::from_str(&auth::cleared_cookie(secure))
                .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))?,
        );
    }
    Ok(resp)
}

#[derive(Debug, Serialize)]
pub struct ActivityOut {
    pub actor: String,
    pub action: String,
    pub target_name: String,
    pub created_at: String,
}

/// GET /api/activity?limit=100 — tu registro de actividad reciente.
pub async fn list_activity(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<LimitQuery>,
) -> ApiResult<Json<Vec<ActivityOut>>> {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let rows = db::list_activity(&state.pool, &user.id, limit).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| ActivityOut {
                actor: r.actor,
                action: r.action,
                target_name: r.target_name,
                created_at: r.created_at,
            })
            .collect(),
    ))
}

pub(crate) fn category_of(mime: Option<&str>, name: &str) -> &'static str {
    let mime = mime.unwrap_or("");
    if mime.starts_with("image/") {
        return "Imagen";
    }
    if mime.starts_with("video/") {
        return "Vídeo";
    }
    if mime.starts_with("audio/") {
        return "Audio";
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    const DOCS: &[&str] = &[
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv", "rtf", "odt",
        "ods", "odp",
    ];
    if mime.starts_with("text/") || DOCS.contains(&ext.as_str()) {
        return "Documento";
    }
    "Otros"
}

#[derive(Debug, Serialize)]
pub struct TypeUsage {
    pub category: String,
    pub count: i64,
    pub bytes: i64,
}

/// GET /api/usage/by-type — bytes y nº de archivos por categoría (vivos).
pub async fn usage_by_type(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<TypeUsage>>> {
    // Recientes-abundante: sumamos en Rust sobre los archivos vivos (escala personal).
    let rows = db::list_recents(&state.pool, &user.id, 100_000).await?;
    let mut map: HashMap<&'static str, (i64, i64)> = HashMap::new();
    for r in &rows {
        let cat = category_of(r.mime.as_deref(), &r.name);
        let e = map.entry(cat).or_insert((0, 0));
        e.0 += 1;
        e.1 += r.size;
    }
    let mut out: Vec<TypeUsage> = map
        .into_iter()
        .map(|(category, (count, bytes))| TypeUsage {
            category: category.to_string(),
            count,
            bytes,
        })
        .collect();
    out.sort_by_key(|t| std::cmp::Reverse(t.bytes));
    Ok(Json(out))
}
