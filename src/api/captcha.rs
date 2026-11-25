use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::client_ip;
use crate::error::AppError;
use crate::service::captcha::CaptchaService;
use crate::shared::response::ApiResponse;
use crate::state::AppState;

/// 滑块校验入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyRequest {
    /// 挑战 ID
    challenge_id: String,
    /// 拖动结束位置（逻辑像素）
    x: u32,
}

/// 签发滑块挑战：返回背景图、拼图块与挑战 ID，答案不返回。
pub async fn issue(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let ip = client_ip(&addr, &headers).unwrap_or_default();
    let service = CaptchaService::with_backgrounds(
        state.cache.as_ref(),
        &state.config.captcha,
        state.captcha_backgrounds.as_ref(),
    );
    let challenge = service.issue(&ip).await?;

    Ok(Json(ApiResponse::ok(json!({
        "challengeId": challenge.challenge_id,
        "background": challenge.background,
        "puzzle": challenge.puzzle,
        "width": challenge.width,
        "height": challenge.height,
        "pieceSize": challenge.piece_size,
        "pieceY": challenge.piece_y,
        "expireAt": challenge.expire_at,
    }))))
}

/// 校验滑块位置：通过后签发一次性票据，登录时消费。
pub async fn verify(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<VerifyRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let ip = client_ip(&addr, &headers).unwrap_or_default();
    let service = CaptchaService::with_backgrounds(
        state.cache.as_ref(),
        &state.config.captcha,
        state.captcha_backgrounds.as_ref(),
    );
    let ticket = match service.verify(&ip, &req.challenge_id, req.x).await {
        Ok(ticket) => ticket,
        Err(error) => {
            tracing::debug!(?error, ip = %ip, "验证码校验未通过");
            return Err(error);
        }
    };

    Ok(Json(ApiResponse::ok(json!({
        "captchaTicket": ticket.captcha_ticket,
        "expireAt": ticket.expire_at,
    }))))
}
