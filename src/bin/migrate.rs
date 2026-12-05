// MSVC 链接器会向 stdout 输出创建 .lib/.exp 的正常信息，不属代码告警。
#![allow(linker_messages)]

//! 初始化快照校验命令：`lingo-admin-migrate [--status|--check|--drop-legacy-records]`。
//!
//! schema 由 `sql/lingomesh_init.sql` 单一承载，默认只读校验必需列；
//! `--drop-legacy-records` 用于清理旧版本残留的 `_sqlx_migrations` 表。

use anyhow::Context;
use sqlx::postgres::PgPoolOptions;

const SCHEMA_CHECK: &str = include_str!("../../sql/schema_check.sql");

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }

    // --status / --check 为只读校验，保留参数以兼容既有部署脚本
    let drop_legacy = args.iter().any(|arg| arg == "--drop-legacy-records");
    let unsupported: Vec<&String> = args
        .iter()
        .filter(|arg| *arg != "--status" && *arg != "--check" && *arg != "--drop-legacy-records")
        .collect();
    if !unsupported.is_empty() {
        anyhow::bail!(
            "不支持的参数 {unsupported:?}；当前版本只做初始化快照校验，可用 --help 查看用法"
        );
    }

    let url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL 未设置；请写入本仓根目录的 .env 或通过环境变量注入")?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .context("连接数据库失败")?;

    if drop_legacy {
        let exists: bool =
            sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
                .fetch_one(&pool)
                .await?;
        if exists {
            sqlx::query("DROP TABLE public._sqlx_migrations")
                .execute(&pool)
                .await
                .context("删除旧迁移记录表失败")?;
            println!("已删除旧版残留表 public._sqlx_migrations");
        } else {
            println!("未发现旧版残留表 public._sqlx_migrations，无需清理");
        }
    }

    sqlx::raw_sql(SCHEMA_CHECK)
        .execute(&pool)
        .await
        .context("初始化快照结构校验失败")?;
    println!("初始化快照校验通过");
    Ok(())
}

fn print_help() {
    println!(
        r#"lingo-admin-migrate

说明：数据库结构由 sql/lingomesh_init.sql 单一承载，本命令只做只读校验。

用法：
  lingo-admin-migrate                          校验数据库结构是否与快照一致
  lingo-admin-migrate --status                 同上，仅查看校验结果
  lingo-admin-migrate --check                  同上，校验失败以非零码退出（CI / 启动预检）
  lingo-admin-migrate --drop-legacy-records    删除旧版本残留的 _sqlx_migrations 表后校验

环境变量：DATABASE_URL（必填），可写入本仓根目录的 .env。"#
    );
}
