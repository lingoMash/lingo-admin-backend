use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::tool_gateway::ToolGateway;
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

/// 统一调用网关：POST /api/v1/tools/{name}
///
/// 认证 → 工具授权判定（默认拒绝）→ 入参校验 → 执行 → 审计。
pub async fn invoke(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(name): Path<String>,
    Json(params): Json<Value>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let gateway = ToolGateway {
        tools: state.repos.tools.as_ref(),
        users: state.repos.users.as_ref(),
        roles: state.repos.roles.as_ref(),
        menus: state.repos.menus.as_ref(),
        depts: state.repos.depts.as_ref(),
        audit: state.audit.as_ref(),
    };
    let result = gateway.invoke(&caller, &name, &params).await?;
    Ok(Json(ApiResponse::ok(result)))
}
