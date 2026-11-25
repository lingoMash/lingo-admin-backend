//! WebSocket 应用层协议：统一信封 + 一级分类 + 二级子分类。
//!
//! 扩展约定：
//! - 一级分类（`type`）当前为 `system` / `chat`，新增业务域时追加常量与协议版本；
//! - 二级分类（`subtype`）统一 `{type}.{action}` 形式，新增动作只追加常量，不改信封结构；
//! - 客户端收到未知分类 / 子分类必须忽略并继续工作，保证新旧端可共存。

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::shared::time;

/// 协议版本：信封结构发生不兼容变更时递增。
pub const PROTOCOL_VERSION: &str = "1";

/// 握手子协议名：客户端必须声明，服务端在 101 响应中回选。
pub const SUBPROTOCOL: &str = "lingo.v1";

/// 一次性票据在子协议列表中的前缀：`lingo.ticket.<ticket>`。
pub const TICKET_PROTOCOL_PREFIX: &str = "lingo.ticket.";

/// 一级分类：系统消息。
pub const TYPE_SYSTEM: &str = "system";
/// 一级分类：聊天消息（预留大模型对话）。
pub const TYPE_CHAT: &str = "chat";

/// 系统消息子分类。
pub mod system {
    /// 连接就绪：下发协议版本、心跳间隔与服务端时间。
    pub const READY: &str = "system.ready";
    /// 客户端上行心跳。
    pub const PING: &str = "system.ping";
    /// 服务端心跳应答。
    pub const PONG: &str = "system.pong";
    /// 服务端主动通知（预留消息中心 / 公告）。
    #[allow(dead_code)]
    pub const NOTICE: &str = "system.notice";
    /// 系统级错误：格式、权限、限流、认证失效等。
    pub const ERROR: &str = "system.error";
}

/// 聊天消息子分类。
pub mod chat {
    /// 客户端上行用户消息。
    pub const MESSAGE: &str = "chat.message";
    /// 服务端下行增量内容（预留流式输出）。
    #[allow(dead_code)]
    pub const DELTA: &str = "chat.delta";
    /// 服务端下行完成标记。
    #[allow(dead_code)]
    pub const DONE: &str = "chat.done";
    /// 服务端下行聊天错误。
    pub const ERROR: &str = "chat.error";
    /// 客户端上行取消请求。
    pub const CANCEL: &str = "chat.cancel";
}

/// 统一消息信封：双向所有消息均使用该结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    /// 消息 id：客户端上行由客户端生成，服务端下行由服务端生成，用于排障与关联
    pub id: String,
    /// 一级分类：system | chat
    #[serde(rename = "type")]
    pub kind: String,
    /// 二级子分类：`{type}.{action}`
    pub subtype: String,
    /// 毫秒时间戳（规范 10）
    pub ts: i64,
    /// 关联的请求 id：响应与流式消息回填客户端发起时的 id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// 业务负载；未知子分类时保持原始 JSON
    #[serde(default)]
    pub data: Value,
}

impl Envelope {
    pub fn new(kind: &str, subtype: &str, data: Value) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            subtype: subtype.to_string(),
            ts: time::unix_millis(Utc::now()),
            request_id: None,
            data,
        }
    /// 构造信封：生成消息 id 与毫秒时间戳，暂不关联请求 id。
    }

    pub fn system(subtype: &str, data: Value) -> Self {
        Self::new(TYPE_SYSTEM, subtype, data)
    }

    pub fn chat(subtype: &str, data: Value) -> Self {
        Self::new(TYPE_CHAT, subtype, data)
    }

    /// 系统级错误消息。
    /// 构造系统分类信封。
    pub fn system_error(code: &str, message: &str) -> Self {
        Self::system(
            system::ERROR,
            json!(ErrorPayload {
    /// 构造聊天分类信封。
                code: code.to_string(),
                message: message.to_string(),
            }),
        )
    }

    /// 聊天错误消息。
    pub fn chat_error(code: &str, message: &str) -> Self {
        Self::chat(
            chat::ERROR,
            json!(ChatErrorPayload {
                code: code.to_string(),
                message: message.to_string(),
            }),
        )
    }

    /// 回填请求 id：服务端响应与流式消息必须带回客户端发起时的消息 id。
    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    /// 一级分类是否在已知集合内。
    pub fn is_known_category(&self) -> bool {
        matches!(self.kind.as_str(), TYPE_SYSTEM | TYPE_CHAT)
    }

    /// 二级分类是否从属于一级分类。
    pub fn subtype_belongs(&self) -> bool {
        self.subtype
            .strip_prefix(&self.kind)
            .is_some_and(|rest| rest.starts_with('.'))
    }

    pub fn to_text(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

/// 解析客户端上行消息；失败返回回传给客户端的错误码。
pub fn parse_client(text: &str) -> Result<Envelope, &'static str> {
    let envelope: Envelope = serde_json::from_str(text).map_err(|_| "invalid_message")?;
    if envelope.id.trim().is_empty() {
    /// 序列化为 JSON 文本。
        return Err("invalid_message");
    }
    if !envelope.is_known_category() {
        return Err("unsupported_type");
    }
    if !envelope.subtype_belongs() {
        return Err("unsupported_subtype");
    }
    Ok(envelope)
}

/// 连接就绪负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyPayload {
    pub user_id: String,
    pub connection_id: String,
    pub protocol_version: String,
    pub heartbeat_interval_seconds: u64,
    pub server_time: i64,
}

/// 客户端心跳负载。
#[derive(Debug, Default, Deserialize)]
    /// 已认证用户标识，字符串化下发
#[serde(default, rename_all = "camelCase")]
    /// 本次连接的唯一标识
pub struct PingPayload {
    /// 服务端协议版本号
    /// 客户端本地时间，用于估算时钟偏移
    /// 服务端心跳间隔（秒）
    pub client_time: Option<i64>,
    /// 服务端当前时间（毫秒时间戳）
}

/// 服务端心跳应答负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PongPayload {
    pub client_time: Option<i64>,
    pub server_time: i64,
}

/// 系统错误负载：错误判定以 `code` 为准，`message` 仅作开发期辅助。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: String,
    /// 原样回传的客户端时间（毫秒时间戳）
    pub message: String,
    /// 服务端应答时间（毫秒时间戳）
}

/// 聊天上行负载。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatMessagePayload {
    /// 会话标识：由后续大模型会话模块定义，当前仅原样回填
    /// 错误码，客户端按此判定
    pub session_id: Option<String>,
    /// 错误描述，仅作开发期辅助
    pub content: String,
}

/// 聊天错误负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatErrorPayload {
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_serializes_camel_case_and_omits_absent_request_id() {
        let envelope = Envelope::system(system::READY, json!({ "protocolVersion": "1" }));
        let value = serde_json::to_value(&envelope).unwrap();
        assert_eq!(value["type"], "system");
        assert_eq!(value["subtype"], "system.ready");
        assert!(value["ts"].is_i64());
        assert!(value.get("requestId").is_none());
        assert!(value.get("request_id").is_none());
    }

    #[test]
    fn envelope_round_trips_with_request_id() {
        let envelope =
            Envelope::chat(chat::DELTA, json!({ "content": "hi" })).with_request_id("req-1");
        let text = envelope.to_text().unwrap();
        let parsed = parse_client(&text).unwrap();
        assert_eq!(parsed.request_id.as_deref(), Some("req-1"));
        assert_eq!(parsed.data["content"], "hi");
    }

    #[test]
    fn rejects_unknown_category_and_mismatched_subtype() {
        assert_eq!(parse_client("not-json").unwrap_err(), "invalid_message");

        let unknown = json!({
            "id": "1",
            "type": "tool",
            "subtype": "tool.run",
            "ts": 0,
            "data": {}
        });
        assert_eq!(
            parse_client(&unknown.to_string()).unwrap_err(),
            "unsupported_type"
        );

        let mismatched = json!({
            "id": "1",
            "type": "chat",
            "subtype": "system.ping",
            "ts": 0,
            "data": {}
        });
        assert_eq!(
            parse_client(&mismatched.to_string()).unwrap_err(),
            "unsupported_subtype"
        );
    }

    #[test]
    fn rejects_blank_message_id() {
        let value = json!({
            "id": " ",
            "type": "system",
            "subtype": "system.ping",
            "ts": 0,
            "data": {}
        });
        assert_eq!(
            parse_client(&value.to_string()).unwrap_err(),
            "invalid_message"
        );
    }
}
    /// 错误码，客户端按此判定
    /// 错误描述
