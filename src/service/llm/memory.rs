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

use crate::config::{LlmMemoryConfig, RetrievalMode};
use crate::domain::KbEmbedder;
use crate::domain::llm::{
    MemoryKind, MemoryRecord, MemoryRepository, MemoryScopeKind, MemorySource, NewMemory, ToolDef,
    extract_keywords, is_expired, is_explicit_memory_request, normalize_dedupe_key,
    render_memory_block, rrf_fuse, score_memory, screen_memory_content, select_memories,
    select_ranked, take_within_token_budget,
};
use crate::infra::observability;

/// 单轮向量回填上限：避免一次保留策略扫描触发过多嵌入调用。
const EMBED_BACKFILL_BATCH: i64 = 32;

/// 显式记忆工具名：由工具桥作为内置工具暴露，不经过业务网关。
pub const MEMORY_SAVE_TOOL: &str = "memory.save";

/// 按需记忆检索工具名：起跑注入不足时由模型主动补充召回。
pub const MEMORY_SEARCH_TOOL: &str = "memory.search";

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

/// 记忆服务：读取与写入共用一份配置与可选嵌入器。
pub struct MemoryService {
    repo: Arc<dyn MemoryRepository>,
    config: LlmMemoryConfig,
    /// 文本嵌入；关键词模式下即使提供也不参与检索
    embedder: Option<Arc<dyn KbEmbedder>>,
}

impl MemoryService {
    /// 绑定仓储、配置与可选嵌入器。
    pub fn new(
        repo: Arc<dyn MemoryRepository>,
        config: LlmMemoryConfig,
        embedder: Option<Arc<dyn KbEmbedder>>,
    ) -> Self {
        Self {
            repo,
            config,
            embedder,
        }
    }

    /// 起跑召回并筛选：用户级跨会话 + 当前会话级。
    ///
    /// 条数取 `start_inject`；关键词、向量与混合三种方式共用同一套去重与截断规则；
    /// 向量路径不可用时（未配置嵌入或嵌入调用失败）自动降级为关键词，召回失败不阻断 run。
    pub async fn recall(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        query: &str,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        self.recall_with(user_id, conversation_id, query, self.config.start_inject)
            .await
    }

    /// 按需检索：供内置工具 `memory.search` 使用，条数由模型给出但不超过 `max_inject`。
    pub async fn search(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        query: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        let limit = limit.clamp(1, self.config.max_inject.max(1));
        self.recall_with(user_id, conversation_id, query, limit)
            .await
    }

    /// 召回主流程：`limit` 与 `max_inject_tokens` 共同约束返回条数与 token 成本。
    async fn recall_with(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        query: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        if !self.config.enabled || limit == 0 {
            return Ok(Vec::new());
        }
        let keywords = extract_keywords(query);
        let now = Utc::now();
        let selected = if !self.config.retrieval.uses_vector() {
            self.keyword_select(user_id, conversation_id, &keywords, now, limit)
                .await?
        } else {
            match self
                .vector_candidates(user_id, conversation_id, query)
                .await
            {
                None => {
                    self.keyword_select(user_id, conversation_id, &keywords, now, limit)
                        .await?
                }
                Some(vector) => match self.config.retrieval {
                    RetrievalMode::Vector => select_ranked(
                        vector
                            .into_iter()
                            .map(|(record, similarity)| (similarity, record))
                            .collect(),
                        now,
                        limit,
                    ),
                    _ => {
                        let keyword = self
                            .keyword_scored(user_id, conversation_id, &keywords, now)
                            .await?;
                        let ranked: Vec<MemoryRecord> =
                            keyword.iter().map(|(_, record)| record.clone()).collect();
                        select_ranked(rrf_fuse(&ranked, &vector), now, limit)
                    }
                },
            }
        };
        Ok(take_within_token_budget(
            selected,
            self.config.max_inject_tokens,
        ))
    }

    /// 关键词粗筛：用户级 + 当前会话级候选。
    async fn keyword_candidates(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        keywords: &[String],
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        let mut candidates = self
            .repo
            .search(
                MemoryScopeKind::User,
                user_id,
                keywords,
                self.config.candidate_limit,
            )
            .await?;
        if let Some(conversation_id) = conversation_id.filter(|id| *id > 0) {
            candidates.extend(
                self.repo
                    .search(
                        MemoryScopeKind::Conversation,
                        conversation_id,
                        keywords,
                        self.config.candidate_limit,
                    )
                    .await?,
            );
        }
        Ok(candidates)
    }

    /// 关键词路径：应用侧打分并按阈值与条数截断。
    async fn keyword_select(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        keywords: &[String],
        now: chrono::DateTime<Utc>,
        limit: usize,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        let candidates = self
            .keyword_candidates(user_id, conversation_id, keywords)
            .await?;
        Ok(select_memories(
            candidates,
            keywords,
            now,
            limit,
            self.config.min_score,
        ))
    }

    /// 关键词路径打分结果：供混合检索按名次融合，已按得分降序。
    async fn keyword_scored(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        keywords: &[String],
        now: chrono::DateTime<Utc>,
    ) -> anyhow::Result<Vec<(f64, MemoryRecord)>> {
        let candidates = self
            .keyword_candidates(user_id, conversation_id, keywords)
            .await?;
        let mut scored: Vec<(f64, MemoryRecord)> = candidates
            .into_iter()
            .filter(|record| !is_expired(record, now))
            .map(|record| (score_memory(&record, keywords, now), record))
            .filter(|(score, _)| *score >= self.config.min_score)
            .collect();
        scored.sort_by(|(left, _), (right, _)| right.total_cmp(left));
        Ok(scored)
    }

    /// 向量召回：查询嵌入 + 双作用域余弦检索；任一步失败返回 None 以降级关键词。
    async fn vector_candidates(
        &self,
        user_id: i64,
        conversation_id: Option<i64>,
        query: &str,
    ) -> Option<Vec<(MemoryRecord, f64)>> {
        let embedder = self.embedder.as_deref()?;
        let mut vectors = match embedder.embed(&[query.to_string()]).await {
            Ok(vectors) => vectors,
            Err(error) => {
                tracing::warn!(%error, "查询嵌入失败，记忆检索降级为关键词");
                return None;
            }
        };
        if vectors.len() != 1 {
            tracing::warn!(
                actual = vectors.len(),
                "查询嵌入条数异常，记忆检索降级为关键词"
            );
            return None;
        }
        let Some(embedding) = vectors.pop() else {
            return None;
        };
        let Ok(dimension) = i32::try_from(embedder.dimension()) else {
            tracing::warn!("嵌入维度超出 i32 范围，记忆检索降级为关键词");
            return None;
        };
        let model = embedder.model();
        let min_similarity = embedder.min_similarity();
        let limit = self.config.candidate_limit;
        let mut scored = match self
            .repo
            .search_vector(
                MemoryScopeKind::User,
                user_id,
                model,
                dimension,
                &embedding,
                limit,
            )
            .await
        {
            Ok(hits) => hits,
            Err(error) => {
                tracing::warn!(%error, "记忆向量检索失败，降级为关键词");
                return None;
            }
        };
        if let Some(conversation_id) = conversation_id.filter(|id| *id > 0) {
            match self
                .repo
                .search_vector(
                    MemoryScopeKind::Conversation,
                    conversation_id,
                    model,
                    dimension,
                    &embedding,
                    limit,
                )
                .await
            {
                Ok(hits) => scored.extend(hits),
                Err(error) => tracing::warn!(%error, "会话级记忆向量检索失败，仅使用用户级结果"),
            }
        }
        scored.retain(|(_, similarity)| *similarity >= min_similarity);
        scored.sort_by(|(left, left_similarity), (right, right_similarity)| {
            right_similarity
                .total_cmp(left_similarity)
                .then_with(|| right.id.cmp(&left.id))
        });
        scored.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        Some(scored)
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
        self.save_with_lineage(user_id, conversation_id, source_message_id, input, &[])
            .await
    }

    /// 保存派生记忆：`source_ids` 为所依据的原记忆 id，删除原记忆时级联失效。
    ///
    /// 供后续巩固 / 摘要等派生写入使用；`memory.save` 工具不暴露内部 id。
    #[allow(dead_code)]
    pub async fn save_derived(
        &self,
        user_id: i64,
        conversation_id: i64,
        source_message_id: Option<i64>,
        input: MemoryInput,
        source_ids: Vec<i64>,
    ) -> anyhow::Result<MemoryRecord> {
        let mut sources: Vec<i64> = source_ids.into_iter().filter(|id| *id > 0).collect();
        sources.sort_unstable();
        sources.dedup();
        if sources.is_empty() {
            anyhow::bail!("派生记忆缺少来源");
        }
        self.save_with_lineage(user_id, conversation_id, source_message_id, input, &sources)
            .await
    }

    async fn save_with_lineage(
        &self,
        user_id: i64,
        conversation_id: i64,
        source_message_id: Option<i64>,
        input: MemoryInput,
        source_ids: &[i64],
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
                source_ids: source_ids.to_vec(),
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
        self.index_embedding(&record).await;
        Ok(record)
    }

    /// 写入向量：仅向量 / 混合检索需要；失败只告警，不影响记忆本身落库。
    async fn index_embedding(&self, record: &MemoryRecord) {
        if !self.config.retrieval.uses_vector() {
            return;
        }
        let Some(embedder) = self.embedder.as_deref() else {
            return;
        };
        let mut vectors = match embedder.embed(&[record.content.clone()]).await {
            Ok(vectors) => vectors,
            Err(error) => {
                tracing::warn!(%error, memory_id = record.id, "记忆向量生成失败，稍后由回填补齐");
                return;
            }
        };
        let Some(embedding) = vectors.pop() else {
            tracing::warn!(memory_id = record.id, "记忆向量生成结果为空");
            return;
        };
        let Ok(dimension) = i32::try_from(embedder.dimension()) else {
            tracing::warn!("嵌入维度超出 i32 范围，跳过记忆向量写入");
            return;
        };
        if let Err(error) = self
            .repo
            .upsert_embedding(record.id, embedder.model(), dimension, &embedding)
            .await
        {
            tracing::warn!(%error, memory_id = record.id, "记忆向量写入失败，稍后由回填补齐");
        }
    }

    /// 存量回填：为缺少当前模型向量的有效记忆补写向量；返回本轮写入条数。
    async fn backfill_embeddings(&self) -> anyhow::Result<usize> {
        let Some(embedder) = self.embedder.as_deref() else {
            return Ok(0);
        };
        let Ok(dimension) = i32::try_from(embedder.dimension()) else {
            return Ok(0);
        };
        let pending = self
            .repo
            .list_missing_embeddings(embedder.model(), dimension, EMBED_BACKFILL_BATCH)
            .await?;
        if pending.is_empty() {
            return Ok(0);
        }
        let texts: Vec<String> = pending
            .iter()
            .map(|record| record.content.clone())
            .collect();
        let vectors = match embedder.embed(&texts).await {
            Ok(vectors) => vectors,
            Err(error) => {
                tracing::warn!(%error, "记忆向量回填失败，等待下一轮");
                return Ok(0);
            }
        };
        if vectors.len() != pending.len() {
            tracing::warn!(
                expected = pending.len(),
                actual = vectors.len(),
                "记忆向量回填条数不匹配，等待下一轮"
            );
            return Ok(0);
        }
        let mut written = 0;
        for (record, vector) in pending.iter().zip(vectors) {
            match self
                .repo
                .upsert_embedding(record.id, embedder.model(), dimension, &vector)
                .await
            {
                Ok(()) => written += 1,
                Err(error) => {
                    tracing::warn!(%error, memory_id = record.id, "记忆向量回填写入失败")
                }
            }
        }
        Ok(written)
    }

    /// 周期保留策略：把到期记录置为过期，并按需回填存量记忆向量；返回到期处理条数。
    pub async fn maintain(&self) -> anyhow::Result<u64> {
        if !self.config.enabled {
            return Ok(0);
        }
        let expired = self.repo.expire_overdue(Utc::now()).await?;
        if self.config.retrieval.uses_vector() {
            match self.backfill_embeddings().await {
                Ok(0) => {}
                Ok(count) => tracing::info!(count, "存量记忆向量已回填"),
                Err(error) => tracing::warn!(%error, "记忆向量回填失败"),
            }
        }
        Ok(expired)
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

/// 记忆检索端口：工具桥据此执行内置工具 `memory.search`。
///
/// 只返回当前用户级与当前会话级的有效记忆，作用域边界由服务端收敛。
#[async_trait]
pub trait MemoryReader: Send + Sync {
    /// 按查询召回记忆；`limit` 为期望条数，实现方按配置的硬上限收敛。
    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<MemoryRecord>>;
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

#[async_trait]
impl MemoryReader for SessionMemory {
    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<MemoryRecord>> {
        self.service
            .search(self.user_id, Some(self.conversation_id), query, limit)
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

/// 内置工具定义：模型据此按需补充检索长期记忆。
pub fn search_tool_def() -> ToolDef {
    ToolDef {
        name: MEMORY_SEARCH_TOOL.to_string(),
        description:
            "按关键词检索当前用户与当前会话的长期记忆。起跑时只注入少量最相关记忆；当回答需要用户偏好、历史事实或此前约定，而上下文里没有时调用。无命中返回空列表。"
                .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "检索关键词或问题，避免整段对话"
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 8,
                    "description": "期望返回条数，默认 3；实际条数不超过服务端上限"
                }
            },
            "required": ["query"],
            "additionalProperties": false
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use chrono::{DateTime, Utc};

    use super::*;
    use crate::domain::llm::MemoryStatus;

    /// 记忆仓储桩：内存保存并按作用域/关键词粗筛，同时保存向量。
    #[derive(Default)]
    struct StubMemoryRepo {
        records: Mutex<Vec<MemoryRecord>>,
        next_id: Mutex<i64>,
        embeddings: Mutex<HashMap<i64, Vec<f32>>>,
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
                source_ids: input.source_ids,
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

        async fn upsert_embedding(
            &self,
            memory_id: i64,
            _model: &str,
            _dimension: i32,
            embedding: &[f32],
        ) -> anyhow::Result<()> {
            self.embeddings
                .lock()
                .unwrap()
                .insert(memory_id, embedding.to_vec());
            Ok(())
        }

        async fn search_vector(
            &self,
            scope_kind: MemoryScopeKind,
            scope_id: i64,
            _model: &str,
            _dimension: i32,
            embedding: &[f32],
            limit: i64,
        ) -> anyhow::Result<Vec<(MemoryRecord, f64)>> {
            let embeddings = self.embeddings.lock().unwrap();
            let records = self.records.lock().unwrap();
            let mut hits: Vec<(MemoryRecord, f64)> = records
                .iter()
                .filter(|record| record.scope_kind == scope_kind && record.scope_id == scope_id)
                .filter_map(|record| {
                    embeddings
                        .get(&record.id)
                        .map(|vector| (record.clone(), cosine(vector, embedding)))
                })
                .collect();
            hits.sort_by(|(_, left), (_, right)| right.total_cmp(left));
            hits.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
            Ok(hits)
        }

        async fn list_missing_embeddings(
            &self,
            _model: &str,
            _dimension: i32,
            limit: i64,
        ) -> anyhow::Result<Vec<MemoryRecord>> {
            let embeddings = self.embeddings.lock().unwrap();
            let records = self.records.lock().unwrap();
            Ok(records
                .iter()
                .filter(|record| !embeddings.contains_key(&record.id))
                .take(usize::try_from(limit).unwrap_or(usize::MAX))
                .cloned()
                .collect())
        }
    }

    /// 余弦相似度：零向量视为不相似。
    fn cosine(left: &[f32], right: &[f32]) -> f64 {
        let mut dot = 0.0f64;
        let mut left_norm = 0.0f64;
        let mut right_norm = 0.0f64;
        for (l, r) in left.iter().zip(right) {
            dot += f64::from(*l) * f64::from(*r);
            left_norm += f64::from(*l) * f64::from(*l);
            right_norm += f64::from(*r) * f64::from(*r);
        }
        if left_norm == 0.0 || right_norm == 0.0 {
            return 0.0;
        }
        dot / (left_norm.sqrt() * right_norm.sqrt())
    }

    /// 确定性嵌入桩：含“中文 / 汉语”映射到 [1,0]，其余映射到 [0,1]。
    struct StubEmbedder;

    #[async_trait]
    impl KbEmbedder for StubEmbedder {
        fn model(&self) -> &str {
            "stub-embed"
        }

        fn dimension(&self) -> usize {
            2
        }

        async fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            Ok(texts
                .iter()
                .map(|text| {
                    if text.contains("中文") || text.contains("汉语") {
                        vec![1.0, 0.0]
                    } else {
                        vec![0.0, 1.0]
                    }
                })
                .collect())
        }
    }

    fn service(repo: Arc<StubMemoryRepo>) -> MemoryService {
        MemoryService::new(repo, LlmMemoryConfig::default(), None)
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
            None,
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

    #[test]
    fn search_tool_schema_requires_query() {
        let def = search_tool_def();
        assert_eq!(def.name, MEMORY_SEARCH_TOOL);
        assert_eq!(def.input_schema["required"][0], "query");
        assert_eq!(def.input_schema["properties"]["limit"]["maximum"], 8);
    }

    #[tokio::test]
    async fn search_clamps_limit_and_start_inject_can_be_zero() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = service(repo.clone());
        for index in 0..5 {
            service
                .save(
                    7,
                    21,
                    None,
                    MemoryInput {
                        content: format!("用户关注的项目代号是 P{index}"),
                        kind: MemoryKind::Fact,
                        scope: MemoryScopeKind::User,
                        importance: 3,
                        source: MemorySource::Tool,
                    },
                )
                .await
                .unwrap();
        }

        // 起跑只注入 start_inject 条，避免长任务一开始就占用过多 token
        let recalled = service.recall(7, Some(21), "项目代号").await.unwrap();
        assert_eq!(recalled.len(), 3);
        // 工具检索按模型给出的条数，但不超过 max_inject
        let searched = service.search(7, Some(21), "项目代号", 8).await.unwrap();
        assert_eq!(searched.len(), 5);

        // start_inject=0 时关闭起跑注入，按需检索仍然可用
        let tool_only = MemoryService::new(
            repo,
            LlmMemoryConfig {
                start_inject: 0,
                ..LlmMemoryConfig::default()
            },
            None,
        );
        assert!(
            tool_only
                .recall(7, Some(21), "项目代号")
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            tool_only
                .search(7, Some(21), "项目代号", 3)
                .await
                .unwrap()
                .len(),
            3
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

    fn vector_config() -> LlmMemoryConfig {
        LlmMemoryConfig {
            retrieval: RetrievalMode::Vector,
            ..LlmMemoryConfig::default()
        }
    }

    fn vector_service(repo: Arc<StubMemoryRepo>) -> MemoryService {
        MemoryService::new(repo, vector_config(), Some(Arc::new(StubEmbedder)))
    }

    #[tokio::test]
    async fn vector_recall_matches_semantics_without_keyword_overlap() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = vector_service(repo.clone());
        service
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "用户偏好简体中文".to_string(),
                    kind: MemoryKind::Preference,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();
        service
            .save(
                7,
                21,
                Some(12),
                MemoryInput {
                    content: "用户所在部门是研发部".to_string(),
                    kind: MemoryKind::Fact,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();

        // 查询与两条记忆都没有字面重叠，只能靠语义向量命中中文偏好
        let recalled = service.recall(7, Some(21), "请用汉语回答").await.unwrap();
        assert_eq!(recalled.len(), 1);
        assert!(recalled[0].content.contains("中文"));
    }

    #[tokio::test]
    async fn vector_mode_falls_back_to_keyword_without_embedder() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = MemoryService::new(repo.clone(), vector_config(), None);
        service
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "用户偏好简体中文".to_string(),
                    kind: MemoryKind::Preference,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();

        let recalled = service.recall(7, Some(21), "偏好中文").await.unwrap();
        assert_eq!(recalled.len(), 1);
        assert!(recalled[0].content.contains("中文"));
    }

    #[tokio::test]
    async fn save_indexes_vectors_and_hybrid_fuses_both_paths() {
        let repo = Arc::new(StubMemoryRepo::default());
        let vector = vector_service(repo.clone());
        vector
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "用户偏好简体中文".to_string(),
                    kind: MemoryKind::Preference,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();
        vector
            .save(
                7,
                21,
                Some(12),
                MemoryInput {
                    content: "用户所在部门是研发部".to_string(),
                    kind: MemoryKind::Fact,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();
        assert_eq!(repo.embeddings.lock().unwrap().len(), 2, "写入时应生成向量");

        // 关键词路命中“部门”，向量路命中“汉语 → 中文”，融合后两条都在
        let hybrid = MemoryService::new(
            repo.clone(),
            LlmMemoryConfig {
                retrieval: RetrievalMode::Hybrid,
                ..LlmMemoryConfig::default()
            },
            Some(Arc::new(StubEmbedder)),
        );
        let recalled = hybrid.recall(7, Some(21), "部门 汉语").await.unwrap();
        assert!(
            recalled
                .iter()
                .any(|record| record.content.contains("部门")),
            "关键词命中应保留"
        );
        assert!(
            recalled
                .iter()
                .any(|record| record.content.contains("中文")),
            "语义命中应保留"
        );
    }

    #[tokio::test]
    async fn maintain_backfills_missing_embeddings() {
        let repo = Arc::new(StubMemoryRepo::default());
        let keyword = service(repo.clone());
        keyword
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "用户偏好简体中文".to_string(),
                    kind: MemoryKind::Preference,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();
        assert!(repo.embeddings.lock().unwrap().is_empty());

        let vector = vector_service(repo.clone());
        vector.maintain().await.unwrap();
        assert_eq!(repo.embeddings.lock().unwrap().len(), 1, "回填应补齐向量");
    }

    #[tokio::test]
    async fn derived_memories_carry_deduplicated_source_ids() {
        let repo = Arc::new(StubMemoryRepo::default());
        let service = service(repo.clone());
        let root = service
            .save(
                7,
                21,
                Some(11),
                MemoryInput {
                    content: "用户偏好简体中文".to_string(),
                    kind: MemoryKind::Preference,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();

        let derived = service
            .save_derived(
                7,
                21,
                Some(12),
                MemoryInput {
                    content: "用户长期偏好中文界面".to_string(),
                    kind: MemoryKind::Summary,
                    scope: MemoryScopeKind::User,
                    importance: 4,
                    source: MemorySource::Tool,
                },
                vec![root.id, root.id, 0],
            )
            .await
            .unwrap();
        assert_eq!(derived.source_ids, vec![root.id], "来源应去重并过滤非法 id");

        let plain = service
            .save(
                7,
                21,
                Some(13),
                MemoryInput {
                    content: "用户所在部门是研发部".to_string(),
                    kind: MemoryKind::Fact,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
            )
            .await
            .unwrap();
        assert!(plain.source_ids.is_empty(), "普通写入不携带血缘");

        let rejected = service
            .save_derived(
                7,
                21,
                None,
                MemoryInput {
                    content: "没有来源的派生记忆".to_string(),
                    kind: MemoryKind::Summary,
                    scope: MemoryScopeKind::User,
                    importance: 3,
                    source: MemorySource::Tool,
                },
                vec![0, -1],
            )
            .await;
        assert!(rejected.is_err(), "派生记忆必须有有效来源");
    }
}
