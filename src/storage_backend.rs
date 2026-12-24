//! Capa de almacenamiento (Fase 6 · Parte 2).
//!
//! El SSD local es siempre el primario (LocalBackend). TeraBox es un
//! secundario opcional: espejo (mirror) u overflow (cuando el SSD baja
//! del mínimo libre, los archivos se mudan a la nube cifrados y se leen
//! bajo demanda, manteniendo Range y vista previa).
//!
//! `open_read_range` decide por archivo: si su copia local fue movida a
//! TeraBox (estado `moved`) lee de la nube (descifrando); en cualquier
//! otro caso lee del SSD. Si TeraBox está desactivado o falla, todo lo
//! local sigue funcionando igual.

use crate::{
    db::{self, FileRecord},
    error::ApiResult,
    handlers::AppState,
    storage,
};
use async_trait::async_trait;
use axum::body::Bytes;
use std::{
    path::{Path, PathBuf},
    pin::Pin,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};

pub type ByteStream =
    Pin<Box<dyn futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

#[async_trait]
#[allow(dead_code)] // superficie completa del trait (put/delete/exists los usan tests y el worker)
pub trait StorageBackend: Send + Sync {
    fn name(&self) -> &'static str;
    /// Stream de bytes [start, start+len) del archivo (len=u64::MAX = hasta el final).
    async fn get_range(&self, rec: &FileRecord, start: u64, len: u64) -> ApiResult<ByteStream>;
    /// Guarda el temporal como contenido de este backend.
    async fn put_from_temp(&self, rec: &FileRecord, temp: &Path) -> ApiResult<()>;
    async fn delete(&self, rec: &FileRecord) -> ApiResult<()>;
    async fn exists(&self, rec: &FileRecord) -> ApiResult<bool>;
}

/// El backend local de siempre: blobs en data_dir con nombre UUID.
pub struct LocalBackend {
    pub blobs_dir: PathBuf,
}

#[async_trait]
impl StorageBackend for LocalBackend {
    fn name(&self) -> &'static str {
        "local"
    }

    async fn get_range(&self, rec: &FileRecord, start: u64, len: u64) -> ApiResult<ByteStream> {
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        let path = storage::ensure_inside(&self.blobs_dir, storage_name)?;
        let mut file = tokio::fs::File::open(&path).await?;
        if start > 0 {
            file.seek(SeekFrom::Start(start)).await?;
        }
        let taken = file.take(len);
        Ok(Box::pin(tokio_util::io::ReaderStream::new(taken)))
    }

    async fn put_from_temp(&self, rec: &FileRecord, temp: &Path) -> ApiResult<()> {
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        let dest = storage::blob_path(&self.blobs_dir, storage_name);
        tokio::fs::rename(temp, &dest).await?;
        Ok(())
    }

    async fn delete(&self, rec: &FileRecord) -> ApiResult<()> {
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        let _ = tokio::fs::remove_file(storage::blob_path(&self.blobs_dir, storage_name)).await;
        Ok(())
    }

    async fn exists(&self, rec: &FileRecord) -> ApiResult<bool> {
        let storage_name = rec.storage_path.as_deref().unwrap_or("");
        Ok(storage::blob_path(&self.blobs_dir, storage_name).exists())
    }
}

/// ¿Este archivo vive ahora solo en TeraBox (movido por overflow)?
pub async fn is_moved(state: &AppState, rec: &FileRecord) -> bool {
    if state.terabox.is_none() {
        return false;
    }
    match db::cloud_get(&state.pool, &rec.id).await {
        Ok(Some(c)) => c.state == "moved",
        _ => false,
    }
}

/// Lee un rango del archivo venga de donde venga (SSD o nube descifrando).
pub async fn open_read_range(
    state: &AppState,
    rec: &FileRecord,
    start: u64,
    len: u64,
) -> ApiResult<ByteStream> {
    if is_moved(state, rec).await {
        if let Some(tb) = &state.terabox {
            return tb.get_range(rec, start, len).await;
        }
    }
    state.storage.get_range(rec, start, len).await
}

/// Ruta local de un temporal con el contenido descifrado (para generar
/// miniaturas de archivos movidos a la nube; se cachea en tmp-uploads).
pub async fn decrypted_temp_path(state: &AppState, rec: &FileRecord) -> ApiResult<PathBuf> {
    let storage_name = rec.storage_path.as_deref().unwrap_or("");
    let local = storage::ensure_inside(&state.blobs_dir, storage_name)?;
    if !is_moved(state, rec).await {
        return Ok(local);
    }
    let tb = state
        .terabox
        .as_ref()
        .ok_or_else(|| ApiError::Any(anyhow::anyhow!("TeraBox no disponible")))?;
    tb.decrypted_cache_path(state, rec).await
}

use crate::error::ApiError;
