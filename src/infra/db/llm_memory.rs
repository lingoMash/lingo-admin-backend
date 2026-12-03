use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::llm::{
    MemoryKind, MemoryRecord, MemoryRepository, MemoryScopeKind, MemorySource, MemoryStatus,
    NewMemory,
};

use super::PgStore;

/// 记忆行的读取投影：所有查询共用同一组列，避免遗漏字段。
const MEMORY_COLUMNS: &str = "id, scope_kind, scope_id, kind, content, source_message_id, \
     source, confidence, dedupe_key, superseded_by, source_ids, importance, status, expires_at, \
     created_at, updated_at";

/// 联表查询使用的限定列：`llm_memory` 与 `llm_memory_embedding` 都有 `updated_at`。
const MEMORY_COLUMNS_M: &str = "m.id, m.scope_kind, m.scope_id, m.kind, m.content, \
     m.source_message_id, m.source, m.confidence, m.dedupe_key, m.superseded_by, m.source_ids, \
     m.importance, m.status, m.expires_at, m.created_at, m.updated_at";

#[derive(Debug, FromRow)]
struct MemoryRow {
    id: i64,
    scope_kind: String,
    scope_id: i64,
    kind: String,
    content: String,
    source_message_id: Option<i64>,
    source: String,
    confidence: f32,
    dedupe_key: Option<String>,
    superseded_by: Option<i64>,
    source_ids: Vec<i64>,
    importance: i16,
    status: String,
    expires_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl TryFrom<MemoryRow> for MemoryRecord {
    type Error = anyhow::Error;

    fn try_from(row: MemoryRow) -> Result<Self, Self::Error> {
        let scope_kind = MemoryScopeKind::from_db(&row.scope_kind)
            .ok_or_else(|| anyhow::anyhow!("未知记忆作用域：{}", row.scope_kind))?;
        Ok(Self {
            id: row.id,
            scope_kind,
            scope_id: row.scope_id,
            kind: MemoryKind::from_db(&row.kind),
            content: row.content,
            source_message_id: row.source_message_id,
            source: MemorySource::from_db(&row.source).unwrap_or(MemorySource::Tool),
            confidence: row.confidence,
            dedupe_key: row.dedupe_key,
            superseded_by: row.superseded_by,
            source_ids: row.source_ids,
            importance: u8::try_from(row.importance.clamp(0, 255)).unwrap_or(3),
            status: MemoryStatus::from_db(&row.status),
            expires_at: row.expires_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

/// 向量召回行：记忆投影 + 余弦相似度。
#[derive(Debug, FromRow)]
struct ScoredMemoryRow {
    #[sqlx(flatten)]
    memory: MemoryRow,
    similarity: f64,
}

/// pgvector 文本字面量：`[0.1,0.2,...]`，由 SQL 侧 `::vector` 转换。
fn vector_literal(values: &[f32]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(f32::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

#[async_trait]
impl MemoryRepository for PgStore {
    async fn insert(&self, input: NewMemory) -> anyhow::Result<MemoryRecord> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, MemoryRow>(&format!(
            "INSERT INTO llm_memory
                 (id, scope_kind, scope_id, kind, content, source_message_id,
                  source, confidence, dedupe_key, importance, expires_at, source_ids)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             RETURNING {MEMORY_COLUMNS}"
        ))
        .bind(id)
        .bind(input.scope_kind.as_str())
        .bind(input.scope_id)
        .bind(input.kind.as_str())
        .bind(&input.content)
        .bind(input.source_message_id)
        .bind(input.source.as_str())
        .bind(input.confidence)
        .bind(input.dedupe_key.as_deref())
        .bind(i16::from(input.importance))
        .bind(input.expires_at)
        .bind(input.source_ids.as_slice())
        .fetch_one(&self.pool)
        .await?;
        row.try_into()
    }

    async fn upsert(&self, input: NewMemory) -> anyhow::Result<MemoryRecord> {
        let mut tx = self.pool.begin().await?;
        let mut superseded_id = None;
        if let Some(key) = input.dedupe_key.as_deref() {
            let existing = sqlx::query_as::<_, MemoryRow>(&format!(
                "SELECT {MEMORY_COLUMNS}
                 FROM llm_memory
                 WHERE scope_kind = $1
                   AND scope_id = $2
                   AND kind = $3
                   AND dedupe_key = $4
                   AND status = 'active'
                 FOR UPDATE"
            ))
            .bind(input.scope_kind.as_str())
            .bind(input.scope_id)
            .bind(input.kind.as_str())
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(existing) = existing {
                let existing_source =
                    MemorySource::from_db(&existing.source).unwrap_or(MemorySource::Tool);
                // 低优先级来源不能覆盖高优先级记忆：直接返回现有记录
                if existing_source.rank() > input.source.rank() {
                    return Ok(existing.try_into()?);
                }
                superseded_id = Some(existing.id);
                sqlx::query(
                    "UPDATE llm_memory
                     SET status = 'superseded', updated_at = now()
                     WHERE id = $1",
                )
                .bind(existing.id)
                .execute(&mut *tx)
                .await?;
            }
        }

        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, MemoryRow>(&format!(
            "INSERT INTO llm_memory
                 (id, scope_kind, scope_id, kind, content, source_message_id,
                  source, confidence, dedupe_key, importance, expires_at, source_ids)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             RETURNING {MEMORY_COLUMNS}"
        ))
        .bind(id)
        .bind(input.scope_kind.as_str())
        .bind(input.scope_id)
        .bind(input.kind.as_str())
        .bind(&input.content)
        .bind(input.source_message_id)
        .bind(input.source.as_str())
        .bind(input.confidence)
        .bind(input.dedupe_key.as_deref())
        .bind(i16::from(input.importance))
        .bind(input.expires_at)
        .bind(input.source_ids.as_slice())
        .fetch_one(&mut *tx)
        .await?;

        if let Some(old_id) = superseded_id {
            sqlx::query(
                "UPDATE llm_memory
                 SET superseded_by = $1, updated_at = now()
                 WHERE id = $2",
            )
            .bind(id)
            .bind(old_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        row.try_into()
    }

    async fn search(
        &self,
        scope_kind: MemoryScopeKind,
        scope_id: i64,
        keywords: &[String],
        limit: i64,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        // 关键词为空时退化为「最近记忆」；ILIKE ANY 只做粗筛，评分在应用侧完成
        let patterns: Option<Vec<String>> = (!keywords.is_empty()).then(|| {
            keywords
                .iter()
                .filter(|keyword| !keyword.is_empty())
                .map(|keyword| format!("%{keyword}%"))
                .collect()
        });
        let rows = sqlx::query_as::<_, MemoryRow>(&format!(
            "SELECT {MEMORY_COLUMNS}
             FROM llm_memory
             WHERE scope_kind = $1
               AND scope_id = $2
               AND status = 'active'
               AND (expires_at IS NULL OR expires_at > now())
               AND ($3::text[] IS NULL OR content ILIKE ANY($3))
             ORDER BY updated_at DESC, id DESC
             LIMIT $4"
        ))
        .bind(scope_kind.as_str())
        .bind(scope_id)
        .bind(patterns)
        .bind(limit.max(1))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn expire_overdue(&self, now: DateTime<Utc>) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "UPDATE llm_memory
             SET status = 'expired', updated_at = now()
             WHERE status = 'active'
               AND expires_at IS NOT NULL
               AND expires_at <= $1",
        )
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    async fn prune_scope(
        &self,
        scope_kind: MemoryScopeKind,
        scope_id: i64,
        keep: i64,
    ) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "DELETE FROM llm_memory
             WHERE id IN (
                 SELECT id FROM llm_memory
                 WHERE scope_kind = $1 AND scope_id = $2 AND status <> 'deleted'
                 ORDER BY updated_at DESC, id DESC
                 OFFSET $3
             )",
        )
        .bind(scope_kind.as_str())
        .bind(scope_id)
        .bind(keep.max(0))
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    async fn upsert_embedding(
        &self,
        memory_id: i64,
        model: &str,
        dimension: i32,
        embedding: &[f32],
    ) -> anyhow::Result<()> {
        if embedding.is_empty() {
            return Ok(());
        }
        if embedding.iter().any(|value| !value.is_finite()) {
            anyhow::bail!("记忆向量包含非法数值");
        }
        let literal = vector_literal(embedding);
        sqlx::query(
            "INSERT INTO llm_memory_embedding (memory_id, model, dimension, embedding, updated_at)
             VALUES ($1, $2, $3, $4::vector, now())
             ON CONFLICT (memory_id) DO UPDATE
             SET model = EXCLUDED.model,
                 dimension = EXCLUDED.dimension,
                 embedding = EXCLUDED.embedding,
                 updated_at = now()",
        )
        .bind(memory_id)
        .bind(model)
        .bind(dimension)
        .bind(literal)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn search_vector(
        &self,
        scope_kind: MemoryScopeKind,
        scope_id: i64,
        model: &str,
        dimension: i32,
        embedding: &[f32],
        limit: i64,
    ) -> anyhow::Result<Vec<(MemoryRecord, f64)>> {
        if embedding.is_empty() || limit <= 0 {
            return Ok(Vec::new());
        }
        if embedding.iter().any(|value| !value.is_finite()) {
            anyhow::bail!("查询向量包含非法数值");
        }
        let literal = vector_literal(embedding);
        // 向量字面量只绑定一次：CTE 同时用于距离计算与排序
        let rows = sqlx::query_as::<_, ScoredMemoryRow>(&format!(
            "WITH q AS (SELECT $1::vector AS v)
             SELECT {MEMORY_COLUMNS_M}, (1 - (e.embedding <=> q.v))::float8 AS similarity
             FROM llm_memory_embedding e
             CROSS JOIN q
             JOIN llm_memory m ON m.id = e.memory_id
             WHERE m.scope_kind = $2
               AND m.scope_id = $3
               AND m.status = 'active'
               AND (m.expires_at IS NULL OR m.expires_at > now())
               AND e.model = $4
               AND e.dimension = $5
             ORDER BY e.embedding <=> q.v, m.id DESC
             LIMIT $6"
        ))
        .bind(literal)
        .bind(scope_kind.as_str())
        .bind(scope_id)
        .bind(model)
        .bind(dimension)
        .bind(limit.max(1))
        .fetch_all(&self.pool)
        .await?;
        let mut hits = Vec::with_capacity(rows.len());
        for row in rows {
            let similarity = row.similarity;
            hits.push((MemoryRecord::try_from(row.memory)?, similarity));
        }
        Ok(hits)
    }

    async fn list_missing_embeddings(
        &self,
        model: &str,
        dimension: i32,
        limit: i64,
    ) -> anyhow::Result<Vec<MemoryRecord>> {
        let rows = sqlx::query_as::<_, MemoryRow>(&format!(
            "SELECT {MEMORY_COLUMNS_M}
             FROM llm_memory m
             LEFT JOIN llm_memory_embedding e
               ON e.memory_id = m.id AND e.model = $1 AND e.dimension = $2
             WHERE m.status = 'active'
               AND (m.expires_at IS NULL OR m.expires_at > now())
               AND e.memory_id IS NULL
             ORDER BY m.updated_at DESC, m.id DESC
             LIMIT $3"
        ))
        .bind(model)
        .bind(dimension)
        .bind(limit.max(1))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn page_for_user(
        &self,
        user_id: i64,
        page: i64,
        page_size: i64,
    ) -> anyhow::Result<crate::domain::llm::MemoryPage> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        // 归属谓词：用户级看 scope_id，会话级要求会话属于该用户
        let (total,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*)
             FROM llm_memory m
             LEFT JOIN llm_conversation c
               ON m.scope_kind = 'conversation' AND c.id = m.scope_id
             WHERE m.status <> 'deleted'
               AND ((m.scope_kind = 'user' AND m.scope_id = $1)
                 OR (m.scope_kind = 'conversation' AND c.user_id = $1))",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        let rows = sqlx::query_as::<_, MemoryRow>(&format!(
            "SELECT {MEMORY_COLUMNS_M}
             FROM llm_memory m
             LEFT JOIN llm_conversation c
               ON m.scope_kind = 'conversation' AND c.id = m.scope_id
             WHERE m.status <> 'deleted'
               AND ((m.scope_kind = 'user' AND m.scope_id = $1)
                 OR (m.scope_kind = 'conversation' AND c.user_id = $1))
             ORDER BY m.updated_at DESC, m.id DESC
             LIMIT $2 OFFSET $3"
        ))
        .bind(user_id)
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&self.pool)
        .await?;
        Ok(crate::domain::llm::MemoryPage {
            total,
            list: rows
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }

    async fn soft_delete_cascade(&self, id: i64, user_id: i64) -> anyhow::Result<u64> {
        let (invalidated,): (i64,) = sqlx::query_as(
            "WITH RECURSIVE lineage AS (
                 SELECT m.id FROM llm_memory m
                 WHERE m.id = $1 AND m.status <> 'deleted'
                   AND ((m.scope_kind = 'user' AND m.scope_id = $2)
                     OR (m.scope_kind = 'conversation' AND EXISTS (
                           SELECT 1 FROM llm_conversation c
                           WHERE c.id = m.scope_id AND c.user_id = $2)))
                 UNION
                 SELECT m.id FROM llm_memory m
                 JOIN lineage l ON m.source_ids @> ARRAY[l.id]
                 WHERE m.status <> 'deleted'
                   AND ((m.scope_kind = 'user' AND m.scope_id = $2)
                     OR (m.scope_kind = 'conversation' AND EXISTS (
                           SELECT 1 FROM llm_conversation c
                           WHERE c.id = m.scope_id AND c.user_id = $2)))
             ), upd AS (
                 UPDATE llm_memory
                 SET status = 'deleted', updated_at = now()
                 WHERE id IN (SELECT id FROM lineage) AND status <> 'deleted'
                 RETURNING id
             ), del AS (
                 DELETE FROM llm_memory_embedding
                 WHERE memory_id IN (SELECT id FROM upd)
                 RETURNING 1
             )
             SELECT count(*) FROM upd",
        )
        .bind(id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(u64::try_from(invalidated).unwrap_or(0))
    }
}

/// 会话删除前失效派生记忆：引用该会话级记忆的记录标记为删除并清理向量。
///
/// 会话级根记录随后由调用方物理删除，这里只处理其他作用域的派生记录，避免重复操作。
pub(super) async fn invalidate_derived_from_conversation(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    conversation_id: i64,
    user_id: i64,
) -> anyhow::Result<()> {
    sqlx::query(
        "WITH RECURSIVE lineage AS (
             SELECT id FROM llm_memory
             WHERE scope_kind = 'conversation' AND scope_id = $1
             UNION
             SELECT m.id FROM llm_memory m
             JOIN lineage l ON m.source_ids @> ARRAY[l.id]
             WHERE m.status <> 'deleted'
               AND ((m.scope_kind = 'user' AND m.scope_id = $2)
                 OR (m.scope_kind = 'conversation' AND EXISTS (
                       SELECT 1 FROM llm_conversation c
                       WHERE c.id = m.scope_id AND c.user_id = $2)))
         ), upd AS (
             UPDATE llm_memory
             SET status = 'deleted', updated_at = now()
             WHERE id IN (SELECT id FROM lineage)
               AND NOT (scope_kind = 'conversation' AND scope_id = $1)
               AND status <> 'deleted'
             RETURNING id
         ), del AS (
             DELETE FROM llm_memory_embedding
             WHERE memory_id IN (SELECT id FROM upd)
             RETURNING 1
         )
         SELECT count(*) FROM upd",
    )
    .bind(conversation_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    fn new_memory(scope_id: i64, content: &str, importance: u8) -> NewMemory {
        NewMemory {
            scope_kind: MemoryScopeKind::User,
            scope_id,
            kind: MemoryKind::Fact,
            content: content.to_string(),
            source_message_id: None,
            source_ids: Vec::new(),
            source: MemorySource::Tool,
            confidence: 1.0,
            dedupe_key: None,
            importance,
            expires_at: None,
        }
    }

    #[tokio::test]
    async fn inserts_and_searches_by_keyword_with_source() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        // 用独立 scope，避免与其它用例共享库中的数据互相干扰
        let scope_id = ids.next_id().unwrap();
        // source_message_id 受唯一约束；复用固定值会在持久测试库上重复冲突
        let source_message_id = ids.next_id().unwrap();
        let mut matching = new_memory(scope_id, "用户偏好简体中文界面", 4);
        matching.source_message_id = Some(source_message_id);
        store.insert(matching).await.unwrap();
        store
            .insert(new_memory(scope_id, "用户所在部门是研发部", 3))
            .await
            .unwrap();

        let found = store
            .search(MemoryScopeKind::User, scope_id, &["偏好".to_string()], 10)
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source_message_id, Some(source_message_id));
        assert_eq!(found[0].content, "用户偏好简体中文界面");

        // 关键词为空时返回最近记录
        let recent = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(recent.len(), 2);
    }

    #[tokio::test]
    async fn upsert_supersedes_same_key_and_respects_source_priority() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();

        let mut first = new_memory(scope_id, "用户偏好中文", 3);
        first.source = MemorySource::Tool;
        first.dedupe_key = Some("用户偏好中文".to_string());
        let first = store.upsert(first).await.unwrap();

        let mut second = new_memory(scope_id, "用户偏好中文", 4);
        second.source = MemorySource::Explicit;
        second.dedupe_key = Some("用户偏好中文".to_string());
        let second = store.upsert(second).await.unwrap();
        assert_ne!(first.id, second.id, "同 key 的新来源应生成新记录");

        let active = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(active.len(), 1, "同 key 只保留一条活跃记录");
        assert_eq!(active[0].id, second.id);
        assert_eq!(active[0].source, MemorySource::Explicit);

        // 低优先级推断不能覆盖显式记录
        let mut third = new_memory(scope_id, "用户偏好中文", 5);
        third.source = MemorySource::Inferred;
        third.dedupe_key = Some("用户偏好中文".to_string());
        let third = store.upsert(third).await.unwrap();
        assert_eq!(third.id, second.id, "低优先级写入应返回现有记录");
    }

    #[tokio::test]
    async fn expired_records_are_hidden_and_swept() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        let mut expired = new_memory(scope_id, "已到期的临时事实", 5);
        expired.expires_at = Some(Utc::now() - chrono::Duration::seconds(1));
        store.insert(expired).await.unwrap();
        store
            .insert(new_memory(scope_id, "仍然有效的事实", 3))
            .await
            .unwrap();

        let visible = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(visible.len(), 1, "过期记录不得参与召回");

        let swept = store.expire_overdue(Utc::now()).await.unwrap();
        assert!(swept >= 1, "扫描应至少处理本用例的到期记录");
        let remaining = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(remaining.len(), 1);
    }

    #[tokio::test]
    async fn prune_keeps_newest_records() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        for index in 0..5 {
            store
                .insert(new_memory(scope_id, &format!("记忆{index}"), 3))
                .await
                .unwrap();
        }

        let removed = store
            .prune_scope(MemoryScopeKind::User, scope_id, 2)
            .await
            .unwrap();
        assert_eq!(removed, 3);
        let kept = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(kept.len(), 2);
    }

    /// 1024 维单位向量：第 `axis` 个分量为 1，其余为 0。
    fn unit_vector(axis: usize) -> Vec<f32> {
        let mut values = vec![0.0f32; 1024];
        values[axis] = 1.0;
        values
    }

    #[tokio::test]
    async fn stores_and_recalls_embeddings_by_cosine_distance() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        // 独立模型标识，避免与其它用例写入的向量互相召回
        let model = format!("test-embed-{}", ids.next_id().unwrap());

        let chinese = store
            .insert(new_memory(scope_id, "用户偏好简体中文", 3))
            .await
            .unwrap();
        let dept = store
            .insert(new_memory(scope_id, "用户所在部门是研发部", 3))
            .await
            .unwrap();
        store
            .upsert_embedding(chinese.id, &model, 1024, &unit_vector(0))
            .await
            .unwrap();
        store
            .upsert_embedding(dept.id, &model, 1024, &unit_vector(1))
            .await
            .unwrap();

        let hits = store
            .search_vector(
                MemoryScopeKind::User,
                scope_id,
                &model,
                1024,
                &unit_vector(0),
                10,
            )
            .await
            .unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].0.id, chinese.id, "同向向量应排在最前");
        assert!(hits[0].1 > 0.99, "自身向量相似度应为 1");
        assert!(hits[1].1 < 0.01, "正交向量相似度应接近 0");

        // 覆盖写入指向另一条记忆的向量方向后，排序随之改变
        store
            .upsert_embedding(chinese.id, &model, 1024, &unit_vector(1))
            .await
            .unwrap();
        let hits = store
            .search_vector(
                MemoryScopeKind::User,
                scope_id,
                &model,
                1024,
                &unit_vector(0),
                10,
            )
            .await
            .unwrap();
        assert_eq!(hits[0].0.id, dept.id, "覆盖写入后按新向量排序");
    }

    #[tokio::test]
    async fn lists_only_memories_missing_current_embedding() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        let model = format!("test-embed-{}", ids.next_id().unwrap());

        let embedded = store
            .insert(new_memory(scope_id, "已有向量的记忆", 3))
            .await
            .unwrap();
        let pending = store
            .insert(new_memory(scope_id, "缺少向量的记忆", 3))
            .await
            .unwrap();
        store
            .upsert_embedding(embedded.id, &model, 1024, &unit_vector(0))
            .await
            .unwrap();

        let missing = store
            .list_missing_embeddings(&model, 1024, 10)
            .await
            .unwrap();
        let ids: Vec<i64> = missing.iter().map(|record| record.id).collect();
        assert!(ids.contains(&pending.id));
        assert!(!ids.contains(&embedded.id));
    }

    #[tokio::test]
    async fn source_ids_round_trip_and_cascade_soft_delete() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        let model = format!("test-embed-{}", ids.next_id().unwrap());

        let root = store
            .insert(new_memory(scope_id, "根记忆", 3))
            .await
            .unwrap();
        store
            .upsert_embedding(root.id, &model, 1024, &unit_vector(0))
            .await
            .unwrap();

        let mut derived = new_memory(scope_id, "派生记忆", 3);
        derived.source_ids = vec![root.id];
        let derived = store.insert(derived).await.unwrap();
        assert_eq!(derived.source_ids, vec![root.id], "血缘应随读取返回");
        store
            .upsert_embedding(derived.id, &model, 1024, &unit_vector(1))
            .await
            .unwrap();

        let mut grand = new_memory(scope_id, "孙派生记忆", 3);
        grand.source_ids = vec![derived.id];
        let grand = store.insert(grand).await.unwrap();

        let unrelated = store
            .insert(new_memory(scope_id, "无关记忆", 3))
            .await
            .unwrap();

        let deleted = store.soft_delete_cascade(root.id, scope_id).await.unwrap();
        assert_eq!(deleted, 3, "根、派生与孙派生都应级联失效");

        let remaining = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, unrelated.id);

        let hits = store
            .search_vector(
                MemoryScopeKind::User,
                scope_id,
                &model,
                1024,
                &unit_vector(0),
                10,
            )
            .await
            .unwrap();
        let hit_ids: Vec<i64> = hits.iter().map(|(record, _)| record.id).collect();
        assert!(!hit_ids.contains(&root.id) && !hit_ids.contains(&derived.id));

        let alive: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM llm_memory_embedding WHERE memory_id = ANY($1)",
        )
        .bind(&[root.id, derived.id, grand.id][..])
        .fetch_one(&store.pool)
        .await
        .unwrap();
        assert_eq!(alive, 0, "失效记忆的向量应同步删除");
    }

    #[tokio::test]
    async fn soft_delete_rejects_non_owner() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let owner = ids.next_id().unwrap();
        let other = ids.next_id().unwrap();
        let record = store
            .insert(new_memory(owner, "私有记忆", 3))
            .await
            .unwrap();

        let deleted = store.soft_delete_cascade(record.id, other).await.unwrap();
        assert_eq!(deleted, 0, "非归属用户不能删除");
        let visible = store
            .search(MemoryScopeKind::User, owner, &[], 10)
            .await
            .unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].status, MemoryStatus::Active);
    }

    #[tokio::test]
    async fn page_for_user_returns_owned_memories_only() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let user = ids.next_id().unwrap();
        let other = ids.next_id().unwrap();
        let conversation = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO llm_conversation (id, user_id, title) VALUES ($1, $2, '测试会话')",
        )
        .bind(conversation)
        .bind(user)
        .execute(&store.pool)
        .await
        .unwrap();

        store
            .insert(new_memory(user, "用户级记忆", 3))
            .await
            .unwrap();
        let mut conversation_memory = new_memory(conversation, "会话级记忆", 3);
        conversation_memory.scope_kind = MemoryScopeKind::Conversation;
        store.insert(conversation_memory).await.unwrap();
        store
            .insert(new_memory(other, "他人记忆", 3))
            .await
            .unwrap();
        let deleted = store
            .insert(new_memory(user, "已删除记忆", 3))
            .await
            .unwrap();
        store.soft_delete_cascade(deleted.id, user).await.unwrap();

        let page = store.page_for_user(user, 1, 10).await.unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.list.len(), 2);
        assert!(
            page.list
                .iter()
                .all(|record| record.status != MemoryStatus::Deleted)
        );
        assert!(
            page.list
                .iter()
                .all(|record| record.scope_id == user || record.scope_id == conversation)
        );
    }

    #[tokio::test]
    async fn soft_deleted_memory_can_be_recreated() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        let source_message = ids.next_id().unwrap();

        let mut original = new_memory(scope_id, "可重建偏好", 3);
        original.source_message_id = Some(source_message);
        original.dedupe_key = Some("可重建偏好".to_string());
        let original = store.insert(original).await.unwrap();
        store
            .soft_delete_cascade(original.id, scope_id)
            .await
            .unwrap();

        // 软删后同内容、同来源消息可以重新写入，不被唯一索引挡住
        let mut rebuilt = new_memory(scope_id, "可重建偏好", 4);
        rebuilt.source_message_id = Some(source_message);
        rebuilt.dedupe_key = Some("可重建偏好".to_string());
        let rebuilt = store.upsert(rebuilt).await.unwrap();
        assert_ne!(rebuilt.id, original.id);
        assert_eq!(rebuilt.status, MemoryStatus::Active);

        let active = store
            .search(MemoryScopeKind::User, scope_id, &[], 10)
            .await
            .unwrap();
        assert_eq!(active.len(), 1, "只保留重建后的活跃记录");
        assert_eq!(active[0].id, rebuilt.id);
    }

    #[tokio::test]
    async fn prune_scope_ignores_soft_deleted() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let scope_id = ids.next_id().unwrap();
        let mut records = Vec::new();
        for index in 0..4 {
            records.push(
                store
                    .insert(new_memory(scope_id, &format!("记忆{index}"), 3))
                    .await
                    .unwrap(),
            );
        }
        store
            .soft_delete_cascade(records[0].id, scope_id)
            .await
            .unwrap();

        let removed = store
            .prune_scope(MemoryScopeKind::User, scope_id, 2)
            .await
            .unwrap();
        assert_eq!(removed, 1, "墓碑不占保留配额，只淘汰一条有效记录");
    }
}
