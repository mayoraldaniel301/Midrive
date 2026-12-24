//! TeraBox como almacenamiento secundario OPCIONAL (el SSD sigue mandando).
//!
//! Cliente de la API oficial (plataforma abierta, flujo tipo Baidu-Pan
//! documentado en terabox.com/integrations/docs): dominios vía
//! /oauth/tokeninfo, precreate + subida por shards (superfile2) + create,
//! filemetas para dlink, manage para borrar y nas/uinfo para cuota.
//! Nada de scrapers ni APIs no oficiales.
//!
//! Seguridad: antes de salir de esta PC, cada archivo se cifra por trozos
//! (XChaCha20-Poly1305, nonce = salt_fichero ‖ índice) con una clave
//! derivada (argon2id) de la contraseña maestra del usuario; la clave vive
//! solo en memoria y el salt en el archivo de secretos (fuera de data_dir).
//! En TeraBox solo hay partes con nombre UUID: ni contenido ni nombres.
//! Los secretos jamás se loguean ni salen por la API.

use crate::handlers::AppState;
use crate::{
    config::TeraboxConfig,
    db::{self, CloudPart, FileRecord},
    error::{ApiError, ApiResult},
    storage,
};
use async_trait::async_trait;
use axum::{extract::State, Json};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use md5::{Digest as Md5Digest, Md5};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sqlx::SqlitePool;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        RwLock,
    },
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

pub const PLAIN_CHUNK: u64 = 1024 * 1024; // 1 MiB de texto plano por frame

/// Nº de partes remotas para un tamaño dado (puro; el límite gratis es de
/// 4 GB por archivo en TeraBox, así que partimos en partes más pequeñas).
#[allow(dead_code)] // lo usan las pruebas del troceo >4 GB
pub fn part_count_for(total_plain: i64, part_size: i64) -> i64 {
    if total_plain <= 0 || part_size <= 0 {
        return 0;
    }
    (total_plain - 1) / part_size + 1
}
const FRAME_OVERHEAD: u64 = 4 + 24 + 16;

fn now_rfc() -> String {
    crate::timeutil::now_rfc3339()
}
fn now_unix() -> i64 {
    crate::timeutil::now_unix()
}

pub(crate) fn hex_encode_pub(bytes: &[u8]) -> String {
    hex_encode(bytes)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok())
        .collect()
}
fn md5_hex(data: &[u8]) -> String {
    hex_encode(&Md5::digest(data))
}
fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// Secretos (archivo aparte, fuera de git y de data_dir)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Secrets {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub private_secret: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub key_salt: String,
    #[serde(default)]
    pub api_domain: String,
    #[serde(default)]
    pub upload_domain: String,
    #[serde(default)]
    pub token_expires_at: i64,
}

impl Secrets {
    pub fn configured(&self) -> bool {
        !self.access_token.is_empty() || !self.refresh_token.is_empty()
    }
}

pub fn load_secrets(path: &Path) -> Option<Secrets> {
    let text = std::fs::read_to_string(path).ok()?;
    toml::from_str(&text).ok()
}

/// Comprueba las credenciales y la cuota remota sin cambiar archivos ni tokens.
pub async fn check_account(cfg: &TeraboxConfig) -> anyhow::Result<(i64, i64, bool)> {
    let path = PathBuf::from(&cfg.secrets_path);
    let secrets = load_secrets(&path)
        .ok_or_else(|| anyhow::anyhow!("no se pudo leer/interpretar {}", path.display()))?;
    if secrets.access_token.trim().is_empty() {
        anyhow::bail!("falta access_token en {}", path.display());
    }
    let auth_base = checked_https_base(&cfg.auth_base_url)
        .map_err(|_| anyhow::anyhow!("auth_base_url debe ser HTTPS y tener un host válido"))?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;
    let tokeninfo = client
        .get(format!("{auth_base}/oauth/tokeninfo"))
        .query(&[("access_token", secrets.access_token.as_str())])
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("no se pudo conectar con TeraBox (red/TLS/timeout)"))?;
    if !tokeninfo.status().is_success() {
        anyhow::bail!("tokeninfo devolvió HTTP {}", tokeninfo.status().as_u16());
    }
    let info: serde_json::Value = tokeninfo
        .json()
        .await
        .map_err(|_| anyhow::anyhow!("tokeninfo devolvió una respuesta no válida"))?;
    let errno = info.get("errno").and_then(|v| v.as_i64()).unwrap_or(0);
    if errno != 0 {
        anyhow::bail!("TeraBox rechazó el token (errno {errno}); revisa o renueva el token");
    }
    let api = info
        .get("api_domain")
        .and_then(|v| v.as_str())
        .unwrap_or(&auth_base);
    let api = checked_https_base(api)
        .map_err(|_| anyhow::anyhow!("TeraBox devolvió un api_domain HTTPS no válido"))?;
    let response = client
        .get(format!("{api}/rest/2.0/xpan/nas"))
        .query(&[
            ("method", "uinfo"),
            ("access_token", secrets.access_token.as_str()),
        ])
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("token válido, pero no se pudo consultar la cuota remota"))?;
    if !response.status().is_success() {
        anyhow::bail!(
            "consulta de cuota devolvió HTTP {}",
            response.status().as_u16()
        );
    }
    let quota: serde_json::Value = response
        .json()
        .await
        .map_err(|_| anyhow::anyhow!("la consulta de cuota devolvió una respuesta no válida"))?;
    let errno = quota.get("errno").and_then(|v| v.as_i64()).unwrap_or(0);
    if errno != 0 {
        anyhow::bail!("tokeninfo respondió, pero la cuota fue rechazada (errno {errno})");
    }
    let read_num = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            quota.get(*key).and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            })
        })
    };
    let total = read_num(&["total", "quota", "total_bytes"])
        .filter(|n| *n > 0)
        .ok_or_else(|| anyhow::anyhow!("cuota contestó, pero no incluyó un total reconocible"))?;
    let used = read_num(&["used", "used_bytes"]).unwrap_or(0);
    let key_ready = derive_key(&secrets.passphrase, &secrets.key_salt).is_some();
    Ok((total, used, key_ready))
}

fn checked_https_base(value: &str) -> Result<String, ()> {
    let url = reqwest::Url::parse(value.trim()).map_err(|_| ())?;
    let loopback_http_for_mock = cfg!(test)
        && url.scheme() == "http"
        && url.host_str().is_some_and(|host| {
            host == "localhost"
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
    if (url.scheme() != "https" && !loopback_http_for_mock)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

fn save_secrets(path: &Path, secrets: &Secrets) -> ApiResult<()> {
    let text = toml::to_string(secrets)
        .map_err(|e| ApiError::Any(anyhow::anyhow!("serializando secretos: {e}")))?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn derive_key(passphrase: &str, salt_hex: &str) -> Option<[u8; 32]> {
    if passphrase.is_empty() {
        return None;
    }
    let salt = hex_decode(salt_hex)?;
    if salt.len() < 8 {
        return None;
    }
    let mut key = [0u8; 32];
    let params = argon2::Params::new(64 * 1024, 3, 2, Some(32)).ok()?;
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), &salt, &mut key)
        .ok()?;
    Some(key)
}

// ---------------------------------------------------------------------------
// Backend
// ---------------------------------------------------------------------------

pub struct TeraBoxBackend {
    pool: SqlitePool,
    blobs_dir: PathBuf,
    uploads_tmp: PathBuf,
    secrets_path: PathBuf,
    auth_base: String,
    app_name: String,
    part_size: i64,
    shard_size: i64,
    client: reqwest::Client,
    secrets: RwLock<Secrets>,
    domains: RwLock<Option<(Instant, String, String)>>,
    space_cache: RwLock<Option<(Instant, (i64, i64))>>,
    key: Option<[u8; 32]>,
    retry_base_ms: AtomicU64,
}

impl TeraBoxBackend {
    /// None si no hay secretos utilizables (la app sigue solo en local).
    pub async fn new(
        pool: SqlitePool,
        blobs_dir: PathBuf,
        uploads_tmp: PathBuf,
        cfg: &TeraboxConfig,
    ) -> Option<std::sync::Arc<Self>> {
        let secrets_path = PathBuf::from(&cfg.secrets_path);
        let mut secrets = load_secrets(&secrets_path)?;
        if !secrets.configured() {
            return None;
        }
        // Salt de derivación: se genera una vez y persiste en el archivo.
        if secrets.key_salt.is_empty() {
            let mut salt = [0u8; 16];
            rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut salt);
            secrets.key_salt = hex_encode(&salt);
            if let Err(e) = save_secrets(&secrets_path, &secrets) {
                tracing::warn!("TeraBox: no se pudo guardar el salt de clave: {e}");
            }
        }
        let key = derive_key(&secrets.passphrase, &secrets.key_salt);
        if key.is_none() {
            tracing::warn!(
                "TeraBox: sin contraseña maestra en {} — la sincronización queda en pausa \
                 (lo local funciona igual)",
                secrets_path.display()
            );
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .ok()?;
        Some(std::sync::Arc::new(Self {
            pool,
            blobs_dir,
            uploads_tmp,
            secrets_path,
            auth_base: cfg.auth_base_url.trim_end_matches('/').to_string(),
            app_name: cfg.app_name.clone(),
            part_size: cfg.part_size_bytes.max(64 * 1024),
            shard_size: cfg.shard_size_bytes.max(64 * 1024),
            client,
            secrets: RwLock::new(secrets),
            domains: RwLock::new(None),
            space_cache: RwLock::new(None),
            key,
            retry_base_ms: AtomicU64::new(500),
        }))
    }

    pub fn key_ready(&self) -> bool {
        self.key.is_some()
    }

    /// Solo para pruebas (mock): backoff casi instantáneo.
    #[allow(dead_code)]
    pub fn set_retry_base_ms(&self, ms: u64) {
        self.retry_base_ms.store(ms, Ordering::Relaxed);
    }

    fn remote_base(&self) -> String {
        let cid = self
            .secrets
            .read()
            .map(|s| s.client_id.clone())
            .unwrap_or_default();
        if cid.is_empty() {
            format!("/From: Other Applications/{}/", self.app_name)
        } else {
            format!("/From: Other Applications/{}-{}/", self.app_name, cid)
        }
    }

    fn remote_name(file_id: &str, idx: i64) -> String {
        format!("{file_id}-{idx}.bin")
    }

    async fn access_token(&self) -> ApiResult<String> {
        let t = self
            .secrets
            .read()
            .map(|s| s.access_token.clone())
            .map_err(|_| ApiError::Any(anyhow::anyhow!("secrets bloqueados")))?;
        if t.is_empty() {
            return Err(ApiError::Any(anyhow::anyhow!(
                "sin access_token configurado"
            )));
        }
        Ok(t)
    }

    async fn domains(&self) -> ApiResult<(String, String)> {
        if let Some((at, api, up)) = self.domains.read().ok().and_then(|g| g.clone()) {
            if at.elapsed() < Duration::from_secs(3600) {
                return Ok((api, up));
            }
        }
        let token = self.access_token().await?;
        let url = format!("{}/oauth/tokeninfo?access_token={}", self.auth_base, token);
        let v = self.get_json_once(&url).await?;
        let api = v
            .get("api_domain")
            .and_then(|x| x.as_str())
            .unwrap_or(&self.auth_base)
            .trim_end_matches('/')
            .to_string();
        let upload = v
            .get("upload_domain")
            .and_then(|x| x.as_str())
            .unwrap_or(&api)
            .trim_end_matches('/')
            .to_string();
        let api = checked_https_base(&api).map_err(|_| {
            ApiError::Any(anyhow::anyhow!(
                "TeraBox devolvió un api_domain no HTTPS válido"
            ))
        })?;
        let upload = checked_https_base(&upload).map_err(|_| {
            ApiError::Any(anyhow::anyhow!(
                "TeraBox devolvió un upload_domain no HTTPS válido"
            ))
        })?;
        *self
            .domains
            .write()
            .map_err(|_| ApiError::Any(anyhow::anyhow!("lock")))? =
            Some((Instant::now(), api.clone(), upload.clone()));
        Ok((api, upload))
    }

    fn is_expired(v: &serde_json::Value) -> bool {
        let errno = v.get("errno").and_then(|e| e.as_i64()).unwrap_or(0);
        if errno == 111 {
            return true;
        }
        let msg = v
            .get("error_msg")
            .or_else(|| v.get("error"))
            .and_then(|e| e.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        msg.contains("expired") || msg.contains("invalid access_token")
    }

    async fn refresh_tokens(&self) -> ApiResult<()> {
        let (cid, csecret, refresh_tok, psecret) = {
            let s = self
                .secrets
                .read()
                .map_err(|_| ApiError::Any(anyhow::anyhow!("secrets bloqueados")))?;
            (
                s.client_id.clone(),
                s.client_secret.clone(),
                s.refresh_token.clone(),
                s.private_secret.clone(),
            )
        };
        if refresh_tok.is_empty() || cid.is_empty() {
            return Err(ApiError::Any(anyhow::anyhow!(
                "sin refresh_token utilizable"
            )));
        }
        let ts = now_unix();
        let sign = md5_hex(format!("{cid}_{ts}_{csecret}_{psecret}").as_bytes());
        let form = [
            ("grant_type", "refresh_token".to_string()),
            ("refresh_token", refresh_tok),
            ("client_id", cid),
            ("timestamp", ts.to_string()),
            ("sign", sign),
        ];
        let url = format!("{}/oauth/gettoken", self.auth_base);
        let v = self.post_form_once(&url, &form).await?;
        let new_access = v
            .get("access_token")
            .or_else(|| v.get("token"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if new_access.is_empty() {
            return Err(ApiError::Any(anyhow::anyhow!(
                "refresh sin access_token nuevo"
            )));
        }
        let new_refresh = v
            .get("refresh_token")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let expires_in = v
            .get("expires_in")
            .and_then(|x| x.as_i64())
            .unwrap_or(2 * 86400);
        let updated = {
            let s = self
                .secrets
                .read()
                .map_err(|_| ApiError::Any(anyhow::anyhow!("secrets bloqueados")))?;
            let mut updated = s.clone();
            updated.access_token = new_access;
            if !new_refresh.is_empty() {
                updated.refresh_token = new_refresh;
            }
            updated.token_expires_at = now_unix() + expires_in;
            updated
        };
        // Nunca aceptar una rotación solo en memoria: si no se persiste el
        // refresh token nuevo, el siguiente proceso quedaría sin credenciales.
        save_secrets(&self.secrets_path, &updated)?;
        *self
            .secrets
            .write()
            .map_err(|_| ApiError::Any(anyhow::anyhow!("secrets bloqueados")))? = updated;
        *self
            .domains
            .write()
            .map_err(|_| ApiError::Any(anyhow::anyhow!("lock")))? = None;
        *self
            .space_cache
            .write()
            .map_err(|_| ApiError::Any(anyhow::anyhow!("lock")))? = None;
        Ok(())
    }

    /// Quita los tokens de un mensaje (los errores de reqwest incluyen la URL).
    fn scrub(&self, msg: String) -> String {
        let (a, r) = self
            .secrets
            .read()
            .map(|s| (s.access_token.clone(), s.refresh_token.clone()))
            .unwrap_or_default();
        let mut out = msg;
        if !a.is_empty() {
            out = out.replace(&a, "***");
        }
        if !r.is_empty() {
            out = out.replace(&r, "***");
        }
        out
    }

    async fn get_json_once(&self, url: &str) -> ApiResult<serde_json::Value> {
        let resp = self.client.get(url).send().await.map_err(|e| {
            ApiError::Any(anyhow::anyhow!(
                self.scrub(format!("TeraBox no responde ({e})"))
            ))
        })?;
        if !resp.status().is_success() {
            return Err(ApiError::Any(anyhow::anyhow!(
                "TeraBox devolvió HTTP {}",
                resp.status().as_u16()
            )));
        }
        let text = resp.text().await.unwrap_or_default();
        serde_json::from_str(&text)
            .map_err(|_| ApiError::Any(anyhow::anyhow!("respuesta no-JSON de TeraBox")))
    }

    async fn post_form_once(
        &self,
        url: &str,
        form: &[(&str, String)],
    ) -> ApiResult<serde_json::Value> {
        let resp = self.client.post(url).form(form).send().await.map_err(|e| {
            ApiError::Any(anyhow::anyhow!(
                self.scrub(format!("TeraBox no responde ({e})"))
            ))
        })?;
        if !resp.status().is_success() {
            return Err(ApiError::Any(anyhow::anyhow!(
                "TeraBox devolvió HTTP {}",
                resp.status().as_u16()
            )));
        }
        let text = resp.text().await.unwrap_or_default();
        serde_json::from_str(&text)
            .map_err(|_| ApiError::Any(anyhow::anyhow!("respuesta no-JSON de TeraBox")))
    }

    /// GET JSON con reintento único tras refresh si el token caducó.
    async fn api_get<F>(&self, make_url: F) -> ApiResult<serde_json::Value>
    where
        F: Fn(&str) -> String,
    {
        let token = self.access_token().await?;
        let v = self.get_json_once(&make_url(&token)).await?;
        if Self::is_expired(&v) {
            self.refresh_tokens().await?;
            let t2 = self.access_token().await?;
            return self.get_json_once(&make_url(&t2)).await;
        }
        Ok(v)
    }

    async fn api_post_form<F>(
        &self,
        make_url: F,
        form: Vec<(&str, String)>,
    ) -> ApiResult<serde_json::Value>
    where
        F: Fn(&str) -> String,
    {
        let token = self.access_token().await?;
        let v = self.post_form_once(&make_url(&token), &form).await?;
        if Self::is_expired(&v) {
            self.refresh_tokens().await?;
            let t2 = self.access_token().await?;
            return self.post_form_once(&make_url(&t2), &form).await;
        }
        Ok(v)
    }

    fn errno_ok(v: &serde_json::Value) -> ApiResult<()> {
        let errno = v.get("errno").and_then(|e| e.as_i64()).unwrap_or(0);
        if errno != 0 {
            let msg = v
                .get("error_msg")
                .or_else(|| v.get("error"))
                .and_then(|e| e.as_str())
                .unwrap_or("error de la API");
            return Err(ApiError::Any(anyhow::anyhow!(
                "TeraBox errno {errno}: {msg}"
            )));
        }
        Ok(())
    }

    // --- Operaciones de la API oficial ---

    async fn precreate(
        &self,
        path: &str,
        size: i64,
        block_list: &[String],
    ) -> ApiResult<(String, Vec<u64>)> {
        let (api, _) = self.domains().await?;
        let blocks = serde_json::to_string(block_list).unwrap_or_default();
        let v = self
            .api_post_form(
                |t| format!("{api}/rest/2.0/xpan/file?method=precreate&access_token={t}"),
                vec![
                    ("path", path.to_string()),
                    ("size", size.to_string()),
                    ("autoinit", "1".to_string()),
                    ("block_list", blocks),
                    ("rtype", "3".to_string()),
                ],
            )
            .await?;
        Self::errno_ok(&v)?;
        let uploadid = match v.get("uploadid") {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => return Err(ApiError::Any(anyhow::anyhow!("precreate sin uploadid"))),
        };
        let indices: Vec<u64> = v
            .get("block_list")
            .and_then(|b| b.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64().or_else(|| x.as_i64().map(|i| i as u64)))
                    .collect()
            })
            .unwrap_or_else(|| (0..block_list.len() as u64).collect());
        Ok((uploadid, indices))
    }

    async fn upload_shard_once(&self, url: &str, bytes: Vec<u8>) -> ApiResult<serde_json::Value> {
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name("blob")
            .mime_str("application/octet-stream")
            .map_err(|e| ApiError::Any(anyhow::anyhow!("multipart: {e}")))?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let resp = self
            .client
            .post(url)
            .multipart(form)
            .send()
            .await
            .map_err(|e| {
                ApiError::Any(anyhow::anyhow!(
                    self.scrub(format!("subida a TeraBox falló ({e})"))
                ))
            })?;
        let text = resp.text().await.unwrap_or_default();
        serde_json::from_str(&text)
            .map_err(|_| ApiError::Any(anyhow::anyhow!("respuesta no-JSON al subir shard")))
    }

    async fn upload_shard(
        &self,
        path: &str,
        uploadid: &str,
        partseq: u64,
        bytes: Vec<u8>,
    ) -> ApiResult<String> {
        let (_, upload) = self.domains().await?;
        let make = |token: &str| {
            format!(
                "{upload}/rest/2.0/pcs/superfile2?method=upload&type=tmpfile&path={}&uploadid={}&partseq={}&access_token={}",
                pct_encode(path),
                pct_encode(uploadid),
                partseq,
                token
            )
        };
        let token = self.access_token().await?;
        let mut v = self.upload_shard_once(&make(&token), bytes.clone()).await?;
        if Self::is_expired(&v) {
            self.refresh_tokens().await?;
            let t2 = self.access_token().await?;
            v = self.upload_shard_once(&make(&t2), bytes).await?;
        }
        Self::errno_ok(&v)?;
        Ok(v.get("md5")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string())
    }

    async fn create_file(
        &self,
        path: &str,
        size: i64,
        uploadid: &str,
        block_list: &[String],
    ) -> ApiResult<String> {
        let (api, _) = self.domains().await?;
        let blocks = serde_json::to_string(block_list).unwrap_or_default();
        let v = self
            .api_post_form(
                |t| format!("{api}/rest/2.0/xpan/file?method=create&access_token={t}"),
                vec![
                    ("path", path.to_string()),
                    ("size", size.to_string()),
                    ("isdir", "0".to_string()),
                    ("uploadid", uploadid.to_string()),
                    ("block_list", blocks),
                    ("rtype", "3".to_string()),
                ],
            )
            .await?;
        Self::errno_ok(&v)?;
        Ok(match v.get("fsid") {
            Some(serde_json::Value::Number(n)) => n.to_string(),
            Some(serde_json::Value::String(s)) => s.clone(),
            _ => String::new(),
        })
    }

    pub async fn list_remote(&self, dir: &str) -> ApiResult<Vec<String>> {
        let (api, _) = self.domains().await?;
        let mut out: Vec<String> = Vec::new();
        let mut page = 1u64;
        loop {
            let dir_enc = pct_encode(dir);
            let v = self
                .api_get(|t| {
                    format!(
                        "{api}/rest/2.0/xpan/file?method=list&access_token={t}&dir={}&page={page}&num=1000&order=time&desc=1",
                        dir_enc
                    )
                })
                .await?;
            match self.dir_list_once(&v) {
                Ok(paths) => {
                    let done = paths.len() < 1000;
                    out.extend(paths);
                    if done {
                        break;
                    }
                    page += 1;
                    if page > 50 {
                        break;
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    fn dir_list_once(&self, v: &serde_json::Value) -> ApiResult<Vec<String>> {
        Self::errno_ok(v)?;
        let arr = v.get("list").and_then(|l| l.as_array());
        match arr {
            Some(a) => Ok(a
                .iter()
                .filter_map(|e| {
                    e.get("path")
                        .and_then(|p| p.as_str())
                        .map(|s| s.to_string())
                        .or_else(|| {
                            e.get("server_filename")
                                .and_then(|p| p.as_str())
                                .map(|s| s.to_string())
                        })
                })
                .collect()),
            None => Ok(Vec::new()),
        }
    }

    // (dir_list_once duplicado como método asociado para usarlo arriba)
    fn _unused() {}

    async fn download_link_by_fsid(&self, fsid: &str) -> ApiResult<String> {
        let (api, _) = self.domains().await?;
        let v = self
            .api_get(|t| {
                format!(
                    "{api}/rest/2.0/xpan/multimedia?method=filemetas&access_token={t}&fsids=[{fsid}]&dlink=1"
                )
            })
            .await?;
        Self::errno_ok(&v)?;
        let dlink = v
            .get("info")
            .and_then(|i| i.as_array())
            .and_then(|a| a.first())
            .and_then(|f| f.get("dlink"))
            .and_then(|d| d.as_str())
            .ok_or_else(|| ApiError::Any(anyhow::anyhow!("filemetas sin dlink")))?;
        let decoded = pct_decode(dlink);
        let token = self.access_token().await?;
        let sep = if decoded.contains('?') { '&' } else { '?' };
        Ok(format!("{decoded}{sep}access_token={token}"))
    }

    async fn download_link_by_path(&self, path: &str) -> ApiResult<String> {
        let (api, _) = self.domains().await?;
        let enc = pct_encode(path);
        let v = self
            .api_get(|t| {
                format!(
                    "{api}/rest/2.0/xpan/multimedia?method=filemetas&access_token={t}&target={enc}&dlink=1"
                )
            })
            .await?;
        Self::errno_ok(&v)?;
        let dlink = v
            .get("info")
            .and_then(|i| i.as_array())
            .and_then(|a| a.first())
            .and_then(|f| f.get("dlink"))
            .and_then(|d| d.as_str())
            .ok_or_else(|| ApiError::Any(anyhow::anyhow!("filemetas (path) sin dlink")))?;
        let decoded = pct_decode(dlink);
        let token = self.access_token().await?;
        let sep = if decoded.contains('?') { '&' } else { '?' };
        Ok(format!("{decoded}{sep}access_token={token}"))
    }

    pub async fn delete_paths(&self, paths: &[String]) -> ApiResult<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let (api, _) = self.domains().await?;
        let list = serde_json::to_string(paths).unwrap_or_default();
        let v = self
            .api_post_form(
                |t| format!("{api}/rest/2.0/xpan/file?method=manage&access_token={t}&opera=delete&async=0"),
                vec![("filelist", list)],
            )
            .await?;
        Self::errno_ok(&v)?;
        Ok(())
    }

    /// (total, used) de la cuenta; None si la API no responde.
    pub async fn space_info(&self) -> Option<(i64, i64)> {
        if let Some((at, val)) = self.space_cache.read().ok().and_then(|g| *g) {
            if at.elapsed() < Duration::from_secs(60) {
                return Some(val);
            }
        }
        let (api, _) = self.domains().await.ok()?;
        let v = self
            .api_get(|t| format!("{api}/rest/2.0/xpan/nas?method=uinfo&access_token={t}"))
            .await
            .ok()?;
        if Self::errno_ok(&v).is_err() {
            return None;
        }
        let num = |keys: &[&str]| -> i64 {
            for k in keys {
                if let Some(n) = v.get(*k).and_then(|x| x.as_i64()) {
                    return n;
                }
                if let Some(s) = v.get(*k).and_then(|x| x.as_str()) {
                    if let Ok(n) = s.parse::<i64>() {
                        return n;
                    }
                }
            }
            0
        };
        let total = num(&["total", "quota", "total_bytes"]);
        let used = num(&["used", "used_bytes"]);
        if total <= 0 {
            return None;
        }
        let pair = (total, used);
        if let Ok(mut g) = self.space_cache.write() {
            *g = Some((Instant::now(), pair));
        }
        Some(pair)
    }

    // --- Cifrado / troceo ---

    fn frame_len(plain_len: u64) -> u64 {
        plain_len + FRAME_OVERHEAD
    }

    async fn encrypt_to_parts(
        &self,
        src: &Path,
        file_id: &str,
        total_plain: i64,
    ) -> ApiResult<(String, Vec<PathBuf>, Vec<CloudPart>, i64)> {
        let key_bytes = self.key.ok_or_else(|| {
            ApiError::Any(anyhow::anyhow!(
                "sin clave maestra: pon tu contraseña en el archivo de secretos"
            ))
        })?;
        let cipher = XChaCha20Poly1305::new((&key_bytes).into());
        let mut salt = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut salt);
        let salt_hex = hex_encode(&salt);

        let mut src_file = tokio::fs::File::open(src).await?;
        let mut part_paths: Vec<PathBuf> = Vec::new();
        let mut parts: Vec<CloudPart> = Vec::new();
        let mut part_plain_len: i64 = 0;
        let mut part_enc_len: i64 = 0;
        let mut enc_offset: i64 = 0;
        let mut chunk_idx: u64 = 0;
        let mut total_enc: i64 = 0;

        async fn open_part_file(
            tmp: &std::path::Path,
            file_id: &str,
            idx: i64,
        ) -> ApiResult<(tokio::fs::File, PathBuf)> {
            let p = tmp.join(format!("cloud-{file_id}-part{idx}.encpart"));
            let f = tokio::fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&p)
                .await?;
            Ok((f, p))
        }

        if total_plain == 0 {
            return Ok((salt_hex, Vec::new(), Vec::new(), 0));
        }
        let (pf, ppath) = open_part_file(&self.uploads_tmp, file_id, 0).await?;
        let mut part_file = Some(pf);
        part_paths.push(ppath);
        let mut part_idx: i64 = 0;
        let mut part_plain_start: i64 = 0;
        let mut buf = vec![0u8; PLAIN_CHUNK as usize];
        loop {
            let n = src_file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            let chunk = &buf[..n];
            let mut nonce_bytes = [0u8; 24];
            nonce_bytes[..16].copy_from_slice(&salt);
            nonce_bytes[16..].copy_from_slice(&chunk_idx.to_le_bytes());
            let ct = cipher
                .encrypt(XNonce::from_slice(&nonce_bytes), chunk)
                .map_err(|e| ApiError::Any(anyhow::anyhow!("cifrado: {e}")))?;
            let frame_len = (ct.len() as u32).to_le_bytes();
            let f = part_file.as_mut().expect("parte abierta");
            f.write_all(&frame_len).await?;
            f.write_all(&nonce_bytes).await?;
            f.write_all(&ct).await?;
            let flen = Self::frame_len(n as u64) as i64;
            part_plain_len += n as i64;
            part_enc_len += flen;
            enc_offset += flen;
            total_enc += flen;
            chunk_idx += 1;
            if part_plain_len >= self.part_size && (chunk_idx * PLAIN_CHUNK) < total_plain as u64 {
                if let Some(mut done) = part_file.take() {
                    done.flush().await?;
                }
                parts.push(CloudPart {
                    idx: part_idx,
                    remote_path: format!(
                        "{}{}",
                        self.remote_base(),
                        Self::remote_name(file_id, part_idx)
                    ),
                    fsid: None,
                    enc_start: enc_offset - part_enc_len,
                    enc_len: part_enc_len,
                    plain_start: part_plain_start,
                    plain_len: part_plain_len,
                    md5: String::new(),
                });
                part_idx += 1;
                part_plain_start += part_plain_len;
                part_plain_len = 0;
                part_enc_len = 0;
                let (nf, np) = open_part_file(&self.uploads_tmp, file_id, part_idx).await?;
                part_file = Some(nf);
                part_paths.push(np);
            }
            if part_file.is_none() {
                break;
            }
        }
        if let Some(mut done) = part_file.take() {
            done.flush().await?;
        }
        if part_plain_len > 0 || parts.is_empty() {
            parts.push(CloudPart {
                idx: part_idx,
                remote_path: format!(
                    "{}{}",
                    self.remote_base(),
                    Self::remote_name(file_id, part_idx)
                ),
                fsid: None,
                enc_start: enc_offset - part_enc_len,
                enc_len: part_enc_len,
                plain_start: part_plain_start,
                plain_len: part_plain_len,
                md5: String::new(),
            });
        }
        Ok((salt_hex, part_paths, parts, total_enc))
    }

    async fn upload_part_file(
        &self,
        local: &Path,
        remote_path: &str,
        part_len: i64,
    ) -> ApiResult<(String, String)> {
        // MD5 por shard (8 MiB por defecto) en una pasada.
        let mut shard_md5s: Vec<String> = Vec::new();
        let mut whole = Md5::new();
        {
            let mut f = tokio::fs::File::open(local).await?;
            let shard = self.shard_size as usize;
            let mut buf = vec![0u8; shard];
            loop {
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                shard_md5s.push(md5_hex(&buf[..n]));
                whole.update(&buf[..n]);
            }
        }
        let part_md5 = hex_encode(&whole.finalize());
        let (uploadid, indices) = self.precreate(remote_path, part_len, &shard_md5s).await?;
        let mut f = tokio::fs::File::open(local).await?;
        for idx in indices {
            let start = idx * self.shard_size as u64;
            let want =
                ((part_len as u64).saturating_sub(start)).min(self.shard_size as u64) as usize;
            if want == 0 {
                continue;
            }
            let mut data = vec![0u8; want];
            // Reintentos del shard con backoff (la red de TeraBox es lenta/inestable).
            let mut attempt = 0u32;
            loop {
                attempt += 1;
                let got = async {
                    f.seek(std::io::SeekFrom::Start(start)).await?;
                    f.read_exact(&mut data).await?;
                    self.upload_shard(remote_path, &uploadid, idx, data.clone())
                        .await
                }
                .await;
                match got {
                    Ok(md5) => {
                        if let Some(expected) = shard_md5s.get(idx as usize) {
                            if !md5.is_empty() && !md5.eq_ignore_ascii_case(expected) {
                                if attempt >= 3 {
                                    return Err(ApiError::Any(anyhow::anyhow!(
                                        "md5 del shard {idx} no coincide tras subirlo"
                                    )));
                                }
                            } else {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    Err(e) => {
                        if attempt >= 3 {
                            return Err(e);
                        }
                    }
                }
                let base = self.retry_base_ms.load(Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(base * (1u64 << (attempt - 1)))).await;
            }
        }
        let fsid = self
            .create_file(remote_path, part_len, &uploadid, &shard_md5s)
            .await?;
        Ok((fsid, part_md5))
    }

    /// Descifra el contenido completo a dest (verificando por el camino vía caller si quiere).
    pub async fn decrypt_to_file(&self, rec: &FileRecord, dest: &Path) -> ApiResult<()> {
        let cloud = db::cloud_get(&self.pool, &rec.id).await?.ok_or_else(|| {
            ApiError::Any(anyhow::anyhow!("sin registro de nube para este archivo"))
        })?;
        let salt = hex_decode(&cloud.salt_hex)
            .filter(|s| s.len() == 16)
            .ok_or_else(|| ApiError::Any(anyhow::anyhow!("salt de cifrado inválido")))?;
        let key_bytes = self
            .key
            .ok_or_else(|| ApiError::Any(anyhow::anyhow!("sin clave maestra para descifrar")))?;
        let cipher = XChaCha20Poly1305::new((&key_bytes).into());
        let parts = db::cloud_parts(&self.pool, &rec.id).await?;
        let mut out = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(dest)
            .await?;
        let mut chunk_idx: u64 = 0;
        for part in &parts {
            let local_part = self.ensure_part_local(rec, part).await?;
            let mut pf = tokio::fs::File::open(&local_part).await?;
            let mut remaining = part.enc_len;
            while remaining > 0 {
                let mut len_b = [0u8; 4];
                pf.read_exact(&mut len_b).await?;
                let ct_len = u32::from_le_bytes(len_b) as usize;
                if ct_len < 16 || ct_len as i64 > remaining {
                    return Err(ApiError::Any(anyhow::anyhow!(
                        "frame corrupto en parte {}",
                        part.idx
                    )));
                }
                let mut nonce_b = [0u8; 24];
                pf.read_exact(&mut nonce_b).await?;
                let mut ct = vec![0u8; ct_len];
                pf.read_exact(&mut ct).await?;
                let mut expect_nonce = [0u8; 24];
                expect_nonce[..16].copy_from_slice(&salt);
                expect_nonce[16..].copy_from_slice(&chunk_idx.to_le_bytes());
                if nonce_b != expect_nonce {
                    return Err(ApiError::Any(anyhow::anyhow!(
                        "nonce inesperado en trozo {chunk_idx}"
                    )));
                }
                let plain = cipher
                    .decrypt(XNonce::from_slice(&nonce_b), ct.as_slice())
                    .map_err(|e| ApiError::Any(anyhow::anyhow!("descifrado: {e}")))?;
                out.write_all(&plain).await?;
                remaining -= (4 + 24 + ct_len) as i64;
                chunk_idx += 1;
            }
        }
        out.flush().await?;
        Ok(())
    }

    async fn ensure_part_local(&self, rec: &FileRecord, part: &CloudPart) -> ApiResult<PathBuf> {
        let dest = self
            .uploads_tmp
            .join(format!("cloud-{}-part{}.bin", rec.id, part.idx));
        if dest.exists() {
            if let Ok(m) = std::fs::metadata(&dest) {
                if m.len() as i64 == part.enc_len {
                    return Ok(dest);
                }
            }
        }
        let link = match &part.fsid {
            Some(fsid) if !fsid.is_empty() => self.download_link_by_fsid(fsid).await?,
            _ => self.download_link_by_path(&part.remote_path).await?,
        };
        let tmp = self
            .uploads_tmp
            .join(format!("cloud-{}-part{}.dl", rec.id, part.idx));
        let resp = self
            .client
            .get(&link)
            .timeout(Duration::from_secs(3600))
            .send()
            .await
            .map_err(|e| {
                ApiError::Any(anyhow::anyhow!(
                    self.scrub(format!("descarga de parte falló ({e})"))
                ))
            })?;
        if !resp.status().is_success() {
            return Err(ApiError::Any(anyhow::anyhow!(
                "descarga de parte HTTP {}",
                resp.status()
            )));
        }
        let mut stream = resp.bytes_stream();
        let mut out = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp)
            .await?;
        use futures_util::StreamExt as _;
        let mut hasher = Md5::new();
        while let Some(item) = stream.next().await {
            let chunk = item.map_err(|e| {
                ApiError::Any(anyhow::anyhow!(
                    self.scrub(format!("descarga truncada ({e})"))
                ))
            })?;
            hasher.update(&chunk);
            out.write_all(&chunk).await?;
        }
        out.flush().await?;
        drop(out);
        if hex_encode(&hasher.finalize()) != part.md5 {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(ApiError::Any(anyhow::anyhow!(
                "md5 de la parte {} no coincide tras descargar",
                part.idx
            )));
        }
        tokio::fs::rename(&tmp, &dest).await?;
        Ok(dest)
    }

    /// Cache local del contenido descifrado (para rangos/miniaturas/ZIP).
    pub async fn decrypted_cache_path(
        &self,
        state: &AppState,
        rec: &FileRecord,
    ) -> ApiResult<PathBuf> {
        let dest = state
            .uploads_tmp
            .join(format!("cloud-cache-{}.bin", rec.id));
        if dest.exists() {
            return Ok(dest);
        }
        let tmp = state
            .uploads_tmp
            .join(format!("cloud-cache-{}.tmp", rec.id));
        self.decrypt_to_file(rec, &tmp).await?;
        tokio::fs::rename(&tmp, &dest).await?;
        Ok(dest)
    }

    /// Sube (cifrado) el blob local y verifica SHA-256 descargando/descifrando.
    pub async fn sync_file(&self, rec: &FileRecord) -> ApiResult<()> {
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        let blob = storage::ensure_inside(&self.blobs_dir, storage_name)?;
        let (salt_hex, part_paths, mut parts, total_enc) =
            self.encrypt_to_parts(&blob, &rec.id, rec.size).await?;
        for (i, part) in parts.iter_mut().enumerate() {
            let local = &part_paths[i];
            let (fsid, md5) = self
                .upload_part_file(local, &part.remote_path, part.enc_len)
                .await?;
            part.fsid = Some(fsid);
            part.md5 = md5;
        }
        for p in &part_paths {
            let _ = tokio::fs::remove_file(p).await;
        }
        db::cloud_store_sync(
            &self.pool,
            &rec.id,
            &salt_hex,
            total_enc,
            &parts,
            "synced",
            &now_rfc(),
        )
        .await?;
        // Verificación SHA-256 tras subir: descargar+descifrar a temporal y comparar.
        let verify_tmp = self
            .uploads_tmp
            .join(format!("cloud-verify-{}.bin", rec.id));
        self.decrypt_to_file(rec, &verify_tmp).await?;
        let sha = sha256_of_file(&verify_tmp).await?;
        let _ = tokio::fs::remove_file(&verify_tmp).await;
        if let Some(expected) = &rec.sha256 {
            if !sha.eq_ignore_ascii_case(expected) {
                db::cloud_set_state(
                    &self.pool,
                    &rec.id,
                    "error",
                    Some("SHA-256 no coincide tras subir"),
                    &now_rfc(),
                )
                .await?;
                return Err(ApiError::Any(anyhow::anyhow!(
                    "verificación SHA-256 tras subir falló para {}",
                    rec.name
                )));
            }
        }
        Ok(())
    }

    /// Restaura la copia local desde la nube (descifra y verifica SHA-256).
    pub async fn restore_to_local(&self, rec: &FileRecord) -> ApiResult<()> {
        let tmp = self.blobs_dir.join(format!(".tmp-restore-{}", rec.id));
        self.decrypt_to_file(rec, &tmp).await?;
        if let Some(expected) = &rec.sha256 {
            let sha = sha256_of_file(&tmp).await?;
            if !sha.eq_ignore_ascii_case(expected) {
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(ApiError::Any(anyhow::anyhow!(
                    "SHA-256 no coincide al restaurar {}",
                    rec.name
                )));
            }
        }
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        let dest = storage::blob_path(&self.blobs_dir, storage_name);
        match tokio::fs::rename(&tmp, &dest).await {
            Ok(()) => Ok(()),
            Err(e) => {
                // `tmp` está en blobs_dir: rename no-op si ya estaba en dest (mismo path imposible).
                let _ = tokio::fs::remove_file(&tmp).await;
                Err(ApiError::Io(e))
            }
        }
    }
}

async fn sha256_of_file(path: &Path) -> ApiResult<String> {
    let mut f = tokio::fs::File::open(path).await?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex_encode(&h.finalize()))
}

#[async_trait]
impl crate::storage_backend::StorageBackend for TeraBoxBackend {
    fn name(&self) -> &'static str {
        "terabox"
    }

    async fn get_range(
        &self,
        rec: &FileRecord,
        start: u64,
        len: u64,
    ) -> ApiResult<crate::storage_backend::ByteStream> {
        // Descifra (con caché en tmp-uploads) y sirve el rango desde el temporal.
        let cloud = db::cloud_get(&self.pool, &rec.id).await?.ok_or_else(|| {
            ApiError::Any(anyhow::anyhow!("sin copia en la nube para este archivo"))
        })?;
        if cloud.state != "synced" && cloud.state != "moved" {
            return Err(ApiError::Any(anyhow::anyhow!(
                "el archivo no está sincronizado en TeraBox (estado {})",
                cloud.state
            )));
        }
        let dest = self.uploads_tmp.join(format!("cloud-cache-{}.bin", rec.id));
        if !dest.exists() {
            let tmp = self.uploads_tmp.join(format!("cloud-cache-{}.tmp", rec.id));
            self.decrypt_to_file(rec, &tmp).await?;
            tokio::fs::rename(&tmp, &dest).await?;
        }
        let mut f = tokio::fs::File::open(&dest).await?;
        if start > 0 {
            use tokio::io::AsyncSeekExt;
            f.seek(std::io::SeekFrom::Start(start)).await?;
        }
        let taken = f.take(len);
        Ok(Box::pin(tokio_util::io::ReaderStream::new(taken)))
    }

    async fn put_from_temp(&self, rec: &FileRecord, temp: &Path) -> ApiResult<()> {
        // Subir un temporal como contenido de rec (cifrado + troceado).
        let (salt_hex, part_paths, mut parts, total_enc) =
            self.encrypt_to_parts(temp, &rec.id, rec.size).await?;
        for (i, part) in parts.iter_mut().enumerate() {
            let (fsid, md5) = self
                .upload_part_file(&part_paths[i], &part.remote_path, part.enc_len)
                .await?;
            part.fsid = Some(fsid);
            part.md5 = md5;
        }
        for p in &part_paths {
            let _ = tokio::fs::remove_file(p).await;
        }
        db::cloud_store_sync(
            &self.pool,
            &rec.id,
            &salt_hex,
            total_enc,
            &parts,
            "synced",
            &now_rfc(),
        )
        .await?;
        Ok(())
    }

    async fn delete(&self, rec: &FileRecord) -> ApiResult<()> {
        let parts = db::cloud_parts(&self.pool, &rec.id).await?;
        let paths: Vec<String> = parts.into_iter().map(|p| p.remote_path).collect();
        self.delete_paths(&paths).await?;
        db::cloud_delete_row(&self.pool, &rec.id).await?;
        Ok(())
    }

    async fn exists(&self, rec: &FileRecord) -> ApiResult<bool> {
        match db::cloud_get(&self.pool, &rec.id).await? {
            Some(c) => Ok(c.state == "synced" || c.state == "moved"),
            None => Ok(false),
        }
    }
}

/// Encola la sincronización de un archivo recién subido (solo si TeraBox
/// está activo y en modo mirror; en overflow manda el disparador por espacio).
pub async fn enqueue_for_upload(state: &AppState, file_id: &str, owner: &str) {
    if state.terabox.is_none() || state.terabox_mode != "mirror" {
        return;
    }
    let _ = db::cloud_upsert_pending(&state.pool, file_id, owner, &now_rfc()).await;
    let _ = db::queue_insert(&state.pool, file_id, "mirror", None, &now_rfc()).await;
}

/// Worker en segundo plano: procesa la cola (con reintentos/backoff),
/// dispara overflow si el SSD baja del mínimo y chequea la copia cada hora.
pub async fn run_worker(
    tb: std::sync::Arc<TeraBoxBackend>,
    pool: SqlitePool,
    blobs_dir: PathBuf,
    mode: String,
    min_free: i64,
) {
    let mut tick: u64 = 0;
    let mut last_check = Instant::now() - Duration::from_secs(3600);
    // Al arrancar en mirror: encolar lo que aún no tiene copia.
    if mode == "mirror" {
        if let Ok(files) = db::files_without_cloud(&pool).await {
            for f in &files {
                let _ = db::cloud_upsert_pending(&pool, &f.id, &f.owner, &now_rfc()).await;
                let _ = db::queue_insert(&pool, &f.id, "mirror", None, &now_rfc()).await;
            }
            if !files.is_empty() {
                tracing::info!("TeraBox: {} archivo(s) encolados al arrancar", files.len());
            }
        }
    }
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        tick += 1;
        if !tb.key_ready() {
            continue;
        }
        // Overflow: si el SSD baja del mínimo, mover los más antiguos.
        if mode == "overflow" && tick.is_multiple_of(15) && min_free > 0 {
            if let Ok(vol) = fs2::statvfs(&blobs_dir) {
                if (vol.free_space() as i64) < min_free {
                    if let Ok(cands) = db::files_without_cloud(&pool).await {
                        for f in cands.iter().take(5) {
                            if f.size <= 0 {
                                continue;
                            }
                            let _ =
                                db::cloud_upsert_pending(&pool, &f.id, &f.owner, &now_rfc()).await;
                            let _ =
                                db::queue_insert(&pool, &f.id, "overflow", None, &now_rfc()).await;
                        }
                        if !cands.is_empty() {
                            tracing::info!(
                                "TeraBox overflow: SSD bajo mínimos, moviendo los más antiguos"
                            );
                        }
                    }
                }
            }
        }
        // Chequeo periódico (1 h): ¿siguen las partes en la nube?
        if last_check.elapsed() >= Duration::from_secs(3600) {
            last_check = Instant::now();
            check_copies(&tb, &pool).await;
        }
        // Procesar un trabajo debido.
        let now = now_rfc();
        let job = match db::queue_claim_due(&pool, &now).await {
            Ok(j) => j,
            Err(e) => {
                tracing::warn!("TeraBox: error leyendo la cola: {e}");
                continue;
            }
        };
        let Some(job) = job else { continue };
        process_job(&tb, &pool, &blobs_dir, &job).await;
    }
}

async fn process_job(
    tb: &std::sync::Arc<TeraBoxBackend>,
    pool: &SqlitePool,
    blobs_dir: &Path,
    job: &db::QueueRow,
) {
    let cloud = db::cloud_get(pool, &job.file_id).await.ok().flatten();
    let owner = cloud.as_ref().map(|c| c.owner.clone()).unwrap_or_default();
    let result: Result<(), String> = match job.kind.as_str() {
        "sync" | "mirror" | "overflow" => {
            let rec_opt = db::get_owned_any(pool, &job.file_id, &owner)
                .await
                .ok()
                .flatten();
            match rec_opt {
                Some(rec) if rec.deleted_at.is_none() => {
                    let _ =
                        db::cloud_set_state(pool, &job.file_id, "pending", None, &now_rfc()).await;
                    match tb.sync_file(&rec).await {
                        Ok(()) => {
                            if job.kind == "overflow" {
                                if let Some(sn) = rec.storage_path.as_deref() {
                                    let _ = tokio::fs::remove_file(crate::storage::blob_path(
                                        blobs_dir, sn,
                                    ))
                                    .await;
                                }
                                let _ = db::cloud_set_state(
                                    pool,
                                    &job.file_id,
                                    "moved",
                                    None,
                                    &now_rfc(),
                                )
                                .await;
                            }
                            let _ = db::add_activity(
                                pool,
                                &owner,
                                "TeraBox",
                                "cloud_synced",
                                &rec.name,
                                &now_rfc(),
                            )
                            .await;
                            Ok(())
                        }
                        Err(e) => Err(e.to_string()),
                    }
                }
                _ => Ok(()), // ya no existe: se descarta el trabajo
            }
        }
        "restore" => {
            let rec_opt = db::get_owned_any(pool, &job.file_id, &owner)
                .await
                .ok()
                .flatten();
            match rec_opt {
                Some(rec) if rec.deleted_at.is_none() => match tb.restore_to_local(&rec).await {
                    Ok(()) => {
                        let _ = db::cloud_set_state(pool, &job.file_id, "synced", None, &now_rfc())
                            .await;
                        Ok(())
                    }
                    Err(e) => Err(e.to_string()),
                },
                _ => Ok(()),
            }
        }
        "delete" => {
            let paths: Vec<String> = job
                .payload
                .as_deref()
                .unwrap_or("")
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect();
            match tb.delete_paths(&paths).await {
                Ok(()) => {
                    let _ = db::cloud_delete_row(pool, &job.file_id).await;
                    Ok(())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        _ => Ok(()),
    };

    match result {
        Ok(()) => {
            let _ = db::queue_delete(pool, &job.file_id).await;
        }
        Err(msg) => {
            let attempts = job.attempts + 1;
            if attempts >= 8 {
                let _ =
                    db::cloud_set_state(pool, &job.file_id, "error", Some(&msg), &now_rfc()).await;
                let _ = db::queue_delete(pool, &job.file_id).await;
                tracing::warn!(
                    "TeraBox: trabajo abandonado tras {attempts} intentos (detalle omitido)"
                );
            } else {
                // Backoff exponencial acotado (30s, 60s, 120s… máx 1 h) + jitter fijo.
                let base = tb.retry_base_ms.load(Ordering::Relaxed);
                let backoff_ms = base * (1u64 << attempts.min(10));
                let secs = (backoff_ms / 1000).clamp(1, 3600) + (((attempts as u64) * 37) % 20);
                let next = crate::timeutil::fmt(
                    &(time::OffsetDateTime::now_utc() + time::Duration::seconds(secs as i64)),
                );
                let _ = db::queue_schedule_retry(pool, &job.file_id, attempts, &next, &msg).await;
                tracing::warn!("TeraBox: reintento {attempts} en {secs}s (detalle omitido)");
            }
        }
    }
}

async fn check_copies(tb: &TeraBoxBackend, pool: &SqlitePool) {
    let Ok(files) = db::cloud_list_synced(pool).await else {
        return;
    };
    if files.is_empty() {
        return;
    }
    let remote = match tb.list_remote(&tb.remote_base()).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("TeraBox: chequeo no pudo listar la carpeta remota: {e}");
            return;
        }
    };
    let remote_set: std::collections::HashSet<&str> = remote.iter().map(|s| s.as_str()).collect();
    for f in &files {
        let parts = db::cloud_parts(pool, &f.file_id).await.unwrap_or_default();
        let missing = parts
            .iter()
            .any(|p| !remote_set.contains(p.remote_path.as_str()));
        let _ = db::cloud_set_checked(pool, &f.file_id, &now_rfc()).await;
        if missing {
            tracing::warn!("TeraBox: faltan partes en la nube para {}", f.file_id);
            let _ = db::cloud_set_state(
                pool,
                &f.file_id,
                "error",
                Some("faltan partes en TeraBox"),
                &now_rfc(),
            )
            .await;
            let _ = db::add_activity(
                pool,
                &f.owner,
                "TeraBox",
                "cloud_missing",
                &f.file_id,
                &now_rfc(),
            )
            .await;
            let _ = db::queue_insert(pool, &f.file_id, "mirror", None, &now_rfc()).await;
        }
    }
    if let Some((total, used)) = tb.space_info().await {
        if total > 0 && used > (total as f64 * 0.95) as i64 {
            tracing::warn!("TeraBox: espacio casi lleno ({used}/{total})");
        }
    }
}

// ---------------------------------------------------------------------------
// Estado para Ajustes (nunca secretos)
// ---------------------------------------------------------------------------

pub async fn status_handler(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let (pending, synced, moved, error) =
        db::cloud_counts(&state.pool).await.unwrap_or((0, 0, 0, 0));
    let queued = db::queue_count(&state.pool).await.unwrap_or(0);
    let mut out = serde_json::json!({
        "enabled": state.terabox.is_some(),
        "mode": state.terabox_mode,
        "synced_files": synced,
        "moved_files": moved,
        "pending_files": pending,
        "error_files": error,
        "queued": queued,
    });
    let map = out.as_object_mut().expect("objeto json");
    let Some(tb) = &state.terabox else {
        map.insert("configured".into(), serde_json::json!(false));
        map.insert("key_ready".into(), serde_json::json!(false));
        map.insert(
            "token_state".into(),
            serde_json::json!(if state.terabox_enabled {
                "not_configured"
            } else {
                "disabled"
            }),
        );
        map.insert("space".into(), serde_json::Value::Null);
        return Ok(Json(out));
    };
    let space = tb.space_info().await;
    let token_state = if !tb.key_ready() {
        "needs_passphrase"
    } else if space.is_some() {
        "ok"
    } else {
        "unavailable"
    };
    map.insert("configured".into(), serde_json::json!(true));
    map.insert("key_ready".into(), serde_json::json!(tb.key_ready()));
    map.insert("token_state".into(), serde_json::json!(token_state));
    map.insert(
        "space".into(),
        match space {
            Some((total, used)) => serde_json::json!({
                "total_bytes": total,
                "used_bytes": used,
                "free_bytes": (total - used).max(0),
            }),
            None => serde_json::Value::Null,
        },
    );
    Ok(Json(out))
}

/// POST /api/terabox/resync — reencola todo lo local no sincronizado.
pub async fn resync_handler(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    if state.terabox.is_none() {
        return Err(ApiError::BadRequest(
            "TeraBox no está activado/configurado".into(),
        ));
    }
    let files = db::files_without_cloud(&state.pool).await?;
    let mine: Vec<_> = files.into_iter().filter(|f| f.owner == user.id).collect();
    for f in &mine {
        let _ = db::cloud_upsert_pending(&state.pool, &f.id, &f.owner, &now_rfc()).await;
        let _ = db::queue_insert(&state.pool, &f.id, "mirror", None, &now_rfc()).await;
    }
    Ok(Json(serde_json::json!({ "queued": mine.len() })))
}

/// POST /api/terabox/restore — reencola la bajada de lo movido a la nube.
pub async fn restore_handler(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    if state.terabox.is_none() {
        return Err(ApiError::BadRequest(
            "TeraBox no está activado/configurado".into(),
        ));
    }
    let moved = db::moved_files(&state.pool).await?;
    let mine: Vec<_> = moved.into_iter().filter(|f| f.owner == user.id).collect();
    for f in &mine {
        let _ = db::queue_insert(&state.pool, &f.id, "restore", None, &now_rfc()).await;
    }
    Ok(Json(serde_json::json!({ "queued": mine.len() })))
}

// ---------------------------------------------------------------------------
// Pruebas con servidor TeraBox simulado (mock en proceso)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::{Query, State as AxState},
        http::StatusCode as HttpStatus,
        routing::{get, post},
        Form, Router,
    };
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    struct MockInner {
        files: HashMap<String, Vec<u8>>,                 // path -> contenido
        fsids: HashMap<String, String>,                  // path -> fsid
        parts: HashMap<(String, u64), Vec<u8>>,          // (uploadid, partseq) -> bytes
        uploads: HashMap<String, (String, Vec<String>)>, // uploadid -> (path, block_list)
        current_token: String,
        fail_shards: usize,
        expire_once: bool,
        next_fsid: u64,
    }
    type MockState = std::sync::Arc<StdMutex<MockInner>>;

    async fn tokeninfo(
        AxState(_st): AxState<MockState>,
        headers: axum::http::HeaderMap,
    ) -> Json<serde_json::Value> {
        let host = headers
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("127.0.0.1")
            .to_string();
        Json(serde_json::json!({
            "api_domain": format!("http://{host}"),
            "upload_domain": format!("http://{host}"),
            "expires_in": 3600,
        }))
    }

    async fn gettoken(
        AxState(st): AxState<MockState>,
        Form(form): Form<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        assert_eq!(
            form.get("grant_type").map(|s| s.as_str()),
            Some("refresh_token")
        );
        let mut g = st.lock().unwrap();
        g.current_token = "token-2".to_string();
        Json(serde_json::json!({
            "access_token": "token-2",
            "refresh_token": "refresh-2",
            "expires_in": 172800,
        }))
    }

    async fn precreate_h(
        AxState(st): AxState<MockState>,
        Query(_q): Query<HashMap<String, String>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        let path = form.get("path").cloned().unwrap_or_default();
        let blocks: Vec<String> =
            serde_json::from_str(form.get("block_list").map(|s| s.as_str()).unwrap_or("[]"))
                .unwrap_or_default();
        let mut g = st.lock().unwrap();
        let uploadid = format!("up-{}", g.uploads.len() + 1);
        g.uploads
            .insert(uploadid.clone(), (path.clone(), blocks.clone()));
        Json(serde_json::json!({
            "errno": 0,
            "uploadid": uploadid,
            "path": path,
            "block_list": (0..blocks.len()).collect::<Vec<_>>(),
            "return_type": 1,
        }))
    }

    async fn superfile_h(
        AxState(st): AxState<MockState>,
        Query(q): Query<HashMap<String, String>>,
        mut multipart: axum::extract::Multipart,
    ) -> Json<serde_json::Value> {
        let uploadid = q.get("uploadid").cloned().unwrap_or_default();
        let partseq: u64 = q.get("partseq").and_then(|s| s.parse().ok()).unwrap_or(0);
        let mut data: Vec<u8> = Vec::new();
        while let Some(field) = multipart.next_field().await.unwrap() {
            data = field.bytes().await.unwrap().to_vec();
        }
        {
            let mut g = st.lock().unwrap();
            if g.expire_once {
                g.expire_once = false;
                return Json(
                    serde_json::json!({ "errno": 111, "error_msg": "access_token expired" }),
                );
            }
            if g.fail_shards > 0 {
                g.fail_shards -= 1;
                return Json(
                    serde_json::json!({ "errno": -1, "error_msg": "simulated network failure" }),
                );
            }
        }
        let md5 = md5_hex(&data);
        st.lock()
            .unwrap()
            .parts
            .insert((uploadid.clone(), partseq), data);
        Json(
            serde_json::json!({ "errno": 0, "md5": md5, "uploadid": uploadid, "partseq": partseq }),
        )
    }

    async fn create_h(
        AxState(st): AxState<MockState>,
        Query(_q): Query<HashMap<String, String>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        let path = form.get("path").cloned().unwrap_or_default();
        let uploadid = form.get("uploadid").cloned().unwrap_or_default();
        let mut g = st.lock().unwrap();
        let mut concat: Vec<u8> = Vec::new();
        let mut seqs: Vec<u64> = g
            .parts
            .keys()
            .filter(|(u, _)| *u == uploadid)
            .map(|(_, s)| *s)
            .collect();
        seqs.sort_unstable();
        for s in seqs {
            concat.extend_from_slice(&g.parts[&(uploadid.clone(), s)]);
        }
        g.next_fsid += 1;
        let fsid = (1000 + g.next_fsid).to_string();
        g.fsids.insert(path.clone(), fsid.clone());
        g.files.insert(path.clone(), concat);
        Json(
            serde_json::json!({ "errno": 0, "fsid": fsid.parse::<u64>().unwrap_or(0), "path": path, "size": form.get("size").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) }),
        )
    }

    async fn list_h(
        AxState(st): AxState<MockState>,
        Query(q): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        let dir = q.get("dir").cloned().unwrap_or_default();
        let g = st.lock().unwrap();
        let list: Vec<serde_json::Value> = g
            .files
            .iter()
            .filter(|(p, _)| p.starts_with(&dir))
            .map(|(p, b)| serde_json::json!({ "path": p, "server_filename": p.rsplit('/').next().unwrap_or(p), "size": b.len(), "isdir": 0 }))
            .collect();
        Json(serde_json::json!({ "errno": 0, "list": list }))
    }

    async fn manage_h(
        AxState(st): AxState<MockState>,
        Query(q): Query<HashMap<String, String>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        assert_eq!(q.get("opera").map(|s| s.as_str()), Some("delete"));
        let paths: Vec<String> =
            serde_json::from_str(form.get("filelist").map(|s| s.as_str()).unwrap_or("[]"))
                .unwrap_or_default();
        let mut g = st.lock().unwrap();
        for p in &paths {
            g.files.remove(p);
            g.fsids.remove(p);
        }
        Json(serde_json::json!({ "errno": 0 }))
    }

    async fn filemetas_h(
        AxState(st): AxState<MockState>,
        Query(q): Query<HashMap<String, String>>,
        headers: axum::http::HeaderMap,
    ) -> Json<serde_json::Value> {
        let host = headers
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("127.0.0.1")
            .to_string();
        let fsids_raw = q.get("fsids").cloned().unwrap_or_default();
        let fsid: String = fsids_raw.trim_matches(|c| c == '[' || c == ']').to_string();
        let g = st.lock().unwrap();
        let path = g
            .fsids
            .iter()
            .find(|(_, f)| **f == fsid)
            .map(|(p, _)| p.clone());
        match path {
            Some(p) => {
                let dlink = format!("http://{host}/download/{fsid}?x=1");
                Json(serde_json::json!({
                    "errno": 0,
                    "info": [{ "fsid": fsid, "dlink": pct_encode(&dlink), "path": p, "size": g.files.get(&p).map(|b| b.len()).unwrap_or(0) }],
                }))
            }
            None => Json(serde_json::json!({ "errno": -9, "error_msg": "not found" })),
        }
    }

    async fn download_h(
        AxState(st): AxState<MockState>,
        axum::extract::Path(fsid): axum::extract::Path<String>,
    ) -> (HttpStatus, Vec<u8>) {
        let g = st.lock().unwrap();
        let path = g
            .fsids
            .iter()
            .find(|(_, f)| **f == fsid)
            .map(|(p, _)| p.clone());
        match path.and_then(|p| g.files.get(&p).cloned()) {
            Some(bytes) => (HttpStatus::OK, bytes),
            None => (HttpStatus::NOT_FOUND, Vec::new()),
        }
    }

    async fn uinfo_h(AxState(st): AxState<MockState>) -> Json<serde_json::Value> {
        let g = st.lock().unwrap();
        let used: usize = g.files.values().map(|b| b.len()).sum();
        Json(serde_json::json!({ "errno": 0, "total": 1099511627776i64, "used": used }))
    }

    async fn xpan_post_h(
        st: AxState<MockState>,
        q: Query<HashMap<String, String>>,
        form: Form<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        match q.get("method").map(|s| s.as_str()) {
            Some("precreate") => precreate_h(st, q, form).await,
            Some("create") => create_h(st, q, form).await,
            Some("manage") => manage_h(st, q, form).await,
            _ => Json(serde_json::json!({ "errno": -2, "error_msg": "unknown method" })),
        }
    }

    #[test]
    fn part_splitting_arithmetic() {
        // >4 GiB con partes de 512 MiB -> 11 partes
        assert_eq!(
            part_count_for(5 * 1024 * 1024 * 1024 + 123, 512 * 1024 * 1024),
            11
        );
        assert_eq!(part_count_for(512 * 1024 * 1024, 512 * 1024 * 1024), 1);
        assert_eq!(part_count_for(0, 512 * 1024 * 1024), 0);
    }

    #[tokio::test]
    async fn sync_roundtrip_with_failures_and_expired_token() {
        // Mock en puerto efímero.
        let mock = std::sync::Arc::new(StdMutex::new(MockInner {
            current_token: "token-1".to_string(),
            fail_shards: 2,
            expire_once: true,
            ..Default::default()
        }));
        let app = Router::new()
            .route("/oauth/tokeninfo", get(tokeninfo))
            .route("/oauth/gettoken", post(gettoken))
            .route("/rest/2.0/xpan/file", get(list_h))
            .route("/rest/2.0/xpan/file", post(xpan_post_h))
            .route("/rest/2.0/pcs/superfile2", post(superfile_h))
            .route("/rest/2.0/xpan/multimedia", get(filemetas_h))
            .route("/rest/2.0/xpan/nas", get(uinfo_h))
            .route("/download/{fsid}", get(download_h))
            .with_state(mock.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let base = format!("http://{addr}");

        // Directorios temporales del test.
        let root = std::env::temp_dir().join(format!("midrive-tb-test-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&root).await;
        let blobs = root.join("blobs");
        let tmp_up = root.join("tmp-uploads");
        tokio::fs::create_dir_all(&blobs).await.unwrap();
        tokio::fs::create_dir_all(&tmp_up).await.unwrap();

        let pool = db::init_pool(&root.join("metadata.db")).await.unwrap();
        let owner = uuid::Uuid::new_v4().to_string();
        db::create_user(
            &pool,
            &db::UserRecord {
                id: owner.clone(),
                username: "tester".into(),
                password_hash: "x".into(),
                created_at: now_rfc(),
                totp_enabled: false,
                totp_secret: None,
                totp_pending_secret: None,
            },
        )
        .await
        .unwrap();

        // Archivo de 3 MiB (patrón) con partes de 1 MiB.
        let plain: Vec<u8> = (0..3 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
        let sha = hex_encode(&Sha256::digest(&plain));
        let file_id = uuid::Uuid::new_v4().to_string();
        tokio::fs::write(blobs.join(&file_id), &plain)
            .await
            .unwrap();
        let rec = db::FileRecord {
            id: file_id.clone(),
            name: "secreto.bin".into(),
            is_dir: false,
            size: plain.len() as i64,
            mime: Some("application/octet-stream".into()),
            parent_id: None,
            owner: owner.clone(),
            storage_path: Some(file_id.clone()),
            sha256: Some(sha.clone()),
            created_at: now_rfc(),
            updated_at: now_rfc(),
            deleted_at: None,
            deleted_batch: None,
            integrity_status: None,
            integrity_checked_at: None,
            color_tag: None,
            note: None,
        };
        db::insert(&pool, &rec).await.unwrap();
        db::cloud_upsert_pending(&pool, &file_id, &owner, &now_rfc())
            .await
            .unwrap();

        // Secretos en archivo aparte.
        let secrets_path = root.join("terabox.secrets.toml");
        let secrets = Secrets {
            access_token: "token-1".into(),
            refresh_token: "refresh-1".into(),
            client_id: "testclient".into(),
            client_secret: "testsecret".into(),
            private_secret: "testprivate".into(),
            passphrase: "clave-maestra-test".into(),
            api_domain: String::new(),
            upload_domain: String::new(),
            ..Default::default()
        };
        save_secrets(&secrets_path, &secrets).unwrap();

        let cfg = crate::config::TeraboxConfig {
            enabled: true,
            mode: "mirror".into(),
            app_name: "MiDrive".into(),
            secrets_path: secrets_path.to_string_lossy().into_owned(),
            auth_base_url: base.clone(),
            part_size_bytes: 1024 * 1024,
            shard_size_bytes: 512 * 1024,
        };
        let tb = TeraBoxBackend::new(pool.clone(), blobs.clone(), tmp_up.clone(), &cfg)
            .await
            .expect("backend con secretos de prueba");
        tb.set_retry_base_ms(1);
        assert!(tb.key_ready());

        // Sincronizar (con 2 fallos de shard y 1 token caducado por el camino).
        tb.sync_file(&rec)
            .await
            .expect("sync_file con fallos simulados");

        // El token se renovó y persistió en el archivo de secretos (nunca aparece en logs).
        let saved = load_secrets(&secrets_path).expect("secretos guardados");
        assert_eq!(saved.access_token, "token-2");
        assert_eq!(saved.refresh_token, "refresh-2");

        // En la nube: 3 partes, nombres UUID opacos (sin el nombre real).
        let parts = db::cloud_parts(&pool, &file_id).await.unwrap();
        assert_eq!(parts.len(), 3);
        {
            let g = mock.lock().unwrap();
            assert_eq!(g.files.len(), 3);
            for p in g.files.keys() {
                assert!(p.contains(&file_id), "ruta remota opaca: {p}");
                assert!(!p.contains("secreto"), "el nombre real no debe viajar: {p}");
            }
        }

        // Descifrar y SHA idéntico.
        let out = root.join("descifrado.bin");
        tb.decrypt_to_file(&rec, &out).await.unwrap();
        let back = tokio::fs::read(&out).await.unwrap();
        assert_eq!(back, plain);

        // Rango (simula preview/streaming): trozo central.
        let stream = crate::storage_backend::StorageBackend::get_range(&*tb, &rec, 1_000_000, 100)
            .await
            .expect("get_range");
        use futures_util::StreamExt as _;
        let mut got: Vec<u8> = Vec::new();
        let mut s = stream;
        while let Some(chunk) = s.next().await {
            got.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(got.as_slice(), &plain[1_000_000..1_000_100]);

        // Restaurar tras borrar el blob local.
        tokio::fs::remove_file(blobs.join(&file_id)).await.unwrap();
        tb.restore_to_local(&rec).await.expect("restore_to_local");
        let restored = tokio::fs::read(blobs.join(&file_id)).await.unwrap();
        assert_eq!(restored, plain);

        let _ = tokio::fs::remove_dir_all(&root).await;
    }
}
