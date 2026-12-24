//! Fase 4 — Subidas reanudables por trozos (chunks).
//!
//! Flujo: POST /api/uploads (init) -> PUT /api/uploads/{id}/chunks/{n} ->
//! GET /api/uploads/{id} (estado: qué trozos faltan) -> POST .../finish.
//! Todo con sesión y filtrado por owner. El contenido se escribe en un
//! temporal (<data_dir>\tmp-uploads\<id>.part) en el desplazamiento exacto
//! de cada trozo; re-subir un trozo lo sobrescribe (idempotente), así que
//! reanudar tras un corte es simplemente seguir por los que faltan.
//! Al finalizar se verifica que están todos, se calcula el SHA-256 en
//! streaming y el temporal pasa a blobs/ moviendo el archivo.

use crate::{
    db::{self, FileInfo, FileRecord, UploadRecord},
    error::{ApiError, ApiResult},
    handlers::{check_disk_space, check_quota, resolve_parent, AppState},
    storage,
};
use axum::{
    body::Body,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom};
use uuid::Uuid;

/// Tamaño de trozo: 1 MiB encaja de sobra en RAM por petición.
pub const CHUNK_SIZE: i64 = 1 << 20;

fn now() -> String {
    crate::timeutil::now_rfc3339()
}

fn total_chunks(size: i64) -> i64 {
    if size <= 0 {
        0
    } else {
        (size - 1) / CHUNK_SIZE + 1
    }
}

fn expected_len(size: i64, idx: i64) -> i64 {
    let start = idx * CHUNK_SIZE;
    CHUNK_SIZE.min(size - start)
}

fn tmp_path(state: &AppState, upload_id: &str) -> PathBuf {
    // upload_id lo genera el servidor (UUID) y solo se acepta si la fila
    // existe en BD para este usuario; aun así se valida el formato.
    debug_assert!(!upload_id.contains(['/', '\\']));
    state.uploads_tmp.join(format!("{upload_id}.part"))
}

async fn get_owned_upload(state: &AppState, id: &str, owner: &str) -> ApiResult<UploadRecord> {
    db::get_upload(&state.pool, id, owner)
        .await?
        .ok_or_else(|| ApiError::NotFound("subida no encontrada".into()))
}

#[derive(Deserialize)]
pub struct InitReq {
    pub name: String,
    pub size: i64,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// POST /api/uploads {name, size, mime?, parent_id?} -> 201 estado inicial.
pub async fn init_upload(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Json(req): Json<InitReq>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    if req.size < 0 {
        return Err(ApiError::BadRequest(
            "el tamaño no puede ser negativo".into(),
        ));
    }
    let name = storage::sanitize_name(&req.name)?;
    let parent_id = resolve_parent(&state, req.parent_id, &user.id).await?;
    // Cuota (Fase 6) y espacio libre del SSD: no se gasta ni un trozo
    // si el archivo no cabe en ninguno de los dos.
    check_quota(&state, &user.id, req.size).await?;
    check_disk_space(&state, req.size).await?;

    let ts = now();
    let rec = UploadRecord {
        id: Uuid::new_v4().to_string(),
        owner: user.id.clone(),
        name,
        parent_id,
        size_total: req.size,
        mime: req.mime.filter(|m| !m.is_empty()),
        chunk_size: CHUNK_SIZE,
        created_at: ts.clone(),
        updated_at: ts,
    };
    db::create_upload(&state.pool, &rec).await?;

    // Temporal con el tamaño final reservado (huecos = trozos por subir).
    let path = tmp_path(&state, &rec.id);
    let file = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .await?;
    if req.size > 0 {
        file.set_len(req.size as u64).await?;
    }
    drop(file);

    Ok((StatusCode::CREATED, Json(status_json(&state, &rec).await?)))
}

#[derive(Serialize)]
struct ChunkStatus {
    upload_id: String,
    size: i64,
    chunk_size: i64,
    received: Vec<i64>,
    missing: Vec<i64>,
    complete: bool,
}

async fn status_json(state: &AppState, rec: &UploadRecord) -> ApiResult<serde_json::Value> {
    let received = db::received_chunks(&state.pool, &rec.id).await?;
    let total = total_chunks(rec.size_total);
    let missing: Vec<i64> = (0..total).filter(|i| !received.contains(i)).collect();
    let st = ChunkStatus {
        upload_id: rec.id.clone(),
        size: rec.size_total,
        chunk_size: rec.chunk_size,
        complete: missing.is_empty(),
        missing,
        received,
    };
    serde_json::to_value(st).map_err(|e| ApiError::Any(e.into()))
}

/// GET /api/uploads/{id} — estado para reanudar (qué trozos faltan).
pub async fn upload_status(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let rec = get_owned_upload(&state, &id, &user.id).await?;
    Ok(Json(status_json(&state, &rec).await?))
}

/// PUT /api/uploads/{id}/chunks/{index} — cuerpo: los bytes del trozo.
/// Stream al temporal en su desplazamiento; idempotente ante reintentos.
pub async fn put_chunk(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Path((id, index)): Path<(String, i64)>,
    body: Body,
) -> ApiResult<Json<serde_json::Value>> {
    // Primero se drena el cuerpo (acotado al tamaño del trozo): responder
    // 404 sin leerlo hace que el cliente aborte la subida y ni vea el estado.
    let drain_limit = (CHUNK_SIZE + 1) as usize;
    let bytes = axum::body::to_bytes(body, drain_limit)
        .await
        .map_err(|e| ApiError::BadRequest(format!("error leyendo el trozo: {e}")))?;
    let rec = get_owned_upload(&state, &id, &user.id).await?;
    let total = total_chunks(rec.size_total);
    if index < 0 || index >= total {
        return Err(ApiError::BadRequest(format!(
            "índice de trozo fuera de rango (válidos: 0..{})",
            total.saturating_sub(1)
        )));
    }
    let expected = expected_len(rec.size_total, index);
    // El trozo entero (≤1 MiB) puede ir a RAM: es el diseño del protocolo.
    if bytes.len() as i64 != expected {
        return Err(ApiError::BadRequest(format!(
            "el trozo {index} debe tener {expected} bytes y llegaron {}",
            bytes.len()
        )));
    }

    let path = tmp_path(&state, &rec.id);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .await?;
    file.seek(SeekFrom::Start((index * CHUNK_SIZE) as u64))
        .await?;
    file.write_all(&bytes).await?;
    file.flush().await?;
    drop(file);

    db::add_chunk(&state.pool, &rec.id, index).await?;
    Ok(Json(status_json(&state, &rec).await?))
}

/// POST /api/uploads/{id}/finish — verifica, hashea y guarda como archivo.
pub async fn finish_upload(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<FileInfo>)> {
    let rec = get_owned_upload(&state, &id, &user.id).await?;
    let received = db::received_chunks(&state.pool, &rec.id).await?;
    let total = total_chunks(rec.size_total);
    let missing: Vec<i64> = (0..total).filter(|i| !received.contains(i)).collect();
    if !missing.is_empty() {
        return Err(ApiError::Conflict(format!(
            "aún faltan trozos: {missing:?}"
        )));
    }
    // Re-chequear al finalizar (otra subida pudo ocupar el hueco mientras
    // esta dormía). Si no cabe, la sesión queda viva para reintentar/abortar.
    check_quota(&state, &user.id, rec.size_total).await?;
    check_disk_space(&state, rec.size_total).await?;

    let path = tmp_path(&state, &rec.id);
    let meta = tokio::fs::metadata(&path).await?;
    if meta.len() as i64 != rec.size_total {
        return Err(ApiError::Conflict(
            "el temporal no coincide con el tamaño declarado".into(),
        ));
    }

    // SHA-256 en streaming sobre el temporal ya completo.
    let mut hasher = Sha256::new();
    let mut f = tokio::fs::File::open(&path).await?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    drop(f);
    let sha256 = format!("{:x}", hasher.finalize());

    // Mover el temporal a blobs/ con nombre UUID y registrar el archivo.
    let file_id = Uuid::new_v4().to_string();
    let final_path = storage::blob_path(&state.blobs_dir, &file_id);
    tokio::fs::rename(&path, &final_path).await?;

    let ts = now();
    let file_rec = FileRecord {
        id: file_id.clone(),
        name: rec.name.clone(),
        is_dir: false,
        size: rec.size_total,
        mime: rec.mime.clone(),
        parent_id: rec.parent_id.clone(),
        owner: user.id.clone(),
        storage_path: Some(file_id),
        sha256: Some(sha256),
        created_at: ts.clone(),
        updated_at: ts,
        deleted_at: None,
        deleted_batch: None,
        integrity_status: None,
        integrity_checked_at: None,
        color_tag: None,
        note: None,
    };
    if let Err(e) = db::insert(&state.pool, &file_rec).await {
        let _ = tokio::fs::remove_file(&final_path).await;
        return Err(e);
    }
    db::delete_upload(&state.pool, &rec.id).await?;
    crate::features::log_activity(&state, &user.id, &user.username, "upload", &rec.name).await;
    crate::terabox::enqueue_for_upload(&state, &file_rec.id, &user.id).await;

    Ok((StatusCode::CREATED, Json(FileInfo::from(&file_rec))))
}

/// DELETE /api/uploads/{id} — cancela la subida y borra el temporal.
pub async fn abort_upload(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let rec = get_owned_upload(&state, &id, &user.id).await?;
    db::delete_upload(&state.pool, &rec.id).await?;
    let _ = tokio::fs::remove_file(tmp_path(&state, &rec.id)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Limpieza al arrancar: sesiones de más de 7 días y sus temporales.
pub async fn cleanup_stale(state: &AppState) {
    let cutoff = crate::timeutil::fmt(&(time::OffsetDateTime::now_utc() - time::Duration::days(7)));
    match db::cleanup_old_uploads(&state.pool, &cutoff).await {
        Ok(ids) => {
            for id in &ids {
                let _ = tokio::fs::remove_file(tmp_path(state, id)).await;
            }
            if !ids.is_empty() {
                tracing::info!(
                    "limpieza inicial: {} subida(s) abandonada(s) eliminada(s)",
                    ids.len()
                );
            }
        }
        Err(e) => tracing::warn!("no se pudieron limpiar subidas viejas: {e}"),
    }
}
