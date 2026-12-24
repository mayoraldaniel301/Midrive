//! Fase 6 — Enlaces para compartir (sin login, solo para ese archivo).
//!
//! - Token aleatorio de 256 bits; en BD solo su SHA-256 (como las sesiones).
//! - Caducidad opcional y contraseña opcional (argon2). Desbloquear emite
//!   una cookie temporal (`midrive_share`, HttpOnly) acotada a /api/public.
//! - Anti fuerza bruta en la contraseña: mismo limitador que el login,
//!   con clave compartida por enlace+IP real (tras Tailscale Serve, la
//!   última entrada de X-Forwarded-For desde loopback).
//! - Anti traversal: el archivo se resuelve por id desde la fila del share;
//!   el token jamás toca el sistema de archivos. La descarga reutiliza
//!   serve_download (Range + rutas verificadas dentro de blobs/).
//! - Alcance Tailscale: la URL /s/<token> solo resuelve dentro de la tailnet
//!   (o en localhost). Fuera de ella el enlace no existe: no hay exposición
//!   a Internet si no usas Funnel (que aquí no se usa).

use crate::{
    auth::{self, AuthUser},
    db::{self, ShareRecord},
    error::{ApiError, ApiResult},
    handlers::{serve_download, AppState},
};
use axum::{
    body::Body,
    extract::{ConnectInfo, Path, Query, State},
    http::{
        header::{HeaderValue, SET_COOKIE},
        HeaderMap, StatusCode, Uri,
    },
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use uuid::Uuid;

const SHARE_COOKIE: &str = "midrive_share";
const SHARE_UNLOCK_COOKIE_PATH: &str = "/api/public";
const UNLOCK_MAX_AGE_SECS: i64 = 24 * 3600;

fn generic_not_found() -> ApiError {
    // El mismo 404 para token malo, caducado o archivo borrado: no se
    // revela cuál de las tres cosas pasó.
    ApiError::NotFound("enlace no válido o caducado".into())
}

fn parse_expiry(s: &str) -> time::OffsetDateTime {
    crate::timeutil::parse(s).unwrap_or_else(time::OffsetDateTime::now_utc)
}

fn share_expired(share: &ShareRecord) -> bool {
    share
        .expires_at
        .as_deref()
        .map(|e| parse_expiry(e) <= time::OffsetDateTime::now_utc())
        .unwrap_or(false)
}

async fn resolve_share(state: &AppState, token: &str) -> ApiResult<ShareRecord> {
    let share = db::share_by_token_hash(&state.pool, &auth::hash_token(token))
        .await?
        .ok_or_else(generic_not_found)?;
    if share_expired(&share) {
        return Err(generic_not_found());
    }
    Ok(share)
}

fn cookie_token(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k.trim() == name).then(|| v.trim().to_string())
        })
}

fn unlocked(share: &ShareRecord, headers: &HeaderMap) -> bool {
    if share.password_hash.is_none() {
        return true; // sin contraseña no hace falta desbloquear
    }
    let (Some(cookie), Some(stored)) = (
        cookie_token(headers, SHARE_COOKIE),
        share.unlock_token_hash.as_deref(),
    ) else {
        return false;
    };
    auth::hash_token(&cookie) == stored
}

// ---------------------------------------------------------------------------
// Gestión (con sesión, solo dueño)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateShareReq {
    /// Días hasta caducar; None = sin caducidad.
    #[serde(default)]
    pub expires_in_days: Option<i64>,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ShareInfo {
    pub id: String,
    pub has_password: bool,
    pub expires_at: Option<String>,
    pub last_used_at: Option<String>,
    pub created_at: String,
}

impl From<&ShareRecord> for ShareInfo {
    fn from(s: &ShareRecord) -> Self {
        Self {
            id: s.id.clone(),
            has_password: s.password_hash.is_some(),
            expires_at: s.expires_at.clone(),
            last_used_at: s.last_used_at.clone(),
            created_at: s.created_at.clone(),
        }
    }
}

/// POST /api/files/{id}/shares {expires_in_days?, password?} -> 201
/// Devuelve el token UNA sola vez (en BD solo va su hash).
pub async fn create_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CreateShareReq>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let file = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(|| ApiError::NotFound("archivo/carpeta no encontrado".into()))?;
    if file.is_dir {
        return Err(ApiError::BadRequest(
            "por ahora solo se pueden compartir archivos, no carpetas".into(),
        ));
    }
    let expires_at = match req.expires_in_days {
        None => None,
        Some(d) if (1..=3650).contains(&d) => Some(crate::timeutil::fmt(
            &(time::OffsetDateTime::now_utc() + time::Duration::days(d)),
        )),
        Some(_) => {
            return Err(ApiError::BadRequest(
                "expires_in_days debe estar entre 1 y 3650 (o no pongas caducidad)".into(),
            ))
        }
    };
    let password_hash = match req.password {
        None => None,
        Some(p) if p.is_empty() => None,
        Some(p) => {
            if p.chars().count() < 8 {
                return Err(ApiError::BadRequest(
                    "la contraseña del enlace debe tener al menos 8 caracteres".into(),
                ));
            }
            if p.chars().count() > 128 {
                return Err(ApiError::BadRequest(
                    "la contraseña del enlace debe tener como máximo 128 caracteres".into(),
                ));
            }
            Some(auth::hash_password(p).await?)
        }
    };

    let token = auth::new_token();
    let rec = ShareRecord {
        id: Uuid::new_v4().to_string(),
        file_id: file.id.clone(),
        owner: user.id.clone(),
        token_hash: auth::hash_token(&token),
        password_hash,
        unlock_token_hash: None,
        expires_at: expires_at.clone(),
        last_used_at: None,
        created_at: crate::timeutil::now_rfc3339(),
    };
    db::create_share(&state.pool, &rec).await?;
    crate::features::log_activity(&state, &user.id, &user.username, "share_create", &file.name)
        .await;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": rec.id,
            "token": token,
            "url_path": format!("/s/{}", token),
            "expires_at": expires_at,
        })),
    ))
}

/// GET /api/files/{id}/shares — enlaces vivos de un archivo tuyo.
pub async fn list_shares(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<ShareInfo>>> {
    // El archivo tiene que ser tuyo (si no, 404 aunque existan shares).
    let _ = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(|| ApiError::NotFound("archivo/carpeta no encontrado".into()))?;
    let rows = db::list_shares(&state.pool, &id, &user.id).await?;
    Ok(Json(rows.iter().map(ShareInfo::from).collect()))
}

/// DELETE /api/shares/{id} — revoca un enlace (solo su dueño).
pub async fn revoke_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let existing = db::share_by_id_owner(&state.pool, &id, &user.id).await?;
    if db::delete_share(&state.pool, &id, &user.id).await? {
        if let Some(share) = existing {
            let target = db::get_owned_any(&state.pool, &share.file_id, &user.id)
                .await
                .ok()
                .flatten()
                .map(|f| f.name)
                .unwrap_or_else(|| "archivo compartido".to_string());
            crate::features::log_activity(
                &state,
                &user.id,
                &user.username,
                "share_revoke",
                &target,
            )
            .await;
        }
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound("enlace no encontrado".into()))
    }
}

// ---------------------------------------------------------------------------
// Acceso público (sin login): /api/public/shares/{token}/…
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct PublicMeta {
    pub requires_password: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}

/// GET /api/public/shares/{token} — metadatos (sin nombre si hay contraseña
/// y aún no se desbloqueó).
pub async fn public_meta(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<PublicMeta>> {
    let share = resolve_share(&state, &token).await?;
    let file = db::get_live_any(&state.pool, &share.file_id)
        .await?
        .ok_or_else(generic_not_found)?;
    if !unlocked(&share, &headers) {
        return Ok(Json(PublicMeta {
            requires_password: true,
            name: None,
            size: None,
            mime: None,
        }));
    }
    Ok(Json(PublicMeta {
        requires_password: false,
        name: Some(file.name),
        size: Some(file.size),
        mime: file.mime.clone(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct UnlockReq {
    pub password: String,
}

/// POST /api/public/shares/{token}/unlock {password} -> 200 + cookie temporal.
/// Limitado como el login: clave share+IP real, 5 fallos -> 429.
pub async fn unlock_share(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    uri: Uri,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<UnlockReq>,
) -> ApiResult<Response> {
    let share = resolve_share(&state, &token).await?;
    let file = db::get_live_any(&state.pool, &share.file_id)
        .await?
        .ok_or_else(generic_not_found)?;
    if share.password_hash.is_none() {
        return Err(ApiError::BadRequest(
            "este enlace no tiene contraseña".into(),
        ));
    }
    let expected = share.password_hash.clone().unwrap_or_default();

    let ip_str = auth::client_ip(ip.0.ip(), &headers);
    let key = format!("share:{}:{ip_str}", share.id);
    if let Err(retry) = state.login_guard.check(&key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    if !auth::verify_password(req.password, expected).await? {
        crate::features::log_activity(
            &state,
            &share.owner,
            "enlace público",
            "share_unlock_failed",
            &file.name,
        )
        .await;
        if let Some(retry) = state.login_guard.record_failure(&key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        return Err(ApiError::Unauthorized("contraseña incorrecta".into()));
    }
    state.login_guard.record_success(&key);

    let unlock_token = auth::new_token();
    db::set_share_unlock(&state.pool, &share.id, &auth::hash_token(&unlock_token)).await?;
    let secure = auth::effective_secure(&state, &headers, Some(&uri));
    let mut cookie = format!(
        "{SHARE_COOKIE}={unlock_token}; Path={SHARE_UNLOCK_COOKIE_PATH}; HttpOnly; SameSite=Strict; Max-Age={UNLOCK_MAX_AGE_SECS}"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(
            SET_COOKIE,
            HeaderValue::from_str(&cookie)
                .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))?,
        )
        .body(Body::empty())
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
}

#[derive(Debug, Deserialize)]
pub struct PublicDownloadQuery {
    pub inline: Option<String>,
}

/// GET /api/public/shares/{token}/download (?inline=1) — sirve el archivo
/// del enlace (Range + anti-traversal). Sin contraseña desbloqueada -> 401.
pub async fn public_download(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(q): Query<PublicDownloadQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let share = resolve_share(&state, &token).await?;
    let file = db::get_live_any(&state.pool, &share.file_id)
        .await?
        .ok_or_else(generic_not_found)?;
    if !unlocked(&share, &headers) {
        return Err(ApiError::Unauthorized("contraseña requerida".into()));
    }
    let _ = db::touch_share(&state.pool, &share.id, &crate::timeutil::now_rfc3339()).await;
    let inline = matches!(q.inline.as_deref(), Some("1") | Some("true"));
    serve_download(&state, &file, &headers, inline).await
}
