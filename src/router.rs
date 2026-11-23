use axum::{Router, routing::get};

use crate::{api, state::AppState};

/// 组装全部路由；新模块的公开接口在此注册。
pub fn build(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(api::health::health))
        .with_state(state)
}
