//! 跨模块公共工具与契约。
//!
//! 边界（规范 01）：只允许依赖 serde / chrono / anyhow 与标准库，
//! 不得引入 axum、tokio、sqlx 等框架或运行时依赖；本模块与 `api/` 平级，不引用任何业务模块。

pub mod id;
pub mod id_json;
pub mod mime;
pub mod redact;
pub mod response;
pub mod time;
