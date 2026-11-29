//! 长期记忆编排：召回注入、显式记忆工具与保留策略。
//!
//! 边界：
//! - 检索评分与筛选是 `domain::llm::memory` 的纯函数，本模块只做作用域合并与 I/O；
//! - 写入只经内置工具 `memory.save`，不从对话里静默抽取；
//! - 来源由服务端校正：本轮用户消息明确要求「记住」时提升为 explicit，
//!   其余保留模型声明的 tool / inferred，避免模型自行提升优先级；
//! - 召回失败不阻断 run：注入是增强，模型仍可基于当前对话回答。

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;

use crate::config::LlmMemoryConfig;
use crate::domain::llm::{
    MemoryKind, MemoryRecord, MemoryRepository, MemoryScopeKind, MemorySource, NewMemory, ToolDef,
    extract_keywords, is_explicit_memory_request, normalize_dedupe_key, render_memory_block,
    screen_memory_content, select_memories, take_within_token_budget,
};
use crate::infra::observability;

/// 显式记忆工具名：由工具桥作为内置工具暴露，不经过业务网关。
pub const MEMORY_SAVE_TOOL: &str = "memory.save";

/// 记忆写入参数：来自模型工具调用。
#[derive(Debug, Clone)]
pub struct MemoryInput {
    /// 记忆正文
    pub content: String,
    /// 记忆类别
    pub kind: MemoryKind,
    /// 作用域：用户级跨会话，会话级只在本会话生效
    pub scope: MemoryScopeKind,
    /// 重要度 1-5
    pub importance: u8,
    /// 记忆来源：显式 > 工具 > 推断
    pub source: MemorySource,
}

/// 记忆服务：读取与写入共用一份配置。
pub struct MemoryService {
    repo: Arc<dyn MemoryRepository>,
    config: LlmMemoryConfig,
}

impl MemoryService {
    /// 绑定仓储与配置。
    pub fn new(repo: Arc<dyn MemoryRepository>, config: LlmMemoryConfig) -> Self {
        Self { repo, config }
    }

    /// 召回并筛选：用户级跨会话 + 当前会话级，按得分截断。
    pub async fn recall(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        query: &str,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        if !self.config.enabled {
            return Ok(Vec::new());
        }
        let keywords = extract_keywords(query);
        let mut candidates = self
            .repo
            .search(
                MemoryScopeKind::User,
                user_id,
                &keywords,
                self.config.candidate_limit,
            )
            .await?;
        if let Some(conversation_id) = conversation_id.filter(|id| *id > 0) {
            let conversation_memories = self
                .repo
                .search(
                    MemoryScopeKind::Conversation,
                    conversation_id,
                    &keywords,
                    self.config.candidate_limit,
                )
                .await?;
            candidates.extend(conversation_memories);
        }
        let selected = select_memories(
            candidates,
            &keywords,
            Utc::now(),
            self.config.max_inject,
            self.config.min_score,
        );
        Ok(take_within_token_budget(
            selected,
            self.config.max_inject_tokens,
        ))
    }

    /// 渲染注入块；无记忆时返回 None。
    pub fn render(&self, memories: &[MemoryRecord]) -> Option<String> {
        render_memory_block(memories)
    }

    /// 写入一条记忆，并按同一作用域的上限淘汰旧记录。
    pub async fn save(
        &self,
        user_id: i64,
        conversation_id: i64,
        source_message_id: Option<i64>,
        input: MemoryInput,
    ) -> anyhow::Result<MemoryRecord> {
        if let Err(reason) = screen_memory_content(&input.content) {
            anyhow::bail!("{}", reason.message());
        }
        let scope_id = match input.scope {
            MemoryScopeKind::User => user_id,
            MemoryScopeKind::Conversation => {
                if conversation_id <= 0 {
                    anyhow::bail!("会话级记忆缺少有效会话");
                }
                conversation_id
            }
        };
        let expires_at = (self.config.default_ttl_days > 0)
            .then(|| Utc::now() + chrono::Duration::days(i64::from(self.config.default_ttl_days)));
        let dedupe_key = normalize_dedupe_key(input.kind, &input.content);
        let record = self
            .repo
            .upsert(NewMemory {
                scope_kind: input.scope,
                scope_id,
                kind: input.kind,
                content: input.content,
                source_message_id,
                source: input.source,
                confidence: input.source.default_confidence(),
                dedupe_key,
                importance: input.importance.clamp(1, 5),
                expires_at,
            })
            .await?;
        // 超出保留上限时删除同作用域最旧记录：失败不影响本次写入
        if let Err(error) = self
            .repo
            .prune_scope(input.scope, scope_id, self.config.max_per_scope)
            .await
        {
            tracing::warn!(
                error = %error,
                scope_kind = input.scope.as_str(),
                scope_id,
                "记忆保留策略执行失败"
            );
        }
        Ok(record)
    }

    /// 周期保留策略：把到期记录置为过期；返回处理条数。
    pub async fn maintain(&self) -> anyhow::Result<u64> {
        if !self.config.enabled {
            return Ok(0);
        }
        self.repo.expire_overdue(Utc::now()).await
    }
}

/// 一次记忆召回的注入结果：正文、记忆 id 与内容指纹。
#[derive(Debug, Clone)]
pub struct MemoryInjection {
    /// 渲染后的 `<memory_context>` 块
    pub block: String,
    /// 本次注入的记忆 id，按渲染顺序
    pub ids: Vec<i64>,
    /// 渲染块的指纹，用于回放与归因
    pub hash: String,
}

/// 记忆注入端口：runner 只依赖该接口，测试可替换为轻量桩。
#[async_trait]
pub trait MemoryPort: Send + Sync {
    /// 按当前问题召回并渲染注入块；无可用记忆时返回 None。
    async fn recall(&self, query: &str) -> Option<MemoryInjection>;
}

/// 记忆写入端口：工具桥据此执行内置工具 `memory.save`。
#[async_trait]
pub trait MemoryWriter: Send + Sync {
    /// 保存一条记忆。
    async fn save(&self, input: MemoryInput) -> anyhow::Result<MemoryRecord>;
}

/// 绑定到单次会话的记忆入口：作用域、来源消息与配置在此收敛。
pub struct SessionMemory {
    service: Arc<MemoryService>,
    user_id: i64,
    conversation_id: i64,
    source_message_id: Option<i64>,
    /// 触发本轮的用户消息：用于判定是否显式要求记住
    user_text: String,
}

impl SessionMemory {
    /// 绑定用户、会话、触发本轮的用户消息与来源消息 id。
    pub fn new(
        service: Arc<MemoryService>,
        user_id: i64,
        conversation_id: i64,
        source_message_id: Option<i64>,
        user_text: &str,
    ) -> Self {
        Self {
            service,
            user_id,
            conversation_id,
            source_message_id,
            user_text: user_text.to_string(),
        }
    }
}

#[async_trait]
impl MemoryPort for SessionMemory {
    async fn recall(&self, query: &str) -> Option<MemoryInjection> {
        match self
            .service
            .recall(self.user_id, Some(self.conversation_id), query)
            .await
        {
            Ok(memories) => {
                let ids = memories.iter().map(|memory| memory.id).collect();
                self.service.render(&memories).map(|block| MemoryInjection {
                    hash: observability::stable_content_hash(&block),
                    block,
                    ids,
                })
            }
            Err(error) => {
                tracing::warn!(error = %error, user_id = self.user_id, "记忆召回失败，本轮不注入");
                None
            }
        }
    }
}

#[async_trait]
impl MemoryWriter for SessionMemory {
    async fn save(&self, input: MemoryInput) -> anyhow::Result<MemoryRecord> {
        // 服务端校正来源：用户明确要求记住时提升为 explicit；
        // 模型不能自行声明 explicit，未识别到显式要求时降级为 tool
        let source = if is_explicit_memory_request(&self.user_text) {
            MemorySource::Explicit
        } else if input.source == MemorySource::Explicit {
            MemorySource::Tool
        } else {
            input.source
        };
        self.service
            .save(
                self.user_id,
                self.conversation_id,
                self.source_message_id,
                MemoryInput { source, ..input },
            )
            .await
    }
}

/// 内置工具定义：模型据此判断何时显式写入记忆。
pub fn save_tool_def() -> ToolDef {
    ToolDef {
        name: MEMORY_SAVE_TOOL.to_string(),
        description:
            "保存值得长期记住的用户事实或偏好（跨会话生效）。同一事实重复保存会更新旧记忆；仅在用户明确表达偏好或关键事实时调用。"
                .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "content": {
                    "type": "string",
                    "description": "一条独立、可复用的事实或偏好，使用陈述句"
                },
                "kind": {
                    "type": "string",
                    "enum": ["fact", "preference"],
                    "description": "记忆类别，默认 fact"
                },
                "scope": {
                    "type": "string",
                    "enum": ["user", "conversation"],
                    "description": "作用域：user 跨会话生效（默认），conversation 只在本会话生效"
                },
                "importance": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 5,
                    "description": "重要度，默认 3"
                },
                "source": {
                    "type": "string",
                    "enum": ["tool", "inferred"],
                    "description": "来源：tool 表示用户要求或一般记录（默认），inferred 表示你从上下文自行推断；explicit 由服务端识别，无需填写"
                }
            },
            "required": ["content"],
            "additionalProperties": false
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use chrono::{DateTime, Utc};

    use super::*;
    use crate::domain::llm::MemoryStatus;

    /// 记忆仓储桩：内存保存并按作用域/关键词粗筛。
    #[derive(Default)]
    struct StubMemoryRepo {
        records: Mutex<Vec<MemoryRecord>>,
        next_id: Mutex<i64>,
    }

    #[async_trait]
    impl MemoryRepository for StubMemoryRepo {
        async fn insert(&self, input: NewMemory) -> anyhow::Result<MemoryRecord> {
            let mut next_id = self.next_id.lock().unwrap();
            *next_id += 1;
            let now = Utc::now();
            let record = MemoryRecord {
                id: *next_id,
                scope_kind: input.scope_kind,
                scope_id: input.scope_id,
                kind: input.kind,
                content: input.content,
                source_message_id: input.source_message_id,
                source: input.source,
                confidence: input.confidence,
                dedupe_key: input.dedupe_key,
                superseded_by: None,
                importance: input.importance,
                status: MemoryStatus::Active,
                expires_at: input.expires_at,
                created_at: now,
                updated_at: now,
            };
            self.records.lock().unwrap().push(record.clone());
            Ok(record)
        }

        async fn search(
            &self,
            scope_kind: MemoryScopeKind,
            scope_id: i64,
            keywords: &[String],
            limit: i64,
        ) -> anyhow::Result<Vec<MemoryRecord>> {
            let records = self.records.lock().unwrap();
            let mut matched: Vec<MemoryRecord> = records
                .iter()
                .filter(|record| record.scope_kind == scope_kind && record.scope_id == scope_id)
                .filter(|record| {
                    keywords.is_empty()
                        || keywords
                            .iter()
                            .any(|keyword| record.content.contains(keyword.as_str()))
                })
                .cloned()
                .collect();
            matched.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
            Ok(matched)
        }

        async fn expire_overdue(&self, _now: DateTime<Utc>) -> anyhow::Result<u64> {
            Ok(0)
        }

        async fn prune_scope(
            &self,
            _scope_kind: MemoryScopeKind,
            _scope_id: i64,
            _keep: i64,
        ) -> anyhow::Result<u64> {
            Ok(0)
        }
    }

    fn service(repo: Arc<StubMemoryRepo>) -> MemoryService {
        MemoryService::new(repo, LlmMemoryConfig::default())
    }

    #[tokio::test]
    async fn recalls_user_memories_across_conversations() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = service(repo.clone());
        service
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "用户偏好简体中文".to_string(),
                    kind: MemoryKind::Preference,
                    scope: MemoryScopeKind::User,
                    importance: 4,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();

        // 另一个会话（会话 id 不同）仍能召回用户级记忆
        let block = service.recall(7, Some(99), "请用中文回答").await.unwrap();
        assert_eq!(block.len(), 1);
        assert_eq!(block[0].source_message_id, Some(11));
    }

    #[tokio::test]
    async fn conversation_memories_stay_in_their_conversation() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = service(repo.clone());
        service
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "本会话约定只输出表格".to_string(),
                    kind: MemoryKind::Fact,
                    scope: MemoryScopeKind::Conversation,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();

        // 同一会话可召回
        let same = service.recall(7, Some(21), "输出表格").await.unwrap();
        assert_eq!(same.len(), 1);
        assert_eq!(same[0].scope_kind, MemoryScopeKind::Conversation);
        assert_eq!(same[0].scope_id, 21);

        // 其它会话不可召回，且未污染用户级作用域
        assert!(
            service
                .recall(7, Some(22), "输出表格")
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn conversation_scope_requires_valid_conversation() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = service(repo);
        let result = service
            .save(
                7,
                0,
                None,
                MemoryInput {
                    content: "无会话的临时记忆".to_string(),
                    kind: MemoryKind::Fact,
                    scope: MemoryScopeKind::Conversation,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn renders_none_when_disabled_or_empty() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = service(repo.clone());
        assert!(service.recall(1, Some(2), "任意").await.unwrap().is_empty());
        assert!(service.render(&[]).is_none());

        let disabled = MemoryService::new(
            repo,
            LlmMemoryConfig {
                enabled: false,
                ..LlmMemoryConfig::default()
            },
        );
        assert!(
            disabled
                .recall(1, Some(2), "任意")
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn save_tool_schema_requires_content() {
        let def = save_tool_def();
        assert_eq!(def.name, MEMORY_SAVE_TOOL);
        assert_eq!(def.input_schema["required"][0], "content");
        assert_eq!(
            def.input_schema["properties"]["source"]["enum"][1],
            "inferred"
        );
    }

    fn memory_input(source: MemorySource) -> MemoryInput {
        MemoryInput {
            content: "用户偏好中文".to_string(),
            kind: MemoryKind::Preference,
            scope: MemoryScopeKind::User,
            importance: 3,
            source,
        }
    }

    #[tokio::test]
    async fn explicit_request_promotes_source_and_rejects_forged_explicit() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = Arc::new(service(repo.clone()));

        let explicit = SessionMemory::new(service.clone(), 7, 21, Some(1), "请记住我喜欢中文");
        let saved = explicit
            .save(memory_input(MemorySource::Tool))
            .await
            .unwrap();
        assert_eq!(
            saved.source,
            MemorySource::Explicit,
            "用户明确要求应升级为显式"
        );

        let inferred = SessionMemory::new(service.clone(), 7, 21, Some(2), "今天天气不错");
        let saved = inferred
            .save(memory_input(MemorySource::Inferred))
            .await
            .unwrap();
        assert_eq!(saved.source, MemorySource::Inferred, "模型可声明推断来源");

        let forged = SessionMemory::new(service, 7, 21, Some(3), "今天天气不错");
        let saved = forged
            .save(memory_input(MemorySource::Explicit))
            .await
            .unwrap();
        assert_eq!(
            saved.source,
            MemorySource::Tool,
            "用户未明确要求时，模型不能自行声明显式来源"
        );
    }
}
