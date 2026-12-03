use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderName, HeaderValue},
    middleware,
    routing::{any, delete, get, post, put},
};
use tower_http::cors::{Any, CorsLayer};

use crate::{api, auth, error::AppError, logging, service, state::AppState};

/// 按配置构造跨域层：留空只允许同源，`*` 显式放开全部，其余按来源白名单。
fn cors_layer(config: &crate::config::CorsConfig) -> CorsLayer {
    let base = CorsLayer::new()
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers(vec![
            HeaderName::from_static(crate::crypto::HEADER_ENCRYPTED),
            HeaderName::from_static(crate::crypto::HEADER_IV),
            HeaderName::from_static(logging::HEADER_REQUEST_ID),
        ]);
    if config.allow_any() {
        return base.allow_origin(Any);
    }
    let origins: Vec<HeaderValue> = config
        .origins()
        .filter_map(|origin| origin.parse().ok())
        .collect();
    if origins.is_empty() {
        base
    } else {
        base.allow_origin(origins)
    }
}

/// 组装全部路由；新模块的公开接口在此注册。
pub fn build(state: AppState) -> Router {
    // 上传接口按配置允许的最大上限放开请求体；实际大小由服务层读取全局设置精确校验
    let upload_limit = (crate::config::MAX_UPLOAD_MB as usize)
        .saturating_mul(1024 * 1024)
        .saturating_add(1024 * 1024);
    let cors = cors_layer(&state.config.cors);

    let mut protected = Router::new()
        .route("/auth/profile", get(api::auth::profile))
        .route("/auth/routes", get(api::auth::routes))
        .route("/auth/logout", post(api::auth::logout))
        .route("/auth/password", put(api::auth::change_password))
        .route(
            "/auth/avatar",
            post(api::auth::upload_avatar).layer(DefaultBodyLimit::max(upload_limit)),
        )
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
        // 提示词管理
        .route(
            "/system/prompts",
            get(api::prompt::list).post(api::prompt::create),
        )
        .route("/system/prompts/variables", get(api::prompt::variables))
        .route("/system/prompts/preview", post(api::prompt::preview))
        .route("/system/prompts/generate", post(api::prompt::generate))
        .route(
            "/system/prompts/{id}",
            get(api::prompt::get)
                .put(api::prompt::update)
                .delete(api::prompt::delete),
        )
        .route(
            "/system/prompts/{id}/default",
            put(api::prompt::set_default),
        )
        .route("/system/prompts/{id}/status", put(api::prompt::set_status))
        .route("/system/prompts/{id}/versions", get(api::prompt::versions))
        .route("/system/prompts/{id}/rollback", post(api::prompt::rollback))
        .route(
            "/system/prompts/{id}/release",
            axum::routing::put(api::prompt::set_release).delete(api::prompt::stop_release),
        )
        .route(
            "/system/prompts/{id}/release/promote",
            post(api::prompt::promote_release),
        )
        .route(
            "/system/prompts/{id}/release/rollback",
            post(api::prompt::rollback_release),
        )
        .route("/system/prompts/{id}/eval", post(api::prompt::eval))
        .route("/system/prompts/{id}/evals", get(api::prompt::evals))
        // 知识库（空间 / 目录 / 文档 / 四档空间授权）
        .route(
            "/kb/spaces",
            get(api::knowledge::list_spaces).post(api::knowledge::create_space),
        )
        .route(
            "/kb/spaces/{id}",
            get(api::knowledge::get_space)
                .put(api::knowledge::update_space)
                .delete(api::knowledge::delete_space),
        )
        .route(
            "/kb/spaces/{id}/status",
            put(api::knowledge::set_space_status),
        )
        .route(
            "/kb/spaces/{id}/folders",
            get(api::knowledge::folder_tree).post(api::knowledge::create_folder),
        )
        .route(
            "/kb/spaces/{id}/folders/{folder_id}",
            put(api::knowledge::update_folder).delete(api::knowledge::delete_folder),
        )
        .route(
            "/kb/spaces/{id}/folders/{folder_id}/summary",
            put(api::knowledge::update_folder_summary),
        )
        .route(
            "/kb/spaces/{id}/folders/{folder_id}/summary/rebuild",
            post(api::knowledge::rebuild_folder_summary),
        )
        .route("/kb/ingest", post(api::knowledge::ingest))
        .route("/kb/search", post(api::knowledge::search))
        .route("/kb/metrics", get(api::knowledge::metrics))
        .route(
            "/kb/spaces/{id}/documents/{doc_id}/reindex",
            post(api::knowledge::reindex_document),
        )
        .route(
            "/kb/spaces/{id}/documents",
            get(api::knowledge::page_documents).post(api::knowledge::create_document),
        )
        .route(
            "/kb/spaces/{id}/documents/{doc_id}",
            get(api::knowledge::get_document)
                .put(api::knowledge::update_document)
                .delete(api::knowledge::delete_document),
        )
        .route(
            "/kb/spaces/{id}/grants",
            get(api::knowledge::list_grants).put(api::knowledge::replace_grants),
        )
        // 文件管理（上传 / 列表 / 删除）与存储连接配置
        .route(
            "/system/files",
            get(api::file::page)
                .post(api::file::upload)
                .layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/system/files/{id}",
            axum::routing::delete(api::file::delete),
        )
        .route(
            "/system/storages",
            get(api::storage::list).post(api::storage::create),
        )
        .route(
            "/system/storages/settings",
            get(api::storage::settings).put(api::storage::save_settings),
        )
        .route(
            "/system/storages/{id}",
            put(api::storage::update).delete(api::storage::delete),
        )
        .route(
            "/system/storages/{id}/default",
            put(api::storage::set_default),
        )
        .route("/system/storages/{id}/test", post(api::storage::test))
        // 配置参数（全局参数，按 key 读取走缓存）
        .route(
            "/system/configs",
            get(api::config::page).post(api::config::create),
        )
        .route(
            "/system/configs/{key}",
            get(api::config::get_by_key)
                .put(api::config::update)
                .delete(api::config::delete),
        )
        // 财务模块（只读报表：读取叠加调用者数据范围）
        .route("/system/finance/accounts", get(api::finance::accounts))
        .route("/system/finance/vouchers", get(api::finance::vouchers))
        .route("/system/finance/vouchers/{id}", get(api::finance::voucher))
        .route("/system/finance/budgets", get(api::finance::budgets))
        .route(
            "/system/finance/reports/dept-summary",
            get(api::finance::dept_summary),
        )
        // 工具管理（清单 / 详情 / 启停 / 删除 / 在线测试）
        .route("/system/tools", get(api::tool::list))
        .route("/system/tools/options", get(api::tool::options))
        .route(
            "/system/tools/{id}",
            get(api::tool::detail).delete(api::tool::delete),
        )
        .route("/system/tools/{id}/status", put(api::tool::update_status))
        .route("/system/tools/{id}/test", post(api::tool::test))
        // 统一工具调用网关
        .route("/tools/{name}", post(api::tool::invoke))
        // LLM 模型调用（状态 / 在线测试，仅超级管理员）
        .route("/system/llm/status", get(api::llm::status))
        .route("/system/llm/test", post(api::llm::test))
        // Agent 版本管理
        .route(
            "/llm/agents",
            get(api::agent::list).post(api::agent::create),
        )
        .route("/llm/agents/{id}", get(api::agent::get))
        .route(
            "/llm/agents/{id}/versions",
            get(api::agent::versions).post(api::agent::create_version),
        )
        .route(
            "/llm/agents/{id}/versions/{vid}/publish",
            post(api::agent::publish),
        )
        .route("/llm/agents/{id}/rollback", post(api::agent::rollback))
        .route("/llm/agents/{id}/disable", post(api::agent::disable))
        // 聊天附件签名链接刷新（按调用者范围签发）
        .route("/llm/attachments/links", post(api::llm::attachment_links))
        // LLM 只读查询：我的会话 / 消息
        .route("/llm/conversations", get(api::llm::conversations))
        .route(
            "/llm/conversations/{id}/messages",
            get(api::llm::conversation_messages),
        )
        // 长期记忆：本人可见列表与删除（删除级联失效派生记忆）
        .route("/llm/memories", get(api::llm::memories))
        .route("/llm/memories/{id}", delete(api::llm::delete_memory))
        // LLM 只读查询：运行与用量（按角色数据范围过滤）
        .route("/llm/runs", get(api::llm::runs))
        .route("/llm/runs/{id}", get(api::llm::run_detail))
        .route("/llm/usage", get(api::llm::usage))
        // 消息推送（独立功能：可选用户、在线概览、系统通知下发）
        .route("/system/messages/targets", get(api::message::targets))
        .route("/system/messages/status", get(api::message::status))
        .route("/system/messages/push", post(api::message::push))
        // 我的消息中心（接收人固定为当前登录用户）
        .route("/system/messages", get(api::message::mine))
        .route("/system/messages/unread", get(api::message::unread))
        .route("/system/messages/read-all", put(api::message::read_all))
        .route("/system/messages/{id}/read", put(api::message::read))
        // 在线用户监控（实时连接列表 / 强制下线）
        .route("/system/online/users", get(api::online::list))
        .route("/system/online/users/{id}", delete(api::online::kick))
        // 日志查询（结果叠加调用者范围条件）
        .route("/logs/login", get(api::audit::login_logs))
        .route("/logs/oper", get(api::audit::oper_logs));

    // 实时通信：票据必须登录后签发
    if state.config.ws.enabled {
        protected = protected.route("/auth/ws-ticket", get(api::ws::ticket));
    }

    let protected = protected
        // 先挂审计，再挂认证：外层认证先执行，内层审计才能拿到 CurrentUser
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            service::audit::record_oper,
        ))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::guard));

    let mut public = Router::new()
        .route("/auth/login", post(api::auth::login))
        .route("/auth/refresh", post(api::auth::refresh))
        // 本地存储预签名下载：凭签名与有效期访问，不经过登录守卫
        .route("/files/{id}/content", get(api::file::content));

    // 关闭验证码时保持改造前的路由集合，避免暴露未启用的能力
    if !state.config.captcha.trigger.is_off() {
        public = public
            .route("/auth/captcha", get(api::captcha::issue))
            .route("/auth/captcha/verify", post(api::captcha::verify));
    }

    // WebSocket 握手：身份由一次性票据承载，不经过 accessToken 守卫
    if state.config.ws.enabled {
        public = public.route("/ws", any(api::ws::connect));
    }

    Router::new()
        .route("/api/health", get(api::health::health))
        .route("/api-docs/openapi.json", get(api::openapi::spec))
        .nest("/api/v1", public.merge(protected))
        .fallback(|| async { AppError::not_found("common.not_found", "接口不存在") })
        .with_state(state.clone())
        // 出口翻译：在业务之外统一补齐展示字段，业务处理器不感知
        .layer(middleware::from_fn_with_state(
            state.clone(),
            service::translate::translate_response,
        ))
        // 请求 / 响应日志：位于加解密之内，debug 模式下输出明文
        .layer(middleware::from_fn_with_state(
            state.clone(),
            logging::http_access,
        ))
        // 加解密：先解密请求再进入日志与业务，响应在离开日志后统一加密
        .layer(middleware::from_fn_with_state(
            state.clone(),
            crate::crypto::guard,
        ))
        // 请求标识：在加解密之外生成 / 透传，加密失败响应也能带上请求 id
        .layer(middleware::from_fn(logging::request_id))
        // 跨域最外层：加密响应与加解密阶段的错误都能带上跨域头
        .layer(cors)
}
