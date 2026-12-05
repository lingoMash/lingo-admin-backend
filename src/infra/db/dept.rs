use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::{Dept, DeptInput, DeptRepository};

use super::PgStore;

#[derive(Debug, FromRow)]
struct DeptRow {
    id: i64,
    pid: Option<i64>,
    ancestors: String,
    name: String,
    dept_type: String,
    sort: i32,
    leader: Option<String>,
    status: i16,
    user_count: i64,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<DeptRow> for Dept {
    fn from(row: DeptRow) -> Self {
        Self {
            id: row.id,
            pid: row.pid,
            ancestors: row.ancestors,
            name: row.name,
            dept_type: row.dept_type,
            sort: row.sort,
            leader: row.leader,
            status: row.status,
            user_count: row.user_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! dept_columns {
    () => {
        "d.id, d.pid, d.ancestors, d.name, d.dept_type, d.sort, d.leader, d.status,
         (SELECT COUNT(*) FROM sys_user u WHERE u.dept_id = d.id AND u.deleted_at IS NULL) AS user_count,
         d.created_at, d.updated_at"
    };
}

const SQL_LIST_ALL: &str = concat!(
    "SELECT ",
    dept_columns!(),
    " FROM sys_dept d ORDER BY d.sort, d.id"
);
const SQL_LIST_SUBTREE: &str = concat!(
    "SELECT ",
    dept_columns!(),
    " FROM sys_dept d
     WHERE d.id = $1 OR (',' || d.ancestors || ',') LIKE ('%,' || $1::bigint || ',%')
     ORDER BY d.sort, d.id"
);
const SQL_SUBTREE_IDS: &str = "SELECT d.id FROM sys_dept d
     WHERE d.id = $1 OR (',' || d.ancestors || ',') LIKE ('%,' || $1::bigint || ',%')
     ORDER BY d.id";
const SQL_FIND: &str = concat!(
    "SELECT ",
    dept_columns!(),
    " FROM sys_dept d WHERE d.id = $1"
);
const SQL_LIST_BY_IDS: &str = concat!(
    "SELECT ",
    dept_columns!(),
    " FROM sys_dept d WHERE d.id = ANY($1) ORDER BY d.sort, d.id"
);
const SQL_INSERT: &str = concat!(
    "INSERT INTO sys_dept (id, pid, ancestors, name, dept_type, sort, leader, status)
     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
     RETURNING ",
    "id, pid, ancestors, name, dept_type, sort, leader, status, 0::bigint AS user_count, created_at, updated_at"
);

#[async_trait]
impl DeptRepository for PgStore {
    async fn root_id(&self) -> anyhow::Result<Option<i64>> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM sys_dept WHERE pid IS NULL ORDER BY id LIMIT 1")
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(id,)| id))
    }

    async fn list_all(&self) -> anyhow::Result<Vec<Dept>> {
        let rows = sqlx::query_as::<_, DeptRow>(SQL_LIST_ALL)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_subtree(&self, root_id: i64) -> anyhow::Result<Vec<Dept>> {
        let rows = sqlx::query_as::<_, DeptRow>(SQL_LIST_SUBTREE)
            .bind(root_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn subtree_ids(&self, root_id: i64) -> anyhow::Result<Vec<i64>> {
        let rows: Vec<(i64,)> = sqlx::query_as(SQL_SUBTREE_IDS)
            .bind(root_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    async fn find(&self, id: i64) -> anyhow::Result<Option<Dept>> {
        let row = sqlx::query_as::<_, DeptRow>(SQL_FIND)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn list_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<Dept>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, DeptRow>(SQL_LIST_BY_IDS)
            .bind(ids)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn name_exists(
        &self,
        pid: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                 SELECT 1 FROM sys_dept
                 WHERE pid IS NOT DISTINCT FROM $1
                   AND name = $2
                   AND ($3::bigint IS NULL OR id <> $3)
             )",
        )
        .bind(pid)
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn count_children(&self, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sys_dept WHERE pid = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    async fn count_users(&self, id: i64) -> anyhow::Result<i64> {
        // 只统计未删除账号，与部门列表的成员数口径一致；已删除账号由 delete 内部迁移归属
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sys_user WHERE dept_id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn is_descendant_of(&self, node_id: i64, ancestor_id: i64) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                 SELECT 1 FROM sys_dept
                 WHERE id = $1 AND (',' || ancestors || ',') LIKE ('%,' || $2::bigint || ',%')
             )",
        )
        .bind(node_id)
        .bind(ancestor_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn create(&self, input: &DeptInput) -> anyhow::Result<Dept> {
        let mut tx = self.pool.begin().await?;

        let ancestors = match input.pid {
            None => "0".to_string(),
            Some(pid) => {
                let parent: Option<(String,)> =
                    sqlx::query_as("SELECT ancestors FROM sys_dept WHERE id = $1")
                        .bind(pid)
                        .fetch_optional(&mut *tx)
                        .await?;
                let parent_ancestors = parent.ok_or_else(|| anyhow::anyhow!("父级部门不存在"))?.0;
                format!("{parent_ancestors},{pid}")
            }
        };

        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, DeptRow>(SQL_INSERT)
            .bind(id)
            .bind(input.pid)
            .bind(&ancestors)
            .bind(&input.name)
            .bind(&input.dept_type)
            .bind(input.sort)
            .bind(&input.leader)
            .bind(input.status)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.into())
    }

    async fn update(&self, id: i64, input: &DeptInput) -> anyhow::Result<Option<Dept>> {
        let mut tx = self.pool.begin().await?;

        let existing: Option<(Option<i64>,)> =
            sqlx::query_as("SELECT pid FROM sys_dept WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        if existing.is_none() {
            return Ok(None);
        }

        if input.pid == Some(id) {
            anyhow::bail!("父级节点不能是自身");
        }

        let ancestors = match input.pid {
            None => "0".to_string(),
            Some(pid) => {
                let parent: Option<(String,)> =
                    sqlx::query_as("SELECT ancestors FROM sys_dept WHERE id = $1")
                        .bind(pid)
                        .fetch_optional(&mut *tx)
                        .await?;
                let parent_ancestors = parent.ok_or_else(|| anyhow::anyhow!("父级部门不存在"))?.0;
                format!("{parent_ancestors},{pid}")
            }
        };

        sqlx::query(
            "UPDATE sys_dept SET
                pid = $2, ancestors = $3, name = $4, dept_type = $5, sort = $6, leader = $7,
                status = $8, updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(input.pid)
        .bind(&ancestors)
        .bind(&input.name)
        .bind(&input.dept_type)
        .bind(input.sort)
        .bind(&input.leader)
        .bind(input.status)
        .execute(&mut *tx)
        .await?;

        // 父级变化后重建整棵子树祖先路径，保证 dept_and_children 与子树查询即时生效
        sqlx::query(
            "WITH RECURSIVE tree AS (
                 SELECT id, pid, ancestors FROM sys_dept WHERE id = $1
                 UNION ALL
                 SELECT d.id, d.pid, t.ancestors || ',' || d.pid
                 FROM sys_dept d JOIN tree t ON d.pid = t.id
             )
             UPDATE sys_dept d
             SET ancestors = t.ancestors, updated_at = now()
             FROM tree t
             WHERE d.id = t.id AND d.ancestors IS DISTINCT FROM t.ancestors",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;

        let row = sqlx::query_as::<_, DeptRow>(SQL_FIND)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.map(Into::into))
    }

    async fn delete(&self, id: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;

        // 锁定目标节点，避免删除与新增用户、挂载子部门并发交错
        let existing: Option<(Option<i64>,)> =
            sqlx::query_as("SELECT pid FROM sys_dept WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((pid,)) = existing else {
            return Ok(false);
        };

        // 已逻辑删除账号仍持有 dept_id 外键但不参与归属校验：先并入父部门；
        // 根节点没有父级，并入现存的主根部门（即 root_id），供后续删除解除外键引用。
        let reassign_to =
            match pid {
                Some(pid) => Some(pid),
                None => sqlx::query_scalar::<_, i64>(
                    "SELECT id FROM sys_dept WHERE pid IS NULL AND id <> $1 ORDER BY id LIMIT 1",
                )
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?,
            };
        match reassign_to {
            Some(target) => {
                sqlx::query(
                    "UPDATE sys_user SET dept_id = $1
                     WHERE dept_id = $2 AND deleted_at IS NOT NULL",
                )
                .bind(target)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                // 最后一个根节点且仍有账号（含已删除）时无处迁移，交由上层拒绝删除
                let has_users: bool =
                    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sys_user WHERE dept_id = $1)")
                        .bind(id)
                        .fetch_one(&mut *tx)
                        .await?;
                if has_users {
                    tx.rollback().await?;
                    return Ok(false);
                }
            }
        }

        let result = sqlx::query(
            "DELETE FROM sys_dept d
             WHERE d.id = $1
               AND NOT EXISTS (SELECT 1 FROM sys_dept c WHERE c.pid = d.id)
               AND NOT EXISTS (
                   SELECT 1 FROM sys_user u WHERE u.dept_id = d.id AND u.deleted_at IS NULL
               )",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;

        if result.rows_affected() != 1 {
            // 并发出现子部门或未删除用户：回滚已执行的归属迁移
            tx.rollback().await?;
            return Ok(false);
        }
        tx.commit().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    /// 已逻辑删除账号不应阻断部门删除，其归属需在删除时迁移到剩余部门。
    #[tokio::test]
    async fn delete_ignores_soft_deleted_users_and_moves_their_dept() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let name = format!("部门删除测试-{}", ids.next_id().unwrap());

        let dept = store
            .create(&DeptInput {
                pid: None,
                name,
                dept_type: "department".into(),
                sort: 0,
                leader: None,
                status: 1,
            })
            .await
            .unwrap();

        let user_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_user (id, dept_id, user_name, password_hash)
             VALUES ($1, $2, $3, 'x')",
        )
        .bind(user_id)
        .bind(dept.id)
        .bind(format!("dept-del-{user_id}"))
        .execute(&pool)
        .await
        .unwrap();

        // 未删除用户仍阻断删除
        assert_eq!(store.count_users(dept.id).await.unwrap(), 1);
        assert!(!store.delete(dept.id).await.unwrap());
        assert!(store.find(dept.id).await.unwrap().is_some());

        // 逻辑删除后不再计数，删除成功且账号归属迁移到现存部门
        sqlx::query("UPDATE sys_user SET deleted_at = now() WHERE id = $1")
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(store.count_users(dept.id).await.unwrap(), 0);
        assert!(store.delete(dept.id).await.unwrap());
        assert!(store.find(dept.id).await.unwrap().is_none());

        let migrated: i64 = sqlx::query_scalar("SELECT dept_id FROM sys_user WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_ne!(migrated, dept.id);
        assert!(store.find(migrated).await.unwrap().is_some());

        sqlx::query("DELETE FROM sys_user WHERE id = $1")
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
    }
}
