use std::sync::Arc;

use crate::config::AppConfig;

/// 全局共享状态；随模块演进挂载连接池、缓存等基础设施。
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config: Arc::new(config),
        }
    }
}
