use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool, postgres::PgPoolOptions};

use crate::config::DatabaseConfig;
use crate::domain::{
    Menu, MenuRepository, Role, RoleRepository, Tool, ToolRepository, User, UserPage,
    UserRepository,
};

/// 建立连接池；连接串只在数据访问层内使用（规范 01）。
pub async fn connect(cfg: &DatabaseConfig) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .connect(&cfg.url)
        .await?;
    Ok(pool)
}

/// PostgreSQL 数据访问实现。
pub struct PgStore {
    pool: PgPool,
}

impl PgStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct UserRow {
    id: i64,
    dept_id: Option<i64>,
    user_name: String,
    password_hash: String,
    nickname: Option<String>,
    avatar: Option<String>,
    gender: Option<i16>,
    email: Option<String>,
    tel: Option<String>,
    status: i16,
    remark: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<UserRow> for User {
    fn from(row: UserRow) -> Self {
        Self {
            id: row.id,
            dept_id: row.dept_id,
            user_name: row.user_name,
            password_hash: row.password_hash,
            nickname: row.nickname,
            avatar: row.avatar,
            gender: row.gender,
            email: row.email,
            tel: row.tel,
            status: row.status,
            remark: row.remark,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const USER_COLUMNS: &str = "id, dept_id, user_name, password_hash, nickname, avatar, gender, email, tel, status, remark, created_at, updated_at";

#[async_trait]
impl UserRepository for PgStore {
    async fn find_by_username(&self, user_name: &str) -> anyhow::Result<Option<User>> {
        let sql = format!("SELECT {USER_COLUMNS} FROM sys_user WHERE user_name = $1");
        let row = sqlx::query_as::<_, UserRow>(&sql)
            .bind(user_name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn find_by_id(&self, id: i64) -> anyhow::Result<Option<User>> {
        let sql = format!("SELECT {USER_COLUMNS} FROM sys_user WHERE id = $1");
        let row = sqlx::query_as::<_, UserRow>(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn count(&self) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sys_user")
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    async fn page(
        &self,
        page: i64,
        page_size: i64,
        keyword: Option<&str>,
        status: Option<i16>,
    ) -> anyhow::Result<UserPage> {
        const FILTER: &str = "($1::text IS NULL
                OR user_name ILIKE '%' || $1 || '%'
                OR COALESCE(nickname, '') ILIKE '%' || $1 || '%')
             AND ($2::smallint IS NULL OR status = $2)";

        let count_sql = format!("SELECT COUNT(*) FROM sys_user WHERE {FILTER}");
        let (total,): (i64,) = sqlx::query_as(&count_sql)
            .bind(keyword)
            .bind(status)
            .fetch_one(&self.pool)
            .await?;

        let list_sql = format!(
            "SELECT {USER_COLUMNS} FROM sys_user WHERE {FILTER} ORDER BY id LIMIT $3 OFFSET $4"
        );
        let rows = sqlx::query_as::<_, UserRow>(&list_sql)
            .bind(keyword)
            .bind(status)
            .bind(page_size)
            .bind((page - 1).max(0) * page_size)
            .fetch_all(&self.pool)
            .await?;

        Ok(UserPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn create(
        &self,
        user_name: &str,
        password_hash: &str,
        nickname: Option<&str>,
    ) -> anyhow::Result<User> {
        let sql = format!(
            "INSERT INTO sys_user (user_name, password_hash, nickname, status) VALUES ($1, $2, $3, 1) RETURNING {USER_COLUMNS}"
        );
        let row = sqlx::query_as::<_, UserRow>(&sql)
            .bind(user_name)
            .bind(password_hash)
            .bind(nickname)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.into())
    }

    async fn assign_role_by_code(&self, user_id: i64, role_code: &str) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO sys_user_role (user_id, role_id)
             SELECT $1, id FROM sys_role WHERE code = $2
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(role_code)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[derive(Debug, FromRow)]
struct RoleRow {
    id: i64,
    code: String,
    name: String,
    data_scope: String,
    status: i16,
}

#[async_trait]
impl RoleRepository for PgStore {
    async fn roles_of_user(&self, user_id: i64) -> anyhow::Result<Vec<Role>> {
        let rows = sqlx::query_as::<_, RoleRow>(
            "SELECT r.id, r.code, r.name, r.data_scope, r.status
             FROM sys_role r
             JOIN sys_user_role ur ON ur.role_id = r.id
             WHERE ur.user_id = $1 AND r.status = 1
             ORDER BY r.id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| Role {
                id: r.id,
                code: r.code,
                name: r.name,
                data_scope: r.data_scope,
                status: r.status,
            })
            .collect())
    }
}

#[derive(Debug, FromRow)]
struct MenuRow {
    id: i64,
    pid: Option<i64>,
    #[sqlx(rename = "type")]
    kind: String,
    name: String,
    title: String,
    path: Option<String>,
    component_path: Option<String>,
    icon: Option<String>,
    sort: i32,
    tool_id: Option<i64>,
    meta: serde_json::Value,
    status: i16,
}

impl From<MenuRow> for Menu {
    fn from(row: MenuRow) -> Self {
        Self {
            id: row.id,
            pid: row.pid,
            kind: row.kind,
            name: row.name,
            title: row.title,
            path: row.path,
            component_path: row.component_path,
            icon: row.icon,
            sort: row.sort,
            tool_id: row.tool_id,
            meta: row.meta,
            status: row.status,
        }
    }
}

const MENU_COLUMNS: &str =
    "id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status";

#[async_trait]
impl MenuRepository for PgStore {
    async fn list_navigation(&self) -> anyhow::Result<Vec<Menu>> {
        let sql = format!(
            "SELECT {MENU_COLUMNS} FROM sys_menu
             WHERE status = 1 AND type IN ('dir', 'menu')
             ORDER BY sort, id"
        );
        let rows = sqlx::query_as::<_, MenuRow>(&sql)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_navigation_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Menu>> {
        let sql = format!(
            "SELECT DISTINCT {MENU_COLUMNS}
             FROM sys_menu m
             JOIN sys_role_menu rm ON rm.menu_id = m.id
             JOIN sys_user_role ur ON ur.role_id = rm.role_id
             WHERE ur.user_id = $1 AND m.status = 1 AND m.type IN ('dir', 'menu')
             ORDER BY m.sort, m.id"
        );
        let rows = sqlx::query_as::<_, MenuRow>(&sql)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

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
        }
    }
}

const TOOL_COLUMNS: &str =
    "id, name, description, input_schema, output_schema, exposure, route, source, version, status";

#[async_trait]
impl ToolRepository for PgStore {
    async fn list_registered(&self) -> anyhow::Result<Vec<Tool>> {
        let sql = format!(
            "SELECT {TOOL_COLUMNS} FROM sys_tool WHERE status = 'registered' ORDER BY name"
        );
        let rows = sqlx::query_as::<_, ToolRow>(&sql)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Tool>> {
        let sql = format!(
            "SELECT DISTINCT {TOOL_COLUMNS}
             FROM sys_tool t
             JOIN sys_role_tool rt ON rt.tool_id = t.id
             JOIN sys_user_role ur ON ur.role_id = rt.role_id
             WHERE ur.user_id = $1 AND t.status = 'registered'
             ORDER BY t.name"
        );
        let rows = sqlx::query_as::<_, ToolRow>(&sql)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}
