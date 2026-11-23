use async_trait::async_trait;
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{Tool, ToolQuery, ToolRepository};

use super::PgStore;

#[derive(Debug, FromRow)]
struct ToolRow {
    id: i64,
    name: String,
    description: String,
    input_schema: serde_json::Value,
    output_schema: Option<serde_json::Value>,
    exposure: String,
    route: Option<String>,
    source: String,
    version: String,
    status: String,
    super_only: bool,
}

impl From<ToolRow> for Tool {
    fn from(row: ToolRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            input_schema: row.input_schema,
            output_schema: row.output_schema,
            exposure: row.exposure,
            route: row.route,
            source: row.source,
            version: row.version,
            status: row.status,
            super_only: row.super_only,
        }
    }
}

macro_rules! tool_columns {
    () => {
        "id, name, description, input_schema, output_schema, exposure, route, source, version, status, super_only"
    };
}

const SQL_LIST_REGISTERED: &str = concat!(
    "SELECT ",
    tool_columns!(),
    " FROM sys_tool WHERE status = 'registered' ORDER BY name"
);
const SQL_FIND_TOOL: &str = concat!("SELECT ", tool_columns!(), " FROM sys_tool WHERE id = $1");
const SQL_FIND_BY_NAME: &str =
    concat!("SELECT ", tool_columns!(), " FROM sys_tool WHERE name = $1");
const SQL_UPDATE_STATUS: &str = "UPDATE sys_tool SET status = $2, updated_at = now() WHERE id = $1";
const SQL_DELETE: &str = "DELETE FROM sys_tool WHERE id = $1 AND status = 'disabled'";
const SQL_LIST_FOR_USER: &str = concat!(
    "SELECT DISTINCT ",
    "t.id, t.name, t.description, t.input_schema, t.output_schema, t.exposure, t.route, ",
    "t.source, t.version, t.status, t.super_only
             FROM sys_tool t
             JOIN sys_role_tool rt ON rt.tool_id = t.id
             JOIN sys_role r ON r.id = rt.role_id AND r.status = 1
             JOIN sys_user_role ur ON ur.role_id = rt.role_id
             WHERE ur.user_id = $1 AND t.status = 'registered' AND t.super_only = FALSE
             ORDER BY t.name"
);

#[async_trait]
impl ToolRepository for PgStore {
    async fn list_registered(&self) -> anyhow::Result<Vec<Tool>> {
        let rows = sqlx::query_as::<_, ToolRow>(SQL_LIST_REGISTERED)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list(&self, query: &ToolQuery) -> anyhow::Result<Vec<Tool>> {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            tool_columns!(),
            " FROM sys_tool WHERE TRUE"
        ));
        if let Some(keyword) = query.keyword.as_deref() {
            qb.push(" AND (name ILIKE ")
                .push_bind(format!("%{keyword}%"))
                .push(" OR description ILIKE ")
                .push_bind(format!("%{keyword}%"))
                .push(")");
        }
        if let Some(exposure) = query.exposure.as_deref() {
            qb.push(" AND exposure = ").push_bind(exposure.to_string());
        }
        if let Some(status) = query.status.as_deref() {
            qb.push(" AND status = ").push_bind(status.to_string());
        }
        qb.push(" ORDER BY name");
        let rows = qb.build_query_as::<ToolRow>().fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_tool(&self, id: i64) -> anyhow::Result<Option<Tool>> {
        let row = sqlx::query_as::<_, ToolRow>(SQL_FIND_TOOL)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn find_by_name(&self, name: &str) -> anyhow::Result<Option<Tool>> {
        let row = sqlx::query_as::<_, ToolRow>(SQL_FIND_BY_NAME)
            .bind(name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn list_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Tool>> {
        let rows = sqlx::query_as::<_, ToolRow>(SQL_LIST_FOR_USER)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_status(&self, id: i64, status: &str) -> anyhow::Result<bool> {
        let result = sqlx::query(SQL_UPDATE_STATUS)
            .bind(id)
            .bind(status)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn delete(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(SQL_DELETE).bind(id).execute(&self.pool).await?;
        Ok(result.rows_affected() == 1)
    }
}
