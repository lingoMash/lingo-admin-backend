//! genai 适配器：把领域请求映射为 genai 调用，把 genai 流事件映射回领域事件。
//!
//! 该文件是唯一允许出现 `genai` 类型的边界；不向 `domain` / `service` 暴露。

use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use genai::adapter::AdapterKind;
use genai::chat::{
    ChatMessage as GenaiMessage, ChatOptions, ChatRequest as GenaiRequest, ChatRole,
    ChatStreamEvent, MessageContent, Tool as GenaiTool, ToolResponse,
};
use genai::resolver::{AuthData, Endpoint};

use crate::config::LlmConfig;
use crate::domain::llm::{
    ChatEvent, ChatEventStream, ChatMessage, ChatModel, ChatRequest, ModelError, ModelErrorKind,
    Role, TokenUsage, ToolCall,
};

/// 基于 genai 的模型调用实现，覆盖 OpenAI 兼容、Anthropic 与 Gemini 原生协议。
pub struct GenaiModel {
    client: genai::Client,
    provider: String,
    model: String,
    options: ChatOptions,
}

impl GenaiModel {
    /// 按配置构建客户端；未知提供方与客户端构建失败在启动期暴露。
    pub fn new(config: &LlmConfig) -> anyhow::Result<Self> {
        let provider = config.provider.trim();
        let adapter = AdapterKind::from_lower_str(provider)
            .ok_or_else(|| anyhow::anyhow!("不支持的模型提供方：{provider}（llm.provider）"))?;

        let mut builder = genai::Client::builder().with_adapter_kind(adapter);
        let auth = AuthData::from_env(config.api_key_env.trim());
        let base_url = config.base_url.trim();
        builder = if base_url.is_empty() {
            builder.append_provider_config(adapter, auth)
        } else {
            builder.append_provider_config(adapter, (Endpoint::from_owned(base_url), auth))
        };
        let client = builder
            .build()
            .map_err(|error| anyhow::anyhow!("构建模型客户端失败: {error}"))?;

        let mut options = ChatOptions::default()
            .with_capture_usage(config.capture_usage)
            .with_capture_content(true)
            // 流式工具参数按增量片段返回：开启后每个 chunk 携带累计参数，供上层按调用 id 合并
            .with_capture_tool_calls(true)
            .with_stream_header_timeout(Duration::from_secs(config.timeout_seconds))
            .with_stream_read_timeout(Duration::from_secs(config.stream_read_timeout_seconds));
        if let Some(temperature) = config.temperature {
            options = options.with_temperature(temperature);
        }
        if let Some(max_tokens) = config.max_tokens {
            options = options.with_max_tokens(max_tokens);
        }

        Ok(Self {
            client,
            provider: provider.to_string(),
            model: config.model.trim().to_string(),
            options,
        })
    }
}

#[async_trait]
impl ChatModel for GenaiModel {
    async fn stream(&self, request: ChatRequest) -> Result<ChatEventStream, ModelError> {
        let model = request
            .model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .unwrap_or(&self.model)
            .to_string();

        let mut options = self.options.clone();
        if let Some(temperature) = request.temperature {
            options = options.with_temperature(temperature);
        }
        if let Some(max_tokens) = request.max_tokens {
            options = options.with_max_tokens(max_tokens);
        }

        let model_name = model.clone();
        let response = self
            .client
            .exec_chat_stream(model, to_genai_request(request), Some(&options))
            .await
            .map_err(map_error)?;

        let stream = response.stream.filter_map(move |item| {
            let model_name = model_name.clone();
            async move {
                match item {
                    Ok(ChatStreamEvent::Start) | Ok(ChatStreamEvent::ThoughtSignatureChunk(_)) => {
                        None
                    }
                    Ok(ChatStreamEvent::Chunk(chunk)) => {
                        Some(Ok(ChatEvent::ContentDelta(chunk.content)))
                    }
                    Ok(ChatStreamEvent::ReasoningChunk(chunk)) => {
                        Some(Ok(ChatEvent::ReasoningDelta(chunk.content)))
                    }
                    Ok(ChatStreamEvent::ToolCallChunk(chunk)) => {
                        Some(Ok(ChatEvent::ToolCall(ToolCall {
                            id: chunk.tool_call.call_id,
                            name: chunk.tool_call.fn_name,
                            arguments: chunk.tool_call.fn_arguments,
                        })))
                    }
                    Ok(ChatStreamEvent::Heartbeat) => Some(Ok(ChatEvent::Heartbeat)),
                    Ok(ChatStreamEvent::End(end)) => Some(Ok(ChatEvent::End {
                        model: Some(model_name),
                        usage: end.captured_usage.map(usage_of).unwrap_or_default(),
                        finish_reason: end
                            .captured_stop_reason
                            .map(|reason| reason.raw().to_string()),
                        content: end
                            .captured_content
                            .and_then(|content| content.into_first_text()),
                        reasoning: end.captured_reasoning_content,
                    })),
                    Err(error) => Some(Err(map_error(error))),
                }
            }
        });

        Ok(Box::pin(stream))
    }

    fn provider(&self) -> &str {
        &self.provider
    }

    fn model(&self) -> &str {
        &self.model
    }
}

/// 领域消息映射为 genai 消息；只使用提供方无关的构造函数。
///
/// 会话消息保持「角色 + 正文」；工具轮次单独追加为 `assistant(tool_calls)` 与
/// `tool(tool_response)` 两类消息，保证 OpenAI / Anthropic / Gemini 能关联调用与结果。
fn to_genai_request(request: ChatRequest) -> GenaiRequest {
    let mut messages: Vec<GenaiMessage> = request
        .messages
        .into_iter()
        .map(|ChatMessage { role, content }| match role {
            Role::System => GenaiMessage::system(content),
            Role::User => GenaiMessage::user(content),
            Role::Assistant => GenaiMessage::assistant(content),
            Role::Tool => GenaiMessage::tool(content),
        })
        .collect();

    for round in request.rounds {
        if round.results.is_empty() {
            continue;
        }
        let calls = round
            .results
            .iter()
            .map(|result| genai::chat::ToolCall {
                call_id: result.call.id.clone(),
                fn_name: result.call.name.clone(),
                fn_arguments: result.call.arguments.clone(),
                thought_signatures: None,
            })
            .collect();
        messages.push(GenaiMessage::new(
            ChatRole::Assistant,
            MessageContent::from_tool_calls(calls),
        ));
        for result in round.results {
            let response =
                ToolResponse::new(result.call.id, result.output).with_fn_name(result.call.name);
            messages.push(GenaiMessage::new(
                ChatRole::Tool,
                MessageContent::from_tool_responses(vec![response]),
            ));
        }
    }

    let tools = (!request.tools.is_empty()).then(|| {
        request
            .tools
            .into_iter()
            .map(|tool| {
                GenaiTool::new(tool.name)
                    .with_description(tool.description)
                    .with_schema(tool.input_schema)
            })
            .collect()
    });

    GenaiRequest {
        system: request.system,
        messages,
        tools,
        previous_response_id: None,
        store: None,
    }
}

/// 提供方用量映射为领域用量；缺失字段按 0 处理。
fn usage_of(usage: genai::chat::Usage) -> TokenUsage {
    let input = usage.prompt_tokens.unwrap_or_default() as i64;
    let output = usage.completion_tokens.unwrap_or_default() as i64;
    let total = usage
        .total_tokens
        .map(i64::from)
        .unwrap_or(input.saturating_add(output));
    TokenUsage {
        input,
        output,
        total,
    }
}

/// genai 错误映射为领域错误；分类决定上层是否重试。
fn map_error(error: genai::Error) -> ModelError {
    match error {
        genai::Error::HttpError {
            status,
            body,
            headers,
            ..
        } => {
            let kind = match status.as_u16() {
                401 | 403 => ModelErrorKind::Auth,
                429 => ModelErrorKind::RateLimited,
                400 => {
                    let lower = body.to_ascii_lowercase();
                    if lower.contains("context length")
                        || lower.contains("context_length")
                        || lower.contains("maximum context")
                    {
                        ModelErrorKind::ContextLength
                    } else {
                        ModelErrorKind::InvalidRequest
                    }
                }
                404 | 422 => ModelErrorKind::InvalidRequest,
                408 | 504 => ModelErrorKind::Timeout,
                code if (500..=599).contains(&code) => ModelErrorKind::Upstream,
                _ => ModelErrorKind::Other,
            };
            ModelError {
                kind,
                message: format!(
                    "模型服务返回 HTTP {}：{}",
                    status.as_u16(),
                    truncate(body.trim(), 300)
                ),
                retry_after: retry_after(&headers),
            }
        }
        genai::Error::RequiresApiKey { .. }
        | genai::Error::NoAuthData { .. }
        | genai::Error::NoAuthResolver { .. } => {
            ModelError::new(ModelErrorKind::Auth, "模型 API Key 未配置或不可用")
        }
        genai::Error::WebStream { cause, .. } => {
            let lower = cause.to_ascii_lowercase();
            let kind = if lower.contains("timed out") || lower.contains("timeout") {
                ModelErrorKind::Timeout
            } else {
                ModelErrorKind::Upstream
            };
            ModelError::new(kind, format!("模型流式响应失败：{cause}"))
        }
        other @ genai::Error::AdapterNotSupported { .. } => {
            ModelError::new(ModelErrorKind::NotImplemented, other.to_string())
        }
        other => ModelError::new(ModelErrorKind::Upstream, other.to_string()),
    }
}

/// 429 的 Retry-After：优先毫秒头，其次秒头；HTTP 日期格式忽略。
fn retry_after(headers: &axum::http::HeaderMap) -> Option<Duration> {
    headers
        .get("retry-after-ms")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_millis)
        .or_else(|| {
            headers
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok())
                .map(Duration::from_secs)
        })
}

/// 截断错误体，避免把整段上游响应写进日志或接口。
fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(max_chars).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_domain_roles_to_genai_messages() {
        let request = ChatRequest {
            model: None,
            system: Some("系统提示".to_string()),
            messages: vec![
                ChatMessage {
                    role: Role::User,
                    content: "你好".to_string(),
                },
                ChatMessage {
                    role: Role::Assistant,
                    content: "你好，有什么可以帮你？".to_string(),
                },
                ChatMessage {
                    role: Role::Tool,
                    content: "{\"ok\":true}".to_string(),
                },
            ],
            temperature: None,
            max_tokens: None,
            tools: Vec::new(),
            rounds: Vec::new(),
        };

        let mapped = to_genai_request(request);
        assert_eq!(mapped.system.as_deref(), Some("系统提示"));
        assert_eq!(mapped.messages.len(), 3);
        assert_eq!(mapped.messages[0].role, genai::chat::ChatRole::User);
        assert_eq!(mapped.messages[1].role, genai::chat::ChatRole::Assistant);
        assert_eq!(mapped.messages[2].role, genai::chat::ChatRole::Tool);
        assert!(mapped.tools.is_none());
    }

    #[test]
    fn maps_tools_and_tool_rounds() {
        use crate::domain::llm::{ToolDef, ToolResult, ToolRound};

        let request = ChatRequest {
            model: None,
            system: None,
            messages: vec![ChatMessage {
                role: Role::User,
                content: "查一下用户".to_string(),
            }],
            tools: vec![ToolDef {
                name: "user.list".to_string(),
                description: "用户列表".to_string(),
                input_schema: serde_json::json!({ "type": "object" }),
            }],
            rounds: vec![ToolRound {
                results: vec![ToolResult {
                    call: ToolCall {
                        id: "call-1".to_string(),
                        name: "user.list".to_string(),
                        arguments: serde_json::json!({ "page": 1 }),
                    },
                    output: "{\"total\":1}".to_string(),
                }],
            }],
            temperature: None,
            max_tokens: None,
        };

        let mapped = to_genai_request(request);
        let tools = mapped.tools.expect("工具定义必须透传");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name.as_str(), "user.list");
        // 1 条用户消息 + 1 条 assistant(tool_calls) + 1 条 tool(response)
        assert_eq!(mapped.messages.len(), 3);
        assert_eq!(mapped.messages[1].role, genai::chat::ChatRole::Assistant);
        assert_eq!(mapped.messages[2].role, genai::chat::ChatRole::Tool);
    }

    #[test]
    fn maps_http_rate_limit_with_retry_after() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("retry-after", "3".parse().unwrap());
        let error = genai::Error::HttpError {
            status: axum::http::StatusCode::TOO_MANY_REQUESTS,
            canonical_reason: "Too Many Requests".to_string(),
            body: "{\"error\":\"rate limited\"}".to_string(),
            headers: Box::new(headers),
        };

        let mapped = map_error(error);
        assert_eq!(mapped.kind, ModelErrorKind::RateLimited);
        assert_eq!(mapped.retry_after, Some(Duration::from_secs(3)));
        assert!(mapped.message.contains("429"));
    }

    #[test]
    fn rejects_unknown_provider() {
        let config = LlmConfig {
            enabled: true,
            provider: "not-a-provider".to_string(),
            model: "some-model".to_string(),
            ..LlmConfig::default()
        };
        assert!(GenaiModel::new(&config).is_err());
    }
}
