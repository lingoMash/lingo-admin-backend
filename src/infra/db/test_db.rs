use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};

use sqlx::{PgPool, postgres::PgPoolOptions};

use crate::utils::id::Snowflake;

/// 测试用雪花节点分配：并行用例各取不同的 (worker, datacenter) 组合，
/// 避免同一毫秒生成相同 id。32 × 32 个组合足以覆盖整个测试进程。
static NEXT_NODE: AtomicU16 = AtomicU16::new(0);

/// 默认提示词唯一索引属于全局资源：涉及默认项的用例用同一把锁串行。
pub static DEFAULT_PROMPT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 连接测试库并执行迁移；缺少连接串或数据库不可达时返回 None（用例自行跳过）。
///
/// 连接串优先级：`TEST_DATABASE_URL` > 由 `DATABASE_URL` 派生的独立测试库。
pub async fn connect() -> Option<PgPool> {
    dotenvy::dotenv().ok();
    let url = test_database_url()?;
    // 测试库尚未创建时先补建；无法建库时继续尝试连接，由连接失败给出明确原因
    ensure_test_database(&url).await;
    let pool = match PgPoolOptions::new().max_connections(4).connect(&url).await {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("跳过 PostgreSQL 集成测试：测试库不可达（{error}）");
            return None;
        }
    };
    if let Err(error) = super::init_test_database(&pool).await {
        panic!("测试库初始化失败: {error}");
    }
    Some(pool)
}

/// 库不存在时连维护库补建；并行用例同时补建时忽略「已存在」错误。
async fn ensure_test_database(url: &str) {
    let Some((base, database)) = url.rsplit_once('/') else {
        return;
    };
    let maintenance = format!("{base}/postgres");
    let Ok(pool) = PgPoolOptions::new()
        .max_connections(1)
        .connect(&maintenance)
        .await
    else {
        return;
    };
    let exists: bool = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname = $1)",
    )
    .bind(database)
    .fetch_one(&pool)
    .await
    .unwrap_or(false);
    if !exists {
        let _ = sqlx::raw_sql(&format!("CREATE DATABASE \"{database}\""))
            .execute(&pool)
            .await;
    }
    pool.close().await;
}

/// 测试用雪花 id 生成器：每个用例分配独立节点，进程内单调。
pub fn snowflake() -> Arc<Snowflake> {
    let node = NEXT_NODE.fetch_add(1, Ordering::Relaxed);
    let worker = (node % 32) as u8;
    let datacenter = ((node / 32) % 32) as u8;
    Arc::new(Snowflake::new(worker, datacenter).expect("测试雪花节点配置非法"))
}

/// 确保工具处于注册态；历史对账可能把同名工具停用。
pub async fn ensure_tools_registered(pool: &PgPool, tools: &[&str]) {
    for tool in tools {
        let restored = sqlx::query(
            "UPDATE sys_tool SET status = 'registered', updated_at = now() WHERE name = $1",
        )
        .bind(*tool)
        .execute(pool)
        .await
        .expect("恢复测试工具注册状态");
        assert_eq!(restored.rows_affected(), 1, "工具 {tool} 应已在注册表中");
    }
}

/// 插入一个仅授予指定工具的普通用户，返回用户 id。
///
/// 工具需已由迁移或启动对账登记；未登记视为用例前置条件缺失，直接失败。
pub async fn user_with_tools(pool: &PgPool, ids: &Snowflake, tools: &[&str]) -> i64 {
    let dept_id = ids.next_id().expect("生成部门 id");
    sqlx::query(
        "INSERT INTO sys_dept (id, pid, name, sort, status, ancestors)
         VALUES ($1, NULL, $2, 0, 1, '0')",
    )
    .bind(dept_id)
    .bind(format!("测试部门{dept_id}"))
    .execute(pool)
    .await
    .expect("插入测试部门");

    let user_id = ids.next_id().expect("生成用户 id");
    sqlx::query(
        "INSERT INTO sys_user (id, dept_id, user_name, password_hash, status, create_by)
         VALUES ($1, $2, $3, 'x', 1, $1)",
    )
    .bind(user_id)
    .bind(dept_id)
    .bind(format!("pg_user_{user_id}"))
    .execute(pool)
    .await
    .expect("插入测试用户");

    let role_id = ids.next_id().expect("生成角色 id");
    sqlx::query(
        "INSERT INTO sys_role (id, code, name, data_scope, status)
         VALUES ($1, $2, '授权测试角色', 'self', 1)",
    )
    .bind(role_id)
    .bind(format!("pg_role_{role_id}"))
    .execute(pool)
    .await
    .expect("插入测试角色");

    sqlx::query("INSERT INTO sys_user_role (user_id, role_id) VALUES ($1, $2)")
        .bind(user_id)
        .bind(role_id)
        .execute(pool)
        .await
        .expect("绑定用户角色");

    ensure_tools_registered(pool, tools).await;

    for tool in tools {
        let result = sqlx::query(
            "INSERT INTO sys_role_tool (role_id, tool_id)
             SELECT $1, id FROM sys_tool WHERE name = $2",
        )
        .bind(role_id)
        .bind(*tool)
        .execute(pool)
        .await
        .expect("授予测试工具");
        assert_eq!(result.rows_affected(), 1, "工具 {tool} 应已在注册表中");
    }

    user_id
}

fn test_database_url() -> Option<String> {
    if let Ok(url) = std::env::var("TEST_DATABASE_URL")
        && !url.is_empty()
    {
        return Some(url);
    }
    let url = std::env::var("DATABASE_URL").ok()?;
    if url.is_empty() {
        eprintln!("跳过 PostgreSQL 集成测试：未配置 TEST_DATABASE_URL / DATABASE_URL");
        return None;
    }
    Some(with_test_database(&url))
}

/// 把连接串里的库名替换为独立测试库，避免污染开发库。
fn with_test_database(url: &str) -> String {
    match url.rsplit_once('/') {
        Some((base, _)) => format!("{base}/lingomesh_admin_test"),
        None => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_database_name() {
        assert_eq!(
            with_test_database("postgres://lemon:lemon@wslpc:5432/lingomesh_admin"),
            "postgres://lemon:lemon@wslpc:5432/lingomesh_admin_test"
        );
    }
}
