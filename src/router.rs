use axum::{
    Router, middleware,
    routing::{get, post},
};
use tower_http::cors::{Any, CorsLayer};

use crate::{api, auth, error::AppError, state::AppState};

/// 组装全部路由；新模块的公开接口在此注册。
pub fn build(state: AppState) -> Router {
    let protected = Router::new()
        .route("/auth/profile", get(api::auth::profile))
        .route("/auth/routes", get(api::auth::routes))
        .route("/auth/logout", post(api::auth::logout))
        .route("/system/users", get(api::user::page))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::guard));

    let public = Router::new()
        .route("/auth/login", post(api::auth::login))
        .route("/auth/refresh", post(api::auth::refresh));

    Router::new()
        .route("/api/health", get(api::health::health))
        .nest("/api/v1", public.merge(protected))
        .fallback(|| async { AppError::NotFound("接口不存在".into()) })
        .with_state(state)
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
}
