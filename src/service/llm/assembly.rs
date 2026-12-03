//! run 装配：把在线入口与恢复入口的差异收敛为一次构造。
//!
//! 边界：
//! - 只做纯构造，不读库、不鉴权、不发事件；入口各自负责授权与持久化前置；
//! - 记忆与工具桥的接线只在此处定义，避免两个入口各写一份；
//! - 单 run 上限一律取 run 记录快照，避免运行中改配置导致判定口径漂移。

use std::sync::Arc;
use std::time::Duration;

use crate::config::LlmConfig;
use crate::domain::llm::{
    AgentVersionSnapshot, ChatModel, Conversation, ConversationRepository,
    DEFAULT_CONVERSATION_TITLE, MemoryRepository, ModelCatalog, RunRecord, RunRepository,
    SummaryStrategy,
};
use crate::domain::{
    KbEmbedder, KnowledgeRepository, OutputContract, RoleRepository, ToolMode, ToolRepository,
};
use crate::infra::export::{TraceExporter, build_exporter};
use crate::service::access::CallerContext;
use crate::service::llm::chat;
use crate::service::llm::memory::{
    MemoryPort, MemoryReader, MemoryService, MemoryWriter, SessionMemory,
};
use crate::service::llm::policy;
use crate::service::llm::rag::{KnowledgePort, SessionKnowledge};
use crate::service::llm::runner::{RunJob, RunSink};
use crate::service::llm::summary::LlmSummaryStrategy;
use crate::service::llm::tool_bridge::{
    GatewayInvoker, KbScopedInvoker, ToolBridge, ToolInvoker, ToolPort, allows_tool,
};
use crate::state::AppState;

/// 装配一次 run 所需的稳定依赖：不随单个 run 变化。
pub struct RunDeps {
    /// 模型调用入口
    pub model: Arc<dyn ChatModel>,
    /// 会话仓储：上下文读取与助手消息落库
    pub conversations: Arc<dyn ConversationRepository>,
    /// 运行仓储：起跑、步骤、续租与终态
    pub runs: Arc<dyn RunRepository>,
    /// 工具仓储：暴露面读取
    pub tools: Arc<dyn ToolRepository>,
    /// 工具执行入口
    pub invoker: Arc<dyn ToolInvoker>,
    /// 长期记忆仓储
    pub memories: Arc<dyn MemoryRepository>,
    /// 知识库仓储：预检索注入；测试装配可为空
    pub knowledge: Option<Arc<dyn KnowledgeRepository>>,
    /// 角色仓储：知识检索授权判定；测试装配可为空
    pub roles: Option<Arc<dyn RoleRepository>>,
    /// 文本嵌入：向量 / 混合记忆检索使用；未启用时降级为关键词
    pub embedder: Option<Arc<dyn KbEmbedder>>,
    /// 链路导出器：为空时不外发
    pub exporter: Option<Arc<dyn TraceExporter>>,
    /// LLM 配置
    pub config: Arc<LlmConfig>,
    /// 模型清单：为空时按适配器默认模型与全局单价运行
    pub catalog: Option<Arc<ModelCatalog>>,
}

impl RunDeps {
    /// 从装配根取用同一批仓储与基础设施。
    pub fn from_state(state: &AppState, model: Arc<dyn ChatModel>) -> Self {
        Self {
            model,
            conversations: state.repos.conversations.clone(),
            runs: state.repos.runs.clone(),
            tools: state.repos.tools.clone(),
            invoker: Arc::new(GatewayInvoker::from_state(state)),
            memories: state.repos.memories.clone(),
            knowledge: Some(state.repos.knowledge.clone()),
            roles: Some(state.repos.roles.clone()),
            embedder: state.kb_embedder.clone(),
            exporter: build_exporter(&state.config.llm.export),
            config: Arc::new(state.config.llm.clone()),
            catalog: state.llm_catalog.clone(),
        }
    }
}

/// 单次 run 的差异输入：身份、触发消息与事件出口。
pub struct RunInput {
    /// 已创建或已领取的运行记录
    pub record: RunRecord,
    /// 所属会话
    pub conversation: Conversation,
    /// 触发本轮的用户文本
    pub user_text: String,
    /// 来源用户消息 id；记忆写入据此回溯
    pub source_message_id: Option<i64>,
    /// 调用者上下文
    pub caller: CallerContext,
    /// 事件出口：在线连接或恢复日志
    pub sink: Arc<dyn RunSink>,
    /// 租约持有者标识
    pub worker_id: String,
    /// 租约时长（秒）
    pub lease_seconds: i64,
    /// 已渲染的提示词；为空时使用配置兜底
    pub rendered_prompt: Option<crate::domain::RenderedPrompt>,
    /// 固定的 Agent 版本快照；为空表示旧路径
    pub agent: Option<AgentVersionSnapshot>,
    /// 调用者界面语言（BCP 47）；用于追加回答语言约束
    pub locale: Option<String>,
}

/// run 装配器：把稳定依赖与单次输入合成为 [`RunJob`]。
pub struct RunAssembler {
    deps: RunDeps,
}

impl RunAssembler {
    /// 绑定稳定依赖。
    pub fn new(deps: RunDeps) -> Self {
        Self { deps }
    }

    /// 从装配根构造：入口只需提供模型入口。
    pub fn from_state(state: &AppState, model: Arc<dyn ChatModel>) -> Self {
        Self::new(RunDeps::from_state(state, model))
    }

    /// 合成一次 run 的全部输入；不读库、不鉴权，因此不会失败。
    pub fn assemble(&self, input: RunInput) -> RunJob {
        let RunInput {
            record,
            conversation,
            user_text,
            source_message_id,
            caller,
            sink,
            worker_id,
            lease_seconds,
            rendered_prompt,
            agent,
            locale,
        } = input;
        let config = self.deps.config.as_ref();
        // 入口未提供渲染结果时回退配置；提示词管理未接线时的默认行为
        let rendered = rendered_prompt.unwrap_or_else(|| {
            crate::domain::RenderedPrompt::fallback(config.system_prompt.clone())
        });

        // 记忆未启用时不注入、不暴露 `memory.save`：模型看不到该工具
        let memory = config.memory.enabled.then(|| {
            Arc::new(SessionMemory::new(
                Arc::new(MemoryService::new(
                    self.deps.memories.clone(),
                    config.memory.clone(),
                    self.deps.embedder.clone(),
                )),
                record.user_id,
                conversation.id,
                source_message_id,
                &user_text,
            ))
        });
        let memory_port: Option<Arc<dyn MemoryPort>> =
            memory.clone().map(|memory| memory as Arc<dyn MemoryPort>);

        // 岗位 Agent 始终启用渐进披露；全局默认助手由配置决定
        let progressive = rendered.post_id.is_some() || config.progressive_tools;
        let output_contract = OutputContract {
            schema: rendered.output_schema.clone(),
            tool_mode: rendered.tool_mode,
        };
        let mut whitelist = merge_tool_whitelists(
            rendered.tool_whitelist.clone(),
            agent
                .as_ref()
                .and_then(|agent| agent.tool_whitelist.clone()),
        );
        // 工具策略 none：不向模型暴露任何工具（含内置记忆工具与知识库预检索）
        if output_contract.tool_mode == ToolMode::None {
            whitelist = Some(Vec::new());
        }
        // 预检索只在配置开启且白名单允许 `kb.search` 时接线：Agent 收窄的能力不被绕过
        let rag_enabled = config.rag.enabled && allows_tool(whitelist.as_deref(), "kb.search");
        let invoker: Arc<dyn ToolInvoker> =
            match agent.as_ref().and_then(|agent| agent.kb_space_limit()) {
                Some(space_ids) => Arc::new(KbScopedInvoker::new(
                    self.deps.invoker.clone(),
                    space_ids.to_vec(),
                )),
                None => self.deps.invoker.clone(),
            };
        let mut bridge = ToolBridge::new(
            self.deps.tools.clone(),
            invoker,
            caller.clone(),
            policy::risk_policy(config),
            policy::tool_limits(config),
        )
        .with_whitelist(whitelist)
        .with_progressive(progressive);
        if let Some(session) = memory.as_ref() {
            bridge = bridge
                .with_memory(session.clone() as Arc<dyn MemoryWriter>)
                .with_memory_reader(session.clone() as Arc<dyn MemoryReader>);
        }
        let knowledge: Option<Arc<dyn KnowledgePort>> = match (
            rag_enabled,
            self.deps.knowledge.clone(),
            self.deps.roles.clone(),
        ) {
            (true, Some(knowledge), Some(roles)) => Some(Arc::new(SessionKnowledge::new(
                knowledge,
                roles,
                self.deps.tools.clone(),
                self.deps.embedder.clone(),
                caller.clone(),
                agent
                    .as_ref()
                    .and_then(|agent| agent.kb_space_limit())
                    .map(|ids| ids.to_vec()),
                config.rag.retrieval,
                config.rag.min_similarity,
                config.rag.limit,
                config.rag.max_tokens,
                record.id,
            )) as Arc<dyn KnowledgePort>),
            _ => None,
        };

        let summarizer: Option<Arc<dyn SummaryStrategy>> = config.summary.enabled.then(|| {
            Arc::new(LlmSummaryStrategy::new(
                self.deps.model.clone(),
                config.summary.min_tokens,
                config.summary.max_tokens,
            )) as Arc<dyn SummaryStrategy>
        });

        RunJob {
            run_id: record.id,
            user_id: record.user_id,
            conversation_id: record.conversation_id,
            user_text,
            title_pending: conversation.title == DEFAULT_CONVERSATION_TITLE,
            model: self.deps.model.clone(),
            repo: self.deps.conversations.clone(),
            run_repo: Some(self.deps.runs.clone()),
            worker_id,
            lease_seconds,
            sink,
            bridge: Some(Arc::new(bridge) as Arc<dyn ToolPort>),
            memory: memory_port,
            knowledge,
            summarizer,
            exporter: self.deps.exporter.clone(),
            context_token_budget: config.context_token_budget,
            tool_result_max_tokens: config.tool_result_max_tokens,
            tool_result_total_tokens: config.tool_result_total_tokens,
            tool_result_max_rounds: config.tool_result_max_rounds,
            caller,
            limits: record.apply_limits(chat::run_limits(config)),
            timeout: Duration::from_secs(config.timeout_seconds.max(1)),
            system_prompt: rendered.system,
            output_contract,
            locale,
            user_prompt: rendered.user,
            prompt_version: rendered.version_id,
            working_state_enabled: config.working_state_enabled,
            last_error: record.last_error.clone(),
            model_name: agent
                .as_ref()
                .and_then(|agent| agent.model_name())
                .map(str::to_string),
            catalog: self.deps.catalog.clone(),
            temperature: agent
                .as_ref()
                .and_then(|agent| agent.temperature())
                .or(config.temperature),
            max_tokens: agent
                .as_ref()
                .and_then(|agent| agent.max_tokens())
                .or(config.max_tokens),
            trace_id: record.trace_id.clone(),
            observability: config.observability.clone(),
        }
    }
}

/// 合并提示词白名单与 Agent 白名单：两者都限制时取交集。
fn merge_tool_whitelists(
    prompt: Option<Vec<String>>,
    agent: Option<Vec<String>>,
) -> Option<Vec<String>> {
    match (prompt, agent) {
        (None, None) => None,
        (Some(list), None) | (None, Some(list)) => Some(list),
        (Some(prompt), Some(agent)) => Some(intersect_entries(&prompt, &agent)),
    }
}

/// 两个白名单条目的交集；无重叠返回 None，有重叠返回更窄的条目。
fn intersect_entry(left: &str, right: &str) -> Option<String> {
    match (left.strip_suffix(".*"), right.strip_suffix(".*")) {
        (Some(left_prefix), Some(right_prefix)) => {
            if left_prefix.starts_with(right_prefix) {
                Some(format!("{left_prefix}.*"))
            } else if right_prefix.starts_with(left_prefix) {
                Some(format!("{right_prefix}.*"))
            } else {
                None
            }
        }
        (Some(prefix), None) => right
            .starts_with(&format!("{prefix}."))
            .then(|| right.to_string()),
        (None, Some(prefix)) => left
            .starts_with(&format!("{prefix}."))
            .then(|| left.to_string()),
        (None, None) => (left == right).then(|| left.to_string()),
    }
}

/// 两组白名单条目的交集，去重并保持顺序。
fn intersect_entries(prompt: &[String], agent: &[String]) -> Vec<String> {
    let mut entries = Vec::new();
    for agent_entry in agent {
        for prompt_entry in prompt {
            if let Some(entry) = intersect_entry(agent_entry, prompt_entry)
                && !entries.iter().any(|existing| existing == &entry)
            {
                entries.push(entry);
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use chrono::Utc;

    use super::*;
    use crate::config::LlmMemoryConfig;
    use crate::domain::llm::{
        AttachmentInput, ChatEventStream, ChatRequest, ConversationMessage, ModelError, Role,
        RunCounters, RunStatus, StopReason,
    };
    use crate::domain::{Tool, ToolModulePage, ToolPageQuery};

    /// 装配阶段不会调用模型。
    struct NullModel;

    #[async_trait]
    impl ChatModel for NullModel {
        async fn stream(&self, _request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            unreachable!("装配测试不应调用模型")
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub"
        }
    }

    /// 会话仓储桩：装配阶段不会读写。
    struct NullConversations;

    #[async_trait]
    impl ConversationRepository for NullConversations {
        async fn list_by_user(&self, _user_id: i64) -> anyhow::Result<Vec<Conversation>> {
            Ok(Vec::new())
        }

        async fn find(&self, _user_id: i64, _id: i64) -> anyhow::Result<Option<Conversation>> {
            Ok(None)
        }

        async fn create(&self, _user_id: i64, _title: &str) -> anyhow::Result<Conversation> {
            anyhow::bail!("装配测试不应创建会话")
        }

        async fn delete(&self, _user_id: i64, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn append_message_with_attachments(
            &self,
            _conversation_id: i64,
            _role: Role,
            _content: &str,
            _attachments: &[AttachmentInput],
        ) -> anyhow::Result<ConversationMessage> {
            anyhow::bail!("装配测试不应写入消息")
        }

        async fn recent_messages(
            &self,
            _conversation_id: i64,
            _limit: i64,
        ) -> anyhow::Result<Vec<ConversationMessage>> {
            Ok(Vec::new())
        }

        async fn update_title_if_default(
            &self,
            _conversation_id: i64,
            _title: &str,
            _default_title: &str,
        ) -> anyhow::Result<bool> {
            Ok(false)
        }
    }

    /// 运行仓储桩：装配阶段不会读写。
    struct NullRuns;

    #[async_trait]
    impl RunRepository for NullRuns {
        async fn create(&self, _input: crate::domain::llm::NewRun) -> anyhow::Result<RunRecord> {
            anyhow::bail!("装配测试不应创建运行")
        }

        async fn create_running(
            &self,
            _input: crate::domain::llm::NewRun,
            _owner: &str,
            _lease_seconds: i64,
        ) -> anyhow::Result<RunRecord> {
            anyhow::bail!("装配测试不应创建运行")
        }

        async fn load(&self, _run_id: i64) -> anyhow::Result<Option<RunRecord>> {
            Ok(None)
        }

        async fn claim(
            &self,
            _owner: &str,
            _limit: i64,
            _lease_seconds: i64,
        ) -> anyhow::Result<Vec<RunRecord>> {
            Ok(Vec::new())
        }

        async fn claim_retries(
            &self,
            _owner: &str,
            _limit: i64,
            _lease_seconds: i64,
        ) -> anyhow::Result<Vec<RunRecord>> {
            Ok(Vec::new())
        }

        async fn reschedule_expired(
            &self,
            _backoff_base_secs: u64,
            _backoff_max_secs: u64,
        ) -> anyhow::Result<u64> {
            Ok(0)
        }

        async fn dead_letter_exhausted(&self) -> anyhow::Result<u64> {
            Ok(0)
        }

        async fn start(
            &self,
            _run_id: i64,
            _owner: &str,
            _lease_seconds: i64,
        ) -> anyhow::Result<Option<RunRecord>> {
            Ok(None)
        }

        async fn renew_lease(
            &self,
            _run_id: i64,
            _owner: &str,
            _lease_seconds: i64,
        ) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn request_cancel(&self, _run_id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn finish(&self, _run_id: i64, _stop: StopReason) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn fail(&self, _run_id: i64, _message: &str) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn append_step(
            &self,
            _run_id: i64,
            _step: &crate::domain::llm::StepInput,
        ) -> anyhow::Result<RunCounters> {
            Ok(RunCounters::default())
        }

        async fn steps(&self, _run_id: i64) -> anyhow::Result<Vec<crate::domain::llm::StoredStep>> {
            Ok(Vec::new())
        }

        async fn queue_metrics(&self) -> anyhow::Result<crate::domain::llm::QueueMetrics> {
            Ok(crate::domain::llm::QueueMetrics::default())
        }
    }

    /// 工具仓储桩：暴露集合为空，便于断言内置工具是否追加。
    struct NullTools;

    #[async_trait]
    impl ToolRepository for NullTools {
        async fn list_registered(&self) -> anyhow::Result<Vec<Tool>> {
            Ok(Vec::new())
        }

        async fn page_grouped(&self, _query: &ToolPageQuery) -> anyhow::Result<ToolModulePage> {
            Ok(ToolModulePage::default())
        }

        async fn find_tool(&self, _id: i64) -> anyhow::Result<Option<Tool>> {
            Ok(None)
        }

        async fn find_by_name(&self, _name: &str) -> anyhow::Result<Option<Tool>> {
            Ok(None)
        }

        async fn list_for_user(&self, _user_id: i64) -> anyhow::Result<Vec<Tool>> {
            Ok(Vec::new())
        }

        async fn update_status(&self, _id: i64, _status: &str) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn delete(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }
    }

    /// 记忆仓储桩：装配阶段只被持有，不被读写。
    struct NullMemories;

    #[async_trait]
    impl crate::domain::llm::MemoryRepository for NullMemories {
        async fn insert(
            &self,
            _input: crate::domain::llm::NewMemory,
        ) -> anyhow::Result<crate::domain::llm::MemoryRecord> {
            anyhow::bail!("装配测试不应写入记忆")
        }

        async fn search(
            &self,
            _scope_kind: crate::domain::llm::MemoryScopeKind,
            _scope_id: i64,
            _keywords: &[String],
            _limit: i64,
        ) -> anyhow::Result<Vec<crate::domain::llm::MemoryRecord>> {
            Ok(Vec::new())
        }

        async fn expire_overdue(&self, _now: chrono::DateTime<Utc>) -> anyhow::Result<u64> {
            Ok(0)
        }

        async fn prune_scope(
            &self,
            _scope_kind: crate::domain::llm::MemoryScopeKind,
            _scope_id: i64,
            _keep: i64,
        ) -> anyhow::Result<u64> {
            Ok(0)
        }
    }

    /// 工具执行桩：装配阶段不会被调用。
    struct NullInvoker;

    #[async_trait]
    impl ToolInvoker for NullInvoker {
        async fn invoke(
            &self,
            _caller: &CallerContext,
            _name: &str,
            _params: &serde_json::Value,
        ) -> Result<serde_json::Value, crate::error::AppError> {
            Err(crate::error::AppError::Internal(anyhow::anyhow!(
                "装配测试不应调用工具"
            )))
        }
    }

    /// 事件出口桩：装配阶段不投递。
    struct NullSink;

    impl RunSink for NullSink {
        fn emit(&self, _event: crate::service::llm::runner::RunEvent) {}
    }

    fn caller() -> CallerContext {
        CallerContext {
            user_id: 7,
            dept_id: Some(1),
            is_super: false,
            scope: crate::domain::scope::ScopeCondition::SelfOnly { user_id: 7 },
            dept_subtree: Some(vec![1]),
            scope_rank: 1,
        }
    }

    fn record() -> RunRecord {
        RunRecord {
            id: 11,
            conversation_id: 7,
            user_id: 7,
            dept_id: Some(1),
            status: RunStatus::Running,
            step_count: 0,
            tool_call_count: 0,
            input_tokens: 0,
            output_tokens: 0,
            cost_micros: 0,
            trace_id: Some("trace".to_string()),
            max_steps: 3,
            max_tool_calls: 5,
            deadline_at: None,
            cancel_requested: false,
            last_error: None,
            attempt: 0,
            prompt_version_id: None,
            agent_id: None,
            agent_version_id: None,
            locale: None,
        }
    }

    fn conversation(title: &str) -> Conversation {
        Conversation {
            id: 7,
            agent_id: None,
            title: title.to_string(),
            last_message_at: Utc::now(),
        }
    }

    fn assembler(memory_enabled: bool) -> RunAssembler {
        RunAssembler::new(RunDeps {
            model: Arc::new(NullModel),
            conversations: Arc::new(NullConversations),
            runs: Arc::new(NullRuns),
            tools: Arc::new(NullTools),
            invoker: Arc::new(NullInvoker),
            memories: Arc::new(NullMemories),
            knowledge: None,
            roles: None,
            embedder: None,
            exporter: None,
            config: Arc::new(LlmConfig {
                memory: LlmMemoryConfig {
                    enabled: memory_enabled,
                    ..LlmMemoryConfig::default()
                },
                ..LlmConfig::default()
            }),
            catalog: None,
        })
    }

    fn input(conversation: Conversation) -> RunInput {
        RunInput {
            record: record(),
            conversation,
            user_text: "查一下用户".to_string(),
            source_message_id: Some(3),
            caller: caller(),
            sink: Arc::new(NullSink),
            worker_id: "test".to_string(),
            lease_seconds: 60,
            rendered_prompt: None,
            agent: None,
            locale: None,
        }
    }

    #[tokio::test]
    async fn derives_identity_limits_and_title_from_input() {
        let job = assembler(false).assemble(input(conversation("自定义标题")));

        assert_eq!(job.run_id, 11);
        assert_eq!(job.conversation_id, 7);
        assert!(!job.title_pending, "标题已生成时不触发总结");
        assert_eq!(job.limits.max_steps, 3, "上限取 run 记录快照");
        assert_eq!(job.limits.max_tool_calls, 5);
        assert_eq!(job.trace_id.as_deref(), Some("trace"));
        assert!(job.memory.is_none(), "记忆关闭时不注入");
        assert!(job.run_repo.is_some(), "生产路径始终带运行仓储");
    }

    #[tokio::test]
    async fn default_title_marks_title_pending() {
        let job = assembler(false).assemble(input(conversation(DEFAULT_CONVERSATION_TITLE)));
        assert!(job.title_pending);
    }

    #[tokio::test]
    async fn locale_flows_from_input_to_job() {
        let mut value = input(conversation("会话"));
        value.locale = Some("en-US".to_string());
        let job = assembler(false).assemble(value);
        assert_eq!(job.locale.as_deref(), Some("en-US"));
    }

    #[tokio::test]
    async fn rendered_prompt_sets_system_user_and_version() {
        let mut value = input(conversation("会话"));
        value.rendered_prompt = Some(crate::domain::RenderedPrompt {
            version_id: Some(9),
            prompt_id: Some(3),
            version_no: Some(2),
            system: "你是小凌".to_string(),
            user: Some("按表格回答".to_string()),
            post_id: Some(5),
            tool_whitelist: Some(vec!["user.*".to_string()]),
            output_schema: Some(serde_json::json!({ "type": "object" })),
            tool_mode: crate::domain::ToolMode::Auto,
        });
        let job = assembler(false).assemble(value);
        assert_eq!(job.system_prompt, "你是小凌");
        assert_eq!(job.user_prompt.as_deref(), Some("按表格回答"));
        assert_eq!(job.prompt_version, Some(9), "run 需固化版本锚点");
        assert_eq!(job.output_contract.tool_mode, crate::domain::ToolMode::Auto);
        assert!(job.output_contract.schema.is_some());
    }

    #[tokio::test]
    async fn tool_mode_none_hides_every_tool() {
        let mut value = input(conversation("会话"));
        value.rendered_prompt = Some(crate::domain::RenderedPrompt {
            version_id: Some(9),
            prompt_id: Some(3),
            version_no: Some(2),
            system: "你是小凌".to_string(),
            user: None,
            post_id: None,
            tool_whitelist: Some(vec!["user.*".to_string()]),
            output_schema: None,
            tool_mode: crate::domain::ToolMode::None,
        });
        let job = assembler(true).assemble(value);
        let exposed = job.bridge.as_ref().unwrap().surface().await.unwrap().defs;
        assert!(exposed.is_empty(), "none 策略下不得暴露任何工具");
        assert_eq!(job.output_contract.tool_mode, crate::domain::ToolMode::None);
    }

    #[tokio::test]
    async fn memory_toggle_controls_port_and_tool() {
        let disabled = assembler(false).assemble(input(conversation("会话")));
        let exposed = disabled
            .bridge
            .as_ref()
            .unwrap()
            .surface()
            .await
            .unwrap()
            .defs;
        assert!(
            !exposed.iter().any(|def| def.name == "memory.save"),
            "记忆关闭时不暴露内置工具"
        );

        let enabled = assembler(true).assemble(input(conversation("会话")));
        assert!(enabled.memory.is_some(), "记忆开启时注入端口");
        let exposed = enabled
            .bridge
            .as_ref()
            .unwrap()
            .surface()
            .await
            .unwrap()
            .defs;
        assert!(
            exposed.iter().any(|def| def.name == "memory.save"),
            "记忆开启时应暴露内置写入工具"
        );
        assert!(
            exposed.iter().any(|def| def.name == "memory.search"),
            "记忆开启时应暴露内置检索工具"
        );
    }

    #[test]
    fn merges_prompt_and_agent_whitelists() {
        assert_eq!(merge_tool_whitelists(None, None), None);
        assert_eq!(
            merge_tool_whitelists(Some(vec!["user.*".to_string()]), None),
            Some(vec!["user.*".to_string()])
        );
        assert_eq!(
            merge_tool_whitelists(None, Some(Vec::new())),
            Some(Vec::new())
        );
        assert_eq!(
            merge_tool_whitelists(
                Some(vec!["user.list".to_string(), "role.list".to_string()]),
                Some(vec!["user.*".to_string()])
            ),
            Some(vec!["user.list".to_string()]),
            "两组白名单取交集"
        );
        assert_eq!(
            merge_tool_whitelists(
                Some(vec!["kb.search".to_string()]),
                Some(vec!["kb.*".to_string()])
            ),
            Some(vec!["kb.search".to_string()])
        );
        assert_eq!(
            merge_tool_whitelists(
                Some(vec!["user.list".to_string()]),
                Some(vec!["role.*".to_string()])
            ),
            Some(Vec::new()),
            "无交集表示无工具"
        );
    }
}
