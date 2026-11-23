use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use sqlx::{PgPool, postgres::PgPoolOptions};

use crate::shared::id::Snowflake;

/// 测试用雪花节点分配：并行用例各取不同工作节点，避免同一毫秒生成相同 id。
static NEXT_WORKER: AtomicU8 = AtomicU8::new(0);

/// 连接测试库并执行迁移；缺少连接串或数据库不可达时返回 None（用例自行跳过）。
///
/// 连接串优先级：`TEST_DATABASE_URL` > 由 `DATABASE_URL` 派生的独立测试库。
pub async fn connect() -> Option<PgPool> {
    dotenvy::dotenv().ok();
    let url = test_database_url()?;
    let pool = match PgPoolOptions::new().max_connections(4).connect(&url).await {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("跳过 PostgreSQL 集成测试：测试库不可达（{error}）");
            return None;
        }
    };
    if let Err(error) = super::migrate(&pool).await {
        panic!("测试库迁移失败: {error}");
    }
    Some(pool)
}

/// 测试用雪花 id 生成器：每个用例分配独立工作节点，进程内单调。
pub fn snowflake() -> Arc<Snowflake> {
    let worker = NEXT_WORKER.fetch_add(1, Ordering::Relaxed) % 32;
    Arc::new(Snowflake::new(worker, 0).expect("测试雪花节点配置非法"))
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
