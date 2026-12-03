//! 知识库预检索：起跑前把 Top-K 片段注入 `retrieved` 段。
//!
//! 边界：
//! - 权限与空间收窄复用 `kb.search` 的工具授权口径，不另开旁路；
//! - 检索失败、无命中或无权时静默跳过，不影响本轮对话；
//! - 注入块与引用来自同一次检索，保证 `chat.done` 的 citations 可回链。

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::config::RetrievalMode;
use crate::domain::{KbEmbedder, KnowledgeRepository, RoleRepository, ToolRepository};
use crate::service::access::CallerContext;
use crate::service::knowledge_search::{
    KbSearchResult, KnowledgeSearchService, build_context_block, citation_json,
};

/// 预检索结果：模型注入块与可回链引用。
#[derive(Debug, Clone)]
pub struct KnowledgeRetrieval {
    /// 注入到 retrieved 段的资料块
    pub block: String,
    /// 与资料块同源的引用
    pub citations: Vec<Value>,
}

/// 知识库预检索端口：由 runner 在起跑前调用一次。
#[async_trait]
pub trait KnowledgePort: Send + Sync {
    /// 按用户问题检索；无命中或不可用时返回 None。
    async fn retrieve(&self, query: &str) -> Option<KnowledgeRetrieval>;
}

/// 会话级预检索：绑定调用者、Agent 空间范围与注入预算。
pub struct SessionKnowledge {
    knowledge: Arc<dyn KnowledgeRepository>,
    roles: Arc<dyn RoleRepository>,
    tools: Arc<dyn ToolRepository>,
    embedder: Option<Arc<dyn KbEmbedder>>,
    caller: CallerContext,
    /// Agent 版本的空间范围；None 表示不额外收窄
    space_ids: Option<Vec<i64>>,
    /// 检索方式：keyword / vector / hybrid
    retrieval: RetrievalMode,
    /// 向量召回的最低相似度
    min_similarity: f64,
    limit: i64,
    max_tokens: usize,
    run_id: i64,
}

impl SessionKnowledge {
    /// 绑定仓储、调用者与预算。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        knowledge: Arc<dyn KnowledgeRepository>,
        roles: Arc<dyn RoleRepository>,
        tools: Arc<dyn ToolRepository>,
        embedder: Option<Arc<dyn KbEmbedder>>,
        caller: CallerContext,
        space_ids: Option<Vec<i64>>,
        retrieval: RetrievalMode,
        min_similarity: f64,
        limit: i64,
        max_tokens: usize,
        run_id: i64,
    ) -> Self {
        Self {
            knowledge,
            roles,
            tools,
            embedder,
            caller,
            space_ids,
            retrieval,
            min_similarity,
            limit,
            max_tokens,
            run_id,
        }
    }
}

#[async_trait]
impl KnowledgePort for SessionKnowledge {
    async fn retrieve(&self, query: &str) -> Option<KnowledgeRetrieval> {
        if query.trim().is_empty() {
            return None;
        }
        let service = KnowledgeSearchService::new(
            self.knowledge.as_ref(),
            self.roles.as_ref(),
            self.tools.as_ref(),
        )
        .with_embedder(self.embedder.as_deref())
        .with_retrieval(self.retrieval, self.min_similarity);
        let result = match service
            .search(
                &self.caller,
                query,
                self.space_ids.clone(),
                self.limit,
                Some(self.run_id),
                "kb.search",
            )
            .await
        {
            Ok(result) => result,
            Err(error) => {
                // 无权或检索失败都按本轮无资料处理，不阻断对话
                tracing::debug!(?error, "知识库预检索跳过");
                return None;
            }
        };
        to_retrieval(&result, self.max_tokens)
    }
}

/// 检索结果转注入块与引用：无命中或预算为 0 时返回 None。
fn to_retrieval(result: &KbSearchResult, max_tokens: usize) -> Option<KnowledgeRetrieval> {
    let block = build_context_block(result, max_tokens)?;
    let citations = result.citations.iter().map(citation_json).collect();
    Some(KnowledgeRetrieval { block, citations })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::knowledge_search::KbCitation;

    fn sample() -> KbSearchResult {
        KbSearchResult {
            query: "主板".to_string(),
            terms: vec!["主板".to_string()],
            citations: vec![KbCitation {
                space_id: 1,
                folder_id: 2,
                doc_id: 3,
                chunk_id: 4,
                title: "维修手册".to_string(),
                path: "资料 / 硬件".to_string(),
                snippet: "主板更换步骤".to_string(),
                seq: 0,
                score: 1.0,
            }],
            no_answer: false,
            elapsed_ms: 3,
        }
    }

    #[test]
    fn maps_hits_to_injection_block_and_citations() {
        let retrieval = to_retrieval(&sample(), 200).expect("有命中应生成注入块");
        assert!(retrieval.block.starts_with("<knowledge_context>"));
        assert!(retrieval.block.contains("维修手册"));
        assert_eq!(retrieval.citations.len(), 1);
        assert_eq!(retrieval.citations[0]["chunkId"], "4");
        assert_eq!(retrieval.citations[0]["docId"], "3");
    }

    #[test]
    fn skips_when_no_hits_or_zero_budget() {
        let mut empty = sample();
        empty.citations.clear();
        assert!(to_retrieval(&empty, 200).is_none());
        assert!(to_retrieval(&sample(), 0).is_none());
    }
}
