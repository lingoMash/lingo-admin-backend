mod api;
mod auth;
mod bootstrap;
mod cache;
mod config;
mod domain;
mod error;
mod infra;
mod router;
mod service;
mod shared;
mod state;

use std::path::Path;
use std::sync::Arc;

use cache::Cache;
use config::AppConfig;
use infra::db::SystemChannel;
use service::audit::AuditService;
use service::file::StoragePolicy;
use shared::id;
use state::{AppState, Repositories};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let config = AppConfig::load(std::env::var_os("APP_CONFIG").as_deref().map(Path::new))?;
    init_tracing(&config.log.level);

    let cache = build_cache(&config).await?;

    // 数据访问层：连接池、破坏性迁移前备份、迁移、启动引导
    let pool = infra::db::connect(&config.database).await?;
    infra::backup::before_migrations(&pool).await?;
    infra::db::migrate(&pool).await?;
    let ids = Arc::new(id::Snowflake::new(
        config.snowflake.worker_id,
        config.snowflake.datacenter_id,
    )?);
    // 系统通道只交给装配根：启动引导与审计模块
    let system = SystemChannel::new(pool.clone(), ids.clone());
    let store = Arc::new(infra::db::PgStore::new(pool, ids));
    let repos = Arc::new(Repositories {
        users: store.clone(),
        roles: store.clone(),
        menus: store.clone(),
        tools: store.clone(),
        dicts: store.clone(),
        depts: store.clone(),
        posts: store.clone(),
        logs: store.clone(),
        files: store.clone(),
        storages: store.clone(),
        configs: store,
    });
    bootstrap::run(
        repos.users.as_ref(),
        repos.depts.as_ref(),
        repos.posts.as_ref(),
        repos.storages.as_ref(),
        &config.storage.local_root,
        config.storage.max_upload_mb as i64,
    )
    .await?;
    bootstrap::reconcile_tools(&system, &service::tool_catalog::catalog()).await?;
    let audit = Arc::new(AuditService::new(system));
    let storage_policy = Arc::new(StoragePolicy::from_config(&config));

    let listen_addr = config.listen_addr();
    let app = router::build(AppState::new(config, cache, repos, audit, storage_policy));

    let listener = tokio::net::TcpListener::bind(&listen_addr).await?;
    tracing::info!("服务启动: http://{}", listen_addr);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

/// 装配根：按配置构造缓存实现（规范 04：形态差异只出现在装配根）。
async fn build_cache(config: &AppConfig) -> anyhow::Result<Arc<Cache>> {
    match config.cache.backend.as_str() {
        "memory" => {
            let cache: Arc<Cache> = Arc::new(Cache::Memory(cache::MemoryCache::new()));
            Ok(cache)
        }
        #[cfg(feature = "redis-cache")]
        "redis" => {
            let cache: Arc<Cache> = Arc::new(Cache::Redis(
                cache::RedisCache::connect(&config.cache.redis_url).await?,
            ));
            Ok(cache)
        }
        #[cfg(not(feature = "redis-cache"))]
        "redis" => anyhow::bail!(
            "配置 cache.backend=redis，但当前编译未启用 redis-cache feature（cargo build --features redis-cache）"
        ),
        other => anyhow::bail!("未知缓存后端: {other}，可选值 memory | redis"),
    }
}

fn init_tracing(level: &str) {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(level))
        .init();
}

/// 等待 Ctrl+C 或进程终止信号，触发优雅停机。
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("注册 Ctrl+C 信号处理失败");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("注册 SIGTERM 信号处理失败")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("收到 Ctrl+C，开始优雅停机"),
        _ = terminate => tracing::info!("收到终止信号，开始优雅停机"),
    }
}
