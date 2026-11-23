use std::sync::Arc;

use sqlx::PgPool;

use crate::domain::{LoginLogEntry, OperLogEntry};
use crate::shared::id::Snowflake;

/// 系统通道：启动对账与审计落库专用。
///
/// 没有调用者，无法按调用者本位生成范围条件，因此不接收也不生成范围条件。
/// 只由装配根构造并交给启动引导与审计模块；业务接口与工具实现都拿不到本类型。
#[derive(Clone)]
pub(crate) struct SystemChannel {
    pool: PgPool,
    ids: Arc<Snowflake>,
}

impl SystemChannel {
    /// 仅装配根调用；业务模块不得构造系统通道。
    pub(crate) fn new(pool: PgPool, ids: Arc<Snowflake>) -> Self {
        Self { pool, ids }
    }

    /// 写入登录日志；部门与操作人按写入时快照落库。
    pub(crate) async fn write_login_log(&self, entry: &LoginLogEntry) -> anyhow::Result<()> {
        let id = self.ids.next_id()?;
        sqlx::query(
            "INSERT INTO sys_login_log
                (id, user_id, user_name, ip, user_agent, status, message, dept_id, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $2)",
        )
        .bind(id)
        .bind(entry.user_id)
        .bind(&entry.user_name)
        .bind(&entry.ip)
        .bind(&entry.user_agent)
        .bind(entry.status)
        .bind(&entry.message)
        .bind(entry.dept_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// 写入操作日志；部门与操作人按写入时快照落库。
    pub(crate) async fn write_oper_log(&self, entry: &OperLogEntry) -> anyhow::Result<()> {
        let id = self.ids.next_id()?;
        sqlx::query(
            "INSERT INTO sys_oper_log
                (id, user_id, dept_id, module, action, method, path, params, result, cost_ms, create_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $2)",
        )
        .bind(id)
        .bind(entry.user_id)
        .bind(entry.dept_id)
        .bind(&entry.module)
        .bind(&entry.action)
        .bind(&entry.method)
        .bind(&entry.path)
        .bind(&entry.params)
        .bind(&entry.result)
        .bind(entry.cost_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
