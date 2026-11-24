use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{ConfigItem, ConfigPage, ConfigPageQuery, ConfigRepository};

use super::PgStore;

#[derive(Debug, FromRow)]
struct ConfigRow {
    id: i64,
    config_key: String,
    config_name: String,
    config_value: String,
    remark: Option<String>,
    status: i16,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<ConfigRow> for ConfigItem {
    fn from(row: ConfigRow) -> Self {
        Self {
            id: row.id,
            config_key: row.config_key,
            config_name: row.config_name,
            config_value: row.config_value,
            remark: row.remark,
            status: row.status,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! config_columns {
    () => {
        "id, config_key, config_name, config_value, remark, status, created_at, updated_at"
    };
}

/// 追加可选过滤条件；调用方已写好 `WHERE 1 = 1`。
fn push_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &ConfigPageQuery) {
    if let Some(keyword) = query.keyword.as_deref() {
        let pattern = format!("%{keyword}%");
        qb.push(" AND (config_key ILIKE ")
            .push_bind(pattern.clone())
            .push(" OR config_name ILIKE ")
            .push_bind(pattern)
            .push(")");
    }
    if let Some(status) = query.status {
        qb.push(" AND status = ").push_bind(status);
    }
}

#[async_trait]
impl ConfigRepository for PgStore {
    async fn page(&self, query: &ConfigPageQuery) -> anyhow::Result<ConfigPage> {
        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM sys_config WHERE 1 = 1");
        push_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            config_columns!(),
            " FROM sys_config WHERE 1 = 1"
        ));
        push_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY config_key, id LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);

        let rows = list_qb
            .build_query_as::<ConfigRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(ConfigPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn find_by_id(&self, id: i64) -> anyhow::Result<Option<ConfigItem>> {
        let row = sqlx::query_as::<_, ConfigRow>(concat!(
            "SELECT ",
            config_columns!(),
            " FROM sys_config WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_by_key(&self, key: &str) -> anyhow::Result<Option<ConfigItem>> {
        let row = sqlx::query_as::<_, ConfigRow>(concat!(
            "SELECT ",
            config_columns!(),
            " FROM sys_config WHERE config_key = $1"
        ))
        .bind(key)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn key_exists(&self, key: &str, exclude_id: Option<i64>) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM sys_config
                WHERE config_key = $1 AND ($2::bigint IS NULL OR id <> $2)
             )",
        )
        .bind(key)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn create(
        &self,
        key: &str,
        name: &str,
        value: &str,
        remark: Option<&str>,
        status: i16,
    ) -> anyhow::Result<ConfigItem> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, ConfigRow>(concat!(
            "INSERT INTO sys_config (id, config_key, config_name, config_value, remark, status)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING ",
            config_columns!()
        ))
        .bind(id)
        .bind(key)
        .bind(name)
        .bind(value)
        .bind(remark)
        .bind(status)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn update(
        &self,
        id: i64,
        name: &str,
        value: &str,
        remark: Option<&str>,
        status: i16,
    ) -> anyhow::Result<Option<ConfigItem>> {
        let row = sqlx::query_as::<_, ConfigRow>(concat!(
            "UPDATE sys_config
             SET config_name = $2, config_value = $3, remark = $4, status = $5, updated_at = now()
             WHERE id = $1
             RETURNING ",
            config_columns!()
        ))
        .bind(id)
        .bind(name)
        .bind(value)
        .bind(remark)
        .bind(status)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn delete(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM sys_config WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }
}
