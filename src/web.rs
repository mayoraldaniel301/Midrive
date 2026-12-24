//! Sirve el frontend ya compilado (frontend/dist, salida de `npm run build`)
//! con fallback a index.html para las rutas del frontend (SPA).
//! En producción NO hace falta Node: dist/ son archivos estáticos.
//! La carpeta se resuelve contra el directorio de trabajo (cargo run
//! lo fija en la raíz del proyecto, donde está frontend/).

use crate::error::{ApiError, ApiResult};
use axum::{
    body::Body,
    http::{
        header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE},
        StatusCode, Uri,
    },
    response::Response,
};
use std::path::PathBuf;

/// Fallback global: archivo real de dist/ si existe; si no, index.html
/// (para rutas del frontend sin extensión). Un .js/.css inexistente da
/// 404 de verdad, no HTML disfrazado. Las rutas /api/ no llegan aquí
/// porque el router de API está montado antes.
pub async fn spa(uri: Uri) -> ApiResult<Response> {
    let path = uri.path();
    if path.starts_with("/api/") || path == "/api" {
        return Err(ApiError::NotFound("no encontrado".into()));
    }
    let dist = tokio::fs::canonicalize("frontend/dist")
        .await
        .map_err(|_| {
            ApiError::NotFound(
                "no se encuentra frontend/dist: compila con `npm run build` en frontend/ \
             (o usa `npm run dev` durante el desarrollo)"
                    .into(),
            )
        })?;

    let rel = path.trim_start_matches('/');
    if rel.is_empty() {
        return serve_file(&dist, dist.join("index.html")).await;
    }

    // Reconstruir la ruta solo con componentes normales: nada de "..",
    // nada de rutas absolutas ni separadores Windows. Anti-traversal.
    let mut target = dist.clone();
    for comp in rel.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." || comp.contains('\\') {
            return Err(ApiError::NotFound("no encontrado".into()));
        }
        target.push(comp);
    }

    if let Ok(canon) = tokio::fs::canonicalize(&target).await {
        if canon.starts_with(&dist) && canon.is_file() {
            return serve_file(&dist, canon).await;
        }
    }

    // No existe: si parece un archivo (tiene extensión) -> 404;
    // si parece una ruta del frontend -> index.html (fallback SPA).
    let last = rel.rsplit('/').next().unwrap_or("");
    if last.contains('.') {
        return Err(ApiError::NotFound("no encontrado".into()));
    }
    serve_file(&dist, dist.join("index.html")).await
}

async fn serve_file(dist: &PathBuf, path: PathBuf) -> ApiResult<Response> {
    let canon = tokio::fs::canonicalize(&path)
        .await
        .map_err(|_| ApiError::NotFound("no encontrado".into()))?;
    if !canon.starts_with(dist) || !canon.is_file() {
        return Err(ApiError::NotFound("no encontrado".into()));
    }
    let file = tokio::fs::File::open(&canon).await?;
    let len = file.metadata().await?.len();
    let mime = mime_guess::from_path(&canon)
        .first_or_octet_stream()
        .to_string();
    let relative = canon.strip_prefix(dist).unwrap_or(&canon);
    let cache = if is_hashed_dist_asset(relative) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime)
        .header(CONTENT_LENGTH, len)
        .header(CACHE_CONTROL, cache)
        .body(body)
        .map_err(|e| ApiError::Any(anyhow::Error::msg(e.to_string())))
}

/// Assets de Vite en `/assets/` llevan un fingerprint de al menos 8 chars
/// antes de su extensión. El resto (en especial index.html y manifest) no se
/// cachea, para que una publicación nueva se aplique sin esperar.
fn is_hashed_dist_asset(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|v| v.to_str()) else {
        return false;
    };
    if path
        .components()
        .next()
        .and_then(|c| c.as_os_str().to_str())
        != Some("assets")
    {
        return false;
    }
    let Some(stem) = path.file_stem().and_then(|v| v.to_str()) else {
        return false;
    };
    let Some((prefix, last)) = stem.rsplit_once('-') else {
        return false;
    };
    let fingerprint = if last.len() < 8 {
        prefix
            .rsplit_once('-')
            .map(|(_, previous)| format!("{previous}-{last}"))
            .unwrap_or_else(|| last.to_string())
    } else {
        last.to_string()
    };
    fingerprint.len() >= 8
        && fingerprint
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !ext.is_empty()
}
