use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::{Post, PostInput, PostRepository};

use super::PgStore;

#[derive(Debug, FromRow)]
struct PostRow {
    id: i64,
    name: String,
    description: String,
    sort: i32,
    status: i16,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<PostRow> for Post {
    fn from(row: PostRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            sort: row.sort,
            status: row.status,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! post_columns {
    () => {
        "id, name, description, sort, status, created_at, updated_at"
    };
}

#[async_trait]
impl PostRepository for PgStore {
    async fn list_all(&self) -> anyhow::Result<Vec<Post>> {
        let rows = sqlx::query_as::<_, PostRow>(concat!(
            "SELECT ",
            post_columns!(),
            " FROM sys_post ORDER BY sort, id"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<Post>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, PostRow>(concat!(
            "SELECT ",
            post_columns!(),
            " FROM sys_post WHERE id = ANY($1) ORDER BY sort, id"
        ))
        .bind(ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find(&self, id: i64) -> anyhow::Result<Option<Post>> {
        let row = sqlx::query_as::<_, PostRow>(concat!(
            "SELECT ",
            post_columns!(),
            " FROM sys_post WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM sys_post
                WHERE name = $1 AND ($2::bigint IS NULL OR id <> $2)
             )",
        )
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn count_users(&self, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sys_user WHERE post_id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    async fn create(&self, input: &PostInput) -> anyhow::Result<Post> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, PostRow>(concat!(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING ",
            post_columns!()
        ))
        .bind(id)
        .bind(&input.name)
        .bind(&input.description)
        .bind(input.sort)
        .bind(input.status)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn update(&self, id: i64, input: &PostInput) -> anyhow::Result<Option<Post>> {
        let row = sqlx::query_as::<_, PostRow>(concat!(
            "UPDATE sys_post
             SET name = $2, description = $3, sort = $4, status = $5, updated_at = now()
             WHERE id = $1
             RETURNING ",
            post_columns!()
        ))
        .bind(id)
        .bind(&input.name)
        .bind(&input.description)
        .bind(input.sort)
        .bind(input.status)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn delete(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    #[tokio::test]
    async fn post_crud_roundtrip() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let name = format!("岗位测试-{}", ids.next_id().unwrap());

        let created = store
            .create(&PostInput {
                name: name.clone(),
                description: "岗位说明".into(),
                sort: 1,
                status: 1,
            })
            .await
            .unwrap();
        assert_eq!(created.name, name);
        assert!(store.name_exists(&name, None).await.unwrap());
        assert!(!store.name_exists(&name, Some(created.id)).await.unwrap());
        assert_eq!(store.count_users(created.id).await.unwrap(), 0);

        let updated = store
            .update(
                created.id,
                &PostInput {
                    name: name.clone(),
                    description: "岗位说明（更新）".into(),
                    sort: 2,
                    status: 0,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.description, "岗位说明（更新）");
        assert_eq!(updated.status, 0);

        let listed = store.list_by_ids(&[created.id]).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);

        assert!(store.delete(created.id).await.unwrap());
        assert!(store.find(created.id).await.unwrap().is_none());
    }
}
