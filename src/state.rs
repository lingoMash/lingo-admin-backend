use std::sync::Arc;

use crate::cache::Cache;
use crate::config::AppConfig;
use crate::domain::Store;

/// 全局共享状态：配置、缓存、数据访问入口。
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub cache: Arc<Cache>,
    pub store: Arc<dyn Store>,
}

impl AppState {
    pub fn new(config: AppConfig, cache: Arc<Cache>, store: Arc<dyn Store>) -> Self {
        Self {
            config: Arc::new(config),
            cache,
            store,
        }
    }
}
