//! 初始化快照结构校验：schema 由 `sql/lingomesh_init.sql` 单一承载。
//!
//! 不再维护版本化迁移；启动只做只读校验，不执行任何 DDL。
//! 校验必需列的存在性与类型，清单见 `sql/schema_check.sql`；
//! 结构变更时同步更新快照、清单，并在 `sql/upgrade/` 留存人工对齐脚本。

use anyhow::Context;
use sqlx::PgPool;

const SCHEMA_CHECK: &str = include_str!("../sql/schema_check.sql");

/// 启动校验：数据库缺少快照关键列时直接失败，避免服务带着旧结构运行。
pub async fn ensure_current(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::raw_sql(SCHEMA_CHECK)
        .execute(pool)
        .await
        .context("初始化快照结构校验失败")?;
    Ok(())
}
