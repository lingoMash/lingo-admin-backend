//! 实时通信入口：一次性票据签发与 WebSocket 握手。

use axum::{
    Extension, Json,
    extract::{State, ws::WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, header},
    response::Response,
};
use chrono::Utc;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::access::ensure_tool;
use crate::service::ws as realtime;
use crate::service::ws::protocol;
use crate::shared::{response::ApiResponse, time};
use crate::state::AppState;

/// 票据有效期由服务端下发，客户端只按 `expiresAt` 判断是否过期。
#[derive(Debug, Serialize)]
    /// 一次性连接票据，握手时经子协议回传
#[serde(rename_all = "camelCase")]
    /// 票据过期时间（毫秒时间戳）
pub struct TicketResponse {
    pub ticket: String,
    pub expires_at: i64,
}

/// 签发一次性连接票据：必须携带有效 accessToken，票据单次使用且短时有效。
pub async fn ticket(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<TicketResponse>>, AppError> {
    let store =
        realtime::TicketStore::new(state.cache.as_ref(), state.config.ws.ticket_ttl_seconds);
    let ticket = store
        .issue(&realtime::Ticket {
            user_id: current.id,
            jti: current.jti,
            token_version: current.ver,
            exp: current.exp,
        })
        .await
        .map_err(AppError::Cache)?;

    let expires_at =
        time::unix_millis(Utc::now()) + (state.config.ws.ticket_ttl_seconds as i64) * 1000;
    Ok(Json(ApiResponse::ok(TicketResponse { ticket, expires_at })))
}

/// WebSocket 握手：来源校验 → 子协议票据 → 票据消费 → 账号与令牌复核 → 升级。
///
/// 票据经 `Sec-WebSocket-Protocol` 传递，不出现在 URL 与访问日志中；
/// 任何一步失败都返回普通 HTTP 错误，不建立连接。
pub async fn connect(
    State(state): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    if !state.config.ws.enabled {
        return Err(AppError::NotFound("接口不存在".into()));
    }

    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if !realtime::origin_allowed(
        origin,
        effective_host(&headers),
        &state.config.ws.allowed_origins,
    ) {
        return Err(AppError::Forbidden("WebSocket 来源不被允许".into()));
    }

    let protocols: Vec<&str> = ws
        .requested_protocols()
        .filter_map(|value| value.to_str().ok())
        .collect();
    if !realtime::supports_protocol(protocols.iter().copied()) {
        return Err(AppError::BadRequest(format!(
            "缺少 WebSocket 子协议 {}",
            protocol::SUBPROTOCOL
        )));
    }
    let token = realtime::ticket_from_protocols(protocols.iter().copied())
        .ok_or_else(|| AppError::Unauthorized("缺少连接票据".into()))?;

    let store =
        realtime::TicketStore::new(state.cache.as_ref(), state.config.ws.ticket_ttl_seconds);
    let ticket = store
        .consume(&token)
        .await
        .map_err(AppError::Cache)?
        .ok_or_else(|| AppError::Unauthorized("连接票据无效或已过期".into()))?;

    // 票据签发后账号可能被停用、令牌可能被登出撤销：升级前全部复核一次
    let revoked: Option<bool> = state
        .cache
        .get(&format!("auth:revoked:{}", ticket.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Err(AppError::Unauthorized("令牌已失效".into()));
    }
    let auth = state
        .repos
        .users
        .auth_state(ticket.user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("用户不存在".into()))?;
    if auth.status != 1 {
        return Err(AppError::Forbidden("账号已禁用".into()));
    }
    if auth.token_version != ticket.token_version {
        return Err(AppError::Unauthorized("令牌已失效，请重新登录".into()));
    }
    if ticket.exp <= Utc::now().timestamp() {
        return Err(AppError::Unauthorized("访问令牌已过期".into()));
    }
    if state.ws.connection_count(ticket.user_id) >= state.config.ws.max_connections_per_user {
        return Err(AppError::Forbidden("连接数超过上限".into()));
    }

    let mut upgrade = ws
        .max_message_size(state.config.ws.max_message_bytes)
        .max_frame_size(state.config.ws.max_message_bytes);
    upgrade.set_selected_protocol(HeaderValue::from_static(protocol::SUBPROTOCOL));

    let ctx = realtime::SessionContext {
        state: state.clone(),
        user_id: ticket.user_id,
        user_name: auth.user_name,
        connection_id: Uuid::new_v4().to_string(),
        jti: ticket.jti,
        token_version: ticket.token_version,
        token_exp: ticket.exp,
    };
    Ok(upgrade.on_upgrade(move |socket| realtime::run(socket, ctx)))
}

/// 在线连接概览：手动推送模块展示“在线用户 / 在线连接”。
pub async fn status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ensure_tool(&caller, state.repos.tools.as_ref(), realtime::PUSH_TOOL).await?;
    Ok(Json(ApiResponse::ok(json!({
        "onlineUsers": state.ws.online_user_count(),
        "onlineConnections": state.ws.connection_count_total(),
    }))))
}

/// 手动推送：按一级分类 / 二级子分类向全部在线或指定用户下发。
///
/// 仅超级管理员可用（工具 `ws.push` 标记为 super_only），每次推送写入操作日志。
pub async fn push(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<realtime::PushRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    ensure_tool(&caller, state.repos.tools.as_ref(), realtime::PUSH_TOOL).await?;

    let (user_id, envelope) = req.into_envelope(state.config.ws.max_message_bytes)?;
    let delivered = match user_id {
        Some(user_id) => state.ws.deliver_to_user(user_id, envelope),
        None => state.ws.broadcast(envelope),
    };
    tracing::info!(user_id = ?user_id, delivered, "手动推送实时消息");

    Ok(Json(ApiResponse::ok(json!({
        "delivered": delivered,
        "onlineUsers": state.ws.online_user_count(),
        "onlineConnections": state.ws.connection_count_total(),
    }))))
}

/// 有效 Host：反向代理部署时优先取 `x-forwarded-host`，用于同源校验。
fn effective_host(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-forwarded-host")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            headers
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
        })
}
