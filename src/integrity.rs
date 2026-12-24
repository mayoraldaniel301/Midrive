//! Comprobación de integridad (Parte 1): compara el SHA-256 de cada blob
//! con el registrado en la BD, marca faltantes/corruptos y lo deja
//! visible en Ajustes. Programable con `integrity_check_interval_hours`
//! (0 = desactivada); también manual desde Ajustes.

use crate::{
    auth::AuthUser,
    db::{self, FileInfo},
    error::ApiResult,
    handlers::AppState,
    storage,
};
use axum::{extract::State, Json};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

#[derive(Debug, Serialize, Clone, Copy, Default)]
pub struct Summary {
    pub checked: i64,
    pub ok: i64,
    pub missing: i64,
    pub corrupt: i64,
}

async fn sha256_of(path: &std::path::Path) -> Option<String> {
    let mut f = tokio::fs::File::open(path).await.ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).await.ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(crate::terabox::hex_encode_pub(&h.finalize()))
}

/// Comprueba los archivos de un usuario (None = todos) y marca estados.
pub async fn run_check(state: &AppState, owner: Option<&str>) -> ApiResult<Summary> {
    let candidates = db::integrity_candidates(&state.pool, owner).await?;
    let mut sum = Summary::default();
    for rec in &candidates {
        let checked_at = crate::timeutil::now_rfc3339();
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        let path = match storage::ensure_inside(&state.blobs_dir, storage_name) {
            Ok(p) => p,
            Err(_) => {
                let _ = db::set_integrity(&state.pool, &rec.id, "missing", &checked_at).await;
                sum.checked += 1;
                sum.missing += 1;
                continue;
            }
        };
        if !path.exists() {
            let _ = db::set_integrity(&state.pool, &rec.id, "missing", &checked_at).await;
            sum.checked += 1;
            sum.missing += 1;
            continue;
        }
        let status = match (&rec.sha256, sha256_of(&path).await) {
            (Some(expected), Some(actual)) if !actual.eq_ignore_ascii_case(expected) => "corrupt",
            _ => "ok",
        };
        let _ = db::set_integrity(&state.pool, &rec.id, status, &checked_at).await;
        sum.checked += 1;
        match status {
            "ok" => sum.ok += 1,
            _ => sum.corrupt += 1,
        }
    }
    Ok(sum)
}

/// Bucle programado: primer pase a los 60 s y luego según intervalo.
pub async fn run_scheduled(state: AppState, interval_hours: i64) {
    if interval_hours <= 0 {
        return;
    }
    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    loop {
        match run_check(&state, None).await {
            Ok(s) => {
                tracing::info!(
                    "integridad: comprobados={} ok={} missing={} corrupt={}",
                    s.checked,
                    s.ok,
                    s.missing,
                    s.corrupt
                );
            }
            Err(e) => tracing::warn!("integridad: error en la comprobación: {e}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(
            (interval_hours as u64) * 3600,
        ))
        .await;
    }
}

/// POST /api/settings/integrity/run — comprobación manual (tus archivos).
pub async fn run_handler(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Summary>> {
    Ok(Json(run_check(&state, Some(&user.id)).await?))
}

#[derive(Serialize)]
pub struct IntegrityStatus {
    pub checked: i64,
    pub ok: i64,
    pub missing: i64,
    pub corrupt: i64,
    pub issues: Vec<FileInfo>,
}

/// GET /api/settings/integrity — resumen y problemas de tus archivos.
pub async fn status_handler(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<IntegrityStatus>> {
    let (checked, ok, missing, corrupt) = db::integrity_counts(&state.pool, &user.id).await?;
    let issues = db::integrity_issues(&state.pool, &user.id).await?;
    Ok(Json(IntegrityStatus {
        checked,
        ok,
        missing,
        corrupt,
        issues: issues.iter().map(FileInfo::from).collect(),
    }))
}
