use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{
    MessageCreateInput, MessagePage, MessageQuery, MessageRepository, MessageUnread, UserMessage,
};

use super::PgStore;

#[derive(Debug, FromRow)]
struct UserMessageRow {
    id: i64,
    user_id: i64,
    sender_id: Option<i64>,
    sender_name: Option<String>,
    category: i16,
    level: String,
    title: String,
    content: String,
    read_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl From<UserMessageRow> for UserMessage {
    fn from(row: UserMessageRow) -> Self {
        Self {
            id: row.id,
            user_id: row.user_id,
            sender_id: row.sender_id,
            sender_name: row.sender_name,
            category: row.category,
            level: row.level,
            title: row.title,
            content: row.content,
            read_at: row.read_at,
            created_at: row.created_at,
        }
    }
}

macro_rules! message_columns {
    () => {
        "m.id, m.user_id, m.sender_id, COALESCE(u.nickname, u.user_name) AS sender_name,
         m.category, m.level, m.title, m.content, m.read_at, m.created_at"
    };
}

#[async_trait]
impl MessageRepository for PgStore {
    async fn create_many(&self, inputs: &[MessageCreateInput]) -> anyhow::Result<usize> {
        if inputs.is_empty() {
            return Ok(0);
        }
        // 主键在进入批量语句前统一生成，避免在 bind 闭包里传播错误
        let ids = inputs
            .iter()
            .map(|_| self.ids.next_id())
            .collect::<anyhow::Result<Vec<_>>>()?;

        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO sys_message (id, user_id, sender_id, category, level, title, content) ",
        );
        qb.push_values(inputs.iter().zip(ids), |mut b, (input, id)| {
            b.push_bind(id)
                .push_bind(input.user_id)
                .push_bind(input.sender_id)
                .push_bind(input.category)
                .push_bind(input.level.clone())
                .push_bind(input.title.clone())
                .push_bind(input.content.clone());
        });
        let result = qb.build().execute(&self.pool).await?;
        Ok(result.rows_affected() as usize)
    }

    async fn page(&self, user_id: i64, query: &MessageQuery) -> anyhow::Result<MessagePage> {
        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM sys_message m WHERE m.user_id = ");
        count_qb.push_bind(user_id);
        push_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            message_columns!(),
            " FROM sys_message m
              LEFT JOIN sys_user u ON u.id = m.sender_id AND u.deleted_at IS NULL
              WHERE m.user_id = "
        ));
        list_qb.push_bind(user_id);
        push_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY m.created_at DESC, m.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);

        let rows = list_qb
            .build_query_as::<UserMessageRow>()
            .fetch_all(&self.pool)
            .await?;

        Ok(MessagePage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn unread(&self, user_id: i64) -> anyhow::Result<MessageUnread> {
        let (total, notices, messages, todos): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*) AS total,
                    COUNT(*) FILTER (WHERE category = 0) AS notices,
                    COUNT(*) FILTER (WHERE category = 1) AS messages,
                    COUNT(*) FILTER (WHERE category = 2) AS todos
             FROM sys_message
             WHERE user_id = $1 AND read_at IS NULL",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(MessageUnread {
            total,
            notices,
            messages,
            todos,
        })
    }

    async fn mark_read(&self, user_id: i64, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE sys_message SET read_at = now()
             WHERE id = $1 AND user_id = $2 AND read_at IS NULL",
        )
        .bind(id)
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn mark_all_read(&self, user_id: i64) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "UPDATE sys_message SET read_at = now()
             WHERE user_id = $1 AND read_at IS NULL",
        )
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }
}

fn push_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &MessageQuery) {
    if let Some(category) = query.category {
        qb.push(" AND m.category = ").push_bind(category);
    }
    if query.unread_only {
        qb.push(" AND m.read_at IS NULL");
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    /// 种子：一个用户与其归属部门。
    async fn seed_user(pool: &sqlx::PgPool, ids: &crate::utils::id::Snowflake) -> i64 {
        let dept_id = ids.next_id().unwrap();
        let user_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_dept (id, pid, name, sort, status, ancestors)
             VALUES ($1, NULL, $2, 0, 1, '0')",
        )
        .bind(dept_id)
        .bind(format!("消息测试部门-{dept_id}"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sys_user (id, dept_id, user_name, password_hash, status, create_by)
             VALUES ($1, $2, $3, 'x', 1, $1)",
        )
        .bind(user_id)
        .bind(dept_id)
        .bind(format!("message_pg_{user_id}"))
        .execute(pool)
        .await
        .unwrap();
        user_id
    }

    fn input(user_id: i64, sender_id: i64, category: i16, title: &str) -> MessageCreateInput {
        MessageCreateInput {
            user_id,
            sender_id: Some(sender_id),
            category,
            level: "info".to_string(),
            title: title.to_string(),
            content: "正文".to_string(),
        }
    }

    #[tokio::test]
    async fn message_persist_page_unread_and_read_are_user_scoped() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let user_id = seed_user(&pool, &ids).await;
        let other_id = seed_user(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());

        let inserted = store
            .create_many(&[
                input(user_id, 1, 0, "通知一"),
                input(user_id, 1, 1, "消息一"),
                input(user_id, 1, 2, "待办一"),
                input(other_id, 1, 0, "他人通知"),
            ])
            .await
            .unwrap();
        assert_eq!(inserted, 4);

        // 列表只返回本人消息，按创建时间倒序
        let page = store.page(user_id, &MessageQuery::default()).await.unwrap();
        assert_eq!(page.total, 3);
        assert_eq!(page.list.len(), 3);
        assert!(page.list.iter().all(|item| item.user_id == user_id));

        // 分组过滤
        let notices = store
            .page(
                user_id,
                &MessageQuery {
                    category: Some(0),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(notices.total, 1);
        assert_eq!(notices.list[0].title, "通知一");

        // 未读数按分组统计
        let unread = store.unread(user_id).await.unwrap();
        assert_eq!(unread.total, 3);
        assert_eq!(unread.notices, 1);
        assert_eq!(unread.messages, 1);
        assert_eq!(unread.todos, 1);
        assert_eq!(store.unread(other_id).await.unwrap().total, 1);

        // 单条已读：只能读自己的；重复标记返回 false
        let target = page.list[0].id;
        assert!(!store.mark_read(other_id, target).await.unwrap());
        assert!(store.mark_read(user_id, target).await.unwrap());
        assert!(!store.mark_read(user_id, target).await.unwrap());
        assert_eq!(store.unread(user_id).await.unwrap().total, 2);

        // 仅未读过滤
        let unread_page = store
            .page(
                user_id,
                &MessageQuery {
                    unread_only: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(unread_page.total, 2);

        // 全部已读只影响本人
        assert_eq!(store.mark_all_read(user_id).await.unwrap(), 2);
        assert_eq!(store.unread(user_id).await.unwrap().total, 0);
        assert_eq!(store.unread(other_id).await.unwrap().total, 1);
    }

    #[tokio::test]
    async fn empty_batch_is_noop() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let store = PgStore::new(pool, test_db::snowflake());
        assert_eq!(store.create_many(&[]).await.unwrap(), 0);
    }
}
