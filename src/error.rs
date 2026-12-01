use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::cache::CacheError;
use crate::utils::response::ApiResponse;

/// 统一应用错误类型。
/// 约定：401 使用 HTTP 401（触发前端刷新令牌），其余业务错误以 HTTP 200 + 非 200 code 返回，
/// 便于前端直接展示后端 message。
#[derive(Debug)]
pub enum AppError {
    /// 请求参数不合法
    BadRequest(String),
    /// 未认证或令牌失效（HTTP 401）
    Unauthorized(String),
    /// 已认证但无权执行该操作
    Forbidden(String),
    /// 资源不存在
    NotFound(String),
    /// 资源状态冲突（并发修改、重复提交）
    Conflict(String),
    /// 缓存操作失败
    Cache(CacheError),
    /// 兜底的内部错误
    Internal(anyhow::Error),
}

impl AppError {
    /// 对外可展示的错误信息；内部错误不暴露细节。
    pub fn message(&self) -> &str {
        match self {
            Self::BadRequest(message)
            | Self::Unauthorized(message)
            | Self::Forbidden(message)
            | Self::NotFound(message)
            | Self::Conflict(message) => message,
            Self::Cache(_) => "基础设施异常",
            Self::Internal(_) => "服务内部错误",
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            AppError::BadRequest(m) => (StatusCode::OK, 400u16, m),
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, 401, m),
            AppError::Forbidden(m) => (StatusCode::OK, 403, m),
            AppError::NotFound(m) => (StatusCode::OK, 404, m),
            AppError::Conflict(m) => (StatusCode::OK, 409, m),
            AppError::Cache(e) => {
                tracing::error!(error = %e, "缓存错误");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    500,
                    "基础设施异常".to_string(),
                )
            }
            AppError::Internal(e) => {
                tracing::error!(error = %e, "内部错误");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    500,
                    "服务内部错误".to_string(),
                )
            }
        };
        let body = ApiResponse {
            code,
            message,
            data: json!(null),
        };
        (status, Json(body)).into_response()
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
