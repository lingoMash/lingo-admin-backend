//! 初始化快照校验测试：schema 由 `sql/lingomesh_init.sql` 单一承载。
//!
//! 测试库不可达时与其他集成测试一致，直接跳过。

use sqlx::{PgPool, postgres::PgPoolOptions};

/// 创建独立临时库；返回连接串与连接池。数据库不可达时返回 None。
async fn temp_database(label: &str) -> Option<(String, PgPool)> {
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|url| !url.is_empty())
        .or_else(|| {
            std::env::var("DATABASE_URL")
                .ok()
                .filter(|url| !url.is_empty())
        })?;
    let (base, rest) = url.rsplit_once('/')?;
    let (_, query) = split_database_query(rest);
    let query = query.map(|query| format!("?{query}")).unwrap_or_default();
    let name = format!(
        "lingomesh_schema_{label}_{}",
        chrono::Utc::now().timestamp_millis()
    );

    let maintenance_url = format!("{base}/postgres{query}");
    let maintenance = PgPoolOptions::new()
        .max_connections(1)
        .connect(&maintenance_url)
        .await
        .ok()?;
    let created = sqlx::query(&format!("CREATE DATABASE \"{name}\""))
        .execute(&maintenance)
        .await;
    maintenance.close().await;
    if let Err(error) = created {
        eprintln!("跳过快照校验测试：临时库创建失败（{error}）");
        return None;
    }

    let database_url = format!("{base}/{name}{query}");
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect(&database_url)
        .await
        .ok()?;
    Some((database_url, pool))
}

async fn drop_database(url: &str, pool: PgPool) {
    pool.close().await;
    let Some((base, rest)) = url.rsplit_once('/') else {
        return;
    };
    let (database, query) = split_database_query(rest);
    let query = query.map(|query| format!("?{query}")).unwrap_or_default();
    let maintenance_url = format!("{base}/postgres{query}");
    let Ok(maintenance) = PgPoolOptions::new()
        .max_connections(1)
        .connect(&maintenance_url)
        .await
    else {
        return;
    };
    let _ = sqlx::query(&format!(
        "DROP DATABASE IF EXISTS \"{database}\" WITH (FORCE)"
    ))
    .execute(&maintenance)
    .await;
    maintenance.close().await;
}

fn split_database_query(value: &str) -> (&str, Option<&str>) {
    match value.split_once('?') {
        Some((database, query)) => (database, Some(query)),
        None => (value, None),
    }
}

#[tokio::test]
async fn snapshot_passes_startup_check() {
    let Some((url, pool)) = temp_database("fresh").await else {
        return;
    };
    crate::infra::db::init_test_database(&pool)
        .await
        .expect("导入初始化快照");

    crate::migrations::ensure_current(&pool)
        .await
        .expect("快照应通过启动校验");

    drop_database(&url, pool).await;
}

#[tokio::test]
async fn startup_guard_rejects_uninitialized_database() {
    let Some((url, pool)) = temp_database("empty").await else {
        return;
    };

    let error = crate::migrations::ensure_current(&pool)
        .await
        .expect_err("空库应被启动校验拒绝");
    let message = format!("{error:#}");
    assert!(
        message.contains("llm_memory.source_ids"),
        "错误信息应指出缺失列: {message}"
    );

    drop_database(&url, pool).await;
}

#[tokio::test]
async fn startup_guard_rejects_stale_snapshot_columns() {
    let Some((url, pool)) = temp_database("stale").await else {
        return;
    };
    crate::infra::db::init_test_database(&pool)
        .await
        .expect("导入初始化快照");

    // 模拟旧库：缺少历史结构演进引入的关键列。
    sqlx::raw_sql("ALTER TABLE public.sys_user DROP COLUMN IF EXISTS must_change_password;")
        .execute(&pool)
        .await
        .expect("构造旧库结构");

    let error = crate::migrations::ensure_current(&pool)
        .await
        .expect_err("缺少快照列应被启动校验拒绝");
    let message = format!("{error:#}");
    assert!(
        message.contains("sys_user.must_change_password"),
        "错误信息应指出缺失列: {message}"
    );

    drop_database(&url, pool).await;
}

#[tokio::test]
async fn startup_guard_rejects_column_type_drift() {
    let Some((url, pool)) = temp_database("type").await else {
        return;
    };
    crate::infra::db::init_test_database(&pool)
        .await
        .expect("导入初始化快照");

    // 模拟类型漂移：灰度比例由 smallint 扩成 integer。
    sqlx::raw_sql("ALTER TABLE public.sys_prompt ALTER COLUMN release_percent TYPE integer;")
        .execute(&pool)
        .await
        .expect("构造类型漂移");

    let error = crate::migrations::ensure_current(&pool)
        .await
        .expect_err("类型漂移应被启动校验拒绝");
    let message = format!("{error:#}");
    assert!(
        message.contains("sys_prompt.release_percent"),
        "错误信息应指出类型漂移列: {message}"
    );
    assert!(
        message.contains("int4"),
        "错误信息应包含实际类型: {message}"
    );

    drop_database(&url, pool).await;
}
