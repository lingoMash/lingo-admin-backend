use serde::Serialize;

/// 统一响应体：code=200 表示成功；业务错误以 200 状态 + 非 200 code 返回，401 用于令牌失效。
/// `error_code` 为稳定业务错误码（如 `user.not_found`），前端据此匹配 i18n 文案；成功响应不输出。
#[derive(Debug, Serialize)]
pub struct ApiResponse<T> {
    /// 业务状态码：200 表示成功
    pub code: u16,
    /// 稳定业务错误码，仅失败响应携带
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    /// 提示信息（中文兜底，仅作开发期辅助）
    pub message: String,
    /// 业务数据
    pub data: T,
}

impl<T> ApiResponse<T> {
    /// 构造成功响应（code=200）。
    pub fn ok(data: T) -> Self {
        Self {
            code: 200,
            error_code: None,
            message: "ok".to_string(),
            data,
        }
    }
}
