//! Fase 2 — Autenticación:
//! - Contraseñas con argon2id (hash PHC en la BD, verificación con el mismo
//!   coste aunque el usuario no exista, para no revelar si la cuenta existe).
//! - Sesiones opacas: la cookie lleva un token aleatorio de 256 bits y en la
//!   BD solo se guarda su SHA-256. Si se filtra la BD, las sesiones no sirven.
//! - Cookie: HttpOnly, SameSite=Strict y Secure cuando hay HTTPS
//!   (X-Forwarded-Proto/URI https, o `cookie_secure = true` en config).
//! - Anti fuerza bruta: 5 fallos de login en 10 min desde una IP+usuario
//!   bloquean esa combinación 15 min (429 + Retry-After). En memoria: se
//!   reinicia al reiniciar el servidor (suficiente para un uso personal).

use crate::{
    db,
    error::{ApiError, ApiResult},
    handlers::AppState,
};
use argon2::{
    password_hash::{PasswordHasher, PasswordVerifier, SaltString},
    Argon2, PasswordHash,
};
use axum::{
    body::Body,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{
        header::{HeaderName, HeaderValue, CONTENT_TYPE, COOKIE, SET_COOKIE},
        request::Parts,
        HeaderMap, StatusCode, Uri,
    },
    response::Response,
    Json,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::{Mutex, OnceLock},
    time::{Duration as StdDuration, Instant},
};
use totp_rs::{Algorithm, Secret, TOTP};
use uuid::Uuid;

pub const SESSION_COOKIE: &str = "midrive_session";
const SESSION_DAYS: i64 = 30;

// ---------------------------------------------------------------------------
// Usuario autenticado (extractor: cualquier handler con este parámetro
// exige sesión; sin cookie válida responde 401).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub username: String,
}

fn unauthorized() -> ApiError {
    ApiError::Unauthorized("inicia sesión para continuar".into())
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = token_from_headers(&parts.headers).ok_or_else(unauthorized)?;
        let info = db::session_user(&state.pool, &hash_token(&token))
            .await?
            .ok_or_else(unauthorized)?;
        // ¿Caducó? Se borra la fila y 401 como si no hubiera sesión.
        let expires =
            crate::timeutil::parse(&info.expires_at).unwrap_or_else(time::OffsetDateTime::now_utc);
        if expires <= time::OffsetDateTime::now_utc() {
            let _ = db::delete_session(&state.pool, &hash_token(&token)).await;
            return Err(unauthorized());
        }
        Ok(AuthUser {
            id: info.user_id,
            username: info.username,
        })
    }
}

/// Extrae el token de sesión de la cabecera Cookie ("a=1; midrive_session=x").
pub fn token_from_headers(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k.trim() == SESSION_COOKIE).then(|| v.trim().to_string())
        })
}

/// IP real del cliente para los limitadores, detrás de Tailscale Serve:
/// el proxy corre en esta PC y llega por loopback añadiendo
/// X-Forwarded-For con la IP del cliente de la tailnet. Solo se confía en
/// la cabecera si el peer es loopback (el servidor escucha en 127.0.0.1:
/// nadie más puede conectar), y se toma la ÚLTIMA entrada, que es la que
/// añadió el proxy; las anteriores las pudo escribir el cliente.
pub(crate) fn client_ip(peer: std::net::IpAddr, headers: &HeaderMap) -> String {
    if peer.is_loopback() {
        if let Some(last) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            return last.to_string();
        }
    }
    peer.to_string()
}

// ---------------------------------------------------------------------------
// Tokens y cookies
// ---------------------------------------------------------------------------

pub(crate) fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn hash_token(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

/// ¿La petición llegó por HTTPS? (directo o detrás de un proxy/Tailscale
/// que pone X-Forwarded-Proto). cfg cookie_secure=true también lo fuerza.
pub(crate) fn effective_secure(state: &AppState, headers: &HeaderMap, uri: Option<&Uri>) -> bool {
    if state.cookie_secure {
        return true;
    }
    if let Some(scheme) = uri.and_then(|u| u.scheme_str()) {
        if scheme.eq_ignore_ascii_case("https") {
            return true;
        }
    }
    let name = HeaderName::from_static("x-forwarded-proto");
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("https")
        })
        .unwrap_or(false)
}

fn session_cookie(token: &str, secure: bool) -> String {
    let mut s = format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
        SESSION_DAYS * 86_400
    );
    if secure {
        s.push_str("; Secure");
    }
    s
}

pub(crate) fn cleared_cookie(secure: bool) -> String {
    let mut s = format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0");
    if secure {
        s.push_str("; Secure");
    }
    s
}

/// Crea la sesión en BD y devuelve el token en claro (solo va a la cookie).
async fn issue_session(state: &AppState, user_id: &str) -> ApiResult<String> {
    let token = new_token();
    let created = time::OffsetDateTime::now_utc();
    let expires = created + time::Duration::days(SESSION_DAYS);
    db::insert_session(
        &state.pool,
        &hash_token(&token),
        user_id,
        &crate::timeutil::fmt(&created),
        &crate::timeutil::fmt(&expires),
    )
    .await?;
    Ok(token)
}

// ---------------------------------------------------------------------------
// Contraseñas (argon2id). Hash/verificación son CPU-intensivos: van a un
// hilo bloqueante para no atascar los workers de tokio.
// ---------------------------------------------------------------------------

fn hash_password_sync(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut rand::thread_rng());
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("argon2: {e}"))?;
    Ok(hash.to_string())
}

pub(crate) async fn hash_password(password: String) -> ApiResult<String> {
    tokio::task::spawn_blocking(move || hash_password_sync(&password))
        .await
        .map_err(|e| ApiError::Any(anyhow::anyhow!("tarea argon2: {e}")))?
        .map_err(ApiError::Any)
}

fn verify_password_sync(password: &str, stored_hash: &str) -> bool {
    let parsed = match PasswordHash::new(stored_hash) {
        Ok(p) => p,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub(crate) async fn verify_password(password: String, stored_hash: String) -> ApiResult<bool> {
    tokio::task::spawn_blocking(move || verify_password_sync(&password, &stored_hash))
        .await
        .map_err(|e| ApiError::Any(anyhow::anyhow!("tarea argon2: {e}")))
}

/// Hash válido para verificar (y fallar) cuando el usuario no existe:
/// así el tiempo de respuesta no revela si la cuenta existe o no.
fn dummy_hash() -> String {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY
        .get_or_init(|| hash_password_sync("clave-falsa-para-igualar-tiempos").unwrap_or_default())
        .clone()
}

/// 3–32 caracteres: letras, dígitos, '.', '_' y '-'.
fn validate_username(raw: &str) -> ApiResult<String> {
    let u = raw.trim();
    if !(3..=32).contains(&u.chars().count()) {
        return Err(ApiError::BadRequest(
            "el nombre de usuario debe tener entre 3 y 32 caracteres".into(),
        ));
    }
    if !u
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(ApiError::BadRequest(
            "el nombre de usuario solo puede contener letras, dígitos, '.', '_' y '-'".into(),
        ));
    }
    Ok(u.to_string())
}

pub(crate) fn validate_password(password: &str) -> ApiResult<()> {
    if password.chars().count() < 8 {
        return Err(ApiError::BadRequest(
            "la contraseña debe tener al menos 8 caracteres".into(),
        ));
    }
    if password.len() > 1024 {
        return Err(ApiError::BadRequest("contraseña demasiado larga".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Limitador de intentos de login (IP + usuario)
// ---------------------------------------------------------------------------

const MAX_FAILURES: usize = 5;
const WINDOW: StdDuration = StdDuration::from_secs(10 * 60);
const LOCK: StdDuration = StdDuration::from_secs(15 * 60);

struct Entry {
    failures: VecDeque<Instant>,
    locked_until: Option<Instant>,
}

pub struct LoginGuard {
    inner: Mutex<HashMap<String, Entry>>,
}

impl Default for LoginGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginGuard {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    fn prune(entry: &mut Entry, now: Instant) {
        if let Some(until) = entry.locked_until {
            if until <= now {
                entry.locked_until = None;
            }
        }
        while entry
            .failures
            .front()
            .map(|t| now.duration_since(*t) > WINDOW)
            .unwrap_or(false)
        {
            entry.failures.pop_front();
        }
    }

    /// Err(segundos) si esta combinación IP+usuario está bloqueada ahora.
    pub fn check(&self, key: &str) -> Result<(), u64> {
        let mut map = self.inner.lock().unwrap();
        let now = Instant::now();
        // Limpieza ocasional para que el mapa no crezca sin límite.
        if map.len() > 4096 {
            map.retain(|_, e| {
                Self::prune(e, now);
                e.locked_until.is_some() || !e.failures.is_empty()
            });
        }
        let Some(entry) = map.get_mut(key) else {
            return Ok(());
        };
        Self::prune(entry, now);
        match entry.locked_until {
            Some(until) => Err(until.duration_since(now).as_secs().max(1)),
            None => Ok(()),
        }
    }

    /// Registra un fallo. Some(segundos) si con este fallo se bloquea.
    pub fn record_failure(&self, key: &str) -> Option<u64> {
        let mut map = self.inner.lock().unwrap();
        let now = Instant::now();
        let entry = map.entry(key.to_string()).or_insert(Entry {
            failures: VecDeque::new(),
            locked_until: None,
        });
        Self::prune(entry, now);
        if entry.locked_until.is_some() {
            return entry
                .locked_until
                .map(|u| u.duration_since(now).as_secs().max(1));
        }
        entry.failures.push_back(now);
        if entry.failures.len() >= MAX_FAILURES {
            entry.locked_until = Some(now + LOCK);
            entry.failures.clear();
            return Some(LOCK.as_secs());
        }
        None
    }

    pub fn record_success(&self, key: &str) {
        self.inner.lock().unwrap().remove(key);
    }
}

// ---------------------------------------------------------------------------
// Endpoints: register / login / logout / me
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CredentialsReq {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
}

fn json_response(status: StatusCode, cookie: String, info: &UserInfo) -> ApiResult<Response> {
    let body = serde_json::to_vec(info).map_err(|e| ApiError::Any(e.into()))?;
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json")
        .header(
            SET_COOKIE,
            HeaderValue::from_str(&cookie)
                .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))?,
        )
        .body(Body::from(body))
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
}

/// POST /api/register {username, password} -> 201 + cookie de sesión.
/// 403 si config allow_registration=false; 409 si el nombre ya existe.
pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    Json(req): Json<CredentialsReq>,
) -> ApiResult<Response> {
    if !state.allow_registration {
        return Err(ApiError::Forbidden(
            "el registro de nuevos usuarios está desactivado".into(),
        ));
    }
    let username = validate_username(&req.username)?;
    validate_password(&req.password)?;
    let password_hash = hash_password(req.password).await?;

    let user = db::UserRecord {
        id: Uuid::new_v4().to_string(),
        username: username.clone(),
        password_hash,
        created_at: crate::timeutil::now_rfc3339(),
        totp_enabled: false,
        totp_secret: None,
        totp_pending_secret: None,
    };
    match db::create_user(&state.pool, &user).await {
        Ok(()) => {}
        // SQLITE_CONSTRAINT_UNIQUE: el nombre (sin distinguir mayúsculas)
        // ya está registrado. Se dice abiertamente: es un Drive personal.
        Err(ApiError::Db(sqlx::Error::Database(ref e))) if e.code().as_deref() == Some("2067") => {
            return Err(ApiError::Conflict(
                "ese nombre de usuario ya está en uso".into(),
            ));
        }
        Err(e) => return Err(e),
    }

    let token = issue_session(&state, &user.id).await?;
    let secure = effective_secure(&state, &headers, Some(&uri));
    let info = UserInfo {
        id: user.id.clone(),
        username: user.username.clone(),
    };
    json_response(StatusCode::CREATED, session_cookie(&token, secure), &info)
}

/// POST /api/login {username, password} -> 200 + cookie de sesión.
/// 401 con mensaje genérico si algo falla; 429 si hay demasiados intentos.
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<CredentialsReq>,
) -> ApiResult<Response> {
    let norm = req.username.trim().to_ascii_lowercase();
    let ip_str = client_ip(ip.0.ip(), &headers);
    let key = format!("{ip_str}|{norm}");

    if let Err(retry) = state.login_guard.check(&key) {
        return Err(ApiError::TooManyRequests(retry));
    }

    let user = db::user_by_norm(&state.pool, &norm).await?;
    // Si el usuario no existe se verifica contra un hash falso: mismo coste.
    let stored = user
        .as_ref()
        .map(|u| u.password_hash.clone())
        .unwrap_or_else(dummy_hash);
    let ok = verify_password(req.password.clone(), stored).await?;

    let fail_log = user.as_ref().map(|u| (u.id.clone(), u.username.clone()));
    let user = match (user, ok) {
        (Some(u), true) => u,
        _ => {
            if let Some((oid, oname)) = &fail_log {
                crate::features::log_activity(&state, oid, oname, "login_failed", oname).await;
            }
            if let Some(retry) = state.login_guard.record_failure(&key) {
                return Err(ApiError::TooManyRequests(retry));
            }
            return Err(ApiError::Unauthorized(
                "usuario o contraseña incorrectos".into(),
            ));
        }
    };

    state.login_guard.record_success(&key);
    // 2FA activado: sin sesión todavía; reto de 10 minutos para el segundo factor.
    if user.totp_enabled {
        let challenge = new_token();
        let expires =
            crate::timeutil::fmt(&(time::OffsetDateTime::now_utc() + time::Duration::minutes(10)));
        db::create_challenge(&state.pool, &hash_token(&challenge), &user.id, &expires).await?;
        let body = serde_json::to_vec(&serde_json::json!({
            "requires_2fa": true,
            "challenge_token": challenge,
        }))
        .map_err(|e| ApiError::Any(e.into()))?;
        return Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())));
    }
    let token = issue_session(&state, &user.id).await?;
    let secure = effective_secure(&state, &headers, Some(&uri));
    let info = UserInfo {
        id: user.id.clone(),
        username: user.username.clone(),
    };
    json_response(StatusCode::OK, session_cookie(&token, secure), &info)
}

/// POST /api/logout -> 204. Borra la sesión (si había) y limpia la cookie.
/// Idempotente a propósito: sin sesión también responde 204.
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(token) = token_from_headers(&headers) {
        let _ = db::delete_session(&state.pool, &hash_token(&token)).await;
    }
    let secure = effective_secure(&state, &headers, None);
    Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header(SET_COOKIE, cleared_cookie(secure))
        .body(Body::empty())
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
}

/// GET /api/me -> el usuario de la sesión actual (401 sin sesión).
pub async fn me(user: AuthUser) -> Json<UserInfo> {
    Json(UserInfo {
        id: user.id,
        username: user.username,
    })
}

// ---------------------------------------------------------------------------
// 2FA TOTP opcional (Parte 1): setup → enable, login con reto, recuperación.
// ---------------------------------------------------------------------------

fn totp_for(enc_secret: &str) -> ApiResult<TOTP> {
    let secret = Secret::Encoded(enc_secret.to_string());
    let bytes = secret
        .to_bytes()
        .map_err(|e| ApiError::Any(anyhow::anyhow!("secreto 2FA inválido: {e}")))?;
    TOTP::new(Algorithm::SHA1, 6, 1, 30, bytes)
        .map_err(|e| ApiError::Any(anyhow::anyhow!("TOTP: {e}")))
}

fn verify_totp(enc_secret: &str, code: &str) -> bool {
    match totp_for(enc_secret) {
        Ok(t) => t.check(code.trim(), crate::timeutil::now_unix() as u64),
        Err(_) => false,
    }
}

fn gen_recovery_codes() -> Vec<String> {
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    (0..8)
        .map(|_| {
            let mut b = [0u8; 8];
            rand::thread_rng().fill_bytes(&mut b);
            let s: String = b
                .iter()
                .map(|x| CHARS[(*x as usize) % CHARS.len()] as char)
                .collect();
            format!("{}-{}", &s[..4], &s[4..])
        })
        .collect()
}

async fn verify_recovery(state: &AppState, user_id: &str, code: &str) -> ApiResult<bool> {
    let norm: String = code
        .chars()
        .filter(|c| *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    for hash in db::recovery_hashes(&state.pool, user_id).await? {
        if verify_password(norm.clone(), hash.clone()).await? {
            db::delete_recovery_hash(&state.pool, user_id, &hash).await?;
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Debug, Serialize)]
pub struct TwoFaStatus {
    pub enabled: bool,
    pub pending: bool,
}

/// GET /api/me/2fa -> {enabled, pending}
pub async fn twofa_status(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<TwoFaStatus>> {
    let rec = db::user_by_id(&state.pool, &user.id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    Ok(Json(TwoFaStatus {
        enabled: rec.totp_enabled,
        pending: rec.totp_pending_secret.is_some(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct PasswordOnlyReq {
    pub password: String,
}

/// Helper: verifica la contraseña actual con limitador por clave dada.
async fn check_password(
    state: &AppState,
    user_id: &str,
    key: &str,
    password: String,
    wrong_msg: &str,
) -> ApiResult<()> {
    if let Err(retry) = state.login_guard.check(key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    let rec = db::user_by_id(&state.pool, user_id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    if !verify_password(password, rec.password_hash.clone()).await? {
        if let Some(retry) = state.login_guard.record_failure(key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        return Err(ApiError::Unauthorized(wrong_msg.into()));
    }
    state.login_guard.record_success(key);
    Ok(())
}

/// POST /api/me/2fa/setup {password} -> {secret, otpauth_url, recovery_codes}
/// No activa nada todavía: hace falta confirmar con un código (enable).
pub async fn twofa_setup(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<PasswordOnlyReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let rec = db::user_by_id(&state.pool, &user.id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    if rec.totp_enabled {
        return Err(ApiError::BadRequest(
            "el 2FA ya está activado; desactívalo primero para reconfigurarlo".into(),
        ));
    }
    let key = format!("2fa-setup:{}:{}", user.id, client_ip(ip.0.ip(), &headers));
    check_password(
        &state,
        &user.id,
        &key,
        req.password,
        "la contraseña no coincide",
    )
    .await?;

    let secret = Secret::generate_secret();
    let enc = match secret.to_encoded() {
        Secret::Encoded(s) => s,
        Secret::Raw(b) => crate::terabox::hex_encode_pub(&b),
    };
    let codes = gen_recovery_codes();
    let mut hashes = Vec::with_capacity(codes.len());
    for c in &codes {
        // Se hashea la forma normalizada (sin guion), que es la que se verifica al introducirlo.
        hashes.push(hash_password(c.replace('-', "")).await?);
    }
    db::set_totp_pending(
        &state.pool,
        &user.id,
        &enc,
        &hashes,
        &crate::timeutil::now_rfc3339(),
    )
    .await?;
    Ok(Json(serde_json::json!({
        "secret": enc,
        "otpauth_url": format!("otpauth://totp/MiDrive:{}?secret={}&issuer=MiDrive", user.username, enc),
        "recovery_codes": codes,
    })))
}

#[derive(Debug, Deserialize)]
pub struct CodeReq {
    pub code: String,
}

/// POST /api/me/2fa/enable {code} -> 204 (confirma el secreto pendiente).
pub async fn twofa_enable(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<CodeReq>,
) -> ApiResult<StatusCode> {
    let rec = db::user_by_id(&state.pool, &user.id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    let pending = rec
        .totp_pending_secret
        .clone()
        .ok_or_else(|| ApiError::BadRequest("no hay configuración 2FA pendiente".into()))?;
    let key = format!("2fa-enable:{}:{}", user.id, client_ip(ip.0.ip(), &headers));
    if let Err(retry) = state.login_guard.check(&key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    if !verify_totp(&pending, &req.code) {
        if let Some(retry) = state.login_guard.record_failure(&key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        return Err(ApiError::Unauthorized("código incorrecto".into()));
    }
    state.login_guard.record_success(&key);
    db::activate_totp(&state.pool, &user.id).await?;
    crate::features::log_activity(
        &state,
        &user.id,
        &user.username,
        "2fa_enabled",
        &user.username,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/login/2fa {challenge_token, code} -> 200 + cookie de sesión.
pub async fn login_2fa(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<Login2faReq>,
) -> ApiResult<Response> {
    let token_hash = hash_token(&req.challenge_token);
    let (user_id, expires_at, attempts) = db::get_challenge(&state.pool, &token_hash)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("código inválido o caducado".into()))?;
    let expires = crate::timeutil::parse(&expires_at).unwrap_or_else(time::OffsetDateTime::now_utc);
    if expires <= time::OffsetDateTime::now_utc() {
        let _ = db::delete_challenge(&state.pool, &token_hash).await;
        return Err(ApiError::Unauthorized("código inválido o caducado".into()));
    }
    let ip_str = client_ip(ip.0.ip(), &headers);
    let key = format!("2fa:{user_id}:{ip_str}");
    if let Err(retry) = state.login_guard.check(&key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    let rec = db::user_by_id(&state.pool, &user_id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("código inválido o caducado".into()))?;
    let secret = rec.totp_secret.clone().unwrap_or_default();
    let code_ok =
        verify_totp(&secret, &req.code) || verify_recovery(&state, &user_id, &req.code).await?;
    if !code_ok {
        let _ = crate::features::log_activity(
            &state,
            &user_id,
            &rec.username,
            "2fa_failed",
            &rec.username,
        )
        .await;
        let n = db::inc_challenge_attempts(&state.pool, &token_hash).await?;
        if n >= 5 {
            let _ = db::delete_challenge(&state.pool, &token_hash).await;
        }
        if let Some(retry) = state.login_guard.record_failure(&key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        let _ = attempts;
        return Err(ApiError::Unauthorized("código incorrecto".into()));
    }
    state.login_guard.record_success(&key);
    let _ = db::delete_challenge(&state.pool, &token_hash).await;
    let token = issue_session(&state, &user_id).await?;
    let secure = effective_secure(&state, &headers, Some(&uri));
    let info = UserInfo {
        id: rec.id.clone(),
        username: rec.username.clone(),
    };
    json_response(StatusCode::OK, session_cookie(&token, secure), &info)
}

#[derive(Debug, Deserialize)]
pub struct Login2faReq {
    pub challenge_token: String,
    pub code: String,
}

#[derive(Debug, Deserialize)]
pub struct Disable2faReq {
    pub password: String,
    pub code: String,
}

/// POST /api/me/2fa/disable {password, code} -> 204 (código TOTP o recuperación).
pub async fn twofa_disable(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<Disable2faReq>,
) -> ApiResult<StatusCode> {
    let rec = db::user_by_id(&state.pool, &user.id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    if !rec.totp_enabled {
        return Err(ApiError::BadRequest("el 2FA no está activado".into()));
    }
    let key = format!("2fa-disable:{}:{}", user.id, client_ip(ip.0.ip(), &headers));
    check_password(
        &state,
        &user.id,
        &key,
        req.password,
        "la contraseña no coincide",
    )
    .await?;
    // Intentos del código 2FA acotados igual que la contraseña: sin esto,
    // quien robe la contraseña podría probar códigos TOTP sin límite.
    let code_key = format!(
        "2fa-disable-code:{}:{}",
        user.id,
        client_ip(ip.0.ip(), &headers)
    );
    if let Err(retry) = state.login_guard.check(&code_key) {
        return Err(ApiError::TooManyRequests(retry));
    }
    let secret = rec.totp_secret.clone().unwrap_or_default();
    let code_ok =
        verify_totp(&secret, &req.code) || verify_recovery(&state, &user.id, &req.code).await?;
    if !code_ok {
        if let Some(retry) = state.login_guard.record_failure(&code_key) {
            return Err(ApiError::TooManyRequests(retry));
        }
        return Err(ApiError::Unauthorized("código incorrecto".into()));
    }
    state.login_guard.record_success(&code_key);
    db::clear_totp(&state.pool, &user.id).await?;
    crate::features::log_activity(
        &state,
        &user.id,
        &user.username,
        "2fa_disabled",
        &user.username,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/me/2fa/recovery {password} -> {recovery_codes} (nuevos, sustituyen a los anteriores).
pub async fn twofa_recovery(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    ip: ConnectInfo<SocketAddr>,
    Json(req): Json<PasswordOnlyReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let rec = db::user_by_id(&state.pool, &user.id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("inicia sesión para continuar".into()))?;
    if !rec.totp_enabled {
        return Err(ApiError::BadRequest("el 2FA no está activado".into()));
    }
    let key = format!(
        "2fa-recovery:{}:{}",
        user.id,
        client_ip(ip.0.ip(), &headers)
    );
    check_password(
        &state,
        &user.id,
        &key,
        req.password,
        "la contraseña no coincide",
    )
    .await?;
    let codes = gen_recovery_codes();
    let mut hashes = Vec::with_capacity(codes.len());
    for c in &codes {
        hashes.push(hash_password(c.replace('-', "")).await?);
    }
    db::replace_recovery_hashes(
        &state.pool,
        &user.id,
        &hashes,
        &crate::timeutil::now_rfc3339(),
    )
    .await?;
    Ok(Json(serde_json::json!({ "recovery_codes": codes })))
}
