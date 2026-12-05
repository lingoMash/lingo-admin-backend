use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, Transaction};

use crate::domain::scope::RoleScopeGrant;
use crate::domain::{Role, RoleGrants, RoleInput, RoleRepository, UserRole};

use super::PgStore;

#[derive(Debug, FromRow)]
struct RoleRow {
    id: i64,
    code: String,
    name: String,
    data_scope: String,
    owner_dept_id: Option<i64>,
    visibility_scope: String,
    status: i16,
    remark: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<RoleRow> for Role {
    fn from(row: RoleRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            data_scope: row.data_scope,
            owner_dept_id: row.owner_dept_id,
            visibility_scope: row.visibility_scope,
            status: row.status,
            remark: row.remark,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct UserRoleRow {
    user_id: i64,
    role_id: i64,
    role_code: String,
    role_name: String,
}

#[derive(Debug, FromRow)]
struct ScopeGrantRow {
    code: String,
    data_scope: String,
    dept_ids: Vec<i64>,
}

macro_rules! role_columns {
    () => {
        "r.id, r.code, r.name, r.data_scope, r.owner_dept_id, r.visibility_scope, r.status, r.remark, r.created_at, r.updated_at"
    };
}

const SQL_LIST_ALL: &str = concat!("SELECT ", role_columns!(), " FROM sys_role r ORDER BY r.id");
const SQL_FIND: &str = concat!(
    "SELECT ",
    role_columns!(),
    " FROM sys_role r WHERE r.id = $1"
);
const SQL_ROLES_OF_USER: &str = concat!(
    "SELECT ",
    role_columns!(),
    " FROM sys_role r
     JOIN sys_user_role ur ON ur.role_id = r.id
     WHERE ur.user_id = $1 AND r.status = 1
     ORDER BY r.id"
);

#[async_trait]
impl RoleRepository for PgStore {
    async fn roles_of_user(&self, user_id: i64) -> anyhow::Result<Vec<Role>> {
        let rows = sqlx::query_as::<_, RoleRow>(SQL_ROLES_OF_USER)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn roles_of_users(&self, user_ids: &[i64]) -> anyhow::Result<Vec<UserRole>> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, UserRoleRow>(
            "SELECT ur.user_id, r.id AS role_id, r.code AS role_code, r.name AS role_name
             FROM sys_user_role ur
             JOIN sys_role r ON r.id = ur.role_id
             WHERE ur.user_id = ANY($1)
             ORDER BY ur.user_id, r.id",
        )
        .bind(user_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| UserRole {
                user_id: row.user_id,
                role_id: row.role_id,
                role_code: row.role_code,
                role_name: row.role_name,
            })
            .collect())
    }

    async fn has_role_code(&self, user_id: i64, code: &str) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                 SELECT 1 FROM sys_user_role ur
                 JOIN sys_role r ON r.id = ur.role_id
                 WHERE ur.user_id = $1 AND r.code = $2
             )",
        )
        .bind(user_id)
        .bind(code)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn list_all(&self) -> anyhow::Result<Vec<Role>> {
        let rows = sqlx::query_as::<_, RoleRow>(SQL_LIST_ALL)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find(&self, id: i64) -> anyhow::Result<Option<Role>> {
        let row = sqlx::query_as::<_, RoleRow>(SQL_FIND)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn code_exists(&self, code: &str, exclude_id: Option<i64>) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                 SELECT 1 FROM sys_role
                 WHERE code = $1 AND ($2::bigint IS NULL OR id <> $2)
             )",
        )
        .bind(code)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn create_with_config(
        &self,
        input: &RoleInput,
        owner_dept_id: Option<i64>,
        menu_ids: &[i64],
        tool_ids: &[i64],
        dept_ids: &[i64],
    ) -> anyhow::Result<Role> {
        let mut tx = self.pool.begin().await?;
        let id = self.ids.next_id()?;

        let row = sqlx::query_as::<_, RoleRow>(
            "INSERT INTO sys_role (id, code, name, data_scope, owner_dept_id, visibility_scope, status, remark)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             RETURNING id, code, name, data_scope, owner_dept_id, visibility_scope, status, remark, created_at, updated_at",
        )
        .bind(id)
        .bind(&input.code)
        .bind(&input.name)
        .bind(&input.data_scope)
        .bind(owner_dept_id)
        .bind(&input.visibility_scope)
        .bind(input.status)
        .bind(&input.remark)
        .fetch_one(&mut *tx)
        .await?;

        replace_role_grants(&mut tx, id, menu_ids, tool_ids).await?;
        replace_role_depts(&mut tx, id, dept_ids).await?;

        tx.commit().await?;
        Ok(row.into())
    }

    async fn update_with_config(
        &self,
        id: i64,
        input: &RoleInput,
        grants: Option<(&[i64], &[i64])>,
        data_scope: Option<(&str, &[i64])>,
    ) -> anyhow::Result<Option<Role>> {
        let mut tx = self.pool.begin().await?;

        let row = sqlx::query_as::<_, RoleRow>(
            "UPDATE sys_role SET
                code = $2, name = $3, data_scope = $4, visibility_scope = $5, status = $6, remark = $7, updated_at = now()
             WHERE id = $1
             RETURNING id, code, name, data_scope, owner_dept_id, visibility_scope, status, remark, created_at, updated_at",
        )
        .bind(id)
        .bind(&input.code)
        .bind(&input.name)
        .bind(&input.data_scope)
        .bind(&input.visibility_scope)
        .bind(input.status)
        .bind(&input.remark)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        if let Some((menu_ids, tool_ids)) = grants {
            replace_role_grants(&mut tx, id, menu_ids, tool_ids).await?;
        }
        if let Some((_scope, dept_ids)) = data_scope {
            replace_role_depts(&mut tx, id, dept_ids).await?;
        }

        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn delete(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "DELETE FROM sys_role r
             WHERE r.id = $1
               AND NOT EXISTS (SELECT 1 FROM sys_user_role ur WHERE ur.role_id = r.id)",
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn count_active_supers(&self) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(DISTINCT u.id)
             FROM sys_user u
             JOIN sys_user_role ur ON ur.user_id = u.id
             JOIN sys_role r ON r.id = ur.role_id
             WHERE r.code = 'super' AND u.deleted_at IS NULL AND u.status = 1",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn grants(&self, role_id: i64) -> anyhow::Result<RoleGrants> {
        let menu_rows: Vec<(i64,)> =
            sqlx::query_as("SELECT menu_id FROM sys_role_menu WHERE role_id = $1 ORDER BY menu_id")
                .bind(role_id)
                .fetch_all(&self.pool)
                .await?;
        let tool_rows: Vec<(i64,)> =
            sqlx::query_as("SELECT tool_id FROM sys_role_tool WHERE role_id = $1 ORDER BY tool_id")
                .bind(role_id)
                .fetch_all(&self.pool)
                .await?;
        let dept_rows: Vec<(i64,)> =
            sqlx::query_as("SELECT dept_id FROM sys_role_dept WHERE role_id = $1 ORDER BY dept_id")
                .bind(role_id)
                .fetch_all(&self.pool)
                .await?;

        Ok(RoleGrants {
            menu_ids: menu_rows.into_iter().map(|(id,)| id).collect(),
            tool_ids: tool_rows.into_iter().map(|(id,)| id).collect(),
            dept_ids: dept_rows.into_iter().map(|(id,)| id).collect(),
        })
    }

    async fn all_grants(&self) -> anyhow::Result<HashMap<i64, RoleGrants>> {
        let menu_rows: Vec<(i64, i64)> =
            sqlx::query_as("SELECT role_id, menu_id FROM sys_role_menu ORDER BY role_id, menu_id")
                .fetch_all(&self.pool)
                .await?;
        let tool_rows: Vec<(i64, i64)> =
            sqlx::query_as("SELECT role_id, tool_id FROM sys_role_tool ORDER BY role_id, tool_id")
                .fetch_all(&self.pool)
                .await?;
        let dept_rows: Vec<(i64, i64)> =
            sqlx::query_as("SELECT role_id, dept_id FROM sys_role_dept ORDER BY role_id, dept_id")
                .fetch_all(&self.pool)
                .await?;

        let mut grants: HashMap<i64, RoleGrants> = HashMap::new();
        for (role_id, menu_id) in menu_rows {
            grants.entry(role_id).or_default().menu_ids.push(menu_id);
        }
        for (role_id, tool_id) in tool_rows {
            grants.entry(role_id).or_default().tool_ids.push(tool_id);
        }
        for (role_id, dept_id) in dept_rows {
            grants.entry(role_id).or_default().dept_ids.push(dept_id);
        }
        Ok(grants)
    }

    async fn replace_grants(
        &self,
        role_id: i64,
        menu_ids: &[i64],
        tool_ids: &[i64],
    ) -> anyhow::Result<()> {
        let mut tx = self.pool.begin().await?;
        replace_role_grants(&mut tx, role_id, menu_ids, tool_ids).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn save_data_scope(
        &self,
        role_id: i64,
        data_scope: &str,
        dept_ids: &[i64],
    ) -> anyhow::Result<Option<Role>> {
        let mut tx = self.pool.begin().await?;

        let row = sqlx::query_as::<_, RoleRow>(
            "UPDATE sys_role SET data_scope = $2, updated_at = now()
             WHERE id = $1
             RETURNING id, code, name, data_scope, owner_dept_id, visibility_scope, status, remark, created_at, updated_at",
        )
        .bind(role_id)
        .bind(data_scope)
        .fetch_optional(&mut *tx)
        .await?;

        replace_role_depts(&mut tx, role_id, dept_ids).await?;

        tx.commit().await?;
        Ok(row.map(Into::into))
    }

    async fn menu_ids_of_user(&self, user_id: i64) -> anyhow::Result<Vec<i64>> {
        let rows: Vec<(i64,)> = sqlx::query_as(
            "SELECT DISTINCT rm.menu_id
             FROM sys_role_menu rm
             JOIN sys_user_role ur ON ur.role_id = rm.role_id
             JOIN sys_role r ON r.id = rm.role_id AND r.status = 1
             WHERE ur.user_id = $1
             ORDER BY rm.menu_id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    async fn tool_ids_of_user(&self, user_id: i64) -> anyhow::Result<Vec<i64>> {
        let rows: Vec<(i64,)> = sqlx::query_as(
            "SELECT DISTINCT rt.tool_id
             FROM sys_role_tool rt
             JOIN sys_user_role ur ON ur.role_id = rt.role_id
             JOIN sys_role r ON r.id = rt.role_id AND r.status = 1
             WHERE ur.user_id = $1
             ORDER BY rt.tool_id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    async fn scope_grants_of_user(&self, user_id: i64) -> anyhow::Result<Vec<RoleScopeGrant>> {
        let rows = sqlx::query_as::<_, ScopeGrantRow>(
            "SELECT r.code, r.data_scope,
                    COALESCE(array_agg(rd.dept_id) FILTER (WHERE rd.dept_id IS NOT NULL), ARRAY[]::bigint[]) AS dept_ids
             FROM sys_role r
             JOIN sys_user_role ur ON ur.role_id = r.id
             LEFT JOIN sys_role_dept rd ON rd.role_id = r.id
             WHERE ur.user_id = $1 AND r.status = 1
             GROUP BY r.id, r.code, r.data_scope
             ORDER BY r.id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|row| RoleScopeGrant {
                code: row.code,
                data_scope: row.data_scope,
                dept_ids: row.dept_ids,
            })
            .collect())
    }

    async fn count_users(&self, role_id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*)
             FROM sys_user_role ur
             JOIN sys_user u ON u.id = ur.user_id
             WHERE ur.role_id = $1 AND u.deleted_at IS NULL",
        )
        .bind(role_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }
}

/// 同一事务内替换角色的菜单与工具授权。
async fn replace_role_grants(
    tx: &mut Transaction<'_, Postgres>,
    role_id: i64,
    menu_ids: &[i64],
    tool_ids: &[i64],
) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM sys_role_menu WHERE role_id = $1")
        .bind(role_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO sys_role_menu (role_id, menu_id)
         SELECT $1, unnest($2::bigint[])
         ON CONFLICT DO NOTHING",
    )
    .bind(role_id)
    .bind(menu_ids)
    .execute(&mut **tx)
    .await?;

    sqlx::query("DELETE FROM sys_role_tool WHERE role_id = $1")
        .bind(role_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO sys_role_tool (role_id, tool_id)
         SELECT $1, unnest($2::bigint[])
         ON CONFLICT DO NOTHING",
    )
    .bind(role_id)
    .bind(tool_ids)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// 同一事务内替换角色的自定义部门。
async fn replace_role_depts(
    tx: &mut Transaction<'_, Postgres>,
    role_id: i64,
    dept_ids: &[i64],
) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM sys_role_dept WHERE role_id = $1")
        .bind(role_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO sys_role_dept (role_id, dept_id)
         SELECT $1, unnest($2::bigint[])
         ON CONFLICT DO NOTHING",
    )
    .bind(role_id)
    .bind(dept_ids)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
