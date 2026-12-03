//! 接口冒烟测试基建。
//!
//! 以真实 HTTP 服务的方式启动 `router::build` 产物，覆盖「登录 → 受保护接口」的最小链路，
//! 便于后续新增业务模块时复制用例。数据库不可达或配置缺失时用例自行跳过。

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::cache::{Cache, MemoryCache};
use crate::config::AppConfig;
use crate::domain::{DeptRepository, PostRepository, UserCreateInput, UserRepository};
use crate::infra::db::{PgStore, SystemChannel};
use crate::service::audit::AuditService;
use crate::service::file::StoragePolicy;
use crate::state::{AppState, Repositories};

/// 测试服务句柄：持有客户端与后台服务任务，析构时中止服务。
struct TestApp {
    base_url: String,
    client: reqwest::Client,
    handle: tokio::task::JoinHandle<()>,
    /// 测试库连接：用例直接造数据，避免依赖推送等前置链路
    pool: sqlx::PgPool,
}

impl TestApp {
    /// 拼接 `/api/v1` 下的接口地址。
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

/// 启动测试服务；测试库不可达或配置缺失时返回 None。
async fn spawn() -> Option<TestApp> {
    let pool = crate::infra::db::test_db::connect().await?;

    let config = match AppConfig::load(Some(Path::new("config/app.toml"))) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("跳过接口冒烟测试：配置加载失败（{error}）");
            return None;
        }
    };

    let ids = crate::infra::db::test_db::snowflake();
    let store = Arc::new(PgStore::new(pool.clone(), ids.clone()));
    let repos = Arc::new(Repositories {
        users: store.clone(),
        roles: store.clone(),
        menus: store.clone(),
        tools: store.clone(),
        dicts: store.clone(),
        depts: store.clone(),
        posts: store.clone(),
        logs: store.clone(),
        files: store.clone(),
        file_refs: store.clone(),
        messages: store.clone(),
        storages: store.clone(),
        configs: store.clone(),
        finance: store.clone(),
        conversations: store.clone(),
        runs: store.clone(),
        memories: store.clone(),
        prompts: store.clone(),
        knowledge: store.clone(),
        agents: store.clone(),
        llm_models: store.clone(),
        health: store.clone(),
    });

    // 测试库被多个用例共享：这里保证独立的冒烟账号存在且可用，
    // 不依赖引导分支，也不占用超级管理员（避免与超管保护用例互相干扰）。
    {
        static SETUP_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _guard = SETUP_LOCK.lock().await;
        ensure_smoke_user(
            &pool,
            ids.as_ref(),
            repos.users.as_ref(),
            repos.depts.as_ref(),
            repos.posts.as_ref(),
        )
        .await;
    }

    let cache: Arc<Cache> = Arc::new(Cache::Memory(MemoryCache::new()));
    let system = SystemChannel::new(pool.clone(), ids.clone());
    let state = AppState::new(
        config.clone(),
        cache,
        Arc::new(crate::bus::Bus::Disabled(crate::bus::NoopBus)),
        repos,
        Arc::new(AuditService::new(system)),
        Arc::new(StoragePolicy::from_config(&config)),
        Arc::new(crate::service::captcha::CaptchaBackgrounds::load(
            &config.captcha,
        )),
        Arc::new(crate::service::ws::Hub::new(
            config.ws.max_connections_per_user,
        )),
        None,
        None,
        None,
        None,
    );

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("绑定测试端口失败");
    let addr = listener.local_addr().expect("读取测试端口失败");
    let app = crate::router::build(state);
    let handle = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("测试服务异常退出");
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("构造测试 HTTP 客户端失败");

    Some(TestApp {
        base_url: format!("http://{addr}/api/v1"),
        client,
        handle,
        pool,
    })
}

/// 冒烟账号：登录名 / 密码 / 角色编码固定，便于用例断言。
const SMOKE_USER: &str = "smoke_user";
const SMOKE_PASSWORD: &str = "smoke123456";
const SMOKE_ROLE: &str = "smoke_role";

/// 保证冒烟账号存在、启用且具备查询用户所需的最小授权。
///
/// 使用独立的非超管账号：既不受「唯一超管保护」用例停用其他超管的影响，
/// 也不会反过来干扰该用例对超管数量的断言。
async fn ensure_smoke_user(
    pool: &sqlx::PgPool,
    ids: &crate::utils::id::Snowflake,
    users: &dyn UserRepository,
    depts: &dyn DeptRepository,
    posts: &dyn PostRepository,
) {
    sqlx::query(
        "INSERT INTO sys_role (id, code, name, data_scope, status)
         VALUES ($1, $2, '冒烟测试角色', 'self', 1)
         ON CONFLICT (code) DO NOTHING",
    )
    .bind(ids.next_id().expect("生成冒烟角色 id"))
    .bind(SMOKE_ROLE)
    .execute(pool)
    .await
    .expect("初始化冒烟角色失败");
    let role_id: i64 = sqlx::query_scalar("SELECT id FROM sys_role WHERE code = $1")
        .bind(SMOKE_ROLE)
        .fetch_one(pool)
        .await
        .expect("查询冒烟角色失败");

    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM sys_user WHERE user_name = $1")
        .bind(SMOKE_USER)
        .fetch_optional(pool)
        .await
        .expect("查询冒烟账号失败");
    let user_id = match existing {
        Some(id) => {
            sqlx::query("UPDATE sys_user SET status = 1, deleted_at = NULL WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await
                .expect("恢复冒烟账号可用状态失败");
            id
        }
        None => {
            let dept_id = depts
                .root_id()
                .await
                .expect("查询根部门失败")
                .expect("初始化脚本缺少根部门");
            let post_id = posts
                .list_all()
                .await
                .expect("查询岗位失败")
                .first()
                .map(|post| post.id)
                .expect("初始化脚本缺少岗位");
            let password_hash =
                crate::auth::hash_password(SMOKE_PASSWORD).expect("生成冒烟账号密码哈希失败");
            users
                .create(&UserCreateInput {
                    user_name: SMOKE_USER.to_string(),
                    password_hash,
                    nickname: Some("冒烟测试账号".to_string()),
                    gender: None,
                    email: None,
                    tel: None,
                    remark: None,
                    dept_id,
                    post_id,
                    role_ids: Vec::new(),
                    status: 1,
                    must_change_password: false,
                    create_by: None,
                })
                .await
                .expect("创建冒烟账号失败")
                .id
        }
    };

    sqlx::query(
        "INSERT INTO sys_user_role (user_id, role_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(role_id)
    .execute(pool)
    .await
    .expect("绑定冒烟账号角色失败");

    let tools = vec![
        "user.list".to_string(),
        "kb.read".to_string(),
        "prompt.list".to_string(),
        "role.list".to_string(),
    ];
    sqlx::query(
        "INSERT INTO sys_role_tool (role_id, tool_id)
         SELECT $1, id FROM sys_tool WHERE name = ANY($2)
         ON CONFLICT DO NOTHING",
    )
    .bind(role_id)
    .bind(&tools)
    .execute(pool)
    .await
    .expect("授予冒烟账号读工具失败");
    let granted: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM sys_role_tool rt
         JOIN sys_tool t ON t.id = rt.tool_id
         WHERE rt.role_id = $1 AND t.name = ANY($2)",
    )
    .bind(role_id)
    .bind(&tools)
    .fetch_one(pool)
    .await
    .expect("校验冒烟账号工具授权失败");
    assert_eq!(
        granted,
        tools.len() as i64,
        "冒烟账号应具备 {tools:?} 的读授权"
    );
}

/// 断言响应为成功，返回解析后的响应体。
async fn ok_json(res: reqwest::Response) -> Value {
    let status = res.status();
    let body: Value = res.json().await.expect("解析响应体失败");
    assert_eq!(status, 200, "HTTP 状态应为 200：{body}");
    assert_eq!(body["code"], 200, "业务状态应为成功：{body}");
    body
}

/// 以冒烟账号登录，返回 accessToken。
async fn login(app: &TestApp) -> String {
    let body = ok_json(
        app.client
            .post(app.url("/auth/login"))
            .json(&serde_json::json!({
                "userName": SMOKE_USER,
                "password": SMOKE_PASSWORD,
            }))
            .send()
            .await
            .expect("请求登录失败"),
    )
    .await;
    body["data"]["accessToken"]
        .as_str()
        .expect("登录响应应包含 accessToken")
        .to_string()
}

#[tokio::test]
async fn force_password_change_flow() {
    let Some(app) = spawn().await else {
        return;
    };

    let user_name = format!("force_pwd_{}", chrono::Utc::now().timestamp_millis());
    let old_password = "force123456";
    let new_password = "force654321";
    let (dept_id, post_id): (i64, Option<i64>) =
        sqlx::query_as("SELECT dept_id, post_id FROM sys_user WHERE user_name = $1")
            .bind(SMOKE_USER)
            .fetch_one(&app.pool)
            .await
            .expect("查询冒烟账号部门与岗位失败");
    let store = PgStore::new(app.pool.clone(), crate::infra::db::test_db::snowflake());
    let user = UserRepository::create(
        &store,
        &UserCreateInput {
            user_name: user_name.clone(),
            password_hash: crate::auth::hash_password(old_password).expect("生成初始密码哈希失败"),
            nickname: Some("强制改密测试账号".to_string()),
            gender: None,
            email: None,
            tel: None,
            remark: None,
            dept_id,
            post_id: post_id.expect("冒烟账号应已绑定岗位"),
            role_ids: Vec::new(),
            status: 1,
            must_change_password: true,
            create_by: None,
        },
    )
    .await
    .expect("创建强制改密测试账号失败");

    // 首次登录返回必须改密标记
    let body = ok_json(
        app.client
            .post(app.url("/auth/login"))
            .json(&serde_json::json!({
                "userName": user_name,
                "password": old_password,
            }))
            .send()
            .await
            .expect("请求登录失败"),
    )
    .await;
    assert_eq!(body["data"]["mustChangePassword"], true);
    let token = body["data"]["accessToken"]
        .as_str()
        .expect("登录响应应包含 accessToken")
        .to_string();

    // 业务接口被拦截
    let res = app
        .client
        .get(app.url("/system/users"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("请求用户列表失败");
    let blocked: Value = res.json().await.expect("解析拦截响应失败");
    assert_eq!(blocked["code"], 403);
    assert_eq!(blocked["error_code"], "auth.password_change_required");

    // 查看本人信息与改密仍放行
    let profile = ok_json(
        app.client
            .get(app.url("/auth/profile"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求本人信息失败"),
    )
    .await;
    assert_eq!(profile["data"]["mustChangePassword"], true);

    ok_json(
        app.client
            .put(app.url("/auth/password"))
            .bearer_auth(&token)
            .json(&serde_json::json!({
                "oldPassword": old_password,
                "newPassword": new_password,
            }))
            .send()
            .await
            .expect("请求修改密码失败"),
    )
    .await;

    // 改密后旧令牌立即失效
    let res = app
        .client
        .get(app.url("/auth/profile"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("请求本人信息失败");
    assert_eq!(res.status(), 401);

    // 新密码登录后不再要求改密
    let body = ok_json(
        app.client
            .post(app.url("/auth/login"))
            .json(&serde_json::json!({
                "userName": user_name,
                "password": new_password,
            }))
            .send()
            .await
            .expect("请求新密码登录失败"),
    )
    .await;
    assert_eq!(body["data"]["mustChangePassword"], false);

    sqlx::query("DELETE FROM sys_user WHERE id = $1")
        .bind(user.id)
        .execute(&app.pool)
        .await
        .expect("清理强制改密测试账号失败");
}

#[tokio::test]
async fn login_then_profile_and_paged_users() {
    let Some(app) = spawn().await else {
        return;
    };

    // 未登录访问受保护接口应被守卫拦截
    let res = app
        .client
        .get(app.url("/system/users"))
        .send()
        .await
        .expect("请求用户列表失败");
    assert_eq!(res.status(), 401, "未登录访问用户列表应返回 401");

    // 登录：冒烟账号由基建保证存在且启用
    let res = app
        .client
        .post(app.url("/auth/login"))
        .json(&serde_json::json!({
            "userName": SMOKE_USER,
            "password": SMOKE_PASSWORD,
        }))
        .send()
        .await
        .expect("请求登录失败");
    let body = ok_json(res).await;
    let token = body["data"]["accessToken"]
        .as_str()
        .expect("登录响应应包含 accessToken")
        .to_string();
    assert_eq!(body["data"]["userName"], SMOKE_USER);
    assert!(
        body["data"]["role"]
            .as_array()
            .expect("登录响应应包含角色列表")
            .iter()
            .any(|role| role == SMOKE_ROLE),
        "冒烟账号应具备 {SMOKE_ROLE} 角色：{body}"
    );

    // 带令牌读取本人信息
    let body = ok_json(
        app.client
            .get(app.url("/auth/profile"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求个人信息失败"),
    )
    .await;
    assert_eq!(body["data"]["userName"], SMOKE_USER);

    // 带令牌读取用户分页
    let body = ok_json(
        app.client
            .get(app.url("/system/users?page=1&pageSize=10"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求用户分页失败"),
    )
    .await;
    assert!(
        body["data"]["total"].as_i64().expect("分页应返回 total") >= 1,
        "用户分页应至少包含初始管理员：{body}"
    );
    assert!(
        body["data"]["list"].is_array(),
        "分页应返回 list 数组：{body}"
    );

    // 无效令牌应返回 401 而不是 200
    let res = app
        .client
        .get(app.url("/auth/profile"))
        .bearer_auth("invalid-token")
        .send()
        .await
        .expect("请求无效令牌失败");
    assert_eq!(res.status(), 401, "无效令牌访问应返回 401");
}

/// 读取当前登录用户的未读总数。
async fn unread_total(app: &TestApp, token: &str) -> i64 {
    let body = ok_json(
        app.client
            .get(app.url("/system/messages/unread"))
            .bearer_auth(token)
            .send()
            .await
            .expect("请求未读数失败"),
    )
    .await;
    body["data"]["total"].as_i64().expect("未读数应返回 total")
}

#[tokio::test]
async fn login_then_my_messages_and_mark_read() {
    let Some(app) = spawn().await else {
        return;
    };

    let body = ok_json(
        app.client
            .post(app.url("/auth/login"))
            .json(&serde_json::json!({
                "userName": SMOKE_USER,
                "password": SMOKE_PASSWORD,
            }))
            .send()
            .await
            .expect("请求登录失败"),
    )
    .await;
    let token = body["data"]["accessToken"]
        .as_str()
        .expect("登录响应应包含 accessToken")
        .to_string();

    let user_id: i64 = sqlx::query_scalar("SELECT id FROM sys_user WHERE user_name = $1")
        .bind(SMOKE_USER)
        .fetch_one(&app.pool)
        .await
        .expect("查询冒烟账号失败");
    let before = unread_total(&app, &token).await;

    // 直接造一条未读消息：验证持久化读取与已读链路，不依赖推送前置条件
    let message_id = crate::infra::db::test_db::snowflake()
        .next_id()
        .expect("生成消息 id 失败");
    sqlx::query(
        "INSERT INTO sys_message (id, user_id, sender_id, category, level, title, content)
         VALUES ($1, $2, NULL, 0, 'info', '冒烟消息', '持久化正文')",
    )
    .bind(message_id)
    .bind(user_id)
    .execute(&app.pool)
    .await
    .expect("写入冒烟消息失败");

    assert_eq!(
        unread_total(&app, &token).await,
        before + 1,
        "新写入的消息应计入未读"
    );

    // 分页应包含该条消息
    let body = ok_json(
        app.client
            .get(app.url("/system/messages?page=1&pageSize=10"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求我的消息失败"),
    )
    .await;
    let expected_id = message_id.to_string();
    let list = body["data"]["list"]
        .as_array()
        .expect("我的消息应返回 list 数组");
    assert!(
        list.iter()
            .any(|item| item["id"].as_str() == Some(expected_id.as_str())),
        "分页应包含刚写入的消息：{body}"
    );

    // 标记已读后未读数回落，且重复标记不影响结果
    ok_json(
        app.client
            .put(app.url(&format!("/system/messages/{message_id}/read")))
            .bearer_auth(&token)
            .send()
            .await
            .expect("标记消息已读失败"),
    )
    .await;
    assert_eq!(
        unread_total(&app, &token).await,
        before,
        "标记已读后未读数应回落"
    );

    // 全部已读接口可用
    ok_json(
        app.client
            .put(app.url("/system/messages/read-all"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("全部已读失败"),
    )
    .await;
    assert_eq!(unread_total(&app, &token).await, 0);
}

#[tokio::test]
async fn login_then_llm_query_endpoints() {
    let Some(app) = spawn().await else {
        return;
    };

    let body = ok_json(
        app.client
            .post(app.url("/auth/login"))
            .json(&serde_json::json!({
                "userName": SMOKE_USER,
                "password": SMOKE_PASSWORD,
            }))
            .send()
            .await
            .expect("请求登录失败"),
    )
    .await;
    let token = body["data"]["accessToken"]
        .as_str()
        .expect("登录响应应包含 accessToken")
        .to_string();

    // 我的会话分页
    let body = ok_json(
        app.client
            .get(app.url("/llm/conversations?page=1&pageSize=10"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求会话分页失败"),
    )
    .await;
    assert!(body["data"]["total"].is_number(), "{body}");
    assert!(body["data"]["list"].is_array(), "{body}");

    // 他人会话严格不可见：写入一条归属其他用户的会话后访问应 404
    let other_user: i64 = sqlx::query_scalar(
        "SELECT id FROM sys_user
         WHERE user_name <> $1 AND deleted_at IS NULL
         ORDER BY id LIMIT 1",
    )
    .bind(SMOKE_USER)
    .fetch_one(&app.pool)
    .await
    .expect("查询其他用户失败");
    let other_conversation = crate::infra::db::test_db::snowflake()
        .next_id()
        .expect("生成会话 id 失败");
    sqlx::query("INSERT INTO llm_conversation (id, user_id, title) VALUES ($1, $2, '他人会话')")
        .bind(other_conversation)
        .bind(other_user)
        .execute(&app.pool)
        .await
        .expect("写入他人会话失败");
    let res = app
        .client
        .get(app.url(&format!("/llm/conversations/{other_conversation}/messages")))
        .bearer_auth(&token)
        .send()
        .await
        .expect("请求他人会话消息失败");
    assert_eq!(res.status(), 200);
    let body: Value = res.json().await.expect("解析他人会话响应失败");
    assert_eq!(body["code"], 404, "他人会话应返回 404：{body}");

    // 长期记忆列表只含本人；删除越权记录 404，删除本人记录后列表消失
    let current_user: i64 = sqlx::query_scalar("SELECT id FROM sys_user WHERE user_name = $1")
        .bind(SMOKE_USER)
        .fetch_one(&app.pool)
        .await
        .expect("查询当前用户失败");
    let own_memory = crate::infra::db::test_db::snowflake()
        .next_id()
        .expect("生成记忆 id 失败");
    let other_memory = crate::infra::db::test_db::snowflake()
        .next_id()
        .expect("生成记忆 id 失败");
    for (id, scope_id, content) in [
        (own_memory, current_user, "冒烟本人记忆"),
        (other_memory, other_user, "冒烟他人记忆"),
    ] {
        sqlx::query(
            "INSERT INTO llm_memory (id, scope_kind, scope_id, kind, content)
             VALUES ($1, 'user', $2, 'fact', $3)",
        )
        .bind(id)
        .bind(scope_id)
        .bind(content)
        .execute(&app.pool)
        .await
        .expect("写入记忆失败");
    }

    let body = ok_json(
        app.client
            .get(app.url("/llm/memories?page=1&pageSize=10"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求记忆分页失败"),
    )
    .await;
    let own_id = own_memory.to_string();
    let other_id = other_memory.to_string();
    let list = body["data"]["list"]
        .as_array()
        .expect("记忆分页应返回 list 数组");
    assert!(
        list.iter()
            .any(|item| item["id"].as_str() == Some(own_id.as_str())),
        "列表应包含本人记忆：{body}"
    );
    assert!(
        !list
            .iter()
            .any(|item| item["id"].as_str() == Some(other_id.as_str())),
        "列表不应包含他人记忆：{body}"
    );

    let res = app
        .client
        .delete(app.url(&format!("/llm/memories/{other_memory}")))
        .bearer_auth(&token)
        .send()
        .await
        .expect("删除他人记忆失败");
    let body: Value = res.json().await.expect("解析删除他人记忆响应失败");
    assert_eq!(body["code"], 404, "删除他人记忆应返回 404：{body}");

    let body = ok_json(
        app.client
            .delete(app.url(&format!("/llm/memories/{own_memory}")))
            .bearer_auth(&token)
            .send()
            .await
            .expect("删除本人记忆失败"),
    )
    .await;
    assert!(
        body["data"]["deleted"].as_u64().unwrap_or(0) >= 1,
        "删除应返回失效条数：{body}"
    );

    let body = ok_json(
        app.client
            .get(app.url("/llm/memories?page=1&pageSize=10"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求记忆分页失败"),
    )
    .await;
    let list = body["data"]["list"]
        .as_array()
        .expect("记忆分页应返回 list 数组");
    assert!(
        !list
            .iter()
            .any(|item| item["id"].as_str() == Some(own_id.as_str())),
        "删除后列表不应再包含该记忆：{body}"
    );

    let res = app
        .client
        .delete(app.url(&format!("/llm/memories/{own_memory}")))
        .bearer_auth(&token)
        .send()
        .await
        .expect("重复删除记忆失败");
    let body: Value = res.json().await.expect("解析重复删除响应失败");
    assert_eq!(body["code"], 404, "重复删除应返回 404：{body}");

    // 运行分页按数据范围过滤
    let body = ok_json(
        app.client
            .get(app.url("/llm/runs?page=1&pageSize=10"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求运行分页失败"),
    )
    .await;
    assert!(body["data"]["total"].is_number(), "{body}");
    assert!(body["data"]["list"].is_array(), "{body}");

    // 不存在的运行 → 404
    let missing_run = crate::infra::db::test_db::snowflake()
        .next_id()
        .expect("生成运行 id 失败");
    let res = app
        .client
        .get(app.url(&format!("/llm/runs/{missing_run}")))
        .bearer_auth(&token)
        .send()
        .await
        .expect("请求运行详情失败");
    assert_eq!(res.status(), 200);
    let body: Value = res.json().await.expect("解析运行详情响应失败");
    assert_eq!(body["code"], 404, "不存在的运行应返回 404：{body}");

    // 非法状态 → 400
    let res = app
        .client
        .get(app.url("/llm/runs?status=invalid"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("请求非法状态失败");
    assert_eq!(res.status(), 200);
    let body: Value = res.json().await.expect("解析非法状态响应失败");
    assert_eq!(body["code"], 400, "非法状态应返回 400：{body}");

    // 用量汇总
    let body = ok_json(
        app.client
            .get(app.url("/llm/usage?from=2026-01-01&to=2026-01-31&groupBy=day"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求用量汇总失败"),
    )
    .await;
    assert!(body["data"]["calls"].is_number(), "{body}");
    assert!(body["data"]["items"].is_array(), "{body}");

    // 非法日期 → 400
    let res = app
        .client
        .get(app.url("/llm/usage?from=bad"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("请求非法日期失败");
    assert_eq!(res.status(), 200);
    let body: Value = res.json().await.expect("解析非法日期响应失败");
    assert_eq!(body["code"], 400, "非法日期应返回 400：{body}");
}

/// 知识库 / 提示词 / 角色列表：覆盖三个模块的「登录 → 受保护接口」链路。
#[tokio::test]
async fn login_then_kb_prompt_role_endpoints() {
    let Some(app) = spawn().await else {
        return;
    };
    let token = login(&app).await;

    let body = ok_json(
        app.client
            .get(app.url("/kb/spaces"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求知识库空间失败"),
    )
    .await;
    assert!(body["data"].is_array(), "知识库空间应返回数组：{body}");

    let body = ok_json(
        app.client
            .get(app.url("/system/prompts"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求提示词列表失败"),
    )
    .await;
    assert!(body["data"].is_array(), "提示词列表应返回数组：{body}");

    let body = ok_json(
        app.client
            .get(app.url("/system/roles"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("请求角色列表失败"),
    )
    .await;
    let roles = body["data"].as_array().expect("角色列表应返回数组");
    assert!(!roles.is_empty(), "角色列表至少应包含冒烟角色：{body}");
}
