use std::sync::Arc;

use crate::cache::Cache;
use crate::config::AppConfig;

/// 全局共享状态；随模块演进挂载连接池等基础设施。
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub cache: Arc<Cache>,
}

impl AppState {
    pub fn new(config: AppConfig, cache: Arc<Cache>) -> Self {
        Self {
            config: Arc::new(config),
            cache,
        }
    }
}
