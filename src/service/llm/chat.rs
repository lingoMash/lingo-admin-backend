//! 上下文装配与运行参数映射：把会话历史与配置收敛成一次模型调用的输入。
//!
//! 系统提示只在此处合成：静态角色来自配置，工具安全声明与重试纠偏按运行期状态追加。

use crate::config::LlmConfig;
use crate::domain::llm::{ChatMessage, ConversationRepository, RunLimits, compact};
use crate::service::llm::conversation::ConversationService;

/// 每次调用模型携带的最近消息条数。
pub const CONTEXT_MESSAGE_LIMIT: i64 = 20;

/// 读取最近消息并转为模型上下文（附件以名称占位进入正文）。
///
/// 估算 token 超过预算时把旧消息折叠为一条摘要消息；预算为 0 表示不压缩。
pub async fn assemble_messages(
    repo: &dyn ConversationRepository,
    conversation_id: i64,
    token_budget: i64,
) -> anyhow::Result<Vec<ChatMessage>> {
    let mut messages = ConversationService::new(repo)
        .recent_context(conversation_id, CONTEXT_MESSAGE_LIMIT)
        .await?;
    let compaction = compact(&mut messages, token_budget);
    if compaction.is_compacted() {
        tracing::debug!(
            conversation_id,
            dropped = compaction.dropped,
            estimated_tokens = compaction.estimated_tokens,
            "上下文超出预算，已折叠为摘要"
        );
    }
    Ok(messages)
}

/// 由 `[llm]` 配置生成单 run 上限；未配置的循环项沿用领域默认值。
pub fn run_limits(config: &LlmConfig) -> RunLimits {
    RunLimits {
        max_steps: config.max_steps,
        max_tool_calls: config.max_tool_calls,
        max_total_tokens: config.max_total_tokens,
        ..RunLimits::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_limits_follow_config_and_keep_domain_defaults() {
        let config = LlmConfig {
            max_steps: 5,
            max_tool_calls: 6,
            max_total_tokens: 7,
            ..LlmConfig::default()
        };
        let limits = run_limits(&config);
        assert_eq!(limits.max_steps, 5);
        assert_eq!(limits.max_tool_calls, 6);
        assert_eq!(limits.max_total_tokens, 7);
        // 未进入配置的循环项保持领域默认
        let defaults = RunLimits::default();
        assert_eq!(
            limits.max_repeated_tool_calls,
            defaults.max_repeated_tool_calls
        );
        assert_eq!(limits.max_empty_outputs, defaults.max_empty_outputs);
        assert_eq!(limits.max_retry_prompt, defaults.max_retry_prompt);
    }
}
