//! 语义摘要策略：把被上下文压缩的旧消息交给模型改写为要点摘要。
//!
//! 边界：
//! - 只在压缩发生且旧消息超过 `min_tokens` 时调用，短历史继续用抽取式；
//! - 结果按「会话 + 被折叠消息内容 + 预算」缓存，避免同一次 run 的多步重复调用；
//! - 调用失败或结果为空时返回 None，调用方回退抽取式摘要，不阻断对话。

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::domain::llm::{
    ChatMessage, ChatModel, ChatRequest, Role, SummaryStrategy, collect, escape_context_delimiters,
    estimate_text_tokens,
};

use super::context::truncate_to_tokens;

/// 摘要器系统提示：只做压缩，不回答问题。
const SUMMARY_SYSTEM: &str = "你是对话摘要器。把给定的较早对话压缩成简洁要点，保留事实、决定、偏好与未完成事项；\
不要编造，不要回答问题，只输出摘要正文。";

/// 送模转录的最大 token：超出时从最早消息开始裁剪，保留较新上下文。
const MAX_TRANSCRIPT_TOKENS: i64 = 6000;

/// 模型语义摘要：带进程内缓存。
pub struct LlmSummaryStrategy {
    model: Arc<dyn ChatModel>,
    cache: Mutex<HashMap<u64, String>>,
    /// 低于该 token 数的历史不调用模型
    min_tokens: i64,
    /// 摘要正文上限
    max_tokens: usize,
}

impl LlmSummaryStrategy {
    /// 绑定模型与闸门。
    pub fn new(model: Arc<dyn ChatModel>, min_tokens: i64, max_tokens: usize) -> Self {
        Self {
            model,
            cache: Mutex::new(HashMap::new()),
            min_tokens,
            max_tokens,
        }
    }
}

#[async_trait]
impl SummaryStrategy for LlmSummaryStrategy {
    async fn summarize(
        &self,
        conversation_id: i64,
        dropped: &[ChatMessage],
        max_tokens: usize,
    ) -> Option<String> {
        let budget = max_tokens.min(self.max_tokens);
        if dropped.is_empty() || budget == 0 {
            return None;
        }
        let dropped_tokens: i64 = dropped
            .iter()
            .map(|message| estimate_text_tokens(&message.content))
            .sum();
        if dropped_tokens < self.min_tokens {
            return None;
        }
        let key = cache_key(conversation_id, dropped, budget);
        if let Some(cached) = self
            .cache
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
        {
            return Some(cached);
        }

        let request = ChatRequest {
            model: None,
            system: Some(SUMMARY_SYSTEM.to_string()),
            messages: vec![ChatMessage {
                role: Role::User,
                content: render_transcript(dropped),
            }],
            tools: Vec::new(),
            rounds: Vec::new(),
            temperature: Some(0.2),
            max_tokens: Some(u32::try_from(budget).unwrap_or(u32::MAX)),
        };
        let stream = match self.model.stream(request).await {
            Ok(stream) => stream,
            Err(error) => {
                tracing::warn!(%error, "语义摘要调用失败，回退抽取式");
                return None;
            }
        };
        let completion = match collect(stream).await {
            Ok(completion) => completion,
            Err(error) => {
                tracing::warn!(%error, "语义摘要流失败，回退抽取式");
                return None;
            }
        };
        let text = completion.content.trim();
        if text.is_empty() {
            return None;
        }
        let body = truncate_to_tokens(text, i64::try_from(budget).unwrap_or(i64::MAX));
        let content = format!(
            "<conversation_summary>\n{}\n</conversation_summary>",
            escape_context_delimiters(&body)
        );
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(key, content.clone());
        }
        Some(content)
    }
}

/// 缓存键：会话、预算与被折叠消息的内容指纹。
///
/// 同一 run 内历史不变，多步装配会命中；历史变化时指纹随之失效。
fn cache_key(conversation_id: i64, dropped: &[ChatMessage], max_tokens: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    conversation_id.hash(&mut hasher);
    max_tokens.hash(&mut hasher);
    for message in dropped {
        message.role.as_str().hash(&mut hasher);
        message.content.hash(&mut hasher);
    }
    hasher.finish()
}

/// 转录为带角色标签的纯文本，超长时从最早消息裁剪。
fn render_transcript(dropped: &[ChatMessage]) -> String {
    let mut lines = Vec::with_capacity(dropped.len());
    for message in dropped.iter().rev() {
        let label = match message.role {
            Role::User => "用户",
            Role::Assistant => "助手",
            Role::System => "系统",
            Role::Tool => "工具",
        };
        lines.push(format!("{label}：{}", message.content.trim()));
    }
    lines.reverse();
    let mut transcript = lines.join("\n\n");
    while estimate_text_tokens(&transcript) > MAX_TRANSCRIPT_TOKENS {
        let remove = transcript.find("\n\n").unwrap_or(0);
        if remove == 0 {
            transcript = truncate_to_tokens(&transcript, MAX_TRANSCRIPT_TOKENS);
            break;
        }
        transcript = transcript[remove + 2..].to_string();
    }
    transcript
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures_util::Stream;

    use crate::domain::llm::{ChatEvent, ChatEventStream, ModelError, TokenUsage};

    use super::*;

    /// 逐次返回固定摘要的模型桩。
    struct EchoModel {
        answer: String,
        calls: AtomicUsize,
    }

    impl EchoModel {
        fn new(answer: &str) -> Self {
            Self {
                answer: answer.to_string(),
                calls: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl ChatModel for EchoModel {
        async fn stream(&self, _request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let events: Vec<Result<ChatEvent, ModelError>> = vec![
                Ok(ChatEvent::ContentDelta(self.answer.clone())),
                Ok(ChatEvent::End {
                    model: Some("stub".to_string()),
                    usage: TokenUsage::default(),
                    finish_reason: Some("stop".to_string()),
                    content: None,
                    reasoning: None,
                }),
            ];
            let stream: Pin<Box<dyn Stream<Item = Result<ChatEvent, ModelError>> + Send>> =
                Box::pin(futures_util::stream::iter(events));
            Ok(stream)
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub"
        }
    }

    fn history() -> Vec<ChatMessage> {
        vec![
            ChatMessage {
                role: Role::User,
                content: "我们决定使用 PostgreSQL".to_string(),
            },
            ChatMessage {
                role: Role::Assistant,
                content: "好的，记录了该决定".to_string(),
            },
        ]
    }

    #[tokio::test]
    async fn summarizes_and_caches_repeated_history() {
        let model = Arc::new(EchoModel::new("决定使用 PostgreSQL"));
        let strategy = LlmSummaryStrategy::new(model.clone(), 1, 200);
        let first = strategy.summarize(7, &history(), 200).await.unwrap();
        assert!(first.contains("<conversation_summary>"));
        assert!(first.contains("决定使用 PostgreSQL"));
        let second = strategy.summarize(7, &history(), 200).await.unwrap();
        assert_eq!(first, second);
        assert_eq!(model.calls.load(Ordering::SeqCst), 1, "相同历史应命中缓存");
    }

    #[tokio::test]
    async fn skips_below_min_tokens_and_zero_budget() {
        let model = Arc::new(EchoModel::new("不该被调用"));
        let strategy = LlmSummaryStrategy::new(model.clone(), 10_000, 200);
        assert!(strategy.summarize(7, &history(), 200).await.is_none());
        let strategy = LlmSummaryStrategy::new(model.clone(), 1, 200);
        assert!(strategy.summarize(7, &history(), 0).await.is_none());
        assert_eq!(model.calls.load(Ordering::SeqCst), 0);
    }
}
