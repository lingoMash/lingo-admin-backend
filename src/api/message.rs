//! 消息推送入口：可选用户、在线概览与系统通知下发。

use axum::{
    Extension, Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::access::ensure_tool;
use crate::service::message::{MessageService, PUSH_TOOL, PushPlan, PushRequest};
use crate::state::AppState;
use crate::utils::{id_json, response::ApiResponse};

/// 可选用户查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetParams {
    page: Option<i64>,
    page_size: Option<i64>,
    /// 用户名 / 昵称关键字
    keyword: Option<String>,
}

/// 可选推送用户：GET /api/v1/system/messages/targets
///
/// 仅返回启用账号，并按调用者数据范围收窄；供页面多选用户使用。
pub async fn targets(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<TargetParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let result = message_service(&state)
        .targets(
            &caller,
            params.keyword,
            params.page.unwrap_or(1).max(1),
            params.page_size.unwrap_or(20).clamp(1, 100),
        )
        .await?;

    let list: Vec<Value> = result
        .list
        .into_iter()
        .map(|target| {
            json!({
                "id": id_json::id_text(target.id),
                "userName": target.user_name,
                "nickname": target.nickname,
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 在线连接概览：GET /api/v1/system/messages/status
pub async fn status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ensure_tool(&caller, state.repos.tools.as_ref(), PUSH_TOOL).await?;
    Ok(Json(ApiResponse::ok(online_stats(&state))))
}

/// 下发系统通知：POST /api/v1/system/messages/push
///
/// 全部在线走广播，指定用户逐个用户投递；推送写入由审计中间件统一留痕。
pub async fn push(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<PushRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let plan = message_service(&state)
        .plan_push(&caller, req, state.config.ws.max_message_bytes)
        .await?;

    let PushPlan { user_ids, envelope } = plan;
    let target_count = user_ids.as_ref().map(Vec::len);
    let delivered = match user_ids {
        Some(user_ids) => user_ids
            .iter()
            .map(|user_id| state.ws.deliver_to_user(*user_id, envelope.clone()))
            .sum(),
        None => state.ws.broadcast(envelope),
    };
    tracing::info!(target_count = ?target_count, delivered, "推送系统通知");

    Ok(Json(ApiResponse::ok(json!({
        "delivered": delivered,
        "onlineUsers": state.ws.online_user_count(),
        "onlineConnections": state.ws.connection_count_total(),
    }))))
}

/// 在线概览 JSON：推送页与推送结果共用同一口径。
fn online_stats(state: &AppState) -> Value {
    json!({
        "onlineUsers": state.ws.online_user_count(),
        "onlineConnections": state.ws.connection_count_total(),
    })
}

fn message_service<'a>(state: &'a AppState) -> MessageService<'a> {
    MessageService::new(state.repos.users.as_ref(), state.repos.tools.as_ref())
}
