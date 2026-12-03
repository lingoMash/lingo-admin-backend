//! 版本化迁移：初始化快照负责全新安装，`migrations/` 负责存量库升级。
//!
//! 启动只校验版本，不自动执行 DDL；迁移由独立命令 `lingo-admin-migrate` 显式执行。

use std::collections::HashSet;

use sqlx::PgPool;
use sqlx::migrate::Migrator;

/// 编译期嵌入迁移目录，部署时无需额外携带 SQL 文件。
pub fn migrator() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// 启动校验：迁移记录缺失、存在未知版本或仍有待执行版本时直接失败。
///
/// 失败信息给出显式修复命令，避免代码先于 schema 启动后产生缺列 / 缺表错误。
pub async fn ensure_current(pool: &PgPool) -> anyhow::Result<()> {
    let table_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(pool)
            .await?;
    if !table_exists {
        anyhow::bail!(
            "数据库缺少迁移记录表；请先执行 `cargo run --bin lingo-admin-migrate`\
             （旧库首次接入会自动接管历史记录）"
        );
    }

    let applied: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
    )
    .fetch_all(pool)
    .await?;
    let migrator = migrator();
    let known: HashSet<i64> = migrator.iter().map(|migration| migration.version).collect();
    let baseline_version = migrator
        .iter()
        .map(|migration| migration.version)
        .min()
        .unwrap_or(0);

    let unknown: Vec<i64> = applied
        .iter()
        .copied()
        .filter(|version| !known.contains(version))
        .collect();
    // 低于基线版本的历史记录由迁移命令自动接管；高于基线的未知版本需要人工确认。
    let future_unknown: Vec<i64> = unknown
        .iter()
        .copied()
        .filter(|version| *version >= baseline_version)
        .collect();
    if !future_unknown.is_empty() {
        anyhow::bail!(
            "数据库存在未知迁移版本 {future_unknown:?}；请确认迁移文件是否完整，\
             或执行 `cargo run --bin lingo-admin-migrate -- --baseline` 显式接管"
        );
    }

    let pending: Vec<i64> = migrator
        .iter()
        .map(|migration| migration.version)
        .filter(|version| !applied.contains(version))
        .collect();
    if !pending.is_empty() {
        anyhow::bail!(
            "数据库迁移未追平，待执行版本 {pending:?}；\
             请执行 `cargo run --bin lingo-admin-migrate`（容器内执行 `lingo-admin-migrate`）"
        );
    }
    Ok(())
}
