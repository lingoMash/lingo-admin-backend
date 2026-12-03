//! LLM 领域契约：模型调用端口、会话仓储、运行状态机与理解层纯函数。
//!
//! 分层约束：`api → service → domain ← infra`。本模块不依赖数据库、网络与框架运行时，
//! 纯函数（决策、意图、暴露面）可直接单测。文件按关注点拆分：
//! `model`（模型与消息）、`conversation`（会话模型）、`repo`（仓储端口）、
//! `run`（状态机与决策）、`run_repo`（运行与步骤仓储）、`intent`（理解层）、`tool`（工具暴露面）。

// 模型适配器由 llm-genai feature 决定：未启用时领域契约暂无构造方。
#![cfg_attr(not(feature = "llm-genai"), allow(dead_code))]
// 对外契约在 L3.2 接线前，部分条目仓内暂无调用方；重导出即为公开面，不按未使用处理。
#![allow(unused_imports)]

mod agent;
mod conversation;
mod intent;
mod memory;
mod model;
mod model_catalog;
mod model_repo;
mod observability;
mod query;
mod repo;
mod run;
mod run_repo;
mod tool;

pub use agent::{
    Agent, AgentDraft, AgentRepository, AgentStatus, AgentVersion, AgentVersionDraft,
    AgentVersionSnapshot, AgentVersionStatus, DEFAULT_AGENT_CODE, LLM_WIKI_AGENT_CODE,
};
pub use conversation::{
    Conversation, ConversationMessage, DEFAULT_CONVERSATION_TITLE, MAX_ATTACHMENT_NAME_CHARS,
    MAX_TITLE_CHARS, MessageAttachment,
};
pub use intent::{
    CONTEXT_DATA_POLICY, EN_US_LANGUAGE_DIRECTIVE, IntentHint, IntentKind, Relevance,
    TOOL_DATA_SAFETY_NOTICE, ZH_CN_LANGUAGE_DIRECTIVE, compose_system_prompt,
    is_relevant_completion, language_directive, understand_intent,
};
pub use memory::{
    MemoryKind, MemoryPage, MemoryRecord, MemoryRejection, MemoryRepository, MemoryScopeKind,
    MemorySource, MemoryStatus, NewMemory, conflict_slot, extract_keywords, is_expired,
    is_explicit_memory_request, normalize_dedupe_key, redact_snapshot_text, render_memory_block,
    rrf_fuse, score_memory, screen_memory_content, select_memories, select_ranked,
    take_within_token_budget,
};
pub use model::{
    ChatEvent, ChatEventStream, ChatMessage, ChatModel, ChatRequest, Compaction, Completion,
    ModelError, ModelErrorKind, RetryPolicy, Role, SummaryStrategy, TokenUsage, ToolCall, collect,
    compact, escape_context_delimiters, estimate_text_tokens, estimate_tokens,
};
pub use model_catalog::{ModelCatalog, ModelSpec};
pub use model_repo::ModelRepository;
pub use observability::{QueueMetrics, cost_micros};
pub use query::{
    ConversationPage, MessagePage, MessageRecord, RunQuery, RunStepDetail, RunSummary,
    RunSummaryPage, UsageGroupBy, UsageItem, UsageQuery, UsageSummary, UsageTotals,
};
pub use repo::{AttachmentInput, ConversationRepository};
pub use run::{
    NextAction, RunCounters, RunLimits, RunSnapshot, RunState, RunStatus, StepKind, StopReason,
    ToolResult, ToolResultBudget, ToolRound, ToolRoundPrune, decide_next, prune_tool_rounds,
    should_stop,
};
pub use run_repo::{
    NewRun, RecoveredRun, RunRecord, RunRepository, StepInput, StoredStep, rebuild_from_steps,
};
pub use tool::{
    RiskPolicy, ToolDef, ToolRisk, build_tool_hint, classify_risk, exposed_tools, tool_group,
    tool_group_label,
};
