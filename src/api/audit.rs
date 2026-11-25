use axum::{
    Extension, Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::{LoginLogQuery, OperLogQuery};
use crate::error::AppError;
use crate::service::access::ensure_tool;
use crate::shared::{id_json, response::ApiResponse, time::unix_millis};
use crate::state::AppState;

/// 登录日志分页查询条件。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginLogParams {
    page: Option<i64>,
    page_size: Option<i64>,
    user_name: Option<String>,
    status: Option<i16>,
}

/// 操作日志分页查询条件。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperLogParams {
    page: Option<i64>,
    page_size: Option<i64>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    operator_id: Option<i64>,
    module: Option<String>,
    action: Option<String>,
}

/// 登录日志分页：GET /api/v1/logs/login
///
/// 查询结果叠加调用者范围条件，越界不可见（返回空集）。
pub async fn login_logs(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<LoginLogParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ensure_tool(&caller, state.repos.tools.as_ref(), "log.login.list").await?;
    let query = LoginLogQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: clamp_page_size(params.page_size),
        user_name: params.user_name.filter(|value| !value.trim().is_empty()),
        status: params.status,
    };

    let page = state.repos.logs.login_logs(&query, &caller.scope).await?;
    let list: Vec<Value> = page
        .list
        .into_iter()
        .map(|log| {
            json!({
                "id": id_json::id_text(log.id),
                "userId": log.user_id.map(id_json::id_text),
                "userName": log.user_name,
                "deptId": log.dept_id.map(id_json::id_text),
                "ip": log.ip,
                "userAgent": log.user_agent,
                "status": log.status,
                "message": log.message,
                "loginTime": unix_millis(log.login_time),
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(
        json!({ "total": page.total, "list": list }),
    )))
}

/// 操作日志分页：GET /api/v1/logs/oper
///
/// 查询结果叠加调用者范围条件，越界不可见（返回空集）。
pub async fn oper_logs(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<OperLogParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ensure_tool(&caller, state.repos.tools.as_ref(), "log.oper.list").await?;
    let query = OperLogQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: clamp_page_size(params.page_size),
        operator_id: params.operator_id,
        module: params.module.filter(|value| !value.trim().is_empty()),
        action: params.action.filter(|value| !value.trim().is_empty()),
    };

    let page = state.repos.logs.oper_logs(&query, &caller.scope).await?;
    let list: Vec<Value> = page
        .list
        .into_iter()
        .map(|log| {
            json!({
                "id": id_json::id_text(log.id),
                "userId": log.user_id.map(id_json::id_text),
                "deptId": log.dept_id.map(id_json::id_text),
                "module": log.module,
                "action": log.action,
                "method": log.method,
                "path": log.path,
                "params": log.params,
                "result": log.result,
                "costMs": log.cost_ms,
                "operTime": unix_millis(log.oper_time),
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(
        json!({ "total": page.total, "list": list }),
    )))
}

fn clamp_page_size(value: Option<i64>) -> i64 {
    value.unwrap_or(10).clamp(1, 100)
}
