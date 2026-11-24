pub mod audit;
pub mod auth;
pub mod config;
pub mod dept;
pub mod dict;
pub mod file;
pub mod health;
pub mod menu;
pub mod post;
pub mod role;
pub mod storage;
pub mod tool;
pub mod user;

use crate::error::AppError;
use crate::service::access::{AccessService, CallerContext};
use crate::state::AppState;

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
