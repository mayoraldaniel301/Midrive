//! Fase 6 — Papelera: listar raíces borradas, restaurar (revive el lote
//! con el que se borró), borrar definitivamente, vaciar y purga automática
//! por antigüedad (`trash_retention_days`, 0 = nunca).
//! Al arrancar se purgan las caducadas; al listar la papelera también
//! (poda perezosa acotada al usuario que consulta).

use crate::{
    auth::AuthUser,
    db::{self, FileInfo, FileRecord},
    error::{ApiError, ApiResult},
    handlers::AppState,
    storage,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};

fn not_found() -> ApiError {
    ApiError::NotFound("archivo/carpeta no encontrado".into())
}

/// ¿Es raíz de papelera? (Sin padre, o con padre vivo.)
async fn is_trash_root(state: &AppState, rec: &FileRecord) -> ApiResult<bool> {
    match &rec.parent_id {
        None => Ok(true),
        Some(pid) => match db::get_owned_any(&state.pool, pid, &rec.owner).await? {
            Some(parent) => Ok(parent.deleted_at.is_none()),
            None => Ok(true),
        },
    }
}

/// Borra definitivamente el subárbol (filas + blobs). Devuelve 204 vía handlers.
pub(crate) async fn permanent_subtree(state: &AppState, root: &FileRecord) -> ApiResult<()> {
    let subtree = db::subtree(&state.pool, &root.id).await?;
    let ids: Vec<String> = subtree.iter().map(|r| r.id.clone()).collect();
    let blobs: Vec<String> = subtree
        .iter()
        .filter_map(|r| r.storage_path.clone())
        .collect();
    // Si había copia en TeraBox, encola el borrado remoto (best effort).
    if state.terabox.is_some() {
        if let Ok(parts) = db::cloud_parts(&state.pool, &root.id).await {
            if !parts.is_empty() {
                let payload = parts
                    .iter()
                    .map(|p| p.remote_path.clone())
                    .collect::<Vec<_>>()
                    .join("\n");
                let ts = crate::timeutil::now_rfc3339();
                let _ =
                    db::queue_insert(&state.pool, &root.id, "delete", Some(&payload), &ts).await;
            }
        }
    }
    db::delete_many(&state.pool, &ids).await?;
    for name in blobs {
        let _ = tokio::fs::remove_file(storage::blob_path(&state.blobs_dir, &name)).await;
    }
    Ok(())
}

/// Purga caducados de un usuario (o de todos si owner=None). Nunca si
/// trash_retention_days <= 0.
pub(crate) async fn purge_expired(state: &AppState, owner: Option<&str>) -> ApiResult<()> {
    if state.trash_retention_days <= 0 {
        return Ok(());
    }
    let cutoff = crate::timeutil::fmt(
        &(time::OffsetDateTime::now_utc() - time::Duration::days(state.trash_retention_days)),
    );
    let expired = db::expired_deleted(&state.pool, owner, &cutoff).await?;
    for rec in &expired {
        if is_trash_root(state, rec).await? {
            permanent_subtree(state, rec).await?;
        }
    }
    Ok(())
}

/// Limpieza al arrancar (todos los usuarios).
pub async fn purge_all(state: &AppState) {
    if let Err(e) = purge_expired(state, None).await {
        tracing::warn!("no se pudo purgar la papelera al arrancar: {e}");
    }
}

/// GET /api/trash — raíces borradas del usuario (tras podar caducadas).
pub async fn list_trash(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<FileInfo>>> {
    purge_expired(&state, Some(&user.id)).await?;
    let rows = db::list_trash(&state.pool, &user.id).await?;
    let mut infos: Vec<FileInfo> = rows.iter().map(FileInfo::from).collect();
    crate::handlers::annotate_cloud(&state, &user.id, &mut infos).await;
    Ok(Json(infos))
}

/// POST /api/files/{id}/restore — revive el lote con el que se borró.
/// Solo raíces de papelera: si el padre sigue borrado, primero él.
pub async fn restore_file(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<FileInfo>> {
    purge_expired(&state, Some(&user.id)).await?;
    let rec = db::get_owned_any(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    if rec.deleted_at.is_none() {
        return Err(ApiError::Conflict(
            "el archivo no está en la papelera".into(),
        ));
    }
    if !is_trash_root(&state, &rec).await? {
        return Err(ApiError::Conflict(
            "restaura primero la carpeta que lo contiene".into(),
        ));
    }
    let batch = rec
        .deleted_batch
        .clone()
        .ok_or_else(|| ApiError::Conflict("el archivo no tiene lote de borrado".into()))?;
    db::restore_batch(&state.pool, &batch, &user.id).await?;
    crate::features::log_activity(&state, &user.id, &user.username, "restore", &rec.name).await;
    let restored = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(|| ApiError::Any(anyhow::anyhow!("restaurado pero no recuperable")))?;
    Ok(Json(FileInfo::from(&restored)))
}

/// DELETE /api/trash/{id} — borrado DEFINITIVO de un elemento (y su subárbol).
pub async fn permanent_delete(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let rec = db::get_owned_any(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(not_found)?;
    if rec.deleted_at.is_none() {
        return Err(ApiError::Conflict(
            "ese archivo no está en la papelera; usa Borrar para moverlo primero".into(),
        ));
    }
    crate::features::log_activity(
        &state,
        &user.id,
        &user.username,
        "delete_permanent",
        &rec.name,
    )
    .await;
    permanent_subtree(&state, &rec).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/trash — vacía toda la papelera del usuario.
pub async fn empty_trash(State(state): State<AppState>, user: AuthUser) -> ApiResult<StatusCode> {
    let roots = db::list_trash(&state.pool, &user.id).await?;
    for root in &roots {
        permanent_subtree(&state, root).await?;
    }
    crate::features::log_activity(&state, &user.id, &user.username, "empty_trash", "Papelera")
        .await;
    Ok(StatusCode::NO_CONTENT)
}
