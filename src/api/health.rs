use axum::{Json, extract::State};
use serde_json::{Value, json};

use crate::state::AppState;

/// 健康检查：GET /api/health
pub async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": state.config.service.name,
        "version": state.config.service.version,
    }))
}
