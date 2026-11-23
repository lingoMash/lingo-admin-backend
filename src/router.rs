use axum::{
    Router, middleware,
    routing::{get, post, put},
};
use tower_http::cors::{Any, CorsLayer};

use crate::{api, auth, error::AppError, service, state::AppState};

/// 组装全部路由；新模块的公开接口在此注册。
pub fn build(state: AppState) -> Router {
    let protected = Router::new()
        .route("/auth/profile", get(api::auth::profile))
        .route("/auth/routes", get(api::auth::routes))
        .route("/auth/logout", post(api::auth::logout))
        // 用户管理
        .route(
            "/system/users",
            get(api::user::page).post(api::user::create),
        )
        .route(
            "/system/users/{id}",
            put(api::user::update).delete(api::user::delete),
        )
        .route("/system/users/{id}/status", put(api::user::update_status))
        .route(
            "/system/users/{id}/password/reset",
            put(api::user::reset_password),
        )
        // 岗位管理（公共配置，不参与数据范围）
        .route(
            "/system/posts",
            get(api::post::list).post(api::post::create),
        )
        .route(
            "/system/posts/{id}",
            put(api::post::update).delete(api::post::delete),
        )
        // 部门管理
        .route(
            "/system/depts",
            get(api::dept::list).post(api::dept::create),
        )
        .route(
            "/system/depts/{id}",
            axum::routing::put(api::dept::update).delete(api::dept::delete),
        )
        // 角色管理
        .route(
            "/system/roles",
            get(api::role::list).post(api::role::create),
        )
        .route(
            "/system/roles/config-options",
            get(api::role::config_options),
        )
        .route(
            "/system/roles/{id}",
            put(api::role::update).delete(api::role::delete),
        )
        .route(
            "/system/roles/{id}/grants",
            get(api::role::grants).put(api::role::replace_grants),
        )
        .route(
            "/system/roles/{id}/data-scope",
            put(api::role::save_data_scope),
        )
        // 字典管理
        .route(
            "/system/dict-types",
            get(api::dict::list_types).post(api::dict::create_type),
        )
        .route(
            "/system/dict-types/{id}",
            axum::routing::put(api::dict::update_type).delete(api::dict::delete_type),
        )
        .route("/system/dicts", get(api::dict::list_by_code))
        .route("/system/dicts/bundle", get(api::dict::bundle))
        .route(
            "/system/dict-items",
            get(api::dict::list_items).post(api::dict::create_item),
        )
        .route(
            "/system/dict-items/{id}",
            axum::routing::put(api::dict::update_item).delete(api::dict::delete_item),
        )
        // 菜单设置
        .route(
            "/system/menus",
            get(api::menu::list).post(api::menu::create),
        )
        .route(
            "/system/menus/{id}",
            axum::routing::put(api::menu::update).delete(api::menu::delete),
        )
        // 工具管理（清单 / 详情 / 启停 / 删除 / 在线测试）
        .route("/system/tools", get(api::tool::list))
        .route(
            "/system/tools/{id}",
            get(api::tool::detail).delete(api::tool::delete),
        )
        .route("/system/tools/{id}/status", put(api::tool::update_status))
        .route("/system/tools/{id}/test", post(api::tool::test))
        // 统一工具调用网关
        .route("/tools/{name}", post(api::tool::invoke))
        // 日志查询（结果叠加调用者范围条件）
        .route("/logs/login", get(api::audit::login_logs))
        .route("/logs/oper", get(api::audit::oper_logs))
        // 先挂审计，再挂认证：外层认证先执行，内层审计才能拿到 CurrentUser
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            service::audit::record_oper,
        ))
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
