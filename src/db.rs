//! Capa de datos SQLite (sqlx en tiempo de ejecución: no hace falta sqlx-cli
//! ni DATABASE_URL al compilar, solo `cargo run`).
//!
//! Fase 2: casi todo va filtrado por `owner` (id del usuario). Pedir un
//! archivo ajeno devuelve "no existe" (404), nunca 403, para no revelar
//! que el id existe en manos de otro usuario.

use crate::error::ApiResult;
use serde::Serialize;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    Row, SqlitePool,
};
use std::{path::Path, str::FromStr, time::Duration};

/// Fila tal cual está en la tabla `files`.
#[derive(Debug, Clone)]
pub struct FileRecord {
    pub id: String,
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
    pub mime: Option<String>,
    pub parent_id: Option<String>,
    /// Id del usuario dueño (Fase 2). Los archivos de la Fase 1 tienen
    /// owner = 'default' y quedan invisibles hasta reasignarlos a mano.
    pub owner: String,
    /// Nombre del blob en disco (UUID). Nunca viene del usuario: es la
    /// primera barrera contra path traversal.
    pub storage_path: Option<String>,
    pub sha256: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Papelera (Fase 6): cuándo se borró y con qué lote (al restaurar una
    /// carpeta solo reviven los borrados en su mismo lote).
    pub deleted_at: Option<String>,
    pub deleted_batch: Option<String>,
    /// Integridad (Parte 1): ok / missing / corrupt + última comprobación.
    pub integrity_status: Option<String>,
    pub integrity_checked_at: Option<String>,
    pub color_tag: Option<String>,
    pub note: Option<String>,
}

/// Lo que ve el cliente por la API (sin rutas internas del servidor).
#[derive(Debug, Serialize)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    pub parent_id: Option<String>,
    pub owner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloud_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity_checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl From<&FileRecord> for FileInfo {
    fn from(r: &FileRecord) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            is_dir: r.is_dir,
            size: r.size,
            mime: r.mime.clone(),
            parent_id: r.parent_id.clone(),
            owner: r.owner.clone(),
            sha256: r.sha256.clone(),
            created_at: r.created_at.clone(),
            updated_at: r.updated_at.clone(),
            deleted_at: r.deleted_at.clone(),
            favorite: false,
            cloud_state: None,
            integrity_status: r.integrity_status.clone(),
            integrity_checked_at: r.integrity_checked_at.clone(),
            color_tag: r.color_tag.clone(),
            note: r.note.clone(),
        }
    }
}

/// Usuario registrado. `password_hash` es el PHC de argon2id, jamás sale por la API.
#[derive(Debug, Clone)]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub created_at: String,
    pub totp_enabled: bool,
    pub totp_secret: Option<String>,
    pub totp_pending_secret: Option<String>,
}

/// Sesión validada: a qué usuario pertenece y cuándo caduca.
#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub user_id: String,
    pub username: String,
    pub expires_at: String,
}

fn row_to_record(row: &sqlx::sqlite::SqliteRow) -> FileRecord {
    FileRecord {
        id: row.get("id"),
        name: row.get("name"),
        is_dir: row.get::<i64, _>("is_dir") != 0,
        size: row.get("size"),
        mime: row.get("mime"),
        parent_id: row.get("parent_id"),
        owner: row.get("owner"),
        storage_path: row.get("storage_path"),
        sha256: row.get("sha256"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        deleted_at: row.get("deleted_at"),
        deleted_batch: row.get("deleted_batch"),
        integrity_status: row.get("integrity_status"),
        integrity_checked_at: row.get("integrity_checked_at"),
        color_tag: row.get("color_tag"),
        note: row.get("note"),
    }
}

const COLS: &str =
    "id, name, is_dir, size, mime, parent_id, owner, storage_path, sha256, created_at, updated_at, deleted_at, deleted_batch, integrity_status, integrity_checked_at, color_tag, note";
const FILE_COLS: &str =
    "f.id, f.name, f.is_dir, f.size, f.mime, f.parent_id, f.owner, f.storage_path, f.sha256, f.created_at, f.updated_at, f.deleted_at, f.deleted_batch, f.integrity_status, f.integrity_checked_at, f.color_tag, f.note";

/// SQL dinámico auditado (sqlx 0.9): las únicas interpolaciones son la
/// constante COLS de este archivo; todo dato de usuario va con binds `?`.
fn q(sql: String) -> sqlx::query::Query<'static, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    sqlx::query(sqlx::AssertSqlSafe(sql))
}

/// Abre (o crea) la base de datos y crea las tablas si no existen.
pub async fn init_pool(db_path: &Path) -> anyhow::Result<SqlitePool> {
    if let Some(parent) = db_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5));

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(opts)
        .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS files (
            id           TEXT PRIMARY KEY,
            name         TEXT NOT NULL,
            is_dir       INTEGER NOT NULL DEFAULT 0,
            size         INTEGER NOT NULL DEFAULT 0,
            mime         TEXT,
            parent_id    TEXT REFERENCES files(id) ON DELETE CASCADE,
            storage_path TEXT,
            sha256       TEXT,
            owner        TEXT NOT NULL DEFAULT 'default',
            created_at   TEXT NOT NULL,
            updated_at   TEXT NOT NULL,
            integrity_status TEXT,
            integrity_checked_at TEXT
        )",
    )
    .execute(&pool)
    .await?;
    let file_columns = sqlx::query("PRAGMA table_info(files)")
        .fetch_all(&pool)
        .await?;
    for (column, definition) in [("color_tag", "TEXT"), ("note", "TEXT")] {
        if !file_columns
            .iter()
            .any(|row| row.get::<String, _>("name") == column)
        {
            q(format!(
                "ALTER TABLE files ADD COLUMN {column} {definition}"
            ))
            .execute(&pool)
            .await?;
        }
    }
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_files_parent ON files(parent_id)")
        .execute(&pool)
        .await?;
    // Fase 2: usuarios (username_norm en minúsculas para login sin distinción
    // de mayúsculas) y sesiones (solo el SHA-256 del token, nunca el token).
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS users (
            id            TEXT PRIMARY KEY,
            username      TEXT NOT NULL,
            username_norm TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            created_at    TEXT NOT NULL,
            totp_enabled  INTEGER NOT NULL DEFAULT 0,
            totp_secret   TEXT,
            totp_pending_secret TEXT
        )",
    )
    .execute(&pool)
    .await?;
    let user_columns = sqlx::query("PRAGMA table_info(users)")
        .fetch_all(&pool)
        .await?;
    for (column, definition) in [
        ("is_admin", "INTEGER NOT NULL DEFAULT 0"),
        ("quota_bytes", "INTEGER"),
    ] {
        if !user_columns
            .iter()
            .any(|row| row.get::<String, _>("name") == column)
        {
            q(format!(
                "ALTER TABLE users ADD COLUMN {column} {definition}"
            ))
            .execute(&pool)
            .await?;
        }
    }
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS sessions (
            token_hash TEXT PRIMARY KEY,
            user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id)")
        .execute(&pool)
        .await?;
    // Fase 4: sesiones de subida por trozos (reanudables).
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS uploads (
            id          TEXT PRIMARY KEY,
            owner       TEXT NOT NULL,
            name        TEXT NOT NULL,
            parent_id   TEXT,
            size_total  INTEGER NOT NULL,
            mime        TEXT,
            chunk_size  INTEGER NOT NULL,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS upload_chunks (
            upload_id TEXT NOT NULL REFERENCES uploads(id) ON DELETE CASCADE,
            idx       INTEGER NOT NULL,
            PRIMARY KEY (upload_id, idx)
        )",
    )
    .execute(&pool)
    .await?;
    // Fase 6: enlaces para compartir. Solo el SHA-256 del token (nunca el
    // token) y, si hay contraseña, su hash argon2. unlock_* es la cookie
    // temporal tras desbloquear un enlace con contraseña.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS shares (
            id               TEXT PRIMARY KEY,
            file_id          TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            owner            TEXT NOT NULL,
            token_hash       TEXT NOT NULL UNIQUE,
            password_hash    TEXT,
            unlock_token_hash TEXT,
            expires_at       TEXT,
            last_used_at     TEXT,
            created_at       TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_shares_file ON shares(file_id)")
        .execute(&pool)
        .await?;
    // Fase 6 · Parte 2: favoritos y registro de actividad.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS favorites (
            owner      TEXT NOT NULL,
            file_id    TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            PRIMARY KEY (owner, file_id)
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS activity (
            id          TEXT PRIMARY KEY,
            owner       TEXT NOT NULL,
            actor       TEXT NOT NULL,
            action      TEXT NOT NULL,
            target_name TEXT NOT NULL,
            created_at  TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_activity_owner ON activity(owner, created_at)")
        .execute(&pool)
        .await?;
    // TeraBox (opcional): estado por archivo, partes remotas y cola persistente.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cloud_files (
            file_id       TEXT PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
            owner         TEXT NOT NULL,
            state         TEXT NOT NULL,
            salt_hex      TEXT NOT NULL DEFAULT '',
            enc_size      INTEGER NOT NULL DEFAULT 0,
            part_count    INTEGER NOT NULL DEFAULT 0,
            last_error    TEXT,
            last_checked_at TEXT,
            updated_at    TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cloud_parts (
            file_id     TEXT NOT NULL REFERENCES cloud_files(file_id) ON DELETE CASCADE,
            idx         INTEGER NOT NULL,
            remote_path TEXT NOT NULL,
            fsid        TEXT,
            enc_start   INTEGER NOT NULL,
            enc_len     INTEGER NOT NULL,
            plain_start INTEGER NOT NULL,
            plain_len   INTEGER NOT NULL,
            md5         TEXT NOT NULL,
            PRIMARY KEY (file_id, idx)
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cloud_queue (
            file_id      TEXT PRIMARY KEY,
            kind         TEXT NOT NULL,
            attempts     INTEGER NOT NULL DEFAULT 0,
            next_retry_at TEXT NOT NULL,
            last_error   TEXT,
            payload      TEXT,
            created_at   TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS albums (
            id TEXT PRIMARY KEY,
            owner TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            created_at TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS album_items (
            album_id TEXT NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
            file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            added_at TEXT NOT NULL,
            PRIMARY KEY (album_id, file_id)
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS album_shares (
            id TEXT PRIMARY KEY,
            album_id TEXT NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
            owner TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            password_hash TEXT,
            unlock_token_hash TEXT,
            expires_at TEXT,
            created_at TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS folder_shares (
            id TEXT PRIMARY KEY,
            folder_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            owner TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            password_hash TEXT,
            unlock_token_hash TEXT,
            expires_at TEXT,
            created_at TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS file_versions (
            id TEXT PRIMARY KEY,
            file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            owner TEXT NOT NULL,
            version_no INTEGER NOT NULL,
            storage_path TEXT NOT NULL,
            size INTEGER NOT NULL,
            sha256 TEXT NOT NULL,
            created_at TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_file_versions_file ON file_versions(file_id, version_no DESC)")
        .execute(&pool).await?;

    // Migración Fase 6 para BDs anteriores: columnas de papelera si faltan.
    let cols: Vec<String> = sqlx::query("PRAGMA table_info(files)")
        .fetch_all(&pool)
        .await?
        .iter()
        .map(|r| r.get::<String, _>("name"))
        .collect();
    if !cols.iter().any(|c| c == "deleted_at") {
        sqlx::query("ALTER TABLE files ADD COLUMN deleted_at TEXT")
            .execute(&pool)
            .await?;
    }
    if !cols.iter().any(|c| c == "deleted_batch") {
        sqlx::query("ALTER TABLE files ADD COLUMN deleted_batch TEXT")
            .execute(&pool)
            .await?;
    }
    // Parte 1: integridad y 2FA (BDs anteriores).
    if !cols.iter().any(|c| c == "integrity_status") {
        sqlx::query("ALTER TABLE files ADD COLUMN integrity_status TEXT")
            .execute(&pool)
            .await?;
    }
    if !cols.iter().any(|c| c == "integrity_checked_at") {
        sqlx::query("ALTER TABLE files ADD COLUMN integrity_checked_at TEXT")
            .execute(&pool)
            .await?;
    }
    let user_cols: Vec<String> = sqlx::query("PRAGMA table_info(users)")
        .fetch_all(&pool)
        .await?
        .iter()
        .map(|r| r.get::<String, _>("name"))
        .collect();
    for (col, ddl) in [
        (
            "totp_enabled",
            "ALTER TABLE users ADD COLUMN totp_enabled INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "totp_secret",
            "ALTER TABLE users ADD COLUMN totp_secret TEXT",
        ),
        (
            "totp_pending_secret",
            "ALTER TABLE users ADD COLUMN totp_pending_secret TEXT",
        ),
    ] {
        if !user_cols.iter().any(|c| c == col) {
            sqlx::query(ddl).execute(&pool).await?;
        }
    }
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS recovery_codes (
            user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            code_hash  TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (user_id, code_hash)
        )",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS twofa_challenges (
            token_hash TEXT PRIMARY KEY,
            user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            expires_at TEXT NOT NULL,
            attempts   INTEGER NOT NULL DEFAULT 0
        )",
    )
    .execute(&pool)
    .await?;

    Ok(pool)
}

// ---- Archivos (siempre con owner) ------------------------------------------}

/// Busca un archivo/carpeta SOLO si es del usuario. Si es de otro, None (404).
pub async fn get_owned(pool: &SqlitePool, id: &str, owner: &str) -> ApiResult<Option<FileRecord>> {
    let row = q(format!(
        "SELECT {COLS} FROM files WHERE id = ?1 AND owner = ?2 AND deleted_at IS NULL"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| row_to_record(&r)))
}

/// Lista los hijos del usuario en una carpeta (parent_id None = raíz),
/// carpetas primero.
pub async fn list(
    pool: &SqlitePool,
    parent_id: Option<&str>,
    owner: &str,
) -> ApiResult<Vec<FileRecord>> {
    let rows = match parent_id {
        None => {
            q(format!(
                "SELECT {COLS} FROM files WHERE parent_id IS NULL AND owner = ?1 AND deleted_at IS NULL \
                 ORDER BY is_dir DESC, lower(name) ASC"
            ))
            .bind(owner)
            .fetch_all(pool)
            .await?
        }
        Some(pid) => {
            q(format!(
                "SELECT {COLS} FROM files WHERE parent_id = ?1 AND owner = ?2 AND deleted_at IS NULL \
                 ORDER BY is_dir DESC, lower(name) ASC"
            ))
            .bind(pid)
            .bind(owner)
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows.iter().map(row_to_record).collect())
}

pub async fn list_media(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL
         AND is_dir = 0 AND (mime LIKE 'image/%' OR mime LIKE 'video/%')
         ORDER BY updated_at DESC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct AlbumRecord {
    pub id: String,
    pub owner: String,
    pub name: String,
    pub created_at: String,
    pub count: i64,
    pub bytes: i64,
}

pub async fn list_albums(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<AlbumRecord>> {
    let rows = sqlx::query(
        "SELECT a.id, a.owner, a.name, a.created_at, COUNT(f.id) AS count,
                COALESCE(SUM(f.size), 0) AS bytes
         FROM albums a LEFT JOIN album_items ai ON ai.album_id = a.id
         LEFT JOIN files f ON f.id = ai.file_id AND f.deleted_at IS NULL
         WHERE a.owner = ?1 GROUP BY a.id ORDER BY a.created_at DESC",
    )
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| AlbumRecord {
            id: r.get("id"),
            owner: r.get("owner"),
            name: r.get("name"),
            created_at: r.get("created_at"),
            count: r.get("count"),
            bytes: r.get("bytes"),
        })
        .collect())
}

pub async fn album_owned(pool: &SqlitePool, id: &str, owner: &str) -> ApiResult<bool> {
    Ok(
        sqlx::query("SELECT 1 FROM albums WHERE id = ?1 AND owner = ?2")
            .bind(id)
            .bind(owner)
            .fetch_optional(pool)
            .await?
            .is_some(),
    )
}

pub async fn create_album(
    pool: &SqlitePool,
    id: &str,
    owner: &str,
    name: &str,
    now: &str,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO albums (id, owner, name, created_at) VALUES (?1, ?2, ?3, ?4)")
        .bind(id)
        .bind(owner)
        .bind(name)
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_album(pool: &SqlitePool, id: &str, owner: &str) -> ApiResult<bool> {
    Ok(
        sqlx::query("DELETE FROM albums WHERE id = ?1 AND owner = ?2")
            .bind(id)
            .bind(owner)
            .execute(pool)
            .await?
            .rows_affected()
            > 0,
    )
}

pub async fn album_items(pool: &SqlitePool, id: &str, owner: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {FILE_COLS} FROM files f JOIN album_items ai ON ai.file_id = f.id
         JOIN albums a ON a.id = ai.album_id
         WHERE a.id = ?1 AND a.owner = ?2 AND f.deleted_at IS NULL
         ORDER BY f.updated_at DESC"
    ))
    .bind(id)
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

pub async fn album_items_public(pool: &SqlitePool, id: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {FILE_COLS} FROM files f JOIN album_items ai ON ai.file_id = f.id
         WHERE ai.album_id = ?1 AND f.deleted_at IS NULL ORDER BY f.updated_at DESC"
    ))
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

pub async fn add_album_items(
    pool: &SqlitePool,
    album: &str,
    owner: &str,
    file_ids: &[String],
    now: &str,
) -> ApiResult<u64> {
    if !album_owned(pool, album, owner).await? {
        return Ok(0);
    }
    let mut added = 0;
    for file_id in file_ids {
        added += sqlx::query(
            "INSERT OR IGNORE INTO album_items (album_id, file_id, added_at)
             SELECT ?1, id, ?3 FROM files WHERE id = ?2 AND owner = ?4
             AND deleted_at IS NULL AND is_dir = 0
             AND (mime LIKE 'image/%' OR mime LIKE 'video/%')",
        )
        .bind(album)
        .bind(file_id)
        .bind(now)
        .bind(owner)
        .execute(pool)
        .await?
        .rows_affected();
    }
    Ok(added)
}

pub async fn remove_album_item(
    pool: &SqlitePool,
    album: &str,
    owner: &str,
    file_id: &str,
) -> ApiResult<bool> {
    Ok(sqlx::query(
        "DELETE FROM album_items WHERE album_id = ?1 AND file_id = ?2
         AND album_id IN (SELECT id FROM albums WHERE id = ?1 AND owner = ?3)",
    )
    .bind(album)
    .bind(file_id)
    .bind(owner)
    .execute(pool)
    .await?
    .rows_affected()
        > 0)
}

pub async fn revoke_album_share(pool: &SqlitePool, share_id: &str, owner: &str) -> ApiResult<bool> {
    Ok(
        sqlx::query("DELETE FROM album_shares WHERE id = ?1 AND owner = ?2")
            .bind(share_id)
            .bind(owner)
            .execute(pool)
            .await?
            .rows_affected()
            > 0,
    )
}

pub async fn insert(pool: &SqlitePool, r: &FileRecord) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO files (id, name, is_dir, size, mime, parent_id, storage_path, sha256, \
         owner, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )
    .bind(&r.id)
    .bind(&r.name)
    .bind(i64::from(r.is_dir))
    .bind(r.size)
    .bind(&r.mime)
    .bind(&r.parent_id)
    .bind(&r.storage_path)
    .bind(&r.sha256)
    .bind(&r.owner)
    .bind(&r.created_at)
    .bind(&r.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_name(pool: &SqlitePool, id: &str, name: &str, now: &str) -> ApiResult<()> {
    sqlx::query("UPDATE files SET name = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(name)
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_parent(
    pool: &SqlitePool,
    id: &str,
    parent_id: Option<&str>,
    now: &str,
) -> ApiResult<()> {
    sqlx::query("UPDATE files SET parent_id = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(parent_id)
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Todo el subárbol (una carpeta y sus descendientes) vía CTE recursiva.
/// El llamador ya comprobó que la raíz es del usuario; los descendientes
/// solo pueden ser suyos (nadie puede crear dentro de carpetas ajenas).
pub async fn subtree(pool: &SqlitePool, root_id: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "WITH RECURSIVE sub(id) AS (
             SELECT id FROM files WHERE id = ?1
             UNION ALL
             SELECT f.id FROM files f JOIN sub ON f.parent_id = sub.id
         )
         SELECT {COLS} FROM files WHERE id IN (SELECT id FROM sub)"
    ))
    .bind(root_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

/// Borra varias filas en una sola transacción.
pub async fn delete_many(pool: &SqlitePool, ids: &[String]) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    for id in ids {
        sqlx::query("DELETE FROM files WHERE id = ?1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

// ---- Búsqueda y carpetas (Fase 3) -------------------------------------------

/// Busca por nombre (sin distinguir mayúsculas) entre TODO lo del usuario.
/// El término va escapado para LIKE: '%' y '_' buscan literalmente.
#[allow(dead_code)]
pub async fn search(pool: &SqlitePool, owner: &str, raw_q: &str) -> ApiResult<Vec<FileRecord>> {
    let escaped = raw_q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = format!("%{}%", escaped.to_lowercase());
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL AND lower(name) LIKE ?2 ESCAPE '\\' \
         ORDER BY is_dir DESC, lower(name) ASC LIMIT 200"
    ))
    .bind(owner)
    .bind(pattern)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

#[allow(clippy::too_many_arguments)]
pub async fn search_advanced(
    pool: &SqlitePool,
    owner: &str,
    name: Option<&str>,
    mime: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    min_size: Option<i64>,
    max_size: Option<i64>,
) -> ApiResult<Vec<FileRecord>> {
    let mut sql = format!("SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL");
    let mut values: Vec<String> = vec![owner.to_string()];
    if let Some(value) = name.filter(|v| !v.trim().is_empty()) {
        sql.push_str(&format!(
            " AND lower(name) LIKE ?{} ESCAPE '\\'",
            values.len() + 1
        ));
        values.push(format!(
            "%{}%",
            value.to_lowercase().replace('%', "\\%").replace('_', "\\_")
        ));
    }
    if let Some(value) = mime.filter(|v| !v.trim().is_empty()) {
        sql.push_str(&format!(
            " AND lower(COALESCE(mime, '')) LIKE ?{}",
            values.len() + 1
        ));
        values.push(format!("%{}%", value.to_lowercase()));
    }
    if let Some(value) = from {
        sql.push_str(&format!(" AND updated_at >= ?{}", values.len() + 1));
        values.push(value.to_string());
    }
    if let Some(value) = to {
        sql.push_str(&format!(" AND updated_at <= ?{}", values.len() + 1));
        values.push(value.to_string());
    }
    if let Some(value) = min_size {
        sql.push_str(&format!(" AND size >= ?{}", values.len() + 1));
        values.push(value.to_string());
    }
    if let Some(value) = max_size {
        sql.push_str(&format!(" AND size <= ?{}", values.len() + 1));
        values.push(value.to_string());
    }
    sql.push_str(" ORDER BY is_dir DESC, lower(name) ASC LIMIT 200");
    let mut query = q(sql);
    for value in values {
        query = query.bind(value);
    }
    let rows = query.fetch_all(pool).await?;
    Ok(rows.iter().map(row_to_record).collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct UserAdminRecord {
    pub id: String,
    pub username: String,
    pub created_at: String,
    pub is_admin: bool,
    pub quota_bytes: Option<i64>,
    pub used_bytes: i64,
}

pub async fn update_file_metadata(
    pool: &SqlitePool,
    id: &str,
    owner: &str,
    color_tag: Option<&str>,
    note: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "UPDATE files SET color_tag = ?1, note = ?2, updated_at = ?3 WHERE id = ?4 AND owner = ?5",
    )
    .bind(color_tag)
    .bind(note)
    .bind(crate::timeutil::now_rfc3339())
    .bind(id)
    .bind(owner)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn user_is_admin(pool: &SqlitePool, id: &str) -> ApiResult<bool> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT COALESCE(is_admin, 0) FROM users WHERE id = ?1")
            .bind(id)
            .fetch_optional(pool)
            .await?
            .unwrap_or(0)
            != 0,
    )
}

pub async fn admin_users(pool: &SqlitePool) -> ApiResult<Vec<UserAdminRecord>> {
    let rows = sqlx::query("SELECT id, username, created_at, is_admin, quota_bytes FROM users ORDER BY lower(username)")
        .fetch_all(pool).await?;
    let mut result = Vec::new();
    for row in rows {
        let id: String = row.get("id");
        let (live, trash) = usage_sums(pool, &id).await?;
        let versions = version_bytes(pool, &id).await?;
        result.push(UserAdminRecord {
            id,
            username: row.get("username"),
            created_at: row.get("created_at"),
            is_admin: row.get::<i64, _>("is_admin") != 0,
            quota_bytes: row.get("quota_bytes"),
            used_bytes: live + trash + versions,
        });
    }
    Ok(result)
}

pub async fn set_user_quota(pool: &SqlitePool, id: &str, quota: Option<i64>) -> ApiResult<bool> {
    Ok(
        sqlx::query("UPDATE users SET quota_bytes = ?1 WHERE id = ?2")
            .bind(quota)
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected()
            > 0,
    )
}

/// Todos los archivos vivos con blob del usuario (prueba de restauración).
pub async fn user_live_files(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL AND is_dir = 0 AND storage_path IS NOT NULL ORDER BY name ASC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

/// Todas las carpetas del usuario (para el selector "mover a…").
pub async fn list_all_folders(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE is_dir = 1 AND owner = ?1 AND deleted_at IS NULL ORDER BY lower(name) ASC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

// ---- Subidas por trozos (Fase 4) --------------------------------------------

/// Sesión de subida en curso. El contenido va a un temporal en disco
/// (tmp-uploads/<id>.part) y los trozos recibidos se anotan en upload_chunks,
/// así un corte (o un reinicio del servidor) no pierde lo ya subido.
#[derive(Debug, Clone)]
pub struct UploadRecord {
    pub id: String,
    pub owner: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub size_total: i64,
    pub mime: Option<String>,
    pub chunk_size: i64,
    pub created_at: String,
    pub updated_at: String,
}

pub async fn create_upload(pool: &SqlitePool, u: &UploadRecord) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO uploads (id, owner, name, parent_id, size_total, mime, chunk_size, \
         created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(&u.id)
    .bind(&u.owner)
    .bind(&u.name)
    .bind(&u.parent_id)
    .bind(u.size_total)
    .bind(&u.mime)
    .bind(u.chunk_size)
    .bind(&u.created_at)
    .bind(&u.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Solo si es del usuario (404 para sesiones ajenas, igual que los archivos).
pub async fn get_upload(
    pool: &SqlitePool,
    id: &str,
    owner: &str,
) -> ApiResult<Option<UploadRecord>> {
    let row = sqlx::query(
        "SELECT id, owner, name, parent_id, size_total, mime, chunk_size, created_at, updated_at \
         FROM uploads WHERE id = ?1 AND owner = ?2",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| UploadRecord {
        id: r.get("id"),
        owner: r.get("owner"),
        name: r.get("name"),
        parent_id: r.get("parent_id"),
        size_total: r.get("size_total"),
        mime: r.get("mime"),
        chunk_size: r.get("chunk_size"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }))
}

/// Marca un trozo como recibido (idempotente: re-subir el mismo trozo vale).
pub async fn add_chunk(pool: &SqlitePool, upload_id: &str, idx: i64) -> ApiResult<()> {
    sqlx::query("INSERT OR IGNORE INTO upload_chunks (upload_id, idx) VALUES (?1, ?2)")
        .bind(upload_id)
        .bind(idx)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn received_chunks(pool: &SqlitePool, upload_id: &str) -> ApiResult<Vec<i64>> {
    let rows = sqlx::query("SELECT idx FROM upload_chunks WHERE upload_id = ?1 ORDER BY idx ASC")
        .bind(upload_id)
        .fetch_all(pool)
        .await?;
    Ok(rows.iter().map(|r| r.get::<i64, _>("idx")).collect())
}

pub async fn delete_upload(pool: &SqlitePool, id: &str) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM upload_chunks WHERE upload_id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM uploads WHERE id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Borra sesiones anteriores a `cutoff` (RFC3339) y devuelve sus ids
/// para que el arranque elimine también los temporales de disco.
pub async fn cleanup_old_uploads(
    pool: &SqlitePool,
    cutoff_rfc3339: &str,
) -> ApiResult<Vec<String>> {
    let ids: Vec<String> = sqlx::query("SELECT id FROM uploads WHERE created_at < ?1")
        .bind(cutoff_rfc3339)
        .fetch_all(pool)
        .await?
        .iter()
        .map(|r| r.get("id"))
        .collect();
    for id in &ids {
        delete_upload(pool, id).await?;
    }
    Ok(ids)
}

// ---- Papelera y cuota (Fase 6) ----------------------------------------------

/// Como get_owned pero incluye lo borrado (para papelera/restaurar/purgar).
pub async fn get_owned_any(
    pool: &SqlitePool,
    id: &str,
    owner: &str,
) -> ApiResult<Option<FileRecord>> {
    let row = q(format!(
        "SELECT {COLS} FROM files WHERE id = ?1 AND owner = ?2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| row_to_record(&r)))
}

/// Archivo vivo sin filtro de dueño (para enlaces públicos: el token ya
/// identifica el archivo; el id jamás viene del cliente).
pub async fn get_live_any(pool: &SqlitePool, id: &str) -> ApiResult<Option<FileRecord>> {
    let row = q(format!(
        "SELECT {COLS} FROM files WHERE id = ?1 AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| row_to_record(&r)))
}

/// Raíces de la papelera: borrados cuyo padre no está borrado.
pub async fn list_trash(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NOT NULL \
         AND (parent_id IS NULL OR parent_id NOT IN \
              (SELECT id FROM files WHERE deleted_at IS NOT NULL)) \
         ORDER BY deleted_at DESC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

/// Mueve a la papelera marcando solo lo que aún no estaba borrado (un hijo
/// borrado antes a su aire conserva su lote y no revive con la carpeta).
pub async fn soft_trash(
    pool: &SqlitePool,
    ids: &[String],
    batch: &str,
    now: &str,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    for id in ids {
        sqlx::query(
            "UPDATE files SET deleted_at = ?1, deleted_batch = ?2 \
             WHERE id = ?3 AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(batch)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn restore_batch(pool: &SqlitePool, batch: &str, owner: &str) -> ApiResult<()> {
    sqlx::query(
        "UPDATE files SET deleted_at = NULL, deleted_batch = NULL \
         WHERE deleted_batch = ?1 AND owner = ?2",
    )
    .bind(batch)
    .bind(owner)
    .execute(pool)
    .await?;
    Ok(())
}

/// Borrados anteriores al corte (para la purga automática de la papelera).
pub async fn expired_deleted(
    pool: &SqlitePool,
    owner: Option<&str>,
    cutoff_rfc3339: &str,
) -> ApiResult<Vec<FileRecord>> {
    let rows = match owner {
        Some(o) => {
            q(format!(
                "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NOT NULL AND deleted_at < ?2"
            ))
            .bind(o)
            .bind(cutoff_rfc3339)
            .fetch_all(pool)
            .await?
        }
        None => {
            q(format!(
                "SELECT {COLS} FROM files WHERE deleted_at IS NOT NULL AND deleted_at < ?1"
            ))
            .bind(cutoff_rfc3339)
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows.iter().map(row_to_record).collect())
}

/// (bytes vivos, bytes en papelera) del usuario; la papelera ocupa disco
/// y por tanto cuenta para la cuota.
pub async fn usage_sums(pool: &SqlitePool, owner: &str) -> ApiResult<(i64, i64)> {
    let row = sqlx::query(
        "SELECT COALESCE(SUM(CASE WHEN deleted_at IS NULL THEN size ELSE 0 END), 0) AS live, \
                COALESCE(SUM(CASE WHEN deleted_at IS NOT NULL THEN size ELSE 0 END), 0) AS trash \
         FROM files WHERE owner = ?1 AND is_dir = 0",
    )
    .bind(owner)
    .fetch_one(pool)
    .await?;
    Ok((row.get::<i64, _>("live"), row.get::<i64, _>("trash")))
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionRecord {
    pub id: String,
    pub file_id: String,
    pub owner: String,
    pub version_no: i64,
    pub storage_path: String,
    pub size: i64,
    pub sha256: String,
    pub created_at: String,
}

fn row_to_version(row: &sqlx::sqlite::SqliteRow) -> VersionRecord {
    VersionRecord {
        id: row.get("id"),
        file_id: row.get("file_id"),
        owner: row.get("owner"),
        version_no: row.get("version_no"),
        storage_path: row.get("storage_path"),
        size: row.get("size"),
        sha256: row.get("sha256"),
        created_at: row.get("created_at"),
    }
}

pub async fn version_bytes(pool: &SqlitePool, owner: &str) -> ApiResult<i64> {
    Ok(
        sqlx::query_scalar("SELECT COALESCE(SUM(size), 0) FROM file_versions WHERE owner = ?1")
            .bind(owner)
            .fetch_one(pool)
            .await?,
    )
}

pub async fn next_version_no(pool: &SqlitePool, file_id: &str) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(MAX(version_no), 0) + 1 FROM file_versions WHERE file_id = ?1",
    )
    .bind(file_id)
    .fetch_one(pool)
    .await?)
}

pub async fn insert_version(pool: &SqlitePool, version: &VersionRecord) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO file_versions (id, file_id, owner, version_no, storage_path, size, sha256, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&version.id)
    .bind(&version.file_id)
    .bind(&version.owner)
    .bind(version.version_no)
    .bind(&version.storage_path)
    .bind(version.size)
    .bind(&version.sha256)
    .bind(&version.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_versions(
    pool: &SqlitePool,
    file_id: &str,
    owner: &str,
) -> ApiResult<Vec<VersionRecord>> {
    let rows = sqlx::query(
        "SELECT id, file_id, owner, version_no, storage_path, size, sha256, created_at
         FROM file_versions WHERE file_id = ?1 AND owner = ?2 ORDER BY version_no DESC",
    )
    .bind(file_id)
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_version).collect())
}

pub async fn get_version(
    pool: &SqlitePool,
    id: &str,
    file_id: &str,
    owner: &str,
) -> ApiResult<Option<VersionRecord>> {
    Ok(sqlx::query(
        "SELECT id, file_id, owner, version_no, storage_path, size, sha256, created_at
         FROM file_versions WHERE id = ?1 AND file_id = ?2 AND owner = ?3",
    )
    .bind(id)
    .bind(file_id)
    .bind(owner)
    .fetch_optional(pool)
    .await?
    .as_ref()
    .map(row_to_version))
}

pub async fn delete_version(pool: &SqlitePool, id: &str, owner: &str) -> ApiResult<bool> {
    Ok(
        sqlx::query("DELETE FROM file_versions WHERE id = ?1 AND owner = ?2")
            .bind(id)
            .bind(owner)
            .execute(pool)
            .await?
            .rows_affected()
            > 0,
    )
}

pub async fn update_content(
    pool: &SqlitePool,
    id: &str,
    size: i64,
    sha256: &str,
    now: &str,
) -> ApiResult<()> {
    sqlx::query("UPDATE files SET size = ?1, sha256 = ?2, updated_at = ?3 WHERE id = ?4")
        .bind(size)
        .bind(sha256)
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---- Enlaces para compartir (Fase 6) ------------------------------------------

#[derive(Debug, Clone)]
pub struct ShareRecord {
    pub id: String,
    pub file_id: String,
    pub owner: String,
    pub token_hash: String,
    pub password_hash: Option<String>,
    pub unlock_token_hash: Option<String>,
    pub expires_at: Option<String>,
    pub last_used_at: Option<String>,
    pub created_at: String,
}

fn share_row(row: &sqlx::sqlite::SqliteRow) -> ShareRecord {
    ShareRecord {
        id: row.get("id"),
        file_id: row.get("file_id"),
        owner: row.get("owner"),
        token_hash: row.get("token_hash"),
        password_hash: row.get("password_hash"),
        unlock_token_hash: row.get("unlock_token_hash"),
        expires_at: row.get("expires_at"),
        last_used_at: row.get("last_used_at"),
        created_at: row.get("created_at"),
    }
}
const SHARE_COLS: &str =
    "id, file_id, owner, token_hash, password_hash, unlock_token_hash, expires_at, last_used_at, created_at";

pub async fn create_share(pool: &SqlitePool, s: &ShareRecord) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO shares (id, file_id, owner, token_hash, password_hash, expires_at, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(&s.id)
    .bind(&s.file_id)
    .bind(&s.owner)
    .bind(&s.token_hash)
    .bind(&s.password_hash)
    .bind(&s.expires_at)
    .bind(&s.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn share_by_token_hash(
    pool: &SqlitePool,
    token_hash: &str,
) -> ApiResult<Option<ShareRecord>> {
    let row = q(format!(
        "SELECT {SHARE_COLS} FROM shares WHERE token_hash = ?1"
    ))
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| share_row(&r)))
}

pub async fn list_shares(
    pool: &SqlitePool,
    file_id: &str,
    owner: &str,
) -> ApiResult<Vec<ShareRecord>> {
    let rows = q(format!(
        "SELECT {SHARE_COLS} FROM shares WHERE file_id = ?1 AND owner = ?2 ORDER BY created_at DESC"
    ))
    .bind(file_id)
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(share_row).collect())
}

/// Revoca un enlace del usuario. Devuelve false si no era suyo/no existía.
pub async fn delete_share(pool: &SqlitePool, id: &str, owner: &str) -> ApiResult<bool> {
    let r = sqlx::query("DELETE FROM shares WHERE id = ?1 AND owner = ?2")
        .bind(id)
        .bind(owner)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn share_by_id_owner(
    pool: &SqlitePool,
    id: &str,
    owner: &str,
) -> ApiResult<Option<ShareRecord>> {
    let row = q(format!(
        "SELECT {SHARE_COLS} FROM shares WHERE id = ?1 AND owner = ?2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| share_row(&r)))
}

pub async fn set_share_unlock(pool: &SqlitePool, share_id: &str, hash: &str) -> ApiResult<()> {
    sqlx::query("UPDATE shares SET unlock_token_hash = ?1 WHERE id = ?2")
        .bind(hash)
        .bind(share_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn touch_share(pool: &SqlitePool, share_id: &str, now: &str) -> ApiResult<()> {
    sqlx::query("UPDATE shares SET last_used_at = ?1 WHERE id = ?2")
        .bind(now)
        .bind(share_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---- Favoritos, recientes, duplicados, actividad (Fase 6 · Parte 2) ---------

pub async fn set_favorite(
    pool: &SqlitePool,
    owner: &str,
    file_id: &str,
    on: bool,
    now: &str,
) -> ApiResult<()> {
    if on {
        sqlx::query(
            "INSERT OR IGNORE INTO favorites (owner, file_id, created_at) VALUES (?1, ?2, ?3)",
        )
        .bind(owner)
        .bind(file_id)
        .bind(now)
        .execute(pool)
        .await?;
    } else {
        sqlx::query("DELETE FROM favorites WHERE owner = ?1 AND file_id = ?2")
            .bind(owner)
            .bind(file_id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

pub async fn is_favorite(pool: &SqlitePool, owner: &str, file_id: &str) -> ApiResult<bool> {
    let row = sqlx::query("SELECT COUNT(*) AS c FROM favorites WHERE owner = ?1 AND file_id = ?2")
        .bind(owner)
        .bind(file_id)
        .fetch_one(pool)
        .await?;
    Ok(row.get::<i64, _>("c") > 0)
}

/// Favoritos vivos del usuario, los más recientes primero.
pub async fn list_favorites(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<FileRecord>> {
    // Columnas cualificadas con f.: favorites también tiene owner/created_at.
    let cols_f = COLS
        .split(',')
        .map(|c| format!("f.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    let rows = q(format!(
        "SELECT {cols_f} FROM files f JOIN favorites fv ON fv.file_id = f.id \
         WHERE f.owner = ?1 AND f.deleted_at IS NULL ORDER BY fv.created_at DESC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

/// Archivos recientes (vivos) por última modificación.
pub async fn list_recents(
    pool: &SqlitePool,
    owner: &str,
    limit: i64,
) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL AND is_dir = 0 \
         ORDER BY updated_at DESC LIMIT ?2"
    ))
    .bind(owner)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

/// Grupos de duplicados por SHA-256: (sha, tamaño, archivos).
pub async fn list_duplicates(
    pool: &SqlitePool,
    owner: &str,
) -> ApiResult<Vec<(String, i64, Vec<FileRecord>)>> {
    let groups = sqlx::query(
        "SELECT sha256, size, COUNT(*) AS c FROM files \
         WHERE owner = ?1 AND deleted_at IS NULL AND is_dir = 0 AND sha256 IS NOT NULL \
         GROUP BY sha256, size HAVING c > 1 ORDER BY size DESC",
    )
    .bind(owner)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for g in &groups {
        let sha: String = g.get("sha256");
        let size: i64 = g.get("size");
        let rows = q(format!(
            "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL AND sha256 = ?2 ORDER BY name ASC"
        ))
        .bind(owner)
        .bind(&sha)
        .fetch_all(pool)
        .await?;
        out.push((sha, size, rows.iter().map(row_to_record).collect()));
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct ActivityRecord {
    pub actor: String,
    pub action: String,
    pub target_name: String,
    pub created_at: String,
}

/// Registra actividad y recorta el historial del usuario a 1000 filas.
pub async fn add_activity(
    pool: &SqlitePool,
    owner: &str,
    actor: &str,
    action: &str,
    target_name: &str,
    now: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO activity (id, owner, actor, action, target_name, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(owner)
    .bind(actor)
    .bind(action)
    .bind(target_name)
    .bind(now)
    .execute(pool)
    .await?;
    sqlx::query(
        "DELETE FROM activity WHERE owner = ?1 AND id NOT IN \
         (SELECT id FROM activity WHERE owner = ?1 ORDER BY created_at DESC LIMIT 1000)",
    )
    .bind(owner)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_activity(
    pool: &SqlitePool,
    owner: &str,
    limit: i64,
) -> ApiResult<Vec<ActivityRecord>> {
    let rows = sqlx::query(
        "SELECT id, actor, action, target_name, created_at FROM activity \
         WHERE owner = ?1 ORDER BY created_at DESC LIMIT ?2",
    )
    .bind(owner)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| ActivityRecord {
            actor: r.get("actor"),
            action: r.get("action"),
            target_name: r.get("target_name"),
            created_at: r.get("created_at"),
        })
        .collect())
}

pub async fn user_by_id(pool: &SqlitePool, id: &str) -> ApiResult<Option<UserRecord>> {
    let row = sqlx::query(
        "SELECT id, username, password_hash, created_at, totp_enabled, totp_secret, totp_pending_secret FROM users WHERE id = ?1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| UserRecord {
        id: r.get("id"),
        username: r.get("username"),
        password_hash: r.get("password_hash"),
        created_at: r.get("created_at"),
        totp_enabled: r.get::<i64, _>("totp_enabled") != 0,
        totp_secret: r.get("totp_secret"),
        totp_pending_secret: r.get("totp_pending_secret"),
    }))
}

pub async fn update_password_hash(pool: &SqlitePool, user_id: &str, hash: &str) -> ApiResult<()> {
    sqlx::query("UPDATE users SET password_hash = ?1 WHERE id = ?2")
        .bind(hash)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub token_hash: String,
    pub created_at: String,
    pub expires_at: String,
}

pub async fn list_sessions(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<SessionRow>> {
    let rows = sqlx::query(
        "SELECT token_hash, created_at, expires_at FROM sessions WHERE user_id = ?1 ORDER BY created_at DESC",
    )
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| SessionRow {
            token_hash: r.get("token_hash"),
            created_at: r.get("created_at"),
            expires_at: r.get("expires_at"),
        })
        .collect())
}

/// Borra una sesión solo si pertenece al usuario. Devuelve si existía.
pub async fn delete_session_owner(
    pool: &SqlitePool,
    token_hash: &str,
    owner: &str,
) -> ApiResult<bool> {
    let r = sqlx::query("DELETE FROM sessions WHERE token_hash = ?1 AND user_id = ?2")
        .bind(token_hash)
        .bind(owner)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

// ---- Nube TeraBox (Fase 6 · Parte 2, opcional) ------------------------------

#[derive(Debug, Clone)]
#[allow(dead_code)] // proyección completa de la fila; la UI usa subsets
pub struct CloudRecord {
    pub file_id: String,
    pub owner: String,
    pub state: String,
    pub salt_hex: String,
    pub enc_size: i64,
    pub part_count: i64,
    pub last_error: Option<String>,
    pub last_checked_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct CloudPart {
    pub idx: i64,
    pub remote_path: String,
    pub fsid: Option<String>,
    pub enc_start: i64,
    pub enc_len: i64,
    pub plain_start: i64,
    pub plain_len: i64,
    pub md5: String,
}

#[derive(Debug, Clone)]
pub struct QueueRow {
    pub file_id: String,
    pub kind: String,
    pub attempts: i64,
    pub payload: Option<String>,
}

pub async fn cloud_upsert_pending(
    pool: &SqlitePool,
    file_id: &str,
    owner: &str,
    now: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO cloud_files (file_id, owner, state, updated_at) VALUES (?1, ?2, 'pending', ?3) \
         ON CONFLICT(file_id) DO NOTHING",
    )
    .bind(file_id)
    .bind(owner)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn cloud_get(pool: &SqlitePool, file_id: &str) -> ApiResult<Option<CloudRecord>> {
    let row = sqlx::query(
        "SELECT file_id, owner, state, salt_hex, enc_size, part_count, last_error, last_checked_at, updated_at \
         FROM cloud_files WHERE file_id = ?1",
    )
    .bind(file_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| CloudRecord {
        file_id: r.get("file_id"),
        owner: r.get("owner"),
        state: r.get("state"),
        salt_hex: r.get("salt_hex"),
        enc_size: r.get("enc_size"),
        part_count: r.get("part_count"),
        last_error: r.get("last_error"),
        last_checked_at: r.get("last_checked_at"),
        updated_at: r.get("updated_at"),
    }))
}

pub async fn cloud_parts(pool: &SqlitePool, file_id: &str) -> ApiResult<Vec<CloudPart>> {
    let rows = sqlx::query(
        "SELECT idx, remote_path, fsid, enc_start, enc_len, plain_start, plain_len, md5 \
         FROM cloud_parts WHERE file_id = ?1 ORDER BY idx ASC",
    )
    .bind(file_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| CloudPart {
            idx: r.get("idx"),
            remote_path: r.get("remote_path"),
            fsid: r.get("fsid"),
            enc_start: r.get("enc_start"),
            enc_len: r.get("enc_len"),
            plain_start: r.get("plain_start"),
            plain_len: r.get("plain_len"),
            md5: r.get("md5"),
        })
        .collect())
}

/// Guarda el resultado de una sincronización (salt, tamaño cifrado y partes).
pub async fn cloud_store_sync(
    pool: &SqlitePool,
    file_id: &str,
    salt_hex: &str,
    enc_size: i64,
    parts: &[CloudPart],
    state: &str,
    now: &str,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE cloud_files SET state = ?1, salt_hex = ?2, enc_size = ?3, part_count = ?4, \
         last_error = NULL, updated_at = ?5 WHERE file_id = ?6",
    )
    .bind(state)
    .bind(salt_hex)
    .bind(enc_size)
    .bind(parts.len() as i64)
    .bind(now)
    .bind(file_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM cloud_parts WHERE file_id = ?1")
        .bind(file_id)
        .execute(&mut *tx)
        .await?;
    for p in parts {
        sqlx::query(
            "INSERT INTO cloud_parts (file_id, idx, remote_path, fsid, enc_start, enc_len, plain_start, plain_len, md5) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(file_id)
        .bind(p.idx)
        .bind(&p.remote_path)
        .bind(&p.fsid)
        .bind(p.enc_start)
        .bind(p.enc_len)
        .bind(p.plain_start)
        .bind(p.plain_len)
        .bind(&p.md5)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn cloud_set_state(
    pool: &SqlitePool,
    file_id: &str,
    state: &str,
    error: Option<&str>,
    now: &str,
) -> ApiResult<()> {
    sqlx::query(
        "UPDATE cloud_files SET state = ?1, last_error = ?2, updated_at = ?3 WHERE file_id = ?4",
    )
    .bind(state)
    .bind(error)
    .bind(now)
    .bind(file_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn cloud_set_checked(pool: &SqlitePool, file_id: &str, now: &str) -> ApiResult<()> {
    sqlx::query("UPDATE cloud_files SET last_checked_at = ?1 WHERE file_id = ?2")
        .bind(now)
        .bind(file_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn cloud_states_map(
    pool: &SqlitePool,
    owner: &str,
) -> ApiResult<std::collections::HashMap<String, String>> {
    let rows = sqlx::query("SELECT file_id, state FROM cloud_files WHERE owner = ?1")
        .bind(owner)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get::<String, _>("file_id"), r.get::<String, _>("state")))
        .collect())
}

/// (pending, synced, moved, error) en toda la cuenta TeraBox.
pub async fn cloud_counts(pool: &SqlitePool) -> ApiResult<(i64, i64, i64, i64)> {
    let row = sqlx::query(
        "SELECT \
           COALESCE(SUM(CASE WHEN state = 'pending' THEN 1 ELSE 0 END), 0) AS pending, \
           COALESCE(SUM(CASE WHEN state = 'synced' THEN 1 ELSE 0 END), 0) AS synced, \
           COALESCE(SUM(CASE WHEN state = 'moved' THEN 1 ELSE 0 END), 0) AS moved, \
           COALESCE(SUM(CASE WHEN state = 'error' THEN 1 ELSE 0 END), 0) AS error \
         FROM cloud_files",
    )
    .fetch_one(pool)
    .await?;
    Ok((
        row.get::<i64, _>("pending"),
        row.get::<i64, _>("synced"),
        row.get::<i64, _>("moved"),
        row.get::<i64, _>("error"),
    ))
}

pub async fn queue_insert(
    pool: &SqlitePool,
    file_id: &str,
    kind: &str,
    payload: Option<&str>,
    now: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO cloud_queue (file_id, kind, next_retry_at, payload, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(file_id) DO UPDATE SET kind = excluded.kind, payload = excluded.payload, \
           attempts = 0, next_retry_at = excluded.next_retry_at",
    )
    .bind(file_id)
    .bind(kind)
    .bind(now)
    .bind(payload)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Siguiente trabajo debido (overflow primero, luego por antigüedad).
pub async fn queue_claim_due(pool: &SqlitePool, now: &str) -> ApiResult<Option<QueueRow>> {
    let row = sqlx::query(
        "SELECT file_id, kind, attempts, payload FROM cloud_queue \
         WHERE next_retry_at <= ?1 ORDER BY CASE kind WHEN 'overflow' THEN 0 ELSE 1 END, created_at ASC LIMIT 1",
    )
    .bind(now)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| QueueRow {
        file_id: r.get("file_id"),
        kind: r.get("kind"),
        attempts: r.get("attempts"),
        payload: r.get("payload"),
    }))
}

pub async fn queue_delete(pool: &SqlitePool, file_id: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM cloud_queue WHERE file_id = ?1")
        .bind(file_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn queue_schedule_retry(
    pool: &SqlitePool,
    file_id: &str,
    attempts: i64,
    next_retry_at: &str,
    error: &str,
) -> ApiResult<()> {
    sqlx::query(
        "UPDATE cloud_queue SET attempts = ?1, next_retry_at = ?2, last_error = ?3 WHERE file_id = ?4",
    )
    .bind(attempts)
    .bind(next_retry_at)
    .bind(error)
    .bind(file_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn queue_count(pool: &SqlitePool) -> ApiResult<i64> {
    let row = sqlx::query("SELECT COUNT(*) AS c FROM cloud_queue")
        .fetch_one(pool)
        .await?;
    Ok(row.get::<i64, _>("c"))
}

/// Archivos vivos sin copia en la nube (para encolar en mirror/resync).
pub async fn files_without_cloud(pool: &SqlitePool) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE deleted_at IS NULL AND is_dir = 0 \
         AND id NOT IN (SELECT file_id FROM cloud_files WHERE state IN ('synced', 'moved')) \
         ORDER BY created_at ASC"
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

pub async fn cloud_delete_row(pool: &SqlitePool, file_id: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM cloud_files WHERE file_id = ?1")
        .bind(file_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn cloud_list_synced(pool: &SqlitePool) -> ApiResult<Vec<CloudRecord>> {
    let rows = sqlx::query(
        "SELECT file_id, owner, state, salt_hex, enc_size, part_count, last_error, last_checked_at, updated_at \
         FROM cloud_files WHERE state IN ('synced', 'moved') ORDER BY updated_at ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| CloudRecord {
            file_id: r.get("file_id"),
            owner: r.get("owner"),
            state: r.get("state"),
            salt_hex: r.get("salt_hex"),
            enc_size: r.get("enc_size"),
            part_count: r.get("part_count"),
            last_error: r.get("last_error"),
            last_checked_at: r.get("last_checked_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

/// Archivos movidos (solo nube): para restaurar a local en bloque.
pub async fn moved_files(pool: &SqlitePool) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files f JOIN cloud_files c ON c.file_id = f.id \
         WHERE c.state = 'moved' AND f.deleted_at IS NULL ORDER BY f.updated_at ASC"
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

// ---- 2FA (Parte 1) ----------------------------------------------------------

pub async fn set_totp_pending(
    pool: &SqlitePool,
    user_id: &str,
    pending_secret: &str,
    recovery_hashes: &[String],
    now: &str,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET totp_pending_secret = ?1 WHERE id = ?2")
        .bind(pending_secret)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    for h in recovery_hashes {
        sqlx::query(
            "INSERT INTO recovery_codes (user_id, code_hash, created_at) VALUES (?1, ?2, ?3)",
        )
        .bind(user_id)
        .bind(h)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn activate_totp(pool: &SqlitePool, user_id: &str) -> ApiResult<()> {
    sqlx::query(
        "UPDATE users SET totp_enabled = 1, totp_secret = totp_pending_secret, \
         totp_pending_secret = NULL WHERE id = ?1",
    )
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn clear_totp(pool: &SqlitePool, user_id: &str) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE users SET totp_enabled = 0, totp_secret = NULL, totp_pending_secret = NULL WHERE id = ?1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn replace_recovery_hashes(
    pool: &SqlitePool,
    user_id: &str,
    hashes: &[String],
    now: &str,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    for h in hashes {
        sqlx::query(
            "INSERT INTO recovery_codes (user_id, code_hash, created_at) VALUES (?1, ?2, ?3)",
        )
        .bind(user_id)
        .bind(h)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn recovery_hashes(pool: &SqlitePool, user_id: &str) -> ApiResult<Vec<String>> {
    let rows = sqlx::query("SELECT code_hash FROM recovery_codes WHERE user_id = ?1")
        .bind(user_id)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .iter()
        .map(|r| r.get::<String, _>("code_hash"))
        .collect())
}

pub async fn delete_recovery_hash(pool: &SqlitePool, user_id: &str, hash: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?1 AND code_hash = ?2")
        .bind(user_id)
        .bind(hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn create_challenge(
    pool: &SqlitePool,
    token_hash: &str,
    user_id: &str,
    expires_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO twofa_challenges (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(expires_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// (user_id, expires_at, attempts) de un reto.
pub async fn get_challenge(
    pool: &SqlitePool,
    token_hash: &str,
) -> ApiResult<Option<(String, String, i64)>> {
    let row = sqlx::query(
        "SELECT user_id, expires_at, attempts FROM twofa_challenges WHERE token_hash = ?1",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| {
        (
            r.get::<String, _>("user_id"),
            r.get::<String, _>("expires_at"),
            r.get::<i64, _>("attempts"),
        )
    }))
}

pub async fn delete_challenge(pool: &SqlitePool, token_hash: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM twofa_challenges WHERE token_hash = ?1")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn inc_challenge_attempts(pool: &SqlitePool, token_hash: &str) -> ApiResult<i64> {
    sqlx::query("UPDATE twofa_challenges SET attempts = attempts + 1 WHERE token_hash = ?1")
        .bind(token_hash)
        .execute(pool)
        .await?;
    let row = sqlx::query("SELECT attempts FROM twofa_challenges WHERE token_hash = ?1")
        .bind(token_hash)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get::<i64, _>("attempts")).unwrap_or(0))
}

// ---- Integridad de archivos (Parte 1) ---------------------------------------

/// Archivos vivos con blob (para comprobar), de un usuario o de todos.
pub async fn integrity_candidates(
    pool: &SqlitePool,
    owner: Option<&str>,
) -> ApiResult<Vec<FileRecord>> {
    let rows = match owner {
        Some(o) => {
            q(format!(
                "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL AND is_dir = 0 AND storage_path IS NOT NULL ORDER BY id ASC"
            ))
            .bind(o)
            .fetch_all(pool)
            .await?
        }
        None => {
            q(format!(
                "SELECT {COLS} FROM files WHERE deleted_at IS NULL AND is_dir = 0 AND storage_path IS NOT NULL ORDER BY id ASC"
            ))
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows.iter().map(row_to_record).collect())
}

pub async fn set_integrity(
    pool: &SqlitePool,
    file_id: &str,
    status: &str,
    checked_at: &str,
) -> ApiResult<()> {
    sqlx::query("UPDATE files SET integrity_status = ?1, integrity_checked_at = ?2 WHERE id = ?3")
        .bind(status)
        .bind(checked_at)
        .bind(file_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn integrity_issues(pool: &SqlitePool, owner: &str) -> ApiResult<Vec<FileRecord>> {
    let rows = q(format!(
        "SELECT {COLS} FROM files WHERE owner = ?1 AND deleted_at IS NULL \
         AND integrity_status IN ('missing', 'corrupt') ORDER BY name ASC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_record).collect())
}

/// (comprobados, ok, missing, corrupt) del usuario.
pub async fn integrity_counts(pool: &SqlitePool, owner: &str) -> ApiResult<(i64, i64, i64, i64)> {
    let row = sqlx::query(
        "SELECT \
           COALESCE(SUM(CASE WHEN integrity_checked_at IS NOT NULL THEN 1 ELSE 0 END), 0) AS checked, \
           COALESCE(SUM(CASE WHEN integrity_status = 'ok' THEN 1 ELSE 0 END), 0) AS ok, \
           COALESCE(SUM(CASE WHEN integrity_status = 'missing' THEN 1 ELSE 0 END), 0) AS missing, \
           COALESCE(SUM(CASE WHEN integrity_status = 'corrupt' THEN 1 ELSE 0 END), 0) AS corrupt \
         FROM files WHERE owner = ?1 AND deleted_at IS NULL AND is_dir = 0",
    )
    .bind(owner)
    .fetch_one(pool)
    .await?;
    Ok((
        row.get::<i64, _>("checked"),
        row.get::<i64, _>("ok"),
        row.get::<i64, _>("missing"),
        row.get::<i64, _>("corrupt"),
    ))
}

// ---- Usuarios y sesiones ----------------------------------------------------

pub async fn create_user(pool: &SqlitePool, u: &UserRecord) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO users (id, username, username_norm, password_hash, created_at, is_admin) \
         VALUES (?1, ?2, ?3, ?4, ?5, CASE WHEN (SELECT COUNT(*) FROM users) = 0 THEN 1 ELSE 0 END)",
    )
    .bind(&u.id)
    .bind(&u.username)
    .bind(u.username.to_ascii_lowercase())
    .bind(&u.password_hash)
    .bind(&u.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Busca por nombre normalizado (minúsculas), sin importar cómo lo escribió
/// el usuario al hacer login.
pub async fn user_by_norm(pool: &SqlitePool, norm: &str) -> ApiResult<Option<UserRecord>> {
    let row = sqlx::query(
        "SELECT id, username, password_hash, created_at, totp_enabled, totp_secret, totp_pending_secret FROM users WHERE username_norm = ?1",
    )
    .bind(norm)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| UserRecord {
        id: r.get("id"),
        username: r.get("username"),
        password_hash: r.get("password_hash"),
        created_at: r.get("created_at"),
        totp_enabled: r.get::<i64, _>("totp_enabled") != 0,
        totp_secret: r.get("totp_secret"),
        totp_pending_secret: r.get("totp_pending_secret"),
    }))
}

pub async fn insert_session(
    pool: &SqlitePool,
    token_hash: &str,
    user_id: &str,
    created_at: &str,
    expires_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4)",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(created_at)
    .bind(expires_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Resuelve un token (ya hasheado) a su usuario. No comprueba la caducidad:
/// eso lo hace el llamador comparando `expires_at` con la hora actual.
pub async fn session_user(pool: &SqlitePool, token_hash: &str) -> ApiResult<Option<SessionInfo>> {
    let row = sqlx::query(
        "SELECT u.id AS user_id, u.username AS username, s.expires_at AS expires_at \
         FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?1",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| SessionInfo {
        user_id: r.get("user_id"),
        username: r.get("username"),
        expires_at: r.get("expires_at"),
    }))
}

pub async fn delete_session(pool: &SqlitePool, token_hash: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?1")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}
