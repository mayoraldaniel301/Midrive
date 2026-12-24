use crate::{
    auth::{self, AuthUser},
    db::{self, FileInfo, FileRecord},
    error::{ApiError, ApiResult},
    handlers::{serve_download, AppState},
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{
        header::{HeaderValue, SET_COOKIE},
        HeaderMap, StatusCode, Uri,
    },
    response::{IntoResponse, Response},
    Json,
};
use exif::{In, Reader, Tag};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::net::SocketAddr;
use std::{fs::File, io::BufReader};
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct PhotoInfo {
    #[serde(flatten)]
    pub file: FileInfo,
    pub captured_at: String,
    pub month: String,
    pub thumbnail_url: String,
}

fn capture_date(rec: &FileRecord, state: &AppState) -> String {
    let Some(path) = rec.storage_path.as_deref().map(|p| state.blobs_dir.join(p)) else {
        return rec.updated_at.clone();
    };
    let parsed = File::open(path).ok().and_then(|file| {
        Reader::new()
            .read_from_container(&mut BufReader::new(file))
            .ok()
    });
    parsed
        .and_then(|exif| {
            exif.get_field(Tag::DateTimeOriginal, In::PRIMARY)
                .or_else(|| exif.get_field(Tag::DateTime, In::PRIMARY))
                .map(|field| {
                    let raw = field.display_value().to_string();
                    raw.replace(':', "-").replace(' ', "T") + "Z"
                })
        })
        .unwrap_or_else(|| rec.updated_at.clone())
}

fn photo_info(rec: &FileRecord, state: &AppState) -> PhotoInfo {
    let captured_at = capture_date(rec, state);
    PhotoInfo {
        file: FileInfo::from(rec),
        month: captured_at.get(0..7).unwrap_or("").to_string(),
        captured_at,
        thumbnail_url: format!("/api/files/{}/thumbnail", rec.id),
    }
}

#[derive(Debug, Deserialize)]
pub struct PhotoQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub kind: Option<String>,
}

pub async fn list_photos(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<PhotoQuery>,
) -> ApiResult<Json<Vec<PhotoInfo>>> {
    let mut records = db::list_media(&state.pool, &user.id).await?;
    let mut result: Vec<_> = records
        .drain(..)
        .filter_map(|rec| {
            if query.kind.as_deref() == Some("image")
                && !rec.mime.as_deref().unwrap_or("").starts_with("image/")
            {
                return None;
            }
            if query.kind.as_deref() == Some("video")
                && !rec.mime.as_deref().unwrap_or("").starts_with("video/")
            {
                return None;
            }
            let info = photo_info(&rec, &state);
            if query
                .from
                .as_deref()
                .is_some_and(|date| info.captured_at.as_str() < date)
            {
                return None;
            }
            if query
                .to
                .as_deref()
                .is_some_and(|date| info.captured_at > format!("{date}T23:59:59Z"))
            {
                return None;
            }
            Some(info)
        })
        .collect();
    result.sort_by(|a, b| b.captured_at.cmp(&a.captured_at));
    Ok(Json(result))
}

pub async fn list_albums(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<db::AlbumRecord>>> {
    Ok(Json(db::list_albums(&state.pool, &user.id).await?))
}

#[derive(Debug, Deserialize)]
pub struct CreateAlbumReq {
    pub name: String,
}

pub async fn create_album(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateAlbumReq>,
) -> ApiResult<(StatusCode, Json<db::AlbumRecord>)> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "el nombre del álbum no es válido".into(),
        ));
    }
    let id = Uuid::new_v4().to_string();
    db::create_album(
        &state.pool,
        &id,
        &user.id,
        name,
        &crate::timeutil::now_rfc3339(),
    )
    .await?;
    let album = db::list_albums(&state.pool, &user.id)
        .await?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| ApiError::Any(anyhow::anyhow!("álbum no creado")))?;
    Ok((StatusCode::CREATED, Json(album)))
}

pub async fn delete_album(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if !db::delete_album(&state.pool, &id, &user.id).await? {
        return Err(ApiError::NotFound("álbum no encontrado".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn album_photos(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<PhotoInfo>>> {
    if !db::album_owned(&state.pool, &id, &user.id).await? {
        return Err(ApiError::NotFound("álbum no encontrado".into()));
    }
    let records = db::album_items(&state.pool, &id, &user.id).await?;
    let mut result: Vec<_> = records.iter().map(|rec| photo_info(rec, &state)).collect();
    result.sort_by(|a, b| b.captured_at.cmp(&a.captured_at));
    Ok(Json(result))
}

#[derive(Debug, Deserialize)]
pub struct AlbumItemsReq {
    pub file_ids: Vec<String>,
}

pub async fn add_album_items(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<AlbumItemsReq>,
) -> ApiResult<Json<serde_json::Value>> {
    if req.file_ids.len() > 500 {
        return Err(ApiError::BadRequest("demasiados elementos".into()));
    }
    let added = db::add_album_items(
        &state.pool,
        &id,
        &user.id,
        &req.file_ids,
        &crate::timeutil::now_rfc3339(),
    )
    .await?;
    Ok(Json(serde_json::json!({ "added": added })))
}

pub async fn remove_album_item(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, file_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    if !db::remove_album_item(&state.pool, &id, &user.id, &file_id).await? {
        return Err(ApiError::NotFound("elemento no encontrado".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct AlbumShareReq {
    pub expires_in_days: Option<i64>,
    pub password: Option<String>,
}

pub async fn create_album_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<AlbumShareReq>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    if !db::album_owned(&state.pool, &id, &user.id).await? {
        return Err(ApiError::NotFound("álbum no encontrado".into()));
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
    sqlx::query("INSERT INTO album_shares (id, album_id, owner, token_hash, password_hash, expires_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")
        .bind(&share_id).bind(&id).bind(&user.id).bind(auth::hash_token(&token))
        .bind(password_hash).bind(&expires_at).bind(crate::timeutil::now_rfc3339()).execute(&state.pool).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            serde_json::json!({ "id": share_id, "token": token, "url_path": format!("/album/{}", token), "expires_at": expires_at }),
        ),
    ))
}

pub async fn revoke_album_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path((_album_id, share_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    if !db::revoke_album_share(&state.pool, &share_id, &user.id).await? {
        return Err(ApiError::NotFound("enlace no encontrado".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

fn album_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k == "midrive_album").then(|| v.to_string())
        })
}

async fn album_share(
    state: &AppState,
    token: &str,
) -> ApiResult<(String, Option<String>, Option<String>, Option<String>)> {
    let row = sqlx::query("SELECT album_id, password_hash, unlock_token_hash, expires_at FROM album_shares WHERE token_hash = ?1")
        .bind(auth::hash_token(token)).fetch_optional(&state.pool).await?
        .ok_or_else(|| ApiError::NotFound("álbum no encontrado o caducado".into()))?;
    let expires: Option<String> = row.get("expires_at");
    if expires.as_deref().is_some_and(|e| {
        crate::timeutil::parse(e).is_some_and(|d| d <= time::OffsetDateTime::now_utc())
    }) {
        return Err(ApiError::NotFound("álbum no encontrado o caducado".into()));
    }
    Ok((
        row.get("album_id"),
        row.get("password_hash"),
        row.get("unlock_token_hash"),
        expires,
    ))
}

pub async fn public_album_meta(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    let (album_id, password_hash, unlock_hash, _) = album_share(&state, &token).await?;
    let album = sqlx::query("SELECT name FROM albums WHERE id = ?1")
        .bind(&album_id)
        .fetch_one(&state.pool)
        .await?;
    let unlocked = password_hash.is_none()
        || album_cookie(&headers).is_some_and(|cookie| {
            unlock_hash.as_deref() == Some(auth::hash_token(&cookie).as_str())
        });
    let requires_password = password_hash.is_some() && !unlocked;
    Ok(Json(serde_json::json!({
        "requires_password": requires_password,
        "name": (!requires_password).then(|| album.get::<String, _>("name"))
    })))
}

pub async fn public_album_unlock(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    Path(token): Path<String>,
    Json(req): Json<serde_json::Value>,
) -> ApiResult<Response> {
    let (album_id, password_hash, _, _) = album_share(&state, &token).await?;
    let Some(stored) = password_hash else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let key = format!(
        "album-unlock:{}:{}",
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
    sqlx::query("UPDATE album_shares SET unlock_token_hash = ?1 WHERE token_hash = ?2")
        .bind(auth::hash_token(&unlock))
        .bind(auth::hash_token(&token))
        .execute(&state.pool)
        .await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    let secure = auth::effective_secure(&state, &headers, Some(&uri));
    response.headers_mut().insert(
        SET_COOKIE,
        HeaderValue::from_str(&format!(
            "midrive_album={unlock}; Path=/api/public; HttpOnly; SameSite=Strict; Max-Age=86400{}",
            if secure { "; Secure" } else { "" }
        ))
        .unwrap(),
    );
    let _ = album_id;
    Ok(response)
}

pub async fn public_album_photos(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<PhotoInfo>>> {
    let (album_id, password_hash, unlock_hash, _) = album_share(&state, &token).await?;
    if password_hash.is_some()
        && !album_cookie(&headers).is_some_and(|cookie| {
            unlock_hash.as_deref() == Some(auth::hash_token(&cookie).as_str())
        })
    {
        return Err(ApiError::Unauthorized("desbloquea el álbum".into()));
    }
    let records = db::album_items_public(&state.pool, &album_id).await?;
    let mut result = Vec::new();
    for rec in records {
        let mut info = photo_info(&rec, &state);
        info.thumbnail_url = format!("/api/public/albums/{token}/files/{}", rec.id);
        result.push(info);
    }
    Ok(Json(result))
}

pub async fn public_album_download(
    State(state): State<AppState>,
    Path((token, file_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (album_id, password_hash, unlock_hash, _) = album_share(&state, &token).await?;
    if password_hash.is_some()
        && !album_cookie(&headers).is_some_and(|cookie| {
            unlock_hash.as_deref() == Some(auth::hash_token(&cookie).as_str())
        })
    {
        return Err(ApiError::Unauthorized("desbloquea el álbum".into()));
    }
    let rec = db::album_items_public(&state.pool, &album_id)
        .await?
        .into_iter()
        .find(|item| item.id == file_id)
        .ok_or_else(|| ApiError::NotFound("archivo no encontrado".into()))?;
    let mut request_headers = headers;
    request_headers.remove(axum::http::header::RANGE);
    serve_download(&state, &rec, &request_headers, true).await
}
