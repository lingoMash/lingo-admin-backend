//! 实时通信入口：一次性票据签发与 WebSocket 握手。

use std::net::SocketAddr;

use axum::{
    Extension, Json,
    extract::{ConnectInfo, State, ws::WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, header},
    response::Response,
};
use chrono::Utc;
use serde::Serialize;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::ws as realtime;
use crate::service::ws::protocol;
use crate::state::AppState;
use crate::utils::{response::ApiResponse, time};

/// 票据有效期由服务端下发，客户端只按 `expiresAt` 判断是否过期。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketResponse {
    /// 一次性连接票据，握手时经子协议回传
    pub ticket: String,
    /// 票据过期时间（毫秒时间戳）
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
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    if !state.config.ws.enabled {
        return Err(AppError::not_found("common.not_found", "接口不存在"));
    }

    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if !realtime::origin_allowed(
        origin,
        effective_host(&headers),
        &state.config.ws.allowed_origins,
    ) {
        return Err(AppError::forbidden(
            "auth.ws_origin_forbidden",
            "WebSocket 来源不被允许",
        ));
    }

    let protocols: Vec<&str> = ws
        .requested_protocols()
        .filter_map(|value| value.to_str().ok())
        .collect();
    if !realtime::supports_protocol(protocols.iter().copied()) {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("缺少 WebSocket 子协议 {}", protocol::SUBPROTOCOL),
        ));
    }
    let token = realtime::ticket_from_protocols(protocols.iter().copied())
        .ok_or_else(|| AppError::unauthorized("auth.ws_ticket_missing", "缺少连接票据"))?;

    let store =
        realtime::TicketStore::new(state.cache.as_ref(), state.config.ws.ticket_ttl_seconds);
    let ticket = store
        .consume(&token)
        .await
        .map_err(AppError::Cache)?
        .ok_or_else(|| AppError::unauthorized("auth.ws_ticket_invalid", "连接票据无效或已过期"))?;

    // 票据签发后账号可能被停用、令牌可能被登出撤销：升级前全部复核一次
    let revoked: Option<bool> = state
        .cache
        .get(&format!("auth:revoked:{}", ticket.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Err(AppError::unauthorized("auth.token_invalid", "令牌已失效"));
    }
    let auth = state
        .repos
        .users
        .auth_state(ticket.user_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("user.not_found", "用户不存在"))?;
    if auth.status != 1 {
        return Err(AppError::forbidden("auth.account_disabled", "账号已禁用"));
    }
    if auth.token_version != ticket.token_version {
        return Err(AppError::unauthorized(
            "auth.token_invalid",
            "令牌已失效，请重新登录",
        ));
    }
    if ticket.exp <= Utc::now().timestamp() {
        return Err(AppError::unauthorized(
            "auth.token_expired",
            "访问令牌已过期",
        ));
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
        ip: super::client_ip(&addr, &headers),
        user_agent: user_agent(&headers),
        connected_at: time::unix_millis(Utc::now()),
    };
    Ok(upgrade.on_upgrade(move |socket| realtime::run(socket, ctx)))
}

/// 客户端 User-Agent：截断到 512 字符，避免异常长头部占用内存与列表空间。
fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(512).collect())
        .filter(|value: &String| !value.is_empty())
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
