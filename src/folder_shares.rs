//! Enlaces públicos de solo lectura para carpetas enteras (v0.1.1).
//! Mismo sistema que los enlaces de álbumes (photos.rs): token aleatorio
//! (solo se guarda su SHA-256), contraseña opcional con argon2, caducidad
//! opcional, cookie de desbloqueo y bloqueo tras intentos fallidos.

use crate::{
    auth::{self, AuthUser},
    db,
    error::{ApiError, ApiResult},
    handlers::{serve_download, AppState},
};
use axum::{
    extract::{ConnectInfo, Path, State},
    http::{
        header::{HeaderValue, SET_COOKIE},
        HeaderMap, StatusCode, Uri,
    },
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::net::SocketAddr;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct FolderShareReq {
    pub expires_in_days: Option<i64>,
    pub password: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FolderShareInfo {
    pub id: String,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub has_password: bool,
}

pub async fn create_folder_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<FolderShareReq>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let rec = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(|| ApiError::NotFound("carpeta no encontrada".into()))?;
    if !rec.is_dir {
        return Err(ApiError::BadRequest(
            "solo se pueden compartir carpetas".into(),
        ));
    }
    let expires_at = match req.expires_in_days {
        None => None,
        Some(days) if (1..=3650).contains(&days) => Some(crate::timeutil::fmt(
            &(time::OffsetDateTime::now_utc() + time::Duration::days(days)),
        )),
        Some(_) => {
            return Err(ApiError::BadRequest(
                "expires_in_days debe estar entre 1 y 3650".into(),
            ))
        }
    };
    let password_hash = match req.password.filter(|p| !p.is_empty()) {
        None => None,
        Some(password) if password.chars().count() > 128 => {
            return Err(ApiError::BadRequest(
                "la contraseña debe tener como máximo 128 caracteres".into(),
            ))
        }
        Some(password) if password.chars().count() >= 8 => {
            Some(auth::hash_password(password).await?)
        }
        Some(_) => {
            return Err(ApiError::BadRequest(
                "la contraseña debe tener al menos 8 caracteres".into(),
            ))
        }
    };
    let token = auth::new_token();
    let share_id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO folder_shares (id, folder_id, owner, token_hash, password_hash, expires_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")
        .bind(&share_id).bind(&id).bind(&user.id).bind(auth::hash_token(&token))
        .bind(password_hash).bind(&expires_at).bind(crate::timeutil::now_rfc3339()).execute(&state.pool).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            serde_json::json!({ "id": share_id, "token": token, "url_path": format!("/folder/{}", token), "expires_at": expires_at }),
        ),
    ))
}

pub async fn list_folder_shares(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<FolderShareInfo>>> {
    let rec = db::get_owned(&state.pool, &id, &user.id)
        .await?
        .ok_or_else(|| ApiError::NotFound("carpeta no encontrada".into()))?;
    if !rec.is_dir {
        return Err(ApiError::BadRequest(
            "solo se pueden compartir carpetas".into(),
        ));
    }
    let rows = sqlx::query("SELECT id, expires_at, created_at, password_hash FROM folder_shares WHERE folder_id = ?1 AND owner = ?2 ORDER BY created_at DESC")
        .bind(&id).bind(&user.id).fetch_all(&state.pool).await?;
    Ok(Json(
        rows.iter()
            .map(|r| FolderShareInfo {
                id: r.get("id"),
                expires_at: r.get("expires_at"),
                created_at: r.get("created_at"),
                has_password: r.get::<Option<String>, _>("password_hash").is_some(),
            })
            .collect(),
    ))
}

pub async fn revoke_folder_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path((folder_id, share_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let deleted =
        sqlx::query("DELETE FROM folder_shares WHERE id = ?1 AND folder_id = ?2 AND owner = ?3")
            .bind(&share_id)
            .bind(&folder_id)
            .bind(&user.id)
            .execute(&state.pool)
            .await?
            .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound("enlace no encontrado".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

fn folder_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k == "midrive_folder").then(|| v.to_string())
        })
}

async fn folder_share(
    state: &AppState,
    token: &str,
) -> ApiResult<(
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
)> {
    let row = sqlx::query("SELECT folder_id, owner, password_hash, unlock_token_hash, expires_at FROM folder_shares WHERE token_hash = ?1")
        .bind(auth::hash_token(token)).fetch_optional(&state.pool).await?
        .ok_or_else(|| ApiError::NotFound("carpeta no encontrada o caducada".into()))?;
    let expires: Option<String> = row.get("expires_at");
    if expires.as_deref().is_some_and(|e| {
        crate::timeutil::parse(e).is_some_and(|d| d <= time::OffsetDateTime::now_utc())
    }) {
        return Err(ApiError::NotFound(
            "carpeta no encontrada o caducada".into(),
        ));
    }
    // Carpeta en la papelera (o inexistente): el enlace deja de servir.
    let folder_id: String = row.get("folder_id");
    let deleted_at: Option<Option<String>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = ?1")
            .bind(&folder_id)
            .fetch_optional(&state.pool)
            .await?;
    if matches!(deleted_at, None | Some(Some(_))) {
        return Err(ApiError::NotFound(
            "carpeta no encontrada o caducada".into(),
        ));
    }
    Ok((
        row.get("folder_id"),
        row.get("password_hash"),
        row.get("unlock_token_hash"),
        expires,
        row.get("owner"),
    ))
}

fn is_unlocked(
    password_hash: &Option<String>,
    unlock_hash: &Option<String>,
    headers: &HeaderMap,
) -> bool {
    password_hash.is_none()
        || folder_cookie(headers).is_some_and(|cookie| {
            unlock_hash.as_deref() == Some(auth::hash_token(&cookie).as_str())
        })
}

pub async fn public_folder_meta(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    let (folder_id, password_hash, unlock_hash, _, _owner) = folder_share(&state, &token).await?;
    let unlocked = is_unlocked(&password_hash, &unlock_hash, &headers);
    let requires_password = password_hash.is_some() && !unlocked;
    if requires_password {
        return Ok(Json(
            serde_json::json!({ "requires_password": true, "name": null, "file_count": null }),
        ));
    }
    let name: String = sqlx::query_scalar("SELECT name FROM files WHERE id = ?1")
        .bind(&folder_id)
        .fetch_one(&state.pool)
        .await?;
    let count = db::subtree(&state.pool, &folder_id)
        .await?
        .iter()
        .filter(|r| !r.is_dir && r.deleted_at.is_none())
        .count();
    Ok(Json(
        serde_json::json!({ "requires_password": false, "name": name, "file_count": count }),
    ))
}

pub async fn public_folder_unlock(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    Path(token): Path<String>,
    Json(req): Json<serde_json::Value>,
) -> ApiResult<Response> {
    let (_, password_hash, _, _, _owner) = folder_share(&state, &token).await?;
    let Some(stored) = password_hash else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let key = format!(
        "folder-unlock:{}:{}",
        auth::hash_token(&token),
        auth::client_ip(peer.ip(), &headers)
    );
    if let Err(retry) = state.login_guard.check(&key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    let password = req
        .get("password")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !auth::verify_password(password, stored).await? {
        if let Some(retry) = state.login_guard.record_failure(&key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        return Err(ApiError::Unauthorized("contraseña incorrecta".into()));
    }
    state.login_guard.record_success(&key);
    let unlock = auth::new_token();
    sqlx::query("UPDATE folder_shares SET unlock_token_hash = ?1 WHERE token_hash = ?2")
        .bind(auth::hash_token(&unlock))
        .bind(auth::hash_token(&token))
        .execute(&state.pool)
        .await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    let secure = auth::effective_secure(&state, &headers, Some(&uri));
    response.headers_mut().insert(
        SET_COOKIE,
        HeaderValue::from_str(&format!(
            "midrive_folder={unlock}; Path=/api/public; HttpOnly; SameSite=Strict; Max-Age=86400{}",
            if secure { "; Secure" } else { "" }
        ))
        .unwrap(),
    );
    Ok(response)
}

#[derive(Debug, Serialize)]
pub struct PublicFolderEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: i64,
    pub mime: Option<String>,
    pub updated_at: String,
}

async fn unlocked_entries(
    state: &AppState,
    token: &str,
    headers: &HeaderMap,
) -> ApiResult<(String, Vec<PublicFolderEntry>)> {
    let (folder_id, password_hash, unlock_hash, _, owner) = folder_share(state, token).await?;
    if !is_unlocked(&password_hash, &unlock_hash, headers) {
        return Err(ApiError::Unauthorized("desbloquea la carpeta".into()));
    }
    let subtree = db::subtree(&state.pool, &folder_id).await?;
    let by_id: std::collections::HashMap<String, &db::FileRecord> =
        subtree.iter().map(|r| (r.id.clone(), r)).collect();
    let mut entries = Vec::new();
    for rec in &subtree {
        if rec.id == folder_id || rec.deleted_at.is_some() {
            continue;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut cur = Some(rec);
        while let Some(c) = cur {
            if c.id == folder_id {
                break;
            }
            parts.push(c.name.clone());
            cur = c.parent_id.as_ref().and_then(|p| by_id.get(p).copied());
        }
        parts.reverse();
        entries.push(PublicFolderEntry {
            id: rec.id.clone(),
            name: rec.name.clone(),
            path: parts.join("/"),
            is_dir: rec.is_dir,
            size: rec.size,
            mime: rec.mime.clone(),
            updated_at: rec.updated_at.clone(),
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((owner, entries))
}

pub async fn public_folder_files(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<PublicFolderEntry>>> {
    Ok(Json(unlocked_entries(&state, &token, &headers).await?.1))
}

pub async fn public_folder_download(
    State(state): State<AppState>,
    Path((token, file_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (owner, entries) = unlocked_entries(&state, &token, &headers).await?;
    let entry = entries
        .iter()
        .find(|e| e.id == file_id && !e.is_dir)
        .ok_or_else(|| ApiError::NotFound("archivo no encontrado".into()))?;
    let rec = db::get_owned(&state.pool, &entry.id, &owner)
        .await?
        .ok_or_else(|| ApiError::NotFound("archivo no encontrado".into()))?;
    let mut request_headers = headers;
    request_headers.remove(axum::http::header::RANGE);
    serve_download(&state, &rec, &request_headers, true).await
}
