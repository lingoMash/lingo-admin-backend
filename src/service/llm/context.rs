//! 上下文装配：把 system、记忆、工作记忆、历史与工具收敛为一次模型输入。
//!
//! 边界：
//! - 历史读取是唯一 I/O；排序、预算、截断与渲染都是纯函数，可直接单测；
//! - system 只在这里合成，动态数据一律放在 user / tool 消息；
//! - 记忆与工作记忆不落库，只对本次模型调用生效。

use serde_json::json;

use crate::domain::llm::{
    ChatMessage, ConversationRepository, Role, ToolDef, ToolResultBudget, ToolRound,
    ToolRoundPrune, compact, compose_system_prompt, estimate_text_tokens, estimate_tokens,
    prune_tool_rounds,
};
use crate::service::llm::conversation::ConversationService;

/// 每次调用模型携带的最近消息条数。
pub const CONTEXT_MESSAGE_LIMIT: i64 = 20;

/// 上一轮回复与用户意图不匹配时追加的系统提示。
pub const RETRY_DIRECTIVE: &str =
    "上一次回复没有直接给出用户要的结果。请直接回答或调用合适的工具，不要寒暄或改换话题。";

/// 一次上下文装配的输入。
pub struct ContextInput<'a> {
    /// 会话 id
    pub conversation_id: i64,
    /// 历史 token 预算；0 表示不压缩
    pub token_budget: i64,
    /// 静态系统提示
    pub system_prompt: &'a str,
    /// 是否因上一轮回复不相关而重试
    pub retry: bool,
    /// 记忆注入块；为空表示不注入
    pub memory_block: Option<&'a str>,
    /// 工作记忆块；为空表示不注入
    pub working_state: Option<&'a str>,
    /// 本轮模型可见工具
    pub tools: &'a [ToolDef],
    /// 已完成的工具轮次
    pub rounds: &'a [ToolRound],
    /// 单条工具结果 token 上限
    pub tool_result_max_tokens: usize,
    /// 全部工具结果 token 总上限
    pub tool_result_total_tokens: usize,
    /// 最多保留的完整工具轮次数
    pub tool_result_max_rounds: usize,
}

/// 装配结果：system、消息与结构化元数据。
pub struct BuiltContext {
    /// 合成后的系统提示；策略句保证通常非空
    pub system: Option<String>,
    /// 历史 + 记忆 + 工作记忆
    pub messages: Vec<ChatMessage>,
    /// 剪枝后的工具轮次
    pub rounds: Vec<ToolRound>,
    /// 段 token、记忆 / 摘要 / 工作记忆标记
    pub meta: serde_json::Value,
}

/// 上下文装配器：历史读取异步，后续排序与渲染走纯函数。
pub struct ContextBuilder<'a> {
    repo: &'a dyn ConversationRepository,
}

impl<'a> ContextBuilder<'a> {
    /// 绑定会话仓储。
    pub fn new(repo: &'a dyn ConversationRepository) -> Self {
        Self { repo }
    }

    /// 装配一次模型输入。
    pub async fn build(&self, input: ContextInput<'_>) -> anyhow::Result<BuiltContext> {
        let mut messages = ConversationService::new(self.repo)
            .recent_context(input.conversation_id, CONTEXT_MESSAGE_LIMIT)
            .await?;
        let compaction = compact(&mut messages, input.token_budget);
        if compaction.is_compacted() {
            tracing::debug!(
                conversation_id = input.conversation_id,
                dropped = compaction.dropped,
                estimated_tokens = compaction.estimated_tokens,
                "上下文超出预算，已折叠为摘要"
            );
        }
        if let Some(block) = input.memory_block.filter(|block| !block.trim().is_empty()) {
            prepend_to_last_user(&mut messages, block);
        }
        if let Some(block) = input.working_state.filter(|block| !block.trim().is_empty()) {
            append_to_last_message(&mut messages, block);
        }
        let base = if input.retry {
            format!("{}\n\n{RETRY_DIRECTIVE}", input.system_prompt.trim())
        } else {
            input.system_prompt.to_string()
        };
        let system = compose_system_prompt(&base, !input.tools.is_empty());
        let rounds = prune_tool_rounds(
            input.rounds,
            ToolResultBudget {
                max_result_tokens: input.tool_result_max_tokens,
                total_tokens: input.tool_result_total_tokens,
                max_rounds: input.tool_result_max_rounds,
            },
        );
        let meta = context_meta(
            &system,
            &messages,
            input.tools,
            &rounds,
            input.memory_block,
            input.working_state,
        );
        Ok(BuiltContext {
            system: (!system.is_empty()).then_some(system),
            messages,
            rounds: rounds.rounds,
            meta,
        })
    }
}

/// 把记忆块前置到本轮触发的最后一条用户消息。
///
/// 记忆是数据，放在 user 消息内而不是 system：既符合指令层级，也避免每轮
/// 改变 system 前缀。没有用户消息时补一条，保证块不丢失。
fn prepend_to_last_user(messages: &mut Vec<ChatMessage>, block: &str) {
    let block = block.trim();
    if block.is_empty() {
        return;
    }
    if let Some(message) = messages
        .iter_mut()
        .rev()
        .find(|message| message.role == Role::User)
    {
        message.content = format!("{block}\n\n{}", message.content.trim_start());
        return;
    }
    messages.push(ChatMessage {
        role: Role::User,
        content: block.to_string(),
    });
}

/// 把工作记忆附加到本轮最后一条消息尾部。
///
/// 工作记忆是数据，角色不变；用独立分隔段附加，不覆盖原消息正文。
/// 没有消息时补一条 user 消息，保证状态不丢失。
fn append_to_last_message(messages: &mut Vec<ChatMessage>, block: &str) {
    let block = block.trim();
    if block.is_empty() {
        return;
    }
    if let Some(message) = messages.last_mut() {
        message.content = format!("{}\n\n{block}", message.content.trim_end());
        return;
    }
    messages.push(ChatMessage {
        role: Role::User,
        content: block.to_string(),
    });
}

/// 记录本次上下文装配的结构化元数据：只记 token 估算与标记，不记正文。
fn context_meta(
    system: &str,
    messages: &[ChatMessage],
    tools: &[ToolDef],
    pruned: &ToolRoundPrune,
    memory_block: Option<&str>,
    working_state: Option<&str>,
) -> serde_json::Value {
    let system_tokens = estimate_text_tokens(system);
    let memory_tokens = memory_block.map(estimate_text_tokens).unwrap_or(0);
    let message_tokens = estimate_tokens(messages);
    let history_tokens = message_tokens.saturating_sub(memory_tokens);
    let working_tokens = working_state.map(estimate_text_tokens).unwrap_or(0);
    let tools_tokens: i64 = tools
        .iter()
        .map(|tool| {
            estimate_text_tokens(&tool.name)
                + estimate_text_tokens(&tool.description)
                + estimate_text_tokens(&tool.input_schema.to_string())
        })
        .sum();
    let tool_result_tokens: i64 = pruned
        .rounds
        .iter()
        .flat_map(|round| round.results.iter())
        .map(|result| estimate_text_tokens(&result.output))
        .sum();
    json!({
        "systemTokens": system_tokens,
        "memoryTokens": memory_tokens,
        "historyTokens": history_tokens,
        "workingTokens": working_tokens,
        "toolsTokens": tools_tokens,
        "toolResultTokens": tool_result_tokens,
        "toolRounds": pruned.rounds.len(),
        "toolRoundsDropped": pruned.dropped_rounds,
        "toolResultsTruncated": pruned.truncated_results,
        "estimatedTokens": system_tokens + message_tokens + tools_tokens + tool_result_tokens,
        "messageCount": messages.len(),
        "memoryPresent": memory_block.is_some(),
        "summaryPresent": messages
            .iter()
            .any(|message| message.content.starts_with("<conversation_summary>")),
        "workingStatePresent": working_state.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: Role, content: &str) -> ChatMessage {
        ChatMessage {
            role,
            content: content.to_string(),
        }
    }

    #[test]
    fn memory_block_prepends_to_last_user_message() {
        let mut messages = vec![
            message(Role::User, "第一问"),
            message(Role::Assistant, "第一答"),
            message(Role::User, "第二问"),
        ];
        prepend_to_last_user(&mut messages, "<memory_context>偏好中文</memory_context>");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].content, "第一问");
        assert!(messages[2].content.starts_with("<memory_context>"));
        assert!(messages[2].content.ends_with("第二问"));
    }

    #[test]
    fn memory_block_creates_user_message_when_missing() {
        let mut messages = vec![message(Role::Assistant, "旧回复")];
        prepend_to_last_user(&mut messages, "<memory_context>偏好中文</memory_context>");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].role, Role::User);
        assert_eq!(
            messages[1].content,
            "<memory_context>偏好中文</memory_context>"
        );
    }

    #[test]
    fn empty_memory_block_is_ignored() {
        let mut messages = vec![message(Role::User, "问题")];
        prepend_to_last_user(&mut messages, "   ");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, "问题");
    }

    #[test]
    fn working_state_appends_to_last_message() {
        let mut messages = vec![message(Role::Tool, "工具结果")];
        append_to_last_message(&mut messages, "<working_state>进度</working_state>");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, Role::Tool);
        assert!(messages[0].content.starts_with("工具结果"));
        assert!(
            messages[0]
                .content
                .ends_with("<working_state>进度</working_state>")
        );
    }

    #[test]
    fn context_meta_records_sections_and_flags() {
        let messages = vec![
            message(
                Role::User,
                "<conversation_summary>旧对话</conversation_summary>",
            ),
            message(
                Role::User,
                "<memory_context>偏好中文</memory_context>\n\n问题",
            ),
        ];
        let memory = "<memory_context>偏好中文</memory_context>";
        let working = "<working_state>目标：查一下用户</working_state>";
        let meta = context_meta(
            "你是助手",
            &messages,
            &[],
            &ToolRoundPrune::default(),
            Some(memory),
            Some(working),
        );
        assert_eq!(meta["memoryPresent"], true);
        assert_eq!(meta["summaryPresent"], true);
        assert_eq!(meta["workingStatePresent"], true);
        assert_eq!(meta["toolRounds"], 0);
        assert_eq!(meta["toolRoundsDropped"], 0);
        assert_eq!(meta["toolResultsTruncated"], 0);
        assert_eq!(meta["messageCount"], 2);
        assert!(meta["memoryTokens"].as_i64().unwrap() > 0);
        assert!(meta["historyTokens"].as_i64().unwrap() > 0);
        assert!(meta["workingTokens"].as_i64().unwrap() > 0);
        assert!(meta["estimatedTokens"].as_i64().unwrap() > 0);
    }
}
