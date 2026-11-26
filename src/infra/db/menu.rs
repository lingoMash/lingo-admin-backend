use async_trait::async_trait;
use sqlx::FromRow;

use crate::domain::{Menu, MenuInput, MenuRepository};

use super::PgStore;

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

macro_rules! menu_columns {
    () => {
        "m.id, m.pid, m.type, m.name, m.title, m.path, m.component_path, m.icon, m.sort, m.tool_id, m.meta, m.status"
    };
}

const SQL_LIST_NAVIGATION: &str = concat!(
    "SELECT ",
    menu_columns!(),
    " FROM sys_menu m
             WHERE m.status = 1 AND m.type IN ('dir', 'menu')
             ORDER BY m.sort, m.id"
);
// 仅返回父级链路完整可见的节点：用户只被授予子节点、未授予其父级目录时，
// 该子节点不参与渲染，避免前端把它提升为孤立的一级菜单。
const SQL_LIST_NAVIGATION_FOR_USER: &str = concat!(
    "WITH RECURSIVE granted AS (
                 SELECT m.id, m.pid
                 FROM sys_menu m
                 JOIN sys_role_menu rm ON rm.menu_id = m.id
                 JOIN sys_user_role ur ON ur.role_id = rm.role_id
                 WHERE ur.user_id = $1 AND m.status = 1 AND m.type IN ('dir', 'menu')
             ),
             renderable AS (
                 SELECT g.id FROM granted g WHERE g.pid IS NULL
                 UNION
                 SELECT g.id FROM granted g JOIN renderable r ON g.pid = r.id
             )
             SELECT ",
    menu_columns!(),
    " FROM sys_menu m
             JOIN renderable r ON r.id = m.id
             ORDER BY m.sort, m.id"
);
const SQL_LIST_MENUS: &str = concat!(
    "SELECT ",
    menu_columns!(),
    " FROM sys_menu m ORDER BY m.sort, m.id"
);
const SQL_FIND_MENU: &str = concat!(
    "SELECT ",
    menu_columns!(),
    " FROM sys_menu m WHERE m.id = $1"
);
const SQL_FIND_MENU_BY_TOOL: &str = concat!(
    "SELECT ",
    menu_columns!(),
    " FROM sys_menu m WHERE m.tool_id = $1"
);

#[async_trait]
impl MenuRepository for PgStore {
    async fn list_navigation(&self) -> anyhow::Result<Vec<Menu>> {
        let rows = sqlx::query_as::<_, MenuRow>(SQL_LIST_NAVIGATION)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_navigation_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Menu>> {
        let rows = sqlx::query_as::<_, MenuRow>(SQL_LIST_NAVIGATION_FOR_USER)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_menus(&self) -> anyhow::Result<Vec<Menu>> {
        let rows = sqlx::query_as::<_, MenuRow>(SQL_LIST_MENUS)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_menu(&self, id: i64) -> anyhow::Result<Option<Menu>> {
        let row = sqlx::query_as::<_, MenuRow>(SQL_FIND_MENU)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn find_by_tool(&self, tool_id: i64) -> anyhow::Result<Option<Menu>> {
        let row = sqlx::query_as::<_, MenuRow>(SQL_FIND_MENU_BY_TOOL)
            .bind(tool_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn menu_name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM sys_menu
                WHERE name = $1 AND ($2::bigint IS NULL OR id <> $2)
             )",
        )
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn create_menu(&self, input: &MenuInput) -> anyhow::Result<Menu> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, MenuRow>(
            "INSERT INTO sys_menu
                (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             RETURNING id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status",
        )
        .bind(id)
        .bind(input.pid)
        .bind(&input.kind)
        .bind(&input.name)
        .bind(&input.title)
        .bind(&input.path)
        .bind(&input.component_path)
        .bind(&input.icon)
        .bind(input.sort)
        .bind(input.tool_id)
        .bind(&input.meta)
        .bind(input.status)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn update_menu(&self, id: i64, input: &MenuInput) -> anyhow::Result<Option<Menu>> {
        let row = sqlx::query_as::<_, MenuRow>(
            "UPDATE sys_menu SET
                pid = $2, type = $3, name = $4, title = $5, path = $6, component_path = $7,
                icon = $8, sort = $9, tool_id = $10, meta = $11, status = $12, updated_at = now()
             WHERE id = $1
             RETURNING id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status",
        )
        .bind(id)
        .bind(input.pid)
        .bind(&input.kind)
        .bind(&input.name)
        .bind(&input.title)
        .bind(&input.path)
        .bind(&input.component_path)
        .bind(&input.icon)
        .bind(input.sort)
        .bind(input.tool_id)
        .bind(&input.meta)
        .bind(input.status)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn delete_menu(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM sys_menu WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn count_menu_children(&self, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sys_menu WHERE pid = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    async fn count_by_tool(&self, tool_id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sys_menu WHERE tool_id = $1")
            .bind(tool_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::db::test_db;

    async fn insert_node(
        pool: &sqlx::PgPool,
        id: i64,
        pid: Option<i64>,
        kind: &str,
        name: &str,
        sort: i32,
    ) {
        sqlx::query(
            "INSERT INTO sys_menu
                (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
             VALUES ($1, $2, $3, $4, $4, $5, $6, NULL, $7, NULL, '{}'::jsonb, 1)",
        )
        .bind(id)
        .bind(pid)
        .bind(kind)
        .bind(name)
        .bind(if kind == "menu" {
            Some(format!("/{name}"))
        } else {
            None
        })
        .bind(if kind == "menu" {
            Some(format!("/views/{name}.vue"))
        } else {
            None
        })
        .bind(sort)
        .execute(pool)
        .await
        .expect("插入测试菜单");
    }

    async fn grant(pool: &sqlx::PgPool, role_id: i64, menu_id: i64) {
        sqlx::query("INSERT INTO sys_role_menu (role_id, menu_id) VALUES ($1, $2)")
            .bind(role_id)
            .bind(menu_id)
            .execute(pool)
            .await
            .expect("授予测试菜单");
    }

    #[tokio::test]
    async fn navigation_requires_full_parent_chain() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());

        let user_id = test_db::user_with_tools(&pool, &ids, &[]).await;
        let (role_id,): (i64,) =
            sqlx::query_as("SELECT role_id FROM sys_user_role WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&pool)
                .await
                .expect("读取测试用户角色");

        let dir_id = ids.next_id().unwrap();
        let page_id = ids.next_id().unwrap();
        let suffix = page_id.to_string();
        insert_node(&pool, dir_id, None, "dir", &format!("pgNavDir{suffix}"), 10).await;
        insert_node(
            &pool,
            page_id,
            Some(dir_id),
            "menu",
            &format!("pgNavPage{suffix}"),
            20,
        )
        .await;

        // 只授予子页面、未授予父目录：整条链都不渲染
        grant(&pool, role_id, page_id).await;
        let granted = store.list_navigation_for_user(user_id).await.unwrap();
        assert!(granted.iter().all(|m| m.id != page_id && m.id != dir_id));

        // 补授父目录：父与子一起返回
        grant(&pool, role_id, dir_id).await;
        let granted = store.list_navigation_for_user(user_id).await.unwrap();
        let ids_returned: Vec<i64> = granted.iter().map(|m| m.id).collect();
        assert!(ids_returned.contains(&dir_id));
        assert!(ids_returned.contains(&page_id));
    }
}
