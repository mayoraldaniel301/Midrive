//! Errores de la API: se traducen a JSON {"error": "..."} con su código HTTP.

use axum::{
    http::{
        header::{HeaderValue, RETRY_AFTER},
        StatusCode,
    },
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("no encontrado")]
    NotFound(String),
    #[error("petición inválida: {0}")]
    BadRequest(String),
    #[error("no autenticado")]
    Unauthorized(String),
    #[error("prohibido: {0}")]
    Forbidden(String),
    #[error("conflicto: {0}")]
    Conflict(String),
    /// Demasiados intentos de login. Lleva los segundos hasta poder reintentar.
    #[error("demasiados intentos; inténtalo de nuevo en {0} s")]
    TooManyRequests(u64),
    #[error("cuota excedida: {0}")]
    QuotaExceeded(String),
    #[error("espacio insuficiente: {0}")]
    InsufficientStorage(String),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Any(#[from] anyhow::Error),
}

pub type ApiResult<T> = Result<T, ApiError>;

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, msg, retry_after) = match &self {
            ApiError::NotFound(m) => (StatusCode::NOT_FOUND, m.clone(), None),
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m.clone(), None),
            ApiError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m.clone(), None),
            ApiError::Forbidden(m) => (StatusCode::FORBIDDEN, m.clone(), None),
            ApiError::Conflict(m) => (StatusCode::CONFLICT, m.clone(), None),
            ApiError::QuotaExceeded(m) => (StatusCode::PAYLOAD_TOO_LARGE, m.clone(), None),
            ApiError::InsufficientStorage(m) => (StatusCode::INSUFFICIENT_STORAGE, m.clone(), None),
            ApiError::TooManyRequests(secs) => {
                (StatusCode::TOO_MANY_REQUESTS, self.to_string(), Some(*secs))
            }
            // Tampoco se registran detalles internos: podrían contener rutas,
            // nombres o URLs sensibles proporcionados por el sistema/proveedor.
            ApiError::Db(_) | ApiError::Io(_) | ApiError::Any(_) => {
                tracing::error!("error interno (detalle omitido)");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "error interno".to_string(),
                    None,
                )
            }
        };
        let mut resp = (status, Json(json!({ "error": msg }))).into_response();
        if let Some(secs) = retry_after {
            resp.headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(secs));
        }
        resp
    }
}
