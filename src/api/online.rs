//! 在线用户监控入口：实时连接列表与强制下线。

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::access::ensure_tool;
use crate::service::online::{ONLINE_LIST_TOOL, OnlineService};
use crate::service::ws::CLOSE_KICKED;
use crate::state::AppState;
use crate::utils::{id_json, response::ApiResponse};

/// 在线用户查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineParams {
    page: Option<i64>,
    page_size: Option<i64>,
    /// 用户名 / 昵称 / IP 关键字
    keyword: Option<String>,
}

/// 在线用户列表：GET /api/v1/system/online/users
///
/// 在线口径为本节点 WebSocket 实时连接，按用户聚合后按调用者数据范围收窄。
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<OnlineParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    // 先授权再读取连接注册表：未授权请求不触达 Hub
    ensure_tool(&caller, state.repos.tools.as_ref(), ONLINE_LIST_TOOL).await?;
    let page = online_service(&state)
        .list(
            &caller,
            state.ws.snapshot(),
            params.keyword,
            params.page.unwrap_or(1),
            params.page_size.unwrap_or(10),
        )
        .await?;

    let list: Vec<Value> = page
        .list
        .into_iter()
        .map(|item| {
            json!({
                "userId": id_json::id_text(item.user_id),
                "userName": item.user_name,
                "nickname": item.nickname,
                "connectionCount": item.connection_count,
                "ip": item.ip,
                "userAgent": item.user_agent,
                "connectedAt": item.connected_at,
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "total": page.total,
        "list": list,
    }))))
}

/// 强制下线：DELETE /api/v1/system/online/users/{id}
///
/// 提升目标用户令牌版本使其全部令牌失效，再断开本节点该用户全部实时连接。
pub async fn kick(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let outcome = online_service(&state).kick(&caller, id).await?;
    let kicked = state
        .ws
        .kick_user(outcome.user_id, outcome.envelope, CLOSE_KICKED, "kicked");
    tracing::info!(
        operator = caller.user_id,
        target = outcome.user_id,
        kicked,
        "强制用户下线"
    );

    Ok(Json(ApiResponse::ok(json!({
        "userId": id_json::id_text(outcome.user_id),
        "userName": outcome.user_name,
        "kickedConnections": kicked,
    }))))
}

fn online_service<'a>(state: &'a AppState) -> OnlineService<'a> {
    OnlineService::new(
        state.repos.users.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.tools.as_ref(),
    )
}
