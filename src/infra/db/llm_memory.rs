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
     source, confidence, dedupe_key, superseded_by, importance, status, expires_at, created_at, \
     updated_at";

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
            importance: u8::try_from(row.importance.clamp(0, 255)).unwrap_or(3),
            status: MemoryStatus::from_db(&row.status),
            expires_at: row.expires_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

#[async_trait]
impl MemoryRepository for PgStore {
    async fn insert(&self, input: NewMemory) -> anyhow::Result<MemoryRecord> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, MemoryRow>(&format!(
            "INSERT INTO llm_memory
                 (id, scope_kind, scope_id, kind, content, source_message_id,
                  source, confidence, dedupe_key, importance, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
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
                  source, confidence, dedupe_key, importance, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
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
                 WHERE scope_kind = $1 AND scope_id = $2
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
}
