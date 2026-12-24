//! Almacenamiento en disco: blobs con nombre UUID dentro de <data_dir>\blobs.
//! El nombre en disco lo genera el servidor; el nombre que ve el usuario
//! solo vive en la base de datos. Así es imposible escapar con "../".

use crate::error::{ApiError, ApiResult};
use std::path::{Path, PathBuf};

/// Nombres reservados en Windows (no pueden usarse como nombre de archivo).
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Valida y limpia un nombre de archivo/carpeta que manda el cliente.
/// Devuelve el nombre limpio o un error 400.
/// (Aunque en disco se usa UUID, se valida igual: el nombre aparece en
/// descargas y futuras fases como ruta visible de carpetas.)
pub fn sanitize_name(raw: &str) -> ApiResult<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ApiError::BadRequest(
            "el nombre no puede estar vacío".into(),
        ));
    }
    if name.len() > 255 {
        return Err(ApiError::BadRequest(
            "el nombre supera los 255 caracteres".into(),
        ));
    }
    if name == "." || name == ".." {
        return Err(ApiError::BadRequest("nombre inválido".into()));
    }
    // Nada de separadores ni caracteres de control: aquí está
    // la protección principal contra path traversal ("../../etc/passwd").
    if name
        .bytes()
        .any(|b| b == b'/' || b == b'\\' || b < 0x20 || b == 0x7f)
    {
        return Err(ApiError::BadRequest(
            "el nombre no puede contener '/', '\\' ni caracteres de control".into(),
        ));
    }
    // Windows rechaza nombres que acaban en punto o espacio.
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(ApiError::BadRequest(
            "el nombre no puede terminar en punto ni espacio".into(),
        ));
    }
    // Parte antes del primer punto, en mayúsculas: CON, NUL, COM1...
    let stem = name.split('.').next().unwrap_or("");
    if RESERVED.contains(&stem.to_ascii_uppercase().as_str()) {
        return Err(ApiError::BadRequest(format!(
            "'{stem}' es un nombre reservado en Windows"
        )));
    }
    Ok(name.to_string())
}

/// Ruta en disco de un blob a partir de su nombre interno (UUID).
pub fn blob_path(blobs_dir: &Path, storage_name: &str) -> PathBuf {
    blobs_dir.join(storage_name)
}

/// Segunda barrera: comprueba que la ruta final (ya resuelta, con symlinks)
/// sigue dentro de la carpeta de blobs. Devuelve la ruta canónica.
pub fn ensure_inside(blobs_dir: &Path, storage_name: &str) -> ApiResult<PathBuf> {
    // El nombre interno nunca debe contener separadores (lo genera el servidor).
    if storage_name.contains(['/', '\\']) || storage_name.contains("..") {
        return Err(ApiError::BadRequest("ruta inválida".into()));
    }
    let path = blob_path(blobs_dir, storage_name);
    let canon_file = path.canonicalize()?;
    let canon_dir = blobs_dir.canonicalize()?;
    if !canon_file.starts_with(&canon_dir) {
        return Err(ApiError::BadRequest(
            "ruta fuera de la carpeta de datos".into(),
        ));
    }
    Ok(canon_file)
}
