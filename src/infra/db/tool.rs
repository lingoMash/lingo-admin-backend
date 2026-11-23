use async_trait::async_trait;
use sqlx::FromRow;

use crate::domain::{Tool, ToolRepository};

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
}
