//! WebSocket 实时通信模块。
//!
//! 结构：
//! - `protocol`：统一信封、一级分类（system / chat）与二级子分类契约；
//! - `ticket`：REST 换取的一次性连接票据（默认 30 秒、单次使用）；
//! - `security`：Origin 校验、票据提取与入站限流；
//! - `hub`：进程内连接注册表（并发上限、按用户推送、广播）；
//! - `chat`：聊天执行（授权、上下文、模型流式增量回填与取消）；
//! - `session`：单连接会话循环（心跳、限流、认证复核、消息分发）。
//!
//! 安全基线：票据不落 URL、握手校验来源、连接后定期复核账号与令牌状态、
//! 入站限流与单条消息大小上限、单用户并发连接上限。
//!
//! 业务推送（消息推送 / 通知中心）由 `service::message` 负责，本模块只提供投递能力。

pub mod protocol;

mod chat;
mod hub;
mod security;
mod session;
mod ticket;

pub use hub::{ConnectionMeta, Hub};
pub use security::{origin_allowed, supports_protocol, ticket_from_protocols};
pub(crate) use session::CLOSE_KICKED;
pub use session::{SessionContext, run};
pub use ticket::{Ticket, TicketStore};
