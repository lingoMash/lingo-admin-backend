use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::FileReferenceGuard;
use crate::domain::llm::{
    AttachmentInput, Conversation, ConversationMessage, ConversationPage, ConversationRepository,
    MessageAttachment, MessagePage, MessageRecord, Role,
};

use super::PgStore;

/// 会话列表一次最多返回的条数：避免单用户历史无限增长拖慢首屏。
const CONVERSATION_LIST_LIMIT: i64 = 50;

#[derive(Debug, FromRow)]
struct ConversationRow {
    id: i64,
    agent_id: Option<i64>,
    title: String,
    last_message_at: DateTime<Utc>,
}

impl From<ConversationRow> for Conversation {
    fn from(row: ConversationRow) -> Self {
        Self {
            id: row.id,
            agent_id: row.agent_id,
            title: row.title,
            last_message_at: row.last_message_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct MessageRow {
    id: i64,
    role: String,
    content: String,
    created_at: DateTime<Utc>,
}

impl TryFrom<MessageRow> for ConversationMessage {
    type Error = anyhow::Error;

    fn try_from(row: MessageRow) -> Result<Self, Self::Error> {
        let role = Role::from_db(&row.role)
            .ok_or_else(|| anyhow::anyhow!("未知消息角色：{}", row.role))?;
        Ok(Self {
            id: row.id,
            role,
            content: row.content,
            created_at: row.created_at,
        })
    }
}

/// 只读消息投影：比运行链路多带 `seq`，用于分页与回放定位。
#[derive(Debug, FromRow)]
struct MessageRecordRow {
    id: i64,
    seq: i64,
    role: String,
    content: String,
    created_at: DateTime<Utc>,
}

impl TryFrom<MessageRecordRow> for MessageRecord {
    type Error = anyhow::Error;

    fn try_from(row: MessageRecordRow) -> Result<Self, Self::Error> {
        let role = Role::from_db(&row.role)
            .ok_or_else(|| anyhow::anyhow!("未知消息角色：{}", row.role))?;
        Ok(Self {
            id: row.id,
            seq: row.seq,
            role,
            content: row.content,
            created_at: row.created_at,
        })
    }
}

#[derive(Debug, FromRow)]
// 行结构逐列对应 llm_message_attachment；id、sort、created_at 仅在完整附件回显路径中读取，当前构建下会被判为未使用
#[allow(dead_code)]
struct AttachmentRow {
    id: i64,
    message_id: i64,
    file_id: i64,
    name: String,
    mime: Option<String>,
    size: i64,
    path: Option<String>,
    sort: i32,
    batch_id: Option<i64>,
    created_at: DateTime<Utc>,
}

impl From<AttachmentRow> for MessageAttachment {
    fn from(row: AttachmentRow) -> Self {
        Self {
            id: row.id,
            message_id: row.message_id,
            file_id: row.file_id,
            name: row.name,
            mime: row.mime,
            size: row.size,
            path: row.path,
            sort: row.sort,
            batch_id: row.batch_id,
            created_at: row.created_at,
        }
    }
}

#[async_trait]
impl ConversationRepository for PgStore {
    async fn list_by_user(&self, user_id: i64) -> anyhow::Result<Vec<Conversation>> {
        let rows = sqlx::query_as::<_, ConversationRow>(
            "SELECT id, agent_id, title, last_message_at
             FROM llm_conversation
             WHERE user_id = $1
             ORDER BY last_message_at DESC, id DESC
             LIMIT $2",
        )
        .bind(user_id)
        .bind(CONVERSATION_LIST_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn page_by_user(
        &self,
        user_id: i64,
        page: i64,
        page_size: i64,
    ) -> anyhow::Result<ConversationPage> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let (total,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM llm_conversation WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await?;
        let rows = sqlx::query_as::<_, ConversationRow>(
            "SELECT id, agent_id, title, last_message_at
             FROM llm_conversation
             WHERE user_id = $1
             ORDER BY last_message_at DESC, id DESC
             LIMIT $2 OFFSET $3",
        )
        .bind(user_id)
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&self.pool)
        .await?;
        Ok(ConversationPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn page_messages(
        &self,
        conversation_id: i64,
        page: i64,
        page_size: i64,
    ) -> anyhow::Result<MessagePage> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let (total,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM llm_message WHERE conversation_id = $1")
                .bind(conversation_id)
                .fetch_one(&self.pool)
                .await?;
        let rows = sqlx::query_as::<_, MessageRecordRow>(
            "SELECT id, seq, role, content, created_at
             FROM llm_message
             WHERE conversation_id = $1
             ORDER BY seq DESC
             LIMIT $2 OFFSET $3",
        )
        .bind(conversation_id)
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&self.pool)
        .await?;
        Ok(MessagePage {
            total,
            list: rows
                .into_iter()
                .map(MessageRecord::try_from)
                .collect::<anyhow::Result<_>>()?,
        })
    }

    async fn find(&self, user_id: i64, id: i64) -> anyhow::Result<Option<Conversation>> {
        let row = sqlx::query_as::<_, ConversationRow>(
            "SELECT id, agent_id, title, last_message_at
             FROM llm_conversation
             WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn create(&self, user_id: i64, title: &str) -> anyhow::Result<Conversation> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, ConversationRow>(
            "INSERT INTO llm_conversation (id, user_id, title)
             VALUES ($1, $2, $3)
             RETURNING id, agent_id, title, last_message_at",
        )
        .bind(id)
        .bind(user_id)
        .bind(title)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn set_agent(&self, conversation_id: i64, agent_id: Option<i64>) -> anyhow::Result<bool> {
        let result = sqlx::query("UPDATE llm_conversation SET agent_id = $2 WHERE id = $1")
            .bind(conversation_id)
            .bind(agent_id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn delete(&self, user_id: i64, id: i64) -> anyhow::Result<bool> {
        // 归属校验与删除合并为单条语句；消息、附件与 run 由外键级联清理。
        // 会话级记忆没有外键，需在同一事务内显式清理，避免删除后残留。
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query("DELETE FROM llm_conversation WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        if result.rows_affected() == 1 {
            // 物理删除会话级记忆前，先按 source_ids 失效引用它们的派生记忆并清理向量
            super::llm_memory::invalidate_derived_from_conversation(&mut tx, id, user_id).await?;
            sqlx::query(
                "DELETE FROM llm_memory WHERE scope_kind = 'conversation' AND scope_id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    async fn append_message_with_attachments(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
        attachments: &[AttachmentInput],
    ) -> anyhow::Result<ConversationMessage> {
        let id = self.ids.next_id()?;
        let mut tx = self.pool.begin().await?;
        // 单条语句完成「会话自增 seq + 消息写入 + 最后消息时间推进」，
        // 并发写入时不会出现同会话重号（唯一约束兜底）；
        // 附件在同一事务内写入，任一步失败整体回滚。
        let row = sqlx::query_as::<_, MessageRow>(
            "WITH seq AS (
                 UPDATE llm_conversation
                 SET next_seq = next_seq + 1,
                     last_message_at = now(),
                     updated_at = now()
                 WHERE id = $1
                 RETURNING next_seq
             )
             INSERT INTO llm_message (id, conversation_id, seq, role, content)
             SELECT $2, $1, seq.next_seq, $3, $4 FROM seq
             RETURNING id, role, content, created_at",
        )
        .bind(conversation_id)
        .bind(id)
        .bind(role.as_str())
        .bind(content)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("会话不存在：{conversation_id}"))?;

        if !attachments.is_empty() {
            // 同一条消息的附件共用批次：前端一次性发送的批量 / 文件夹分组
            let batch_id = self.ids.next_id()?;
            for (sort, item) in attachments.iter().enumerate() {
                let attachment_id = self.ids.next_id()?;
                sqlx::query(
                    "INSERT INTO llm_message_attachment
                         (id, conversation_id, message_id, file_id, name, mime, size, path, sort, batch_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
                )
                .bind(attachment_id)
                .bind(conversation_id)
                .bind(row.id)
                .bind(item.file_id)
                .bind(&item.name)
                .bind(&item.mime)
                .bind(item.size)
                .bind(&item.path)
                .bind(i32::try_from(sort).unwrap_or(i32::MAX))
                .bind(batch_id)
                .execute(&mut *tx)
                .await?;
            }
        }

        tx.commit().await?;
        Ok(row.try_into()?)
    }

    async fn list_attachments_by_message_ids(
        &self,
        message_ids: &[i64],
    ) -> anyhow::Result<Vec<MessageAttachment>> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, AttachmentRow>(
            "SELECT id, message_id, file_id, name, mime, size, path, sort, batch_id, created_at
             FROM llm_message_attachment
             WHERE message_id = ANY($1)
             ORDER BY message_id, sort, id",
        )
        .bind(message_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn recent_messages(
        &self,
        conversation_id: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<ConversationMessage>> {
        let rows = sqlx::query_as::<_, MessageRow>(
            "SELECT id, role, content, created_at
             FROM (
                 SELECT id, role, content, created_at, seq
                 FROM llm_message
                 WHERE conversation_id = $1
                 ORDER BY seq DESC
                 LIMIT $2
             ) recent
             ORDER BY seq",
        )
        .bind(conversation_id)
        .bind(limit.max(1))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(ConversationMessage::try_from)
            .collect()
    }

    async fn update_title_if_default(
        &self,
        conversation_id: i64,
        title: &str,
        default_title: &str,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE llm_conversation
             SET title = $2, updated_at = now()
             WHERE id = $1 AND title = $3",
        )
        .bind(conversation_id)
        .bind(title)
        .bind(default_title)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }
}

#[async_trait]
impl FileReferenceGuard for PgStore {
    async fn file_referenced(&self, file_id: i64) -> anyhow::Result<bool> {
        // 文件模块不感知 LLM / 知识库表结构：引用判定只由本实现承担
        let exists: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM llm_message_attachment WHERE file_id = $1
             UNION ALL
             SELECT 1 FROM kb_document WHERE file_id = $1 AND deleted_at IS NULL
             LIMIT 1",
        )
        .bind(file_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(exists.is_some())
    }

    async fn release_soft_deleted(&self, file_id: i64) -> anyhow::Result<u64> {
        // 软删文档保留行与外键；文件真正删除前在此释放，避免 DELETE sys_file 触发外键约束
        let result = sqlx::query(
            "UPDATE kb_document SET file_id = NULL
             WHERE file_id = $1 AND deleted_at IS NOT NULL",
        )
        .bind(file_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::llm::DEFAULT_CONVERSATION_TITLE;
    use crate::infra::db::test_db;

    #[tokio::test]
    async fn conversation_lifecycle_is_scoped_to_user() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let owner = ids.next_id().unwrap();
        let other = ids.next_id().unwrap();

        let created = store
            .create(owner, DEFAULT_CONVERSATION_TITLE)
            .await
            .unwrap();
        assert_eq!(created.title, DEFAULT_CONVERSATION_TITLE);
        assert!(store.find(other, created.id).await.unwrap().is_none());
        assert!(store.find(owner, created.id).await.unwrap().is_some());

        let first = store
            .append_message(created.id, Role::User, "第一问")
            .await
            .unwrap();
        let second = store
            .append_message(created.id, Role::Assistant, "第一答")
            .await
            .unwrap();
        assert_ne!(first.id, second.id);

        let recent = store.recent_messages(created.id, 10).await.unwrap();
        assert_eq!(
            recent
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["第一问", "第一答"]
        );
        assert_eq!(recent[0].role, Role::User);
        assert_eq!(recent[1].role, Role::Assistant);

        // 只允许从初始标题覆盖一次，避免模型总结覆盖后续人工标题
        assert!(
            !store
                .update_title_if_default(created.id, "标题A", "其他初始值")
                .await
                .unwrap()
        );
        assert!(
            store
                .update_title_if_default(created.id, "标题A", DEFAULT_CONVERSATION_TITLE)
                .await
                .unwrap()
        );
        assert!(
            !store
                .update_title_if_default(created.id, "标题B", DEFAULT_CONVERSATION_TITLE)
                .await
                .unwrap()
        );
        assert_eq!(
            store.find(owner, created.id).await.unwrap().unwrap().title,
            "标题A"
        );

        assert_eq!(store.list_by_user(owner).await.unwrap().len(), 1);
        assert!(store.list_by_user(other).await.unwrap().is_empty());

        // 删除严格限定归属：他人删除无效，本人删除后消息随之级联清理
        assert!(!store.delete(other, created.id).await.unwrap());
        assert!(store.find(owner, created.id).await.unwrap().is_some());
        assert!(store.delete(owner, created.id).await.unwrap());
        assert!(store.find(owner, created.id).await.unwrap().is_none());
        assert!(
            store
                .recent_messages(created.id, 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(store.list_by_user(owner).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn recent_messages_respects_limit_and_keeps_ascending_order() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let owner = ids.next_id().unwrap();
        let conversation = store
            .create(owner, DEFAULT_CONVERSATION_TITLE)
            .await
            .unwrap();

        for index in 1..=5 {
            store
                .append_message(conversation.id, Role::User, &format!("消息{index}"))
                .await
                .unwrap();
        }

        let recent = store.recent_messages(conversation.id, 3).await.unwrap();
        assert_eq!(
            recent
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["消息3", "消息4", "消息5"]
        );
    }

    #[tokio::test]
    async fn conversation_and_message_paging_are_user_scoped() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let owner = ids.next_id().unwrap();
        let other = ids.next_id().unwrap();

        let active = store
            .create(owner, DEFAULT_CONVERSATION_TITLE)
            .await
            .unwrap();
        let idle = store
            .create(owner, DEFAULT_CONVERSATION_TITLE)
            .await
            .unwrap();
        store
            .create(other, DEFAULT_CONVERSATION_TITLE)
            .await
            .unwrap();

        for index in 1..=5 {
            store
                .append_message(active.id, Role::User, &format!("消息{index}"))
                .await
                .unwrap();
        }

        // 会话分页只返回本人，最近有消息的会话排在最前
        let page = store.page_by_user(owner, 1, 1).await.unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.list.len(), 1);
        assert_eq!(page.list[0].id, active.id);
        assert_ne!(page.list[0].id, idle.id);

        // 消息按 seq 倒序：第 1 页为最新
        let messages = store.page_messages(active.id, 1, 2).await.unwrap();
        assert_eq!(messages.total, 5);
        assert_eq!(messages.list.len(), 2);
        assert_eq!(messages.list[0].seq, 5);
        assert_eq!(messages.list[0].content, "消息5");
        assert_eq!(messages.list[1].seq, 4);

        let third = store.page_messages(active.id, 3, 2).await.unwrap();
        assert_eq!(third.list.len(), 1);
        assert_eq!(third.list[0].seq, 1);

        assert_eq!(store.page_by_user(other, 1, 10).await.unwrap().total, 1);
    }
}
