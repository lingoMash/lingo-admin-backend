use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::cache::CacheError;

/// 统一应用错误类型。
/// 当前骨架覆盖缓存等基础设施错误；业务错误类型随模块演进在此扩展。
#[derive(Debug)]
pub enum AppError {
    Internal(anyhow::Error),
    Cache(CacheError),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::Internal(e) => {
                tracing::error!(error = %e, "内部错误");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal error")
            }
            AppError::Cache(e) => {
                tracing::error!(error = %e, "缓存错误");
                (StatusCode::INTERNAL_SERVER_ERROR, "cache error")
            }
        };
        (
            status,
            Json(json!({ "code": status.as_u16(), "message": message })),
        )
            .into_response()
    }
}

impl<E> From<E> for AppError
where
    E: Into<anyhow::Error>,
{
    fn from(err: E) -> Self {
        Self::Internal(err.into())
    }
}
