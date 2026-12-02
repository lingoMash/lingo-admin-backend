use std::fmt;
use std::ops::Deref;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::cache::CacheError;
use crate::utils::response::ApiResponse;

/// 带稳定业务错误码的错误明细。
///
/// - `code`：前后端契约用稳定标识（如 `user.not_found`），前端据此走 i18n 文案；
/// - `message`：中文兜底文案，仅用于日志、开发期辅助与中文界面回退。
#[derive(Debug, Clone)]
pub struct ErrorDetail {
    code: &'static str,
    message: String,
}

impl ErrorDetail {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        debug_assert!(code.contains('.'), "错误码须为带命名空间的稳定标识: {code}");
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn as_str(&self) -> &str {
        &self.message
    }
}

impl Deref for ErrorDetail {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.message
    }
}

impl fmt::Display for ErrorDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// 统一应用错误类型。
/// 约定：401 使用 HTTP 401（触发前端刷新令牌），其余业务错误以 HTTP 200 + 非 200 code 返回；
/// 响应体额外携带稳定 `error_code`，前端按该码查本地化文案。
#[derive(Debug)]
pub enum AppError {
    /// 请求参数不合法
    BadRequest(ErrorDetail),
    /// 未认证或令牌失效（HTTP 401）
    Unauthorized(ErrorDetail),
    /// 已认证但无权执行该操作
    Forbidden(ErrorDetail),
    /// 资源不存在
    NotFound(ErrorDetail),
    /// 资源状态冲突（并发修改、重复提交）
    Conflict(ErrorDetail),
    /// 缓存操作失败
    Cache(CacheError),
    /// 兜底的内部错误
    Internal(anyhow::Error),
}

impl AppError {
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::BadRequest(ErrorDetail::new(code, message))
    }

    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> Self {
        Self::Unauthorized(ErrorDetail::new(code, message))
    }

    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::Forbidden(ErrorDetail::new(code, message))
    }

    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::NotFound(ErrorDetail::new(code, message))
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::Conflict(ErrorDetail::new(code, message))
    }

    /// 稳定业务错误码。
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(detail)
            | Self::Unauthorized(detail)
            | Self::Forbidden(detail)
            | Self::NotFound(detail)
            | Self::Conflict(detail) => detail.code(),
            Self::Cache(_) => "cache.error",
            Self::Internal(_) => "internal.error",
        }
    }

    /// 对外可展示的错误信息；内部错误不暴露细节。
    pub fn message(&self) -> &str {
        match self {
            Self::BadRequest(detail)
            | Self::Unauthorized(detail)
            | Self::Forbidden(detail)
            | Self::NotFound(detail)
            | Self::Conflict(detail) => detail.as_str(),
            Self::Cache(_) => "基础设施异常",
            Self::Internal(_) => "服务内部错误",
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, error_code, message) = match self {
            AppError::BadRequest(detail) => (StatusCode::OK, 400u16, detail.code, detail.message),
            AppError::Unauthorized(detail) => {
                (StatusCode::UNAUTHORIZED, 401, detail.code, detail.message)
            }
            AppError::Forbidden(detail) => (StatusCode::OK, 403, detail.code, detail.message),
            AppError::NotFound(detail) => (StatusCode::OK, 404, detail.code, detail.message),
            AppError::Conflict(detail) => (StatusCode::OK, 409, detail.code, detail.message),
            AppError::Cache(e) => {
                tracing::error!(error = %e, "缓存错误");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    500,
                    "cache.error",
                    "基础设施异常".to_string(),
                )
            }
            AppError::Internal(e) => {
                tracing::error!(error = %e, "内部错误");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    500,
                    "internal.error",
                    "服务内部错误".to_string(),
                )
            }
        };
        let body = ApiResponse {
            code,
            error_code: Some(error_code),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_code_is_namespaced() {
        let error = AppError::not_found("user.not_found", "用户不存在");
        assert_eq!(error.code(), "user.not_found");
        assert_eq!(error.message(), "用户不存在");
    }

    #[test]
    fn internal_error_uses_fallback_code() {
        let error = AppError::Internal(anyhow::anyhow!("boom"));
        assert_eq!(error.code(), "internal.error");
        assert_eq!(error.message(), "服务内部错误");
    }
}
