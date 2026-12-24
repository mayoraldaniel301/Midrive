//! Configuración leída de config.toml (junto al directorio de trabajo).
//! Orden de prioridad: variable MIDRIVE_DATA_DIR > config.toml > valores por defecto.

use serde::Deserialize;
use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
pub struct Config {
    pub data_dir: PathBuf,
    #[serde(default = "default_bind")]
    pub bind_addr: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// true = cualquiera puede registrarse en /api/register.
    /// Ponlo en false (y reinicia) una vez creada tu cuenta.
    #[serde(default = "default_true")]
    pub allow_registration: bool,
    /// Fuerza Secure en la cookie de sesión. En false se activa solo con HTTPS.
    #[serde(default)]
    pub cookie_secure: bool,
    /// URL pública HTTPS (tu *.ts.net vía Tailscale Serve), p. ej.
    /// "https://midrive.tailnet-xxxx.ts.net". Se expone en /api/config
    /// y la usarán los enlaces para compartir (Fase 6). None = solo local.
    #[serde(default)]
    pub public_url: Option<String>,
    /// Cuota por usuario en bytes (suma de sus archivos, incluida la papelera).
    /// None = sin límite. Ejemplo 100 GiB = 107374182400.
    #[serde(default)]
    pub quota_per_user_bytes: Option<i64>,
    /// Días que sobrevive un archivo en la papelera antes de borrarse solo.
    /// 0 = nunca se vacía sola.
    #[serde(default = "default_trash_days")]
    pub trash_retention_days: i64,
    /// Espacio libre mínimo que debe quedar en el disco de datos (bytes).
    /// Por debajo de eso se rechazan subidas (507). 0 = desactivado.
    #[serde(default = "default_min_free")]
    pub min_free_bytes: i64,
    /// Intervalo (horas) de la comprobación automática de integridad.
    /// 0 = desactivada (sigue disponible manual desde Ajustes).
    #[serde(default = "default_integrity_hours")]
    pub integrity_check_interval_hours: i64,
    /// Retención de logs en data_dir\logs: días y tamaño total máximo (bytes).
    #[serde(default = "default_log_days")]
    pub log_retention_days: i64,
    #[serde(default = "default_log_max")]
    pub log_max_total_bytes: i64,
    /// Tamaño máximo de la caché de miniaturas en data_dir\thumbs (bytes).
    /// Al superarlo se borran las más viejas. 0 = sin límite.
    #[serde(default = "default_thumb_cache")]
    pub thumb_cache_max_bytes: i64,
    /// Almacenamiento secundario TeraBox (opcional, desactivado por defecto).
    #[serde(default)]
    pub terabox: TeraboxConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TeraboxConfig {
    #[serde(default)]
    pub enabled: bool,
    /// "mirror" (copia en segundo plano) o "overflow" (mover al llenarse el SSD).
    #[serde(default = "default_tb_mode")]
    pub mode: String,
    /// Nombre de la app registrada en TeraBox (para la ruta remota fija).
    #[serde(default = "default_tb_app")]
    pub app_name: String,
    /// Archivo de secretos (tokens/claves), fuera del repo y de data_dir.
    #[serde(default = "default_tb_secrets")]
    pub secrets_path: String,
    /// Host OAuth (de ahí salen api_domain/upload_domain vía tokeninfo).
    #[serde(default = "default_tb_auth")]
    pub auth_base_url: String,
    /// Tamaño de cada parte remota (bytes); por debajo del límite gratis de 4 GB.
    #[serde(default = "default_tb_part")]
    pub part_size_bytes: i64,
    /// Tamaño de cada shard de superfile2 (>4 MB exige la API).
    #[serde(default = "default_tb_shard")]
    pub shard_size_bytes: i64,
}

fn default_tb_mode() -> String {
    "mirror".to_string()
}
fn default_tb_app() -> String {
    "MiDrive".to_string()
}
fn default_tb_secrets() -> String {
    "terabox.secrets.toml".to_string()
}
fn default_tb_auth() -> String {
    "https://openapi.terabox.com".to_string()
}
fn default_tb_part() -> i64 {
    512 * 1024 * 1024
}
fn default_tb_shard() -> i64 {
    8 * 1024 * 1024
}

impl Default for TeraboxConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: default_tb_mode(),
            app_name: default_tb_app(),
            secrets_path: default_tb_secrets(),
            auth_base_url: default_tb_auth(),
            part_size_bytes: default_tb_part(),
            shard_size_bytes: default_tb_shard(),
        }
    }
}

fn default_bind() -> String {
    "127.0.0.1".to_string()
}
fn default_port() -> u16 {
    18080
}
fn default_true() -> bool {
    true
}
fn default_trash_days() -> i64 {
    30
}
fn default_min_free() -> i64 {
    21_474_836_480 // 20 GiB
}
fn default_thumb_cache() -> i64 {
    536_870_912 // 512 MiB
}
fn default_integrity_hours() -> i64 {
    24
}
fn default_log_days() -> i64 {
    14
}
fn default_log_max() -> i64 {
    104_857_600 // 100 MiB
}

impl Default for Config {
    fn default() -> Self {
        // Por defecto D:\MiDrive\data; si no hay unidad D:, se usa ./data.
        let data_dir = if Path::new("D:\\").exists() {
            PathBuf::from(r"D:\MiDrive\data")
        } else {
            PathBuf::from("data")
        };
        Self {
            data_dir,
            bind_addr: default_bind(),
            port: default_port(),
            allow_registration: true,
            cookie_secure: false,
            public_url: None,
            quota_per_user_bytes: None,
            trash_retention_days: 30,
            min_free_bytes: default_min_free(),
            thumb_cache_max_bytes: default_thumb_cache(),
            integrity_check_interval_hours: default_integrity_hours(),
            log_retention_days: default_log_days(),
            log_max_total_bytes: default_log_max(),
            terabox: TeraboxConfig::default(),
        }
    }
}

impl Config {
    /// Ruta de la base de datos SQLite: <data_dir>\metadata.db (se copia junto a los datos).
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("metadata.db")
    }
    /// Carpeta de blobs: <data_dir>\blobs. Los archivos se guardan con nombre UUID.
    pub fn blobs_dir(&self) -> PathBuf {
        self.data_dir.join("blobs")
    }
}

pub fn load() -> anyhow::Result<Config> {
    let cfg_path = env::var("MIDRIVE_CONFIG").unwrap_or_else(|_| "config.toml".to_string());
    let mut cfg: Config = if Path::new(&cfg_path).exists() {
        let text = std::fs::read_to_string(&cfg_path)?;
        toml::from_str(&text)?
    } else {
        // eprintln (no tracing): load() puede correr antes de init del subscriber.
        eprintln!(
            "AVISO: no se encuentra {cfg_path}; se usan los valores por defecto (puerto 18080, \
             registro abierto: ejecútalo de nuevo con tu config.toml o con \
             scripts\\primer-arranque.ps1 para configurarlo)"
        );
        Config::default()
    };

    // public_url debe ser una URL HTTPS válida (la de Tailscale Serve);
    // si no lo es, se avisa y se ignora en vez de romper el arranque.
    if let Some(url) = cfg.public_url.clone() {
        let valid = url.starts_with("https://")
            && url[8..]
                .split(['/', ':'])
                .next()
                .is_some_and(|h| h.contains('.'));
        if !valid {
            tracing::warn!("public_url inválida; se ignora (se omite el valor configurado)");
            cfg.public_url = None;
        }
    }

    // Validar cuota/papelera: valores imposibles se ignoran con aviso.
    if let Some(q) = cfg.quota_per_user_bytes {
        if q <= 0 {
            tracing::warn!("quota_per_user_bytes debe ser positivo ({q}); se ignora (sin cuota)");
            cfg.quota_per_user_bytes = None;
        }
    }
    if cfg.trash_retention_days < 0 {
        tracing::warn!("trash_retention_days negativo; se usa 30");
        cfg.trash_retention_days = 30;
    }
    if cfg.min_free_bytes < 0 {
        tracing::warn!("min_free_bytes negativo; se desactiva (0)");
        cfg.min_free_bytes = 0;
    }
    if cfg.thumb_cache_max_bytes < 0 {
        tracing::warn!("thumb_cache_max_bytes negativo; se usa 0 (sin límite)");
        cfg.thumb_cache_max_bytes = 0;
    }
    if cfg.terabox.mode != "mirror" && cfg.terabox.mode != "overflow" {
        tracing::warn!(
            "terabox.mode inválido ({:?}); se usa mirror",
            cfg.terabox.mode
        );
        cfg.terabox.mode = "mirror".to_string();
    }
    if cfg.terabox.part_size_bytes <= 0 {
        cfg.terabox.part_size_bytes = default_tb_part();
    }
    if cfg.terabox.shard_size_bytes <= 0 {
        cfg.terabox.shard_size_bytes = default_tb_shard();
    }

    // La variable de entorno manda sobre el archivo (útil para pruebas).
    if let Ok(d) = env::var("MIDRIVE_DATA_DIR") {
        if !d.trim().is_empty() {
            cfg.data_dir = PathBuf::from(d);
        }
    }

    // Si la unidad configurada no existe (p. ej. config pide D: pero no hay D:),
    // se avisa y se cae a ./data para que `cargo run` nunca falle por esto.
    if cfg.data_dir.is_absolute() {
        if let Some(root) = cfg.data_dir.ancestors().last() {
            if !root.exists() {
                tracing::warn!(
                    "la unidad de {} no existe; usando .\\data como carpeta de datos",
                    cfg.data_dir.display()
                );
                cfg.data_dir = PathBuf::from("data");
            }
        }
    }

    // Hacer la ruta absoluta basándose en el directorio actual.
    if cfg.data_dir.is_relative() {
        cfg.data_dir = env::current_dir()?.join(&cfg.data_dir);
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::default_port;
    #[test]
    fn puerto_por_defecto_es_18080() {
        assert_eq!(default_port(), 18080);
    }
}
