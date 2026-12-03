// MSVC 链接器会向 stdout 输出创建 .lib/.exp 的正常信息，不属代码告警。
#![allow(linker_messages)]

mod api;
mod auth;
mod bootstrap;
mod bus;
mod cache;
mod config;
mod crypto;
mod domain;
mod error;
mod infra;
mod logging;
#[cfg(test)]
mod migration_tests;
mod migrations;
mod router;
mod service;
#[cfg(test)]
mod smoke_tests;
mod state;
mod utils;

#[cfg(feature = "llm-genai")]
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
#[cfg(feature = "nats-bus")]
use std::time::Duration;

use cache::Cache;
use config::AppConfig;
#[cfg(feature = "llm-genai")]
use config::LlmConfig;
use domain::KbEmbedder;
#[cfg(feature = "llm-genai")]
use domain::llm::ModelSpec;
use domain::llm::{ChatModel, ModelCatalog, ModelRepository};
use infra::db::SystemChannel;
use service::audit::AuditService;
use service::file::StoragePolicy;
use state::{AppState, Repositories};
use utils::id;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let config = AppConfig::load(std::env::var_os("APP_CONFIG").as_deref().map(Path::new))?;
    // 日志守卫需持有到进程退出，保证文件写入线程把缓冲刷盘
    let _log_guard = logging::init(&config.log)?;
    // 启动即暴露编译特性：配置启用但未编译对应实现时，下方装配根会直接报错退出
    tracing::info!(
        redis_cache = cfg!(feature = "redis-cache"),
        nats_bus = cfg!(feature = "nats-bus"),
        llm_genai = cfg!(feature = "llm-genai"),
        "编译特性"
    );

    let cache = build_cache(&config).await?;
    let bus = build_bus(&config).await?;
    if !config.captcha.trigger.is_off() && config.cache.backend == "memory" {
        tracing::warn!(
            "验证码依赖缓存保存挑战与票据；多实例部署请启用 redis-cache feature 并配置 cache.backend=redis"
        );
    }

    // 数据访问层：连接池、初始化校验、启动引导（仅创建初始管理员）
    let pool = infra::db::connect(&config.database, config.log.mode.is_debug()).await?;
    infra::db::ensure_initialized(&pool).await?;
    migrations::ensure_current(&pool).await?;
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
        file_refs: store.clone(),
        messages: store.clone(),
        storages: store.clone(),
        configs: store.clone(),
        finance: store.clone(),
        conversations: store.clone(),
        runs: store.clone(),
        memories: store.clone(),
        prompts: store.clone(),
        knowledge: store.clone(),
        agents: store.clone(),
        llm_models: store.clone(),
        health: store.clone(),
    });
    bootstrap::run(
        repos.users.as_ref(),
        repos.depts.as_ref(),
        repos.posts.as_ref(),
    )
    .await?;
    let audit = Arc::new(AuditService::new(system));
    let storage_policy = Arc::new(StoragePolicy::from_config(&config));
    let captcha_backgrounds = Arc::new(service::captcha::CaptchaBackgrounds::load(&config.captcha));
    let ws_hub = Arc::new(service::ws::Hub::new(config.ws.max_connections_per_user));
    let llm_runtime = build_llm(&config, repos.llm_models.as_ref()).await?;
    let kb_embedder = build_embedder(&config)?;
    // 加密通信：只持有 SM2 私钥，未启用时为 None
    let sm_crypto = crypto::Crypto::from_config(&config.crypto)?.map(Arc::new);
    if sm_crypto.is_some() {
        tracing::info!("SM2+SM4 加密通信已启用");
    }

    let listen_addr = config.listen_addr();
    let state = AppState::new(
        config,
        cache,
        bus,
        repos,
        audit,
        storage_policy,
        captcha_backgrounds,
        ws_hub,
        llm_runtime.as_ref().map(|runtime| runtime.model.clone()),
        llm_runtime.as_ref().map(|runtime| runtime.catalog.clone()),
        kb_embedder,
        sm_crypto,
    );
    // 队列 worker：启动期接管遗留 run，此后周期恢复、退避重试与并发闸门
    service::llm::worker::spawn_worker(state.clone());
    // 知识库 worker：摄取、切片与目录概要编译
    service::knowledge_worker::spawn(state.clone());
    let app = router::build(state);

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

/// 装配根：按配置构造消息总线（规范 04：形态差异只出现在装配根）。
/// NATS 连接失败按降级处理：记录告警并退化为空实现，不阻塞启动。
async fn build_bus(config: &AppConfig) -> anyhow::Result<Arc<bus::Bus>> {
    match config.bus.backend.as_str() {
        "none" => Ok(Arc::new(bus::Bus::Disabled(bus::NoopBus))),
        #[cfg(feature = "nats-bus")]
        "nats" => {
            let options = bus::NatsOptions {
                connect_timeout: Duration::from_millis(config.bus.connect_timeout_ms),
                max_reconnects: config.bus.max_reconnects,
                reconnect_delay: Duration::from_millis(config.bus.reconnect_delay_ms),
                publish_retry_attempts: config.bus.publish_retry_attempts,
                publish_retry_backoff: Duration::from_millis(config.bus.publish_retry_backoff_ms),
            };
            match bus::NatsBus::connect(&config.bus.nats_url, &options).await {
                Ok(nats) => {
                    tracing::info!(
                        max_reconnects = options.max_reconnects,
                        publish_retry_attempts = options.publish_retry_attempts,
                        "消息总线已连接：nats"
                    );
                    Ok(Arc::new(bus::Bus::Nats(nats)))
                }
                Err(error) => {
                    tracing::warn!(%error, "NATS 连接失败，消息总线降级为未启用");
                    Ok(Arc::new(bus::Bus::Disabled(bus::NoopBus)))
                }
            }
        }
        #[cfg(not(feature = "nats-bus"))]
        "nats" => anyhow::bail!(
            "配置 bus.backend=nats，但当前编译未启用 nats-bus feature（cargo run --features nats-bus）"
        ),
        other => anyhow::bail!("未知消息总线后端: {other}，可选值 none | nats"),
    }
}

/// 模型路由运行时：调用入口与启动期加载的模型清单。
struct LlmRuntime {
    model: Arc<dyn ChatModel>,
    catalog: Arc<ModelCatalog>,
}

/// 装配根：按配置与模型清单构造模型路由入口（规范 04：形态差异只出现在装配根）。
///
/// 未启用时返回 None；启用但未编译 `llm-genai` 时启动失败，避免静默降级。
/// 默认模型缺失时用 `[llm]` 与全局单价合成内存条目，不写库。
async fn build_llm(
    config: &AppConfig,
    repo: &dyn ModelRepository,
) -> anyhow::Result<Option<LlmRuntime>> {
    if !config.llm.enabled {
        return Ok(None);
    }

    #[cfg(feature = "llm-genai")]
    {
        let key_env = config.llm.api_key_env.trim();
        if std::env::var(key_env).is_err() {
            tracing::warn!(
                env = key_env,
                "模型 API Key 环境变量未设置，调用将返回未授权错误"
            );
        }

        let mut specs = repo.list_models().await?;
        let default_model = config.llm.model.trim().to_string();
        if !specs.iter().any(|spec| spec.name == default_model) {
            tracing::warn!(
                model = %default_model,
                "默认模型未在 llm_model 注册，按 [llm] 配置与全局单价运行"
            );
            specs.push(ModelSpec {
                name: default_model.clone(),
                provider: config.llm.provider.clone(),
                base_url: config.llm.base_url.clone(),
                api_key_env: config.llm.api_key_env.clone(),
                price_input_micros: config.llm.observability.price_input_micros,
                price_output_micros: config.llm.observability.price_output_micros,
                fallback_order: 0,
                enabled: true,
            });
        }

        let catalog = Arc::new(ModelCatalog::new(default_model, specs));
        let mut models: HashMap<String, Arc<dyn ChatModel>> = HashMap::new();
        for spec in catalog.list() {
            if !spec.enabled {
                continue;
            }
            let model = infra::llm::GenaiModel::new(&model_config(&config.llm, spec))
                .map_err(|error| anyhow::anyhow!("模型 {} 初始化失败: {error}", spec.name))?;
            models.insert(spec.name.clone(), Arc::new(model));
        }
        tracing::info!(
            default = %catalog.default_model(),
            models = models.len(),
            "LLM 模型路由已启用"
        );
        let model: Arc<dyn ChatModel> = Arc::new(service::llm::router::RouterModel::new(
            catalog.clone(),
            models,
        ));
        Ok(Some(LlmRuntime { model, catalog }))
    }

    #[cfg(not(feature = "llm-genai"))]
    {
        let _ = repo;
        anyhow::bail!(
            "配置 llm.enabled=true，但当前编译未启用 llm-genai feature（cargo run --features llm-genai）"
        )
    }
}

/// 由基础配置与模型条目合成适配器配置：条目留空的字段沿用 `[llm]`。
#[cfg(feature = "llm-genai")]
fn model_config(base: &LlmConfig, spec: &ModelSpec) -> LlmConfig {
    let mut config = base.clone();
    config.model = spec.name.clone();
    if !spec.provider.trim().is_empty() {
        config.provider = spec.provider.clone();
    }
    if !spec.base_url.trim().is_empty() {
        config.base_url = spec.base_url.clone();
    }
    if !spec.api_key_env.trim().is_empty() {
        config.api_key_env = spec.api_key_env.clone();
    }
    config
}

/// 装配根：按配置构造知识库文本嵌入入口。
///
/// 未启用时返回 None；启用但缺少模型 / 维度配置时启动失败，避免静默降级。
fn build_embedder(config: &AppConfig) -> anyhow::Result<Option<Arc<dyn KbEmbedder>>> {
    if !config.llm.embedding.enabled {
        return Ok(None);
    }
    let embedder = infra::llm::OpenAiEmbedder::from_config(config)?;
    tracing::info!(
        model = %config.llm.embedding.model,
        dimension = config.llm.embedding.dimension,
        "知识库文本嵌入已启用"
    );
    Ok(Some(Arc::new(embedder)))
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
