pub mod audit;
pub mod config;
pub mod dept;
pub mod dict;
pub mod file;
pub mod finance;
pub mod health;
pub mod knowledge;
pub mod llm_agent;
pub mod llm_conversation;
pub mod llm_memory;
pub mod llm_model;
pub mod llm_run;
pub mod menu;
pub mod message;
pub mod post;
pub mod prompt;
pub mod role;
pub mod scope_sql;
pub mod storage;
pub mod system;
pub mod tool;
pub mod user;

#[cfg(test)]
pub(crate) mod test_db;

pub(crate) use system::SystemChannel;

use std::str::FromStr;
use std::sync::Arc;

use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

use crate::config::DatabaseConfig;
use crate::utils::id::Snowflake;

/// 建立连接池；连接串只在数据访问层内使用（规范 01）。
///
/// `log_sql` 由 `log.mode` 决定：debug 输出每条 SQL 语句（不含绑定参数值），prod 关闭 SQL 日志。
pub async fn connect(cfg: &DatabaseConfig, log_sql: bool) -> anyhow::Result<PgPool> {
    let mut options = PgConnectOptions::from_str(&cfg.url)?;
    options = if log_sql {
        options.log_statements(log::LevelFilter::Debug)
    } else {
        options.disable_statement_logging()
    };
    let pool = PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .connect_with(options)
        .await?;
    Ok(pool)
}

/// 人工导入脚本目录（文档与报错提示使用）。
const SQL_DIR: &str = "sql";

/// 必需的模块表：启动与测试库初始化都以该清单判定是否已完整初始化。
const REQUIRED_TABLES: [&str; 7] = [
    "public.sys_user",
    "public.sys_tool",
    "public.kb_space",
    "public.llm_agent",
    "public.llm_model",
    "public.fin_account",
    "public.sys_message",
];

/// 启动校验：确认数据库已按单一初始化脚本人工初始化。
///
/// 应用启动不再自动建表或写入种子配置；建表、模块增量与可配置项全部收敛在
/// `lingomesh_init.sql`，由运维手工导入。这里只做存在性检查，缺表时直接失败。
pub async fn ensure_initialized(pool: &PgPool) -> anyhow::Result<()> {
    let mut missing = Vec::new();
    for table in REQUIRED_TABLES {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(table)
            .fetch_one(pool)
            .await?;
        if !exists {
            missing.push(table);
        }
    }
    if !missing.is_empty() {
        anyhow::bail!(
            "数据库未初始化或缺少模块表：{}；请先人工导入 {SQL_DIR}/lingomesh_init.sql\
             （已包含模块增量建表与可配置项种子）",
            missing.join(", ")
        );
    }
    Ok(())
}

/// 测试库初始化：仅测试使用，生产启动不执行任何建表或种子写入。
#[cfg(test)]
pub(crate) async fn init_test_database(pool: &PgPool) -> anyhow::Result<()> {
    // 并行用例会同时触发初始化：进程内串行化，避免 COPY 与 DDL 竞态
    static INIT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = INIT_LOCK.lock().await;

    // 任一必需表缺失即视为未完整初始化：脚本为幂等快照，可安全重建测试库
    let mut missing = Vec::new();
    for table in REQUIRED_TABLES {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(table)
            .fetch_one(pool)
            .await?;
        if !exists {
            missing.push(table);
        }
    }
    // 存量测试库可能已建表但缺少新增列：同样视为需要重建，避免新查询报缺列
    let missing_column: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (
             SELECT 1 FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'llm_memory'
               AND column_name = 'source_ids'
         )
         OR NOT EXISTS (
             SELECT 1 FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'sys_prompt'
               AND column_name = 'output_schema'
         )
         OR NOT EXISTS (
             SELECT 1 FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'sys_prompt'
               AND column_name = 'release_version_no'
         )
         OR NOT EXISTS (
             SELECT 1 FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'sys_user'
               AND column_name = 'must_change_password'
         )
         OR NOT EXISTS (
             SELECT 1 FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'sys_role'
               AND column_name = 'owner_dept_id'
         )
         OR NOT EXISTS (
             SELECT 1 FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'sys_role'
               AND column_name = 'visibility_scope'
         )",
    )
    .fetch_one(pool)
    .await?;
    if !missing.is_empty() || missing_column {
        eprintln!("测试库缺少模块表 {missing:?} 或增量列，重新导入初始化脚本");
        apply_script(pool, include_str!("../../../sql/lingomesh_init.sql")).await?;
    }
    Ok(())
}

/// 在测试事务内执行脚本：普通 SQL 累积后整段提交，`COPY` 数据块按协议发送。
#[cfg(test)]
async fn apply_script(pool: &PgPool, script: &str) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    let mut sql = String::new();
    let mut lines = script.lines();

    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();

        // psql 元命令（\set / \restrict / \unrestrict）不是 SQL，直接忽略
        if trimmed.starts_with('\\') {
            continue;
        }

        // COPY 数据块不能拼进 SQL 文本，必须先冲刷已累积语句再按协议发送
        if trimmed.starts_with("COPY ") && trimmed.ends_with("FROM stdin;") {
            flush_sql(&mut tx, &mut sql).await?;
            let statement = trimmed.trim_end_matches(';').to_string();
            let mut copy = tx.as_mut().copy_in_raw(&statement).await?;
            loop {
                let data = lines.next().ok_or_else(|| {
                    anyhow::anyhow!("SQL 脚本的 COPY 数据缺少结束标记: {statement}")
                })?;
                if data == "\\." {
                    break;
                }
                copy.send(data.as_bytes()).await?;
                copy.send(b"\n".as_slice()).await?;
            }
            copy.finish().await?;
            continue;
        }

        sql.push_str(line);
        sql.push('\n');
    }

    flush_sql(&mut tx, &mut sql).await?;
    // 快照开头会把 search_path 置空，提交前恢复，避免影响连接池后续查询
    sqlx::raw_sql("SET search_path TO public")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// 冲刷累积的普通 SQL；空内容直接跳过。
#[cfg(test)]
async fn flush_sql(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    sql: &mut String,
) -> anyhow::Result<()> {
    if sql.trim().is_empty() {
        sql.clear();
        return Ok(());
    }
    sqlx::raw_sql(sql.as_str()).execute(&mut **tx).await?;
    sql.clear();
    Ok(())
}

/// PostgreSQL 数据访问实现；各聚合的仓储实现位于同目录子模块。
pub struct PgStore {
    pool: PgPool,
    ids: Arc<Snowflake>,
}

impl PgStore {
    /// 用连接池与 id 生成器构造数据访问实现。
    pub fn new(pool: PgPool, ids: Arc<Snowflake>) -> Self {
        Self { pool, ids }
    }
}
