//! 模型调用的可观测性映射：span 字段与内容策略集中在同一文件。
//!
//! 字段命名对齐 OpenTelemetry GenAI 语义约定（`gen_ai.*`），但 `tracing` 宏的
//! 字段名必须是标识符，因此以 `gen_ai_xxx` 形式保留可检索前缀；对外导出
//! OTel 时只需在此文件完成一次名称映射。
//!
//! 内容策略：默认只记录长度与指纹；仅当 `llm.observability.capture_content`
//! 开启时才返回正文预览，避免 prompt / response 进入日志与 span。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use tracing::Span;

use crate::domain::llm::TokenUsage;

/// run 顶层 span：一次对话运行的全部模型与工具调用都在其下。
pub fn run_span(run_id: i64, user_id: i64, conversation_id: i64, trace_id: Option<&str>) -> Span {
    tracing::info_span!(
        "llm.run",
        run_id,
        user_id,
        conversation_id,
        trace_id = trace_id.unwrap_or("-"),
    )
}

/// step span：一次模型调用或一次工具执行。
pub fn step_span(seq: u32, kind: &str) -> Span {
    tracing::info_span!("llm.step", seq, kind)
}

/// 模型调用 span：usage 与延迟在调用结束后补记。
pub fn model_call_span(provider: &str, model: &str) -> Span {
    tracing::info_span!(
        "llm.model.call",
        gen_ai_operation_name = "chat",
        gen_ai_provider_name = provider,
        gen_ai_request_model = model,
        gen_ai_usage_input_tokens = tracing::field::Empty,
        gen_ai_usage_output_tokens = tracing::field::Empty,
        latency_ms = tracing::field::Empty,
        first_token_ms = tracing::field::Empty,
    )
}

/// 工具执行 span：一轮可能包含多个调用，批次大小作为字段。
pub fn tool_invoke_span(batch: usize) -> Span {
    tracing::info_span!("tool.invoke", batch)
}

/// 调用结束后补记用量与延迟。
pub fn record_model_usage(
    span: &Span,
    usage: &TokenUsage,
    latency_ms: i64,
    first_token_ms: Option<i64>,
) {
    span.record("gen_ai_usage_input_tokens", usage.input);
    span.record("gen_ai_usage_output_tokens", usage.output);
    span.record("latency_ms", latency_ms);
    if let Some(first_token_ms) = first_token_ms {
        span.record("first_token_ms", first_token_ms);
    }
}

/// 正文指纹：长度 + 稳定哈希，用于在不记录正文时仍可比对同一次回复。
pub fn content_fingerprint(text: &str) -> (usize, u64) {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    (text.chars().count(), hasher.finish())
}

/// 稳定内容哈希：SHA-256 前 16 位十六进制，跨进程与 Rust 版本可复现。
///
/// 记忆快照回放依赖该哈希校验渲染块，不能使用 `DefaultHasher`（其算法不保证长期稳定）。
pub fn stable_content_hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(text.as_bytes());
    hex::encode(digest)[..16].to_string()
}

/// 正文预览：仅显式开启采集时返回原文，否则返回 None。
pub fn content_preview(text: &str, capture_content: bool) -> Option<&str> {
    capture_content.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_stable_and_length_is_in_chars() {
        let (len, hash) = content_fingerprint("你好");
        assert_eq!(len, 2, "长度按字符而不是字节");
        assert_eq!(hash, content_fingerprint("你好").1);
        assert_ne!(hash, content_fingerprint("你好！").1);
    }

    #[test]
    fn stable_content_hash_is_hex_and_deterministic() {
        let hash = stable_content_hash("<memory_context>偏好中文</memory_context>");
        assert_eq!(hash.len(), 16);
        assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(
            hash,
            stable_content_hash("<memory_context>偏好中文</memory_context>")
        );
        assert_ne!(
            hash,
            stable_content_hash("<memory_context>偏好英文</memory_context>")
        );
    }

    #[test]
    fn preview_only_when_capture_enabled() {
        assert_eq!(content_preview("正文", false), None);
        assert_eq!(content_preview("正文", true), Some("正文"));
    }

    #[test]
    fn spans_and_usage_can_be_created_without_collector() {
        // 无订阅者时 span 为 no-op，构造与补记不得 panic
        let span = run_span(1, 2, 3, Some("trace-1"));
        let step = step_span(1, "model_call");
        let model = model_call_span("stub", "stub-model");
        let tool = tool_invoke_span(2);
        record_model_usage(
            &model,
            &TokenUsage {
                input: 3,
                output: 2,
                total: 5,
            },
            12,
            Some(4),
        );
        drop((span, step, tool));
    }
}
