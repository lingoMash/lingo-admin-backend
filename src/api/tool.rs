use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::ToolQuery;
use crate::error::AppError;
use crate::service::tool_admin::{ToolAdminService, tool_json};
use crate::service::tool_gateway::ToolGateway;
use crate::shared::response::ApiResponse;
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolListParams {
    /// 名称 / 描述模糊匹配
    keyword: Option<String>,
    /// 兼容按名称筛选的参数名
    name: Option<String>,
    /// llm | api | both
    exposure: Option<String>,
    /// registered | disabled | all；缺省只看已注册（菜单按钮绑定口径）
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatusRequest {
    status: String,
}

/// 工具清单：GET /api/v1/system/tools
///
/// 缺省只返回 registered（菜单按钮绑定口径）；管理视图传 `status=all` 查看全部。
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<ToolListParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let status = match params.status.as_deref() {
        None => Some("registered".to_string()),
        Some("all") => None,
        Some(other) => Some(other.to_string()),
    };
    let query = ToolQuery {
        keyword: params
            .keyword
            .or(params.name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        exposure: params
            .exposure
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        status,
    };

    let tools = ToolAdminService::new(state.repos.tools.as_ref(), state.repos.menus.as_ref())
        .list(&caller, &query)
        .await?;
    let list: Vec<Value> = tools.iter().map(tool_json).collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}

/// 工具详情：GET /api/v1/system/tools/{id}
pub async fn detail(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let tool = ToolAdminService::new(state.repos.tools.as_ref(), state.repos.menus.as_ref())
        .detail(&caller, id)
        .await?;
    Ok(Json(ApiResponse::ok(tool_json(&tool))))
}

/// 启停工具：PUT /api/v1/system/tools/{id}/status
pub async fn update_status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<ToolStatusRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ToolAdminService::new(state.repos.tools.as_ref(), state.repos.menus.as_ref())
        .update_status(&caller, id, req.status.trim())
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 删除工具：DELETE /api/v1/system/tools/{id}（仅已停用且无按钮引用）
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ToolAdminService::new(state.repos.tools.as_ref(), state.repos.menus.as_ref())
        .delete(&caller, id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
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
        posts: state.repos.posts.as_ref(),
        dicts: state.repos.dicts.as_ref(),
        logs: state.repos.logs.as_ref(),
        audit: state.audit.as_ref(),
    };
    let result = gateway.invoke(&caller, &name, &params).await?;
    Ok(Json(ApiResponse::ok(result)))
}

/// 在线调用测试：POST /api/v1/system/tools/{id}/test
///
/// 先校验 tool.test 授权，再由统一网关执行目标工具（同一套鉴权、入参校验与审计）。
pub async fn test(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(params): Json<Value>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let admin = ToolAdminService::new(state.repos.tools.as_ref(), state.repos.menus.as_ref());
    admin.ensure_testable(&caller).await?;
    let tool = state
        .repos
        .tools
        .find_tool(id)
        .await?
        .ok_or_else(|| AppError::NotFound("工具不存在".into()))?;

    let gateway = ToolGateway {
        tools: state.repos.tools.as_ref(),
        users: state.repos.users.as_ref(),
        roles: state.repos.roles.as_ref(),
        menus: state.repos.menus.as_ref(),
        depts: state.repos.depts.as_ref(),
        posts: state.repos.posts.as_ref(),
        dicts: state.repos.dicts.as_ref(),
        logs: state.repos.logs.as_ref(),
        audit: state.audit.as_ref(),
    };
    let result = gateway.invoke(&caller, &tool.name, &params).await?;
    Ok(Json(ApiResponse::ok(result)))
}
