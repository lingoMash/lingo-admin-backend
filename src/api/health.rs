use std::time::Duration;

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::error::AppError;
use crate::state::AppState;
use crate::utils::response::ApiResponse;

/// 数据库探活超时：连接池耗尽或数据库失联时快速返回，避免健康检查被拖住。
const DB_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// 健康检查：缓存读写探测 + 数据库探活；数据库不可用时返回 503。
pub async fn health(State(state): State<AppState>) -> Result<Response, AppError> {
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

    let database_ok = tokio::time::timeout(DB_PROBE_TIMEOUT, state.repos.health.ping())
        .await
        .map(|result| result.is_ok())
        .unwrap_or(false);
    let status = if database_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let payload = json!({
        "status": if database_ok { "ok" } else { "degraded" },
        "service": state.config.service.name,
        "version": state.config.service.version,
        "cache": probe.is_some(),
        "database": { "ok": database_ok },
        "bus": {
            "backend": state.bus.backend(),
            "connected": state.bus.is_connected(),
        },
    });
    let body = if database_ok {
        ApiResponse::ok(payload)
    } else {
        ApiResponse {
            code: 503,
            error_code: Some("common.degraded"),
            message: "服务依赖不可用".to_string(),
            data: payload,
        }
    };
    Ok((status, Json(body)).into_response())
}
