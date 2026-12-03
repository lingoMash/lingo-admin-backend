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

use crate::utils::time;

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
    /// 服务端主动通知（消息推送 / 通知中心）。
    pub const NOTICE: &str = "system.notice";
    /// 系统级错误：格式、权限、限流、认证失效等。
    pub const ERROR: &str = "system.error";
    /// 强制下线：服务端下发后立即关闭连接。
    pub const KICK: &str = "system.kick";
}

/// 聊天消息子分类。
pub mod chat {
    /// 客户端上行用户消息。
    pub const MESSAGE: &str = "chat.message";
    /// 服务端下行增量内容（流式输出）。
    pub const DELTA: &str = "chat.delta";
    /// 服务端下行完成标记。
    pub const DONE: &str = "chat.done";
    /// 服务端下行聊天错误。
    pub const ERROR: &str = "chat.error";
    /// 客户端上行取消请求。
    pub const CANCEL: &str = "chat.cancel";
    /// 客户端上行：请求会话列表。
    pub const CONVERSATION_LIST: &str = "chat.conversation.list";
    /// 客户端上行：打开指定会话并拉取历史。
    pub const CONVERSATION_OPEN: &str = "chat.conversation.open";
    /// 客户端上行：删除指定会话。
    pub const CONVERSATION_DELETE: &str = "chat.conversation.delete";
    /// 服务端下行：会话列表。
    pub const CONVERSATIONS: &str = "chat.conversations";
    /// 服务端下行：会话历史消息。
    pub const HISTORY: &str = "chat.history";
    /// 服务端下行：会话已删除。
    pub const DELETED: &str = "chat.conversation.deleted";
    /// 服务端下行：本次回复已绑定会话（新会话在此下发 id）。
    pub const STARTED: &str = "chat.started";
    /// 服务端下行：会话标题已由模型总结更新。
    pub const TITLE: &str = "chat.conversation.title";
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
    /// 构造信封：生成消息 id 与毫秒时间戳，暂不关联请求 id。
    pub fn new(kind: &str, subtype: &str, data: Value) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            subtype: subtype.to_string(),
            ts: time::unix_millis(Utc::now()),
            request_id: None,
            data,
        }
    }

    /// 构造系统分类信封。
    pub fn system(subtype: &str, data: Value) -> Self {
        Self::new(TYPE_SYSTEM, subtype, data)
    }

    /// 构造聊天分类信封。
    pub fn chat(subtype: &str, data: Value) -> Self {
        Self::new(TYPE_CHAT, subtype, data)
    }

    /// 系统级错误消息。
    pub fn system_error(code: &str, message: &str) -> Self {
        Self::system(
            system::ERROR,
            json!(ErrorPayload {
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

    /// 序列化为 JSON 文本。
    pub fn to_text(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

/// 解析客户端上行消息；失败返回回传给客户端的错误码。
pub fn parse_client(text: &str) -> Result<Envelope, &'static str> {
    let envelope: Envelope = serde_json::from_str(text).map_err(|_| "invalid_message")?;
    if envelope.id.trim().is_empty() {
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
    /// 已认证用户标识，字符串化下发
    pub user_id: String,
    /// 本次连接的唯一标识
    pub connection_id: String,
    /// 服务端协议版本号
    pub protocol_version: String,
    /// 服务端心跳间隔（秒）
    pub heartbeat_interval_seconds: u64,
    /// 服务端当前时间（毫秒时间戳）
    pub server_time: i64,
}

/// 客户端心跳负载。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingPayload {
    /// 客户端本地时间，用于估算时钟偏移
    pub client_time: Option<i64>,
}

/// 服务端心跳应答负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PongPayload {
    /// 原样回传的客户端时间（毫秒时间戳）
    pub client_time: Option<i64>,
    /// 服务端应答时间（毫秒时间戳）
    pub server_time: i64,
}

/// 系统错误负载：错误判定以 `code` 为准，`message` 仅作开发期辅助。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    /// 错误码，客户端按此判定
    pub code: String,
    /// 错误描述，仅作开发期辅助
    pub message: String,
}

/// 强制下线负载：告知客户端被踢原因与操作人，随后由服务端关闭连接。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KickPayload {
    /// 机器可读原因码，客户端按码本地化展示
    pub reason: String,
    /// 操作人 id，字符串化下发
    pub operator_id: String,
    /// 操作人账号；系统触发时缺省
    pub operator_name: Option<String>,
    /// 强制下线时间（毫秒时间戳）
    pub kicked_at: i64,
}

/// 聊天上行负载。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatMessagePayload {
    /// 目标会话；缺省时由服务端新建会话并在 `chat.started` 下发 id
    #[serde(deserialize_with = "crate::utils::id_json::deserialize_opt_id")]
    pub conversation_id: Option<i64>,
    /// 用户消息正文；无附件时不得为空
    pub content: String,
    /// 本次消息携带的附件：名称 / 类型 / 大小由服务端按文件记录补全
    pub attachments: Vec<AttachmentRefPayload>,
    /// 指定 Agent；缺省使用会话默认或全局 default
    #[serde(
        default,
        deserialize_with = "crate::utils::id_json::deserialize_opt_id"
    )]
    pub agent_id: Option<i64>,
    /// 调用者界面语言（BCP 47，如 zh-CN / en-US）；用于约束模型回答语言
    pub locale: Option<String>,
}

/// 上行附件引用：只传文件 id 与可选展示路径。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRefPayload {
    /// 引用已上传文件的雪花 id
    #[serde(deserialize_with = "crate::utils::id_json::deserialize_id")]
    pub file_id: i64,
    /// 文件夹内相对路径，仅用于展示
    #[serde(default)]
    pub path: Option<String>,
}

/// 打开会话的上行负载。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationOpenPayload {
    /// 要打开的会话 id
    #[serde(deserialize_with = "crate::utils::id_json::deserialize_id")]
    pub conversation_id: i64,
}

/// 删除会话的上行负载。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationDeletePayload {
    /// 要删除的会话 id
    #[serde(deserialize_with = "crate::utils::id_json::deserialize_id")]
    pub conversation_id: i64,
}

/// 会话删除完成的下行负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationDeletedPayload {
    /// 已删除的会话 id，字符串化下发
    pub conversation_id: String,
}

/// 会话摘要：列表、开始与历史共用。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummaryPayload {
    /// 雪花 id 以字符串下发，避免前端精度丢失
    pub id: String,
    /// 会话标题
    pub title: String,
    /// 标题仍为后端初始占位值：前端据此按界面语言渲染本地化默认标题
    pub title_pending: bool,
    /// 最后消息时间（毫秒时间戳）
    pub last_message_at: i64,
}

/// 会话列表负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationListPayload {
    /// 调用者名下的会话摘要列表
    pub conversations: Vec<ConversationSummaryPayload>,
}

/// 回复开始负载：新会话在此拿到 id 与初始标题。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartedPayload {
    /// 本次回复绑定的会话摘要
    pub conversation: ConversationSummaryPayload,
}

/// 会话历史负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPayload {
    /// 历史所属会话摘要
    pub conversation: ConversationSummaryPayload,
    /// 按时间升序排列的历史消息
    pub messages: Vec<HistoryMessagePayload>,
}

/// 历史消息：只读展示，按时间升序。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryMessagePayload {
    /// 消息 id，字符串化下发
    pub id: String,
    /// 消息角色
    pub role: String,
    /// 消息正文
    pub content: String,
    /// 毫秒时间戳
    pub created_at: i64,
    /// 附件列表；`fileUrl` 由出口翻译按调用者范围补齐
    pub attachments: Vec<HistoryAttachmentPayload>,
}

/// 历史消息附件：展示快照 + 文件 id。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryAttachmentPayload {
    /// 雪花 id 以字符串下发，避免前端精度丢失
    pub file_id: String,
    /// 附件展示名称快照
    pub name: String,
    /// 附件 MIME 类型
    pub mime: Option<String>,
    /// 附件字节数
    pub size: i64,
    /// 文件夹内相对路径，仅用于展示
    pub path: Option<String>,
    /// 上传批次标识；无批次时为空
    pub batch_id: Option<String>,
}

/// 会话标题更新负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationTitlePayload {
    /// 会话 id，字符串化下发
    pub conversation_id: String,
    /// 模型总结后的新标题
    pub title: String,
}

/// 聊天错误负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatErrorPayload {
    /// 错误码，客户端按此判定
    pub code: String,
    /// 错误描述
    pub message: String,
}

/// 增量类别：`chat.delta` 负载中的 `kind` 取值。
pub mod delta_kind {
    /// 正文增量
    pub const CONTENT: &str = "content";
    /// 推理增量
    pub const REASONING: &str = "reasoning";
    /// 模型请求调用工具
    pub const TOOL_CALL: &str = "tool_call";
    /// 工具执行结果
    pub const TOOL_RESULT: &str = "tool_result";
}

/// 增量负载：正文与推理复用 `content`，工具事件额外带调用标识。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaPayload {
    /// 会话 id，字符串化下发
    pub conversation_id: String,
    /// 增量类别，见 [`delta_kind`]
    pub kind: &'static str,
    /// 文本内容：正文、推理与工具结果共用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// 工具名，仅工具事件携带
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 工具调用 id，仅工具事件携带
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// 工具入参，仅工具调用携带
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
}

/// token 用量。
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePayload {
    /// 输入 token 数
    pub input: i64,
    /// 输出 token 数
    pub output: i64,
    /// 总 token 数
    pub total: i64,
}

/// 完成回执负载。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DonePayload {
    /// 会话 id，字符串化下发
    pub conversation_id: String,
    /// 运行 id，字符串化下发
    pub run_id: String,
    /// 停止原因：completed / cancelled / max_steps 等
    pub status: String,
    /// 提供方结束原因；未知时省略
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// 本次运行的累计用量
    pub usage: UsagePayload,
    /// 知识库引用；无引用时为空数组
    pub citations: Vec<serde_json::Value>,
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
