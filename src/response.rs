use serde::Serialize;

/// 统一响应体：code=200 表示成功；业务错误以 200 状态 + 非 200 code 返回，401 用于令牌失效。
#[derive(Debug, Serialize)]
pub struct ApiResponse<T> {
    pub code: u16,
    pub message: String,
    pub data: T,
}

impl<T> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        Self {
            code: 200,
            message: "ok".to_string(),
            data,
        }
    }
}
