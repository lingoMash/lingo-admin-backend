use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::{
    LogRepository, LoginLog, LoginLogPage, LoginLogQuery, OperLog, OperLogPage, OperLogQuery,
    ScopeCondition,
};

use super::PgStore;
use super::scope_sql::push_log_scope;

#[derive(Debug, FromRow)]
struct LoginLogRow {
    id: i64,
    user_id: Option<i64>,
    user_name: String,
    dept_id: Option<i64>,
    ip: Option<String>,
    user_agent: Option<String>,
    status: i16,
    message: Option<String>,
    login_time: DateTime<Utc>,
}

impl From<LoginLogRow> for LoginLog {
    fn from(row: LoginLogRow) -> Self {
        Self {
            id: row.id,
            user_id: row.user_id,
            user_name: row.user_name,
            dept_id: row.dept_id,
            ip: row.ip,
            user_agent: row.user_agent,
            status: row.status,
            message: row.message,
            login_time: row.login_time,
        }
    }
}

#[derive(Debug, FromRow)]
struct OperLogRow {
    id: i64,
    user_id: Option<i64>,
    dept_id: Option<i64>,
    module: String,
    action: String,
    method: Option<String>,
    path: Option<String>,
    params: Option<serde_json::Value>,
    result: Option<String>,
    cost_ms: Option<i64>,
    oper_time: DateTime<Utc>,
}

impl From<OperLogRow> for OperLog {
    fn from(row: OperLogRow) -> Self {
        Self {
            id: row.id,
            user_id: row.user_id,
            dept_id: row.dept_id,
            module: row.module,
            action: row.action,
            method: row.method,
            path: row.path,
            params: row.params,
            result: row.result,
            cost_ms: row.cost_ms,
            oper_time: row.oper_time,
        }
    }
}

macro_rules! login_log_columns {
    () => {
        "l.id, l.user_id, l.user_name, l.dept_id, l.ip, l.user_agent, l.status, l.message, l.login_time"
    };
}

macro_rules! oper_log_columns {
    () => {
        "l.id, l.user_id, l.dept_id, l.module, l.action, l.method, l.path, l.params, l.result, l.cost_ms, l.oper_time"
    };
}

#[async_trait]
impl LogRepository for PgStore {
    async fn login_logs(
        &self,
        query: &LoginLogQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<LoginLogPage> {
        let resolved = self.resolve_scope(scope).await?;

        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM sys_login_log l WHERE (");
        push_log_scope(&mut count_qb, &resolved);
        count_qb.push(")");
        push_login_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            login_log_columns!(),
            " FROM sys_login_log l WHERE ("
        ));
        push_log_scope(&mut list_qb, &resolved);
        list_qb.push(")");
        push_login_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY l.login_time DESC, l.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);

        let rows = list_qb
            .build_query_as::<LoginLogRow>()
            .fetch_all(&self.pool)
            .await?;

        Ok(LoginLogPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn oper_logs(
        &self,
        query: &OperLogQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<OperLogPage> {
        let resolved = self.resolve_scope(scope).await?;

        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM sys_oper_log l WHERE (");
        push_log_scope(&mut count_qb, &resolved);
        count_qb.push(")");
        push_oper_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(concat!(
            "SELECT ",
            oper_log_columns!(),
            " FROM sys_oper_log l WHERE ("
        ));
        push_log_scope(&mut list_qb, &resolved);
        list_qb.push(")");
        push_oper_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY l.oper_time DESC, l.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);

        let rows = list_qb
            .build_query_as::<OperLogRow>()
            .fetch_all(&self.pool)
            .await?;

        Ok(OperLogPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }
}

fn push_login_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &LoginLogQuery) {
    if let Some(user_name) = query.user_name.as_deref() {
        qb.push(" AND l.user_name ILIKE ")
            .push_bind(format!("%{user_name}%"));
    }
    if let Some(status) = query.status {
        qb.push(" AND l.status = ").push_bind(status);
    }
}

fn push_oper_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &OperLogQuery) {
    if let Some(operator_id) = query.operator_id {
        qb.push(" AND l.create_by = ").push_bind(operator_id);
    }
    if let Some(module) = query.module.as_deref() {
        qb.push(" AND l.module = ").push_bind(module.to_string());
    }
    if let Some(action) = query.action.as_deref() {
        qb.push(" AND l.action = ").push_bind(action.to_string());
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::audit::{LoginLogEntry, OperLogEntry};
    use crate::infra::db::{SystemChannel, test_db};

    /// 种子：两个部门 + 一个归属部门 A 的用户
    async fn seed(pool: &sqlx::PgPool, ids: &crate::shared::id::Snowflake) -> (i64, i64, i64) {
        let dept_a = ids.next_id().unwrap();
        let dept_b = ids.next_id().unwrap();
        let user_id = ids.next_id().unwrap();
        let suffix = user_id.to_string();
        sqlx::query(
            "INSERT INTO sys_dept (id, pid, name, sort, status, ancestors)
             VALUES ($1, NULL, $2, 0, 1, '0'), ($3, NULL, $4, 0, 1, '0')",
        )
        .bind(dept_a)
        .bind(format!("测试部门A{suffix}"))
        .bind(dept_b)
        .bind(format!("测试部门B{suffix}"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sys_user (id, dept_id, user_name, password_hash, status, create_by)
             VALUES ($1, $2, $3, 'x', 1, $1)",
        )
        .bind(user_id)
        .bind(dept_a)
        .bind(format!("audit_pg_{suffix}"))
        .execute(pool)
        .await
        .unwrap();
        (dept_a, dept_b, user_id)
    }

    #[tokio::test]
    async fn login_log_snapshot_survives_user_transfer_and_scope_filters() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let (dept_a, dept_b, user_id) = seed(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        let user_name = format!("audit_pg_{user_id}");

        channel
            .write_login_log(&LoginLogEntry {
                user_id: Some(user_id),
                user_name: user_name.clone(),
                dept_id: Some(dept_a),
                ip: Some("127.0.0.1".into()),
                user_agent: Some("test".into()),
                status: 1,
                message: Some("登录成功".into()),
            })
            .await
            .unwrap();

        // 调岗后历史日志仍停留在写入时的部门快照
        sqlx::query("UPDATE sys_user SET dept_id = $2 WHERE id = $1")
            .bind(user_id)
            .bind(dept_b)
            .execute(&pool)
            .await
            .unwrap();

        let query = LoginLogQuery {
            user_name: Some(user_name.clone()),
            ..Default::default()
        };
        let all = store
            .login_logs(&query, &ScopeCondition::All)
            .await
            .unwrap();
        assert_eq!(all.total, 1);
        assert_eq!(
            all.list[0].dept_id,
            Some(dept_a),
            "快照不得回写为调岗后的部门"
        );

        let own_dept = store
            .login_logs(
                &query,
                &ScopeCondition::Depts {
                    include_descendants: false,
                    ids: vec![dept_a],
                },
            )
            .await
            .unwrap();
        assert_eq!(own_dept.total, 1, "原部门范围仍应可见历史日志");

        let other_dept = store
            .login_logs(
                &query,
                &ScopeCondition::Depts {
                    include_descendants: false,
                    ids: vec![dept_b],
                },
            )
            .await
            .unwrap();
        assert_eq!(other_dept.total, 0, "新部门范围不得看到调岗前的日志");

        let self_only = store
            .login_logs(&query, &ScopeCondition::SelfOnly { user_id })
            .await
            .unwrap();
        assert_eq!(self_only.total, 1, "本人范围按 create_by 快照命中");

        let others = store
            .login_logs(
                &query,
                &ScopeCondition::SelfOnly {
                    user_id: user_id.wrapping_add(1),
                },
            )
            .await
            .unwrap();
        assert_eq!(others.total, 0);

        let empty = store
            .login_logs(&query, &ScopeCondition::Empty)
            .await
            .unwrap();
        assert_eq!(empty.total, 0);
    }

    #[tokio::test]
    async fn oper_log_records_snapshot_result_and_scope() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let (dept_a, dept_b, user_id) = seed(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        let module = format!("pgtest_{user_id}");

        channel
            .write_oper_log(&OperLogEntry {
                user_id: Some(user_id),
                dept_id: Some(dept_a),
                module: module.clone(),
                action: "PUT".into(),
                method: Some("PUT".into()),
                path: Some("/api/v1/system/users/1/status".into()),
                params: None,
                result: Some("403: 无权执行该操作".into()),
                cost_ms: 12,
            })
            .await
            .unwrap();

        let query = OperLogQuery {
            module: Some(module.clone()),
            ..Default::default()
        };
        let own = store
            .oper_logs(
                &query,
                &ScopeCondition::Depts {
                    include_descendants: false,
                    ids: vec![dept_a],
                },
            )
            .await
            .unwrap();
        assert_eq!(own.total, 1);
        assert_eq!(own.list[0].result.as_deref(), Some("403: 无权执行该操作"));
        assert_eq!(own.list[0].dept_id, Some(dept_a));

        let denied = store
            .oper_logs(
                &query,
                &ScopeCondition::Depts {
                    include_descendants: false,
                    ids: vec![dept_b],
                },
            )
            .await
            .unwrap();
        assert_eq!(denied.total, 0, "越界查询返回空集");

        let by_operator = store
            .oper_logs(
                &OperLogQuery {
                    operator_id: Some(user_id),
                    ..query.clone()
                },
                &ScopeCondition::All,
            )
            .await
            .unwrap();
        assert_eq!(by_operator.total, 1, "按操作人快照可精确过滤");
    }
}
