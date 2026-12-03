// MSVC 链接器会向 stdout 输出创建 .lib/.exp 的正常信息，不属代码告警。
#![allow(linker_messages)]

//! 版本化迁移命令：`cargo run --bin lingo-admin-migrate [--status|--check|--baseline]`。
//!
//! 生产容器内直接执行 `lingo-admin-migrate`；启动服务前必须先让迁移追平。

use std::collections::HashSet;

use anyhow::{Context, bail};
use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;

/// 与服务器二进制共享同一份编译期迁移目录。
static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }
    let status_only = args.iter().any(|arg| arg == "--status");
    let check_only = args.iter().any(|arg| arg == "--check");
    let baseline = args.iter().any(|arg| arg == "--baseline");

    let url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL 未设置；请写入 backend/.env 或通过环境变量注入")?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .context("连接数据库失败")?;

    let table_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(&pool)
            .await?;
    let applied: Vec<i64> = if table_exists {
        sqlx::query_scalar(
            "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
        )
        .fetch_all(&pool)
        .await?
    } else {
        Vec::new()
    };
    let known: HashSet<i64> = MIGRATOR.iter().map(|migration| migration.version).collect();
    let unknown: Vec<i64> = applied
        .iter()
        .copied()
        .filter(|version| !known.contains(version))
        .collect();

    if status_only || check_only {
        print_status(&applied, &unknown);
        if check_only {
            let pending: Vec<i64> = MIGRATOR
                .iter()
                .map(|migration| migration.version)
                .filter(|version| !applied.contains(version))
                .collect();
            if !unknown.is_empty() || !pending.is_empty() {
                bail!("迁移检查未通过：待执行 {pending:?}，未知版本 {unknown:?}");
            }
            println!("迁移检查通过");
        }
        return Ok(());
    }

    if !unknown.is_empty() {
        let baseline_version = MIGRATOR
            .iter()
            .map(|migration| migration.version)
            .min()
            .unwrap_or(0);
        let legacy: Vec<i64> = unknown
            .iter()
            .copied()
            .filter(|version| *version < baseline_version)
            .collect();
        let future: Vec<i64> = unknown
            .iter()
            .copied()
            .filter(|version| *version >= baseline_version)
            .collect();

        if !future.is_empty() && !baseline {
            bail!(
                "检测到未知迁移版本 {future:?}；确认迁移文件完整后，\
                 可执行 `lingo-admin-migrate --baseline` 显式接管"
            );
        }
        // 旧库历史记录（低于基线版本）自动清理；--baseline 允许同时接管未知的新版本。
        let cleanup: Vec<i64> = if baseline {
            unknown.clone()
        } else {
            legacy.clone()
        };
        if !cleanup.is_empty() {
            sqlx::query("DELETE FROM public._sqlx_migrations WHERE version = ANY($1)")
                .bind(&cleanup)
                .execute(&pool)
                .await
                .context("清理历史迁移记录失败")?;
            println!("已接管 {} 条历史迁移记录: {cleanup:?}", cleanup.len());
        }
    }

    MIGRATOR.run(&pool).await.context("执行迁移失败")?;

    let applied: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
    )
    .fetch_all(&pool)
    .await?;
    println!("迁移完成，已应用 {} 个版本", applied.len());
    Ok(())
}

fn print_status(applied: &[i64], unknown: &[i64]) {
    println!("版本\t状态\t说明");
    for migration in MIGRATOR.iter() {
        let state = if applied.contains(&migration.version) {
            "已应用"
        } else {
            "待执行"
        };
        println!(
            "{}\t{}\t{}",
            migration.version, state, migration.description
        );
    }
    for version in unknown {
        println!("{version}\t历史记录\t不在当前迁移目录，执行迁移时自动接管");
    }
}

fn print_help() {
    println!(
        "lingo-admin-migrate\n\
         \n\
         用法：\n\
           lingo-admin-migrate            执行所有待执行迁移\n\
           lingo-admin-migrate --status   仅查看迁移状态，不修改数据库\n\
           lingo-admin-migrate --check    检查迁移是否追平，未追平以非零码退出\n\
           lingo-admin-migrate --baseline 接管未知迁移版本后执行（旧库首次接入）\n\
         \n\
         环境变量：DATABASE_URL（必填），可写入 backend/.env。"
    );
}
