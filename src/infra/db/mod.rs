pub mod audit;
pub mod config;
pub mod dept;
pub mod dict;
pub mod file;
pub mod menu;
pub mod post;
pub mod role;
pub mod scope_sql;
pub mod storage;
pub mod system;
pub mod tool;
pub mod user;

#[cfg(test)]
pub(crate) mod test_db;

pub(crate) use system::SystemChannel;

use std::sync::Arc;

use sqlx::{PgPool, postgres::PgPoolOptions};

use crate::config::DatabaseConfig;
use crate::shared::id::Snowflake;

/// 建立连接池；连接串只在数据访问层内使用（规范 01）。
pub async fn connect(cfg: &DatabaseConfig) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .connect(&cfg.url)
        .await?;
    Ok(pool)
}

/// 执行数据库迁移。
///
/// 迁移脚本只由数据访问层读取，装配根不得直接依赖 sqlx（规范 01）。
pub async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::migrate!("./sql").run(pool).await?;
    Ok(())
}

/// PostgreSQL 数据访问实现；各聚合的仓储实现位于同目录子模块。
pub struct PgStore {
    pool: PgPool,
    ids: Arc<Snowflake>,
}

impl PgStore {
    pub fn new(pool: PgPool, ids: Arc<Snowflake>) -> Self {
        Self { pool, ids }
    }
}
