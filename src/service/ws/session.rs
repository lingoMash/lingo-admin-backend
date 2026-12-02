//! 单连接会话循环：握手后负责就绪下发、心跳、限流、认证复核与消息分发。
//!
//! 读写分离：写任务独占 `SplitSink`，会话主循环只通过有界 `mpsc` 投递，
//! 慢消费者写满时由 Hub 丢弃新消息，不会阻塞其它连接。

use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use chrono::Utc;
use futures_util::{
    sink::SinkExt,
    stream::{SplitSink, SplitStream, StreamExt},
};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::time::{self, MissedTickBehavior};

use super::chat::ChatSession;
use super::protocol::{
    self, ChatMessagePayload, ConversationDeletePayload, ConversationOpenPayload, Envelope,
    PingPayload, PongPayload, ReadyPayload, chat, system,
};
use super::security::RateLimiter;
use crate::error::AppError;
use crate::state::AppState;
use crate::utils::{id_json, time as utils_time};

/// 连续协议错误容忍次数：达到后断开，避免异常客户端长期占用连接。
const MAX_PROTOCOL_ERRORS: u32 = 5;

/// 关闭码（RFC 6455 私有区间）：认证失效。
pub(crate) const CLOSE_AUTH_EXPIRED: u16 = 4401;
/// 关闭码：被管理员强制下线。
pub(crate) const CLOSE_KICKED: u16 = 4403;
/// 关闭码：单用户连接数超限。
pub(crate) const CLOSE_TOO_MANY: u16 = 4409;

const CLOSE_PROTOCOL_ERROR: u16 = 4400;
const CLOSE_IDLE: u16 = 4408;
const CLOSE_RATE_LIMITED: u16 = 4429;

/// 出站帧：信封或带原因的关闭指令。
pub(crate) enum Outbound {
    Envelope(Envelope),
    Close { code: u16, reason: &'static str },
}

/// 会话上下文：身份在握手阶段已复核，会话内只按不可变快照工作。
pub struct SessionContext {
    /// 应用状态共享句柄
    pub state: AppState,
    /// 已认证的用户 id
    pub user_id: i64,
    /// 用户名称，仅用于日志
    pub user_name: String,
    /// 本次连接的唯一标识
    pub connection_id: String,
    /// 访问令牌 jti，用于撤销复核
    pub jti: String,
    /// 签发令牌时的账号版本
    pub token_version: i64,
    /// 访问令牌过期时间（秒）：连接不得存活超过签发它的令牌
    pub token_exp: i64,
    /// 客户端 IP（握手时记录，供在线列表展示）
    pub ip: Option<String>,
    /// 客户端 User-Agent（握手时记录，供在线列表展示）
    pub user_agent: Option<String>,
    /// 连接建立时间（毫秒时间戳）
    pub connected_at: i64,
}

/// 连接生命周期入口。
pub async fn run(socket: WebSocket, ctx: SessionContext) {
    let (mut sink, mut stream) = socket.split();
    let (tx, rx) = mpsc::channel(ctx.state.config.ws.send_buffer.max(1));

    if !ctx.state.ws.register(
        super::hub::ConnectionMeta {
            user_id: ctx.user_id,
            connection_id: ctx.connection_id.clone(),
            connected_at: ctx.connected_at,
            ip: ctx.ip.clone(),
            user_agent: ctx.user_agent.clone(),
        },
        tx.clone(),
    ) {
        let error = Envelope::system_error("too_many_connections", "连接数超过上限");
        let _ = send_text(&mut sink, &error).await;
        let _ = sink
            .send(Message::Close(Some(CloseFrame {
                code: CLOSE_TOO_MANY,
                reason: "too many connections".into(),
            })))
            .await;
        let _ = sink.close().await;
        return;
    }

    let heartbeat = Duration::from_secs(ctx.state.config.ws.heartbeat_interval_seconds.max(1));
    let writer = tokio::spawn(write_loop(sink, rx, heartbeat));

    let ready = Envelope::system(
        system::READY,
        json!(ReadyPayload {
            user_id: id_json::id_text(ctx.user_id),
            connection_id: ctx.connection_id.clone(),
            protocol_version: protocol::PROTOCOL_VERSION.to_string(),
            heartbeat_interval_seconds: ctx.state.config.ws.heartbeat_interval_seconds,
            server_time: utils_time::unix_millis(Utc::now()),
        }),
    );
    let _ = tx.send(Outbound::Envelope(ready)).await;

    let (code, reason) = {
        let mut chat_session = ChatSession::new(ctx.state.clone(), ctx.user_id, tx.clone());
        let result = read_loop(&mut stream, &ctx, &tx, &mut chat_session).await;
        chat_session.shutdown();
        result
    };
    let _ = time::timeout(
        Duration::from_secs(1),
        tx.send(Outbound::Close { code, reason }),
    )
    .await;
    drop(tx);
    ctx.state.ws.unregister(ctx.user_id, &ctx.connection_id);
    let _ = time::timeout(Duration::from_secs(2), writer).await;

    tracing::debug!(
        user_id = ctx.user_id,
        user_name = %ctx.user_name,
        connection_id = %ctx.connection_id,
        code,
        reason,
        "WebSocket 连接关闭"
    );
}

/// 读循环：心跳复核、空闲超时、速率限制与消息分发。
async fn read_loop(
    stream: &mut SplitStream<WebSocket>,
    ctx: &SessionContext,
    tx: &mpsc::Sender<Outbound>,
    chat_session: &mut ChatSession,
) -> (u16, &'static str) {
    let config = &ctx.state.config.ws;
    let idle = Duration::from_secs(config.idle_timeout_seconds.max(1));
    let mut limiter = RateLimiter::new(config.max_messages_per_second);
    let mut protocol_errors = 0u32;

    let mut auth_tick = time::interval(Duration::from_secs(config.auth_recheck_seconds.max(1)));
    auth_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    auth_tick.tick().await;

    loop {
        tokio::select! {
            _ = time::sleep(idle) => {
                return (CLOSE_IDLE, "idle timeout");
            }
            _ = auth_tick.tick() => {
                match auth_still_valid(ctx).await {
                    Ok(true) => {}
                    Ok(false) => {
                        let _ = tx.send(Outbound::Envelope(
                            Envelope::system_error("auth_expired", "登录状态已失效，请重新登录"),
                        )).await;
                        return (CLOSE_AUTH_EXPIRED, "auth expired");
                    }
                    Err(error) => {
                        tracing::warn!(error = ?error, user_id = ctx.user_id, "WebSocket 认证复核失败");
                    }
                }
            }
            frame = stream.next() => {
                let Some(frame) = frame else {
                    return (1000, "client closed");
                };
                let message = match frame {
                    Ok(message) => message,
                    Err(error) => {
                        tracing::debug!(error = %error, user_id = ctx.user_id, "WebSocket 读取失败");
                        return (1000, "read error");
                    }
                };
                if let Some(close) = handle_frame(
                    message,
                    tx,
                    chat_session,
                    &mut limiter,
                    &mut protocol_errors,
                )
                .await
                {
                    return close;
                }
            }
        }
    }
}

/// 处理单个入站帧；返回关闭码表示应结束当前连接。
async fn handle_frame(
    message: Message,
    tx: &mpsc::Sender<Outbound>,
    chat_session: &mut ChatSession,
    limiter: &mut RateLimiter,
    protocol_errors: &mut u32,
) -> Option<(u16, &'static str)> {
    match message {
        Message::Text(text) => {
            if !limiter.allow() {
                let _ = tx
                    .send(Outbound::Envelope(Envelope::system_error(
                        "rate_limited",
                        "消息发送过于频繁",
                    )))
                    .await;
                return Some((CLOSE_RATE_LIMITED, "rate limited"));
            }
            match dispatch(text.as_str(), tx, chat_session).await {
                Ok(()) => {
                    *protocol_errors = 0;
                    None
                }
                Err(error) => {
                    *protocol_errors += 1;
                    let _ = tx
                        .send(Outbound::Envelope(Envelope::system_error(
                            error.code,
                            error.message,
                        )))
                        .await;
                    if *protocol_errors >= MAX_PROTOCOL_ERRORS {
                        Some((CLOSE_PROTOCOL_ERROR, "too many protocol errors"))
                    } else {
                        None
                    }
                }
            }
        }
        Message::Binary(_) => {
            // 协议只承载 JSON 文本；二进制一律拒绝并计入错误次数
            *protocol_errors += 1;
            let _ = tx
                .send(Outbound::Envelope(Envelope::system_error(
                    "unsupported_message",
                    "仅支持 JSON 文本消息",
                )))
                .await;
            if *protocol_errors >= MAX_PROTOCOL_ERRORS {
                Some((CLOSE_PROTOCOL_ERROR, "too many protocol errors"))
            } else {
                None
            }
        }
        Message::Close(_) => Some((1000, "client closed")),
        // Ping 由 axum 自动回 Pong；任何帧都视为存活信号
        Message::Ping(_) | Message::Pong(_) => None,
    }
}

/// 认证复核：令牌过期、账号停用、令牌撤销或令牌版本提升都立即断开。
pub(crate) async fn auth_still_valid(ctx: &SessionContext) -> Result<bool, AppError> {
    if ctx.token_exp <= Utc::now().timestamp() {
        return Ok(false);
    }
    let revoked: Option<bool> = ctx
        .state
        .cache
        .get(&format!("auth:revoked:{}", ctx.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Ok(false);
    }
    match ctx.state.repos.users.auth_state(ctx.user_id).await? {
        Some(auth) => Ok(auth.status == 1 && auth.token_version == ctx.token_version),
        None => Ok(false),
    }
}

/// 协议级错误：回传 `system.error`，由读循环累计次数。
struct ProtocolError {
    code: &'static str,
    message: &'static str,
}

/// 按一级分类分发；新增业务类型时在此追加分支。
async fn dispatch(
    text: &str,
    tx: &mpsc::Sender<Outbound>,
    chat_session: &mut ChatSession,
) -> Result<(), ProtocolError> {
    let envelope = protocol::parse_client(text).map_err(|code| ProtocolError {
        code,
        message: "消息格式不合法",
    })?;
    match envelope.kind.as_str() {
        protocol::TYPE_SYSTEM => handle_system(envelope, tx).await,
        protocol::TYPE_CHAT => handle_chat(envelope, chat_session, tx).await,
        _ => Err(ProtocolError {
            code: "unsupported_type",
            message: "不支持的消息分类",
        }),
    }
}

/// 系统消息：当前只接受客户端心跳，其余子分类均为服务端下发。
async fn handle_system(
    envelope: Envelope,
    tx: &mpsc::Sender<Outbound>,
) -> Result<(), ProtocolError> {
    let Envelope {
        id, subtype, data, ..
    } = envelope;
    match subtype.as_str() {
        system::PING => {
            let payload: PingPayload = serde_json::from_value(data).map_err(|_| ProtocolError {
                code: "invalid_message",
                message: "心跳消息格式不合法",
            })?;
            let pong = Envelope::system(
                system::PONG,
                json!(PongPayload {
                    client_time: payload.client_time,
                    server_time: utils_time::unix_millis(Utc::now()),
                }),
            )
            .with_request_id(id);
            let _ = tx.send(Outbound::Envelope(pong)).await;
            Ok(())
        }
        _ => Err(ProtocolError {
            code: "unsupported_subtype",
            message: "该子分类仅由服务端下发",
        }),
    }
}

/// 聊天消息：会话管理与会话内回复，增量经本连接回填。
///
/// 处理本身不等待模型：`ChatSession::send` 只做校验、落库与入队，增量由后台任务推送，
/// 读循环继续处理心跳、会话切换与 `chat.cancel`。
async fn handle_chat(
    envelope: Envelope,
    chat_session: &mut ChatSession,
    tx: &mpsc::Sender<Outbound>,
) -> Result<(), ProtocolError> {
    let Envelope {
        id,
        subtype,
        data,
        request_id,
        ..
    } = envelope;
    match subtype.as_str() {
        chat::MESSAGE => {
            let payload: ChatMessagePayload =
                serde_json::from_value(data).map_err(|_| ProtocolError {
                    code: "invalid_message",
                    message: "聊天消息格式不合法",
                })?;
            if payload.content.trim().is_empty() && payload.attachments.is_empty() {
                let error =
                    Envelope::chat_error("empty_message", "消息内容不能为空").with_request_id(id);
                let _ = tx.send(Outbound::Envelope(error)).await;
                return Ok(());
            }
            tracing::debug!(
                content_len = payload.content.chars().count(),
                attachment_count = payload.attachments.len(),
                "收到聊天消息，转交模型"
            );
            chat_session
                .send(
                    id,
                    payload.conversation_id,
                    payload.content,
                    payload.attachments,
                    payload.agent_id,
                    payload.locale,
                )
                .await;
            Ok(())
        }
        chat::CANCEL => {
            chat_session.cancel(request_id).await;
            Ok(())
        }
        chat::CONVERSATION_LIST => {
            chat_session.list(id).await;
            Ok(())
        }
        chat::CONVERSATION_OPEN => {
            let payload: ConversationOpenPayload =
                serde_json::from_value(data).map_err(|_| ProtocolError {
                    code: "invalid_message",
                    message: "会话标识格式不合法",
                })?;
            chat_session.open(id, payload.conversation_id).await;
            Ok(())
        }
        chat::CONVERSATION_DELETE => {
            let payload: ConversationDeletePayload =
                serde_json::from_value(data).map_err(|_| ProtocolError {
                    code: "invalid_message",
                    message: "会话标识格式不合法",
                })?;
            chat_session.delete(id, payload.conversation_id).await;
            Ok(())
        }
        _ => Err(ProtocolError {
            code: "unsupported_subtype",
            message: "该子分类仅由服务端下发",
        }),
    }
}

/// 写循环：出站信封、服务端 Ping 与关闭帧。
async fn write_loop(
    mut sink: SplitSink<WebSocket, Message>,
    mut rx: mpsc::Receiver<Outbound>,
    heartbeat: Duration,
) {
    let mut ticker = time::interval(heartbeat);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticker.tick().await;

    loop {
        tokio::select! {
            outbound = rx.recv() => match outbound {
                Some(Outbound::Envelope(envelope)) => {
                    if !send_text(&mut sink, &envelope).await {
                        break;
                    }
                }
                Some(Outbound::Close { code, reason }) => {
                    let _ = sink.send(Message::Close(Some(CloseFrame {
                        code,
                        reason: reason.into(),
                    }))).await;
                    break;
                }
                None => break,
            },
            _ = ticker.tick() => {
                if sink.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
        }
    }
    let _ = sink.close().await;
}

/// 序列化并发送单条信封；序列化或发送失败返回 `false`（终止连接）。
async fn send_text(sink: &mut SplitSink<WebSocket, Message>, envelope: &Envelope) -> bool {
    match envelope.to_text() {
        Ok(text) => sink.send(Message::Text(text.into())).await.is_ok(),
        Err(error) => {
            tracing::error!(error = %error, "WebSocket 消息序列化失败");
            false
        }
    }
}
