use std::time::Duration;

use axum::{Json, extract::State};
use serde_json::{Value, json};

use crate::error::AppError;
use crate::shared::response::ApiResponse;
use crate::state::AppState;

/// 健康检查：缓存读写探测，验证缓存依赖连通
pub async fn health(State(state): State<AppState>) -> Result<Json<ApiResponse<Value>>, AppError> {
    const PROBE_KEY: &str = "health:probe";
    state
        .cache
        .set(PROBE_KEY, &"ok", Duration::from_secs(5))
        .await
        .map_err(AppError::Cache)?;
    let probe: Option<String> = state.cache.get(PROBE_KEY).await.map_err(AppError::Cache)?;
    state
        .cache
        .delete(PROBE_KEY)
        .await
        .map_err(AppError::Cache)?;

    Ok(Json(ApiResponse::ok(json!({
        "status": "ok",
        "service": state.config.service.name,
        "version": state.config.service.version,
        "cache": probe.is_some(),
        "bus": {
            "backend": state.bus.backend(),
            "connected": state.bus.is_connected(),
        },
    }))))
}
