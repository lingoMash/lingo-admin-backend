use axum::{Json, extract::State};
use serde_json::{Value, json};

use crate::error::AppError;
use crate::shared::{id_json, response::ApiResponse};
use crate::state::AppState;

/// 已注册工具列表：GET /api/v1/system/tools
/// 供菜单按钮绑定工具时选择，仅返回可调用（registered）的工具
pub async fn list(State(state): State<AppState>) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tools = state.repos.tools.list_registered().await?;
    let list: Vec<Value> = tools
        .into_iter()
        .map(|tool| {
            json!({
                "id": id_json::id_text(tool.id),
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.input_schema,
                "exposure": tool.exposure,
                "route": tool.route,
                "status": tool.status,
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}
