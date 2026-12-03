pub mod agent;
pub mod audit;
pub mod auth;
pub mod captcha;
pub mod config;
pub mod dept;
pub mod dict;
pub mod file;
pub mod finance;
pub mod health;
pub mod knowledge;
pub mod llm;
pub mod menu;
pub mod message;
pub mod online;
pub mod openapi;
pub mod post;
pub mod prompt;
pub mod role;
pub mod storage;
pub mod tool;
pub mod user;
pub mod ws;

use std::net::SocketAddr;

use axum::http::HeaderMap;

use crate::error::AppError;
use crate::service::access::{AccessService, CallerContext};
use crate::state::AppState;

/// 客户端 IP：优先取反向代理头，否则取连接地址。
pub(crate) fn client_ip(addr: &SocketAddr, headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|ip| !ip.is_empty())
        .map(str::to_string)
        .or_else(|| Some(addr.ip().to_string()))
}

/// 解析调用者身份与范围条件，写操作统一经由此入口。
pub(crate) async fn resolve_caller(
    state: &AppState,
    user_id: i64,
) -> Result<CallerContext, AppError> {
    AccessService::new(
        state.repos.users.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.depts.as_ref(),
    )
    .resolve(user_id)
    .await
}
