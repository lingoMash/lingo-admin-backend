pub mod audit;
pub mod config;
pub mod dept;
pub mod dict;
pub mod file;
pub mod finance;
pub mod knowledge;
pub mod llm_agent;
pub mod llm_conversation;
pub mod llm_memory;
pub mod llm_run;
pub mod menu;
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

/// 启动初始化脚本：完整建库脚本，编译期嵌入。
///
/// 脚本为 `pg_dump` 输出的结构加基础数据，测试数据已剔除，仅保留部门、用户、角色
/// 及其授权关系与菜单、字典、工具、岗位、存储等系统配置。脚本含
/// `COPY ... FROM stdin` 数据块与 psql 元命令，不能交给 `sqlx::migrate!` 处理
/// （文件名无版本号前缀，且 psql 元命令不是 SQL），因此按 COPY 协议逐块发送，
/// 运行期只在空库执行一次。
const INIT_SCRIPT: &str = include_str!("../../../sql/lingomesh_init.sql");

/// 空库判定的哨兵表：初始化脚本包含全部业务表，`sys_user` 存在即视为已初始化。
const SENTINEL_TABLE: &str = "public.sys_user";

/// 执行数据库初始化。
///
/// 迁移脚本只由数据访问层读取，装配根不得直接依赖 sqlx（规范 01）。
pub async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    let initialized: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(SENTINEL_TABLE)
        .fetch_one(pool)
        .await?;
    if !initialized {
        ensure_pgvector_available(pool).await?;
        apply_snapshot(pool, INIT_SCRIPT).await?;
        tracing::info!("数据库已按初始化脚本完成建库");
    }

    // 存量库增量补齐：初始化脚本之后建表，空库与既有库走同一路径
    finance::ensure_schema(pool).await?;
    knowledge::ensure_schema(pool).await?;
    llm_agent::ensure_schema(pool).await?;
    Ok(())
}

/// 初始化脚本包含 `vector(1024)` 列与 hnsw 索引，缺少扩展时直接失败并给出指引。
async fn ensure_pgvector_available(pool: &PgPool) -> anyhow::Result<()> {
    let available: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'vector')",
    )
    .fetch_one(pool)
    .await?;
    if !available {
        anyhow::bail!(
            "初始化脚本包含 pgvector 表与索引，但当前 PostgreSQL 未安装 vector 扩展；\
             请先安装 pgvector 后重试"
        );
    }
    Ok(())
}

/// 在一个事务内执行整个快照：普通 SQL 累积后整段提交，`COPY` 数据块按协议发送。
async fn apply_snapshot(pool: &PgPool, script: &str) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    let mut sql = String::new();
    let mut lines = script.lines();

    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();

        // psql 元命令（\restrict / \unrestrict）不是 SQL，直接忽略
        if trimmed.starts_with('\\') {
            continue;
        }

        // COPY 数据块不能拼进 SQL 文本，必须先冲刷已累积语句再按协议发送
        if trimmed.starts_with("COPY ") && trimmed.ends_with("FROM stdin;") {
            flush_sql(&mut tx, &mut sql).await?;
            let statement = trimmed.trim_end_matches(';').to_string();
            let mut copy = (&mut *tx).copy_in_raw(&statement).await?;
            loop {
                let data = lines.next().ok_or_else(|| {
                    anyhow::anyhow!("初始化脚本的 COPY 数据缺少结束标记: {statement}")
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
