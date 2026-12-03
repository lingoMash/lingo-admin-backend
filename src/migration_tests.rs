//! 迁移双路径测试：全新快照安装与旧库增量升级。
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
        "lingomesh_mig_{label}_{}",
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
        eprintln!("跳过迁移测试：临时库创建失败（{error}）");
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

async fn run_migrations(pool: &PgPool) {
    let mut migrator = sqlx::migrate!("./migrations");
    // 临时库由快照创建，不存在历史迁移记录；保留宽松校验便于复用真实测试库。
    migrator.set_ignore_missing(true);
    migrator.run(pool).await.expect("执行迁移失败");
}

async fn column_exists(pool: &PgPool, table: &str, column: &str) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM information_schema.columns
            WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2
        )",
    )
    .bind(table)
    .bind(column)
    .fetch_one(pool)
    .await
    .expect("查询列是否存在")
}

#[tokio::test]
async fn fresh_snapshot_then_migrations_apply_all_versions() {
    let Some((url, pool)) = temp_database("fresh").await else {
        return;
    };
    crate::infra::db::init_test_database(&pool)
        .await
        .expect("导入初始化快照");
    run_migrations(&pool).await;

    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM public._sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await
            .expect("读取迁移版本");
    let expected: Vec<i64> = sqlx::migrate!("./migrations")
        .iter()
        .map(|migration| migration.version)
        .collect();
    assert_eq!(versions, expected);

    assert!(column_exists(&pool, "llm_memory", "source_ids").await);
    assert!(column_exists(&pool, "sys_prompt", "release_percent").await);

    drop_database(&url, pool).await;
}

#[tokio::test]
async fn startup_guard_blocks_unmigrated_database() {
    let Some((url, pool)) = temp_database("guard").await else {
        return;
    };
    crate::infra::db::init_test_database(&pool)
        .await
        .expect("导入初始化快照");

    let error = crate::migrations::ensure_current(&pool)
        .await
        .expect_err("未迁移的数据库应被启动校验拒绝");
    assert!(
        error.to_string().contains("迁移记录表"),
        "错误信息应提示缺少迁移记录: {error}"
    );

    run_migrations(&pool).await;
    crate::migrations::ensure_current(&pool)
        .await
        .expect("迁移完成后启动校验应通过");

    drop_database(&url, pool).await;
}

#[tokio::test]
async fn legacy_database_is_upgraded_by_migrations() {
    let Some((url, pool)) = temp_database("legacy").await else {
        return;
    };
    crate::infra::db::init_test_database(&pool)
        .await
        .expect("导入初始化快照");

    // 模拟旧库：删除最近增量对应的列与索引。
    sqlx::raw_sql(
        "DROP INDEX IF EXISTS public.idx_llm_memory_source_ids;
         ALTER TABLE public.llm_memory DROP COLUMN IF EXISTS source_ids;
         ALTER TABLE public.sys_prompt
             DROP COLUMN IF EXISTS output_schema,
             DROP COLUMN IF EXISTS tool_mode,
             DROP COLUMN IF EXISTS release_version_no,
             DROP COLUMN IF EXISTS release_baseline_version_no,
             DROP COLUMN IF EXISTS release_percent;
         ALTER TABLE public.sys_user DROP COLUMN IF EXISTS must_change_password;",
    )
    .execute(&pool)
    .await
    .expect("构造旧库结构");

    assert!(!column_exists(&pool, "llm_memory", "source_ids").await);
    run_migrations(&pool).await;
    assert!(column_exists(&pool, "llm_memory", "source_ids").await);
    assert!(column_exists(&pool, "sys_prompt", "release_percent").await);
    assert!(column_exists(&pool, "sys_user", "must_change_password").await);

    let admin_must_change: bool =
        sqlx::query_scalar("SELECT must_change_password FROM sys_user WHERE user_name = 'admin'")
            .fetch_one(&pool)
            .await
            .expect("查询 admin 改密标记");
    assert!(admin_must_change, "内置 admin 升级后应强制改密");

    let index_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_indexes
            WHERE schemaname = 'public' AND indexname = 'idx_llm_memory_source_ids'
        )",
    )
    .fetch_one(&pool)
    .await
    .expect("查询索引是否存在");
    assert!(index_exists);

    drop_database(&url, pool).await;
}
