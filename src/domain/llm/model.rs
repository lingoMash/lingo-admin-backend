//! 模型调用契约：消息、事件、用量、错误与 `ChatModel` 端口。
//!
//! 只承载与提供方无关的字段；协议差异由 `infra/llm` 的适配器负责。

use std::fmt;
use std::pin::Pin;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};

use super::run::ToolRound;
use super::tool::ToolDef;

/// 对话角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    /// 落库值：与序列化保持一致的小写形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    /// 从落库值还原；未知值返回 None。
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }
}

/// 一次模型调用中的单条消息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    /// 消息角色
    pub role: Role,
    /// 消息正文
    pub content: String,
}

/// 模型调用请求。
///
/// 只承载与提供方无关的字段；具体协议差异由适配器负责。
#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    /// 覆盖默认模型；None 时使用配置中的默认模型
    pub model: Option<String>,
    /// 系统提示
    pub system: Option<String>,
    /// 对话消息列表，按时间顺序排列
    pub messages: Vec<ChatMessage>,
    /// 模型可见的工具定义；空表示不启用工具调用
    pub tools: Vec<ToolDef>,
    /// 本次调用前已完成的工具轮次（assistant 调用 + tool 结果）
    pub rounds: Vec<ToolRound>,
    /// 采样温度；None 时使用适配器默认值
    pub temperature: Option<f64>,
    /// 输出 token 上限；None 表示不限制
    pub max_tokens: Option<u32>,
}

/// 一次调用的 token 用量。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// 输入 token 数
    pub input: i64,
    /// 输出 token 数
    pub output: i64,
    /// 总 token 数
    pub total: i64,
}

/// 模型返回的工具调用。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// 提供方生成的调用 id，回传结果时需原样带上
    pub id: String,
    /// 待调用的工具名
    pub name: String,
    /// 调用参数
    pub arguments: serde_json::Value,
}

/// 模型流式事件。
#[derive(Debug, Clone)]
pub enum ChatEvent {
    /// 正文增量
    ContentDelta(String),
    /// 推理内容增量（如 Anthropic thinking）
    ReasoningDelta(String),
    /// 完整的工具调用
    ToolCall(ToolCall),
    /// 提供方心跳，仅用于保活
    Heartbeat,
    /// 流结束：携带用量、结束原因与可选的完整内容
    End {
        usage: TokenUsage,
        finish_reason: Option<String>,
        content: Option<String>,
        reasoning: Option<String>,
    },
}

/// 非流式结果：由 `collect` 聚合流式事件得到。
#[derive(Debug, Clone, Default)]
pub struct Completion {
    /// 聚合后的正文
    pub content: String,
    /// 聚合后的推理内容；无则为 None
    pub reasoning: Option<String>,
    /// 本次返回的工具调用
    pub tool_calls: Vec<ToolCall>,
    /// 本次调用的 token 用量
    pub usage: TokenUsage,
    /// 结束原因，取值由提供方决定
    pub finish_reason: Option<String>,
}

/// 模型事件流；取消即丢弃该流，由适配器保证连接释放。
pub type ChatEventStream = Pin<Box<dyn Stream<Item = Result<ChatEvent, ModelError>> + Send>>;

/// 模型调用端口：业务层只依赖本 trait，不感知具体提供方。
#[async_trait]
pub trait ChatModel: Send + Sync {
    /// 发起一次流式调用；连接建立失败在返回前暴露，流内错误随事件返回。
    async fn stream(&self, request: ChatRequest) -> Result<ChatEventStream, ModelError>;

    /// 提供方标识（如 openai / anthropic）。
    fn provider(&self) -> &str;

    /// 默认模型名。
    fn model(&self) -> &str;
}

/// 模型错误分类：供上层决定重试、降级或直接返回。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelErrorKind {
    Auth,
    RateLimited,
    InvalidRequest,
    ContextLength,
    Timeout,
    Upstream,
    NotImplemented,
    Other,
}

/// 模型调用错误。
#[derive(Debug, Clone)]
pub struct ModelError {
    /// 错误分类
    pub kind: ModelErrorKind,
    /// 错误描述
    pub message: String,
    /// 提供方建议的重试等待时间（如 429 的 Retry-After）；供后续重试策略读取
    #[allow(dead_code)]
    pub retry_after: Option<Duration>,
}

impl ModelError {
    /// 构造不含重试提示的错误。
    pub fn new(kind: ModelErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
        }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ModelError {}

/// 聚合流式事件为非流式结果。
///
/// 正文以增量为准；若提供方只给出结束态完整内容，则回退使用 `End.content`。
pub async fn collect(mut stream: ChatEventStream) -> Result<Completion, ModelError> {
    let mut completion = Completion::default();

    while let Some(event) = stream.next().await {
        match event? {
            ChatEvent::ContentDelta(text) => completion.content.push_str(&text),
            ChatEvent::ReasoningDelta(text) => completion
                .reasoning
                .get_or_insert_with(String::new)
                .push_str(&text),
            ChatEvent::ToolCall(call) => completion.tool_calls.push(call),
            ChatEvent::Heartbeat => {}
            ChatEvent::End {
                usage,
                finish_reason,
                content,
                reasoning,
            } => {
                completion.usage = usage;
                completion.finish_reason = finish_reason;
                if completion.content.is_empty() {
                    completion.content = content.unwrap_or_default();
                }
                if completion
                    .reasoning
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
                {
                    completion.reasoning = reasoning.filter(|text| !text.is_empty());
                }
            }
        }
    }

    if completion.reasoning.as_deref() == Some("") {
        completion.reasoning = None;
    }
    Ok(completion)
}

#[cfg(test)]
mod tests {
    use futures_util::stream;

    use super::*;

    fn stream_of(events: Vec<ChatEvent>) -> ChatEventStream {
        Box::pin(stream::iter(events.into_iter().map(Ok)))
    }

    #[tokio::test]
    async fn collect_accumulates_deltas_and_usage() {
        let completion = collect(stream_of(vec![
            ChatEvent::ContentDelta("你".to_string()),
            ChatEvent::ContentDelta("好".to_string()),
            ChatEvent::ReasoningDelta("先思考".to_string()),
            ChatEvent::ToolCall(ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: serde_json::json!({ "page": 1 }),
            }),
            ChatEvent::End {
                usage: TokenUsage {
                    input: 12,
                    output: 5,
                    total: 17,
                },
                finish_reason: Some("tool_calls".to_string()),
                content: None,
                reasoning: None,
            },
        ]))
        .await
        .unwrap();

        assert_eq!(completion.content, "你好");
        assert_eq!(completion.reasoning.as_deref(), Some("先思考"));
        assert_eq!(completion.tool_calls.len(), 1);
        assert_eq!(completion.tool_calls[0].name, "user.list");
        assert_eq!(completion.usage.total, 17);
        assert_eq!(completion.finish_reason.as_deref(), Some("tool_calls"));
    }

    #[tokio::test]
    async fn collect_falls_back_to_end_content_when_no_deltas() {
        let completion = collect(stream_of(vec![ChatEvent::End {
            usage: TokenUsage::default(),
            finish_reason: Some("stop".to_string()),
            content: Some("完整回答".to_string()),
            reasoning: Some("".to_string()),
        }]))
        .await
        .unwrap();

        assert_eq!(completion.content, "完整回答");
        assert_eq!(completion.reasoning, None);
    }

    #[test]
    fn role_serializes_lowercase() {
        assert_eq!(serde_json::to_value(Role::User).unwrap(), "user");
        assert_eq!(serde_json::to_value(Role::Assistant).unwrap(), "assistant");
    }

    #[test]
    fn role_round_trips_through_db_values() {
        for role in [Role::System, Role::User, Role::Assistant, Role::Tool] {
            assert_eq!(Role::from_db(role.as_str()), Some(role));
        }
        assert_eq!(Role::from_db("unknown"), None);
    }
}
