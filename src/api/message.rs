//! 消息推送入口：可选用户、在线概览与系统通知下发。

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::MessageQuery;
use crate::error::AppError;
use crate::service::access::ensure_tool;
use crate::service::message::{MessageService, PUSH_TOOL, PushPlan, PushRequest};
use crate::state::AppState;
use crate::utils::{id_json, response::ApiResponse, time};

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

    let PushPlan {
        user_ids,
        envelope,
        notice,
    } = plan;
    // 落库接收人：指定用户按选择结果；全部在线取推送时刻的在线用户快照
    let recipients: Vec<i64> = match &user_ids {
        Some(ids) => ids.clone(),
        None => state.ws.online_user_ids(),
    };
    let recorded = message_service(&state)
        .record(current.id, &recipients, &notice)
        .await?;
    let target_count = user_ids.as_ref().map(Vec::len);
    // 落库与投递使用同一接收人快照：全员推送只投递给快照时刻在线的用户，
    // 避免快照之后新连接的客户端收到未落库的通知。
    let delivered: usize = recipients
        .iter()
        .map(|user_id| state.ws.deliver_to_user(*user_id, envelope.clone()))
        .sum();
    tracing::info!(target_count = ?target_count, recorded, delivered, "推送系统通知");

    Ok(Json(ApiResponse::ok(json!({
        "recorded": recorded,
        "delivered": delivered,
        "onlineUsers": state.ws.online_user_count(),
        "onlineConnections": state.ws.connection_count_total(),
    }))))
}

/// 我的消息查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MineParams {
    page: Option<i64>,
    page_size: Option<i64>,
    /// 分组：0 通知 / 1 消息 / 2 待办；缺省全部
    category: Option<i16>,
    /// 仅未读
    unread_only: Option<bool>,
}

/// 我的消息分页：GET /api/v1/system/messages
///
/// 接收人固定为当前登录用户，不参与角色授权与数据范围。
pub async fn mine(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<MineParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let result = message_service(&state)
        .page_mine(
            current.id,
            MessageQuery {
                page: params.page.unwrap_or(1).max(1),
                page_size: params.page_size.unwrap_or(20).clamp(1, 100),
                category: params.category,
                unread_only: params.unread_only.unwrap_or(false),
            },
        )
        .await?;

    let list: Vec<Value> = result
        .list
        .into_iter()
        .map(|message| {
            json!({
                "id": id_json::id_text(message.id),
                "type": message.category,
                "level": message.level,
                "title": message.title,
                "content": message.content,
                "senderId": message.sender_id.map(id_json::id_text),
                "senderName": message.sender_name,
                "isRead": message.read_at.is_some(),
                "createdAt": time::unix_millis(message.created_at),
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 我的未读数：GET /api/v1/system/messages/unread
pub async fn unread(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let unread = message_service(&state).unread_mine(current.id).await?;
    Ok(Json(ApiResponse::ok(json!({
        "total": unread.total,
        "notices": unread.notices,
        "messages": unread.messages,
        "todos": unread.todos,
    }))))
}

/// 标记单条消息已读：PUT /api/v1/system/messages/{id}/read
pub async fn read(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    message_service(&state).mark_read(current.id, id).await?;
    Ok(Json(ApiResponse::ok(json!({
        "id": id_json::id_text(id),
    }))))
}

/// 标记我的全部消息已读：PUT /api/v1/system/messages/read-all
pub async fn read_all(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let updated = message_service(&state).mark_all_read(current.id).await?;
    Ok(Json(ApiResponse::ok(json!({ "updated": updated }))))
}

/// 在线概览 JSON：推送页与推送结果共用同一口径。
fn online_stats(state: &AppState) -> Value {
    json!({
        "onlineUsers": state.ws.online_user_count(),
        "onlineConnections": state.ws.connection_count_total(),
    })
}

fn message_service<'a>(state: &'a AppState) -> MessageService<'a> {
    MessageService::new(
        state.repos.users.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.messages.as_ref(),
    )
}
