use std::net::SocketAddr;

use axum::{
    Extension, Json,
    extract::{ConnectInfo, Multipart, State},
    http::{HeaderMap, header::USER_AGENT},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::client_ip;
use crate::auth::{CurrentUser, decode_token, hash_password, issue_pair, revoke, verify_password};
use crate::domain::{LoginLogEntry, Menu, ScopeCondition, User};
use crate::error::AppError;
use crate::service::audit::login_snapshot;
use crate::service::captcha::CaptchaService;
use crate::service::file::FileDraft;
use crate::state::AppState;
use crate::utils::{id_json, response::ApiResponse};

/// 账号密码登录入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    user_name: String,
    password: String,
    #[serde(default)]
    captcha_ticket: Option<String>,
}

/// 刷新令牌入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    refresh_token: String,
}

/// 登出入参：可选携带需一并撤销的刷新令牌。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LogoutRequest {
    refresh_token: Option<String>,
}

/// 修改本人密码入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    old_password: String,
    new_password: String,
}

/// 登录：校验密码后签发双令牌，返回用户信息、角色与可调用工具清单。
///
/// 成功与失败都写入登录日志，部门与操作人取写入时快照。
pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let ip = client_ip(&addr, &headers);
    let ip_text = ip.clone().unwrap_or_default();
    let user_agent = headers
        .get(USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    let captcha = CaptchaService::with_backgrounds(
        state.cache.as_ref(),
        &state.config.captcha,
        state.captcha_backgrounds.as_ref(),
    );
    if captcha
        .requires_verification(&req.user_name, &ip_text)
        .await?
    {
        let ticket = req
            .captcha_ticket
            .as_deref()
            .filter(|ticket| !ticket.is_empty());
        let verified = match ticket {
            Some(ticket) => captcha.consume_ticket(ticket).await?,
            None => false,
        };

        if !verified {
            let (message, log_message) = if ticket.is_some() {
                ("安全验证已失效，请重新验证", "安全验证已失效")
            } else {
                ("请先完成安全验证", "未完成安全验证")
            };
            record_login(
                &state,
                login_snapshot(
                    None,
                    &req.user_name,
                    ip.clone(),
                    user_agent.clone(),
                    0,
                    log_message,
                ),
            )
            .await;
            return Ok(Json(ApiResponse {
                code: 400,
                error_code: Some("auth.captcha_required"),
                message: message.to_string(),
                data: json!({ "captchaRequired": true, "captchaReason": "required" }),
            }));
        }
    }

    let user = match state.repos.users.find_by_username(&req.user_name).await? {
        Some(user) => user,
        None => {
            captcha.record_login_failure(&req.user_name, &ip_text).await;
            record_login(
                &state,
                login_snapshot(None, &req.user_name, ip, user_agent, 0, "用户不存在"),
            )
            .await;
            // 本次失败后达到阈值时，在同一响应中告知前端立即拉起滑块。
            if captcha
                .requires_verification(&req.user_name, &ip_text)
                .await?
            {
                return Ok(Json(ApiResponse {
                    code: 400,
                    error_code: Some("auth.login_failed"),
                    message: "用户名或密码错误".into(),
                    data: json!({ "captchaRequired": true, "captchaReason": "failed" }),
                }));
            }
            return Err(AppError::bad_request(
                "auth.login_failed",
                "用户名或密码错误",
            ));
        }
    };

    if !verify_password(&user.password_hash, &req.password) {
        captcha.record_login_failure(&req.user_name, &ip_text).await;
        record_login(
            &state,
            login_snapshot(Some(&user), &user.user_name, ip, user_agent, 0, "密码错误"),
        )
        .await;
        if captcha
            .requires_verification(&req.user_name, &ip_text)
            .await?
        {
            return Ok(Json(ApiResponse {
                code: 400,
                error_code: Some("auth.login_failed"),
                message: "用户名或密码错误".into(),
                data: json!({ "captchaRequired": true }),
            }));
        }
        return Err(AppError::bad_request(
            "auth.login_failed",
            "用户名或密码错误",
        ));
    }
    if user.status != 1 {
        captcha.record_login_failure(&req.user_name, &ip_text).await;
        record_login(
            &state,
            login_snapshot(
                Some(&user),
                &user.user_name,
                ip,
                user_agent,
                0,
                "账号已禁用",
            ),
        )
        .await;
        return Err(AppError::forbidden("auth.account_disabled", "账号已禁用"));
    }

    captcha.clear_account_failures(&req.user_name).await;
    record_login(
        &state,
        login_snapshot(Some(&user), &user.user_name, ip, user_agent, 1, "登录成功"),
    )
    .await;

    let auth = state
        .repos
        .users
        .auth_state(user.id)
        .await?
        .ok_or_else(|| AppError::unauthorized("user.not_found", "用户不存在"))?;
    let tokens = issue_pair(
        &state.config.auth,
        user.id,
        &user.user_name,
        auth.token_version,
    )?;
    let mut payload = profile_payload(&state, &user).await?;
    if let Value::Object(map) = &mut payload {
        map.insert("accessToken".into(), json!(tokens.access_token));
        map.insert("refreshToken".into(), json!(tokens.refresh_token));
    }
    Ok(Json(ApiResponse::ok(payload)))
}

/// 登录日志写入失败不阻断登录，仅记录错误。
async fn record_login(state: &AppState, entry: LoginLogEntry) {
    if let Err(error) = state.audit.login(&entry).await {
        tracing::error!(error = %error, user_name = %entry.user_name, "写入登录日志失败");
    }
}

/// 刷新令牌：校验 refreshToken 后轮换双令牌，旧 refresh 立即失效
pub async fn refresh(
    State(state): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let claims = decode_token(&state.config.auth, &req.refresh_token)?;
    if claims.typ != "refresh" {
        return Err(AppError::unauthorized(
            "auth.token_type_invalid",
            "令牌类型错误",
        ));
    }

    // 刷新令牌一次性使用：已轮换或已登出的 refresh 一律拒绝
    let revoked: Option<bool> = state
        .cache
        .get(&format!("auth:revoked:{}", claims.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Err(AppError::unauthorized(
            "auth.refresh_invalid",
            "刷新令牌已失效",
        ));
    }

    let auth = state
        .repos
        .users
        .auth_state(claims.uid)
        .await?
        .ok_or_else(|| AppError::unauthorized("user.not_found", "用户不存在"))?;
    if auth.status != 1 {
        return Err(AppError::forbidden("auth.account_disabled", "账号已禁用"));
    }
    if claims.ver != auth.token_version {
        return Err(AppError::unauthorized(
            "auth.token_invalid",
            "令牌已失效，请重新登录",
        ));
    }

    revoke(&state, &claims.jti, claims.exp).await?;
    let tokens = issue_pair(
        &state.config.auth,
        claims.uid,
        &auth.user_name,
        auth.token_version,
    )?;
    Ok(Json(ApiResponse::ok(json!({
        "accessToken": tokens.access_token,
        "refreshToken": tokens.refresh_token,
    }))))
}

/// 登出：撤销当前访问令牌，附带 refreshToken 时一并撤销
pub async fn logout(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<LogoutRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    revoke(&state, &current.jti, current.exp).await?;
    if let Some(refresh_token) = req.refresh_token
        && let Ok(claims) = decode_token(&state.config.auth, &refresh_token)
    {
        revoke(&state, &claims.jti, claims.exp).await?;
    }
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 当前用户信息（含角色与可调用工具）
pub async fn profile(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let user = state
        .repos
        .users
        .find_by_id(current.id)
        .await?
        .ok_or_else(|| AppError::not_found("user.not_found", "用户不存在"))?;
    Ok(Json(ApiResponse::ok(profile_payload(&state, &user).await?)))
}

/// 上传本人头像：图片写入文件库并回填头像文件 id，返回带时效的访问链接。
///
/// 个人中心自助能力，不要求 `file.upload` 工具授权；
/// 仅接受魔数可识别的栅格图片，SVG 等可执行内容一律拒绝。
pub async fn upload_avatar(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    mut multipart: Multipart,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let mut name = String::new();
    let mut content = None;

    while let Some(field) = multipart.next_field().await.map_err(|error| {
        AppError::bad_request("common.invalid_param", format!("解析上传内容失败: {error}"))
    })? {
        if field.name() != Some("file") {
            continue;
        }
        name = field.file_name().unwrap_or("avatar").to_string();
        content = Some(
            field
                .bytes()
                .await
                .map_err(|error| {
                    AppError::bad_request(
                        "common.invalid_param",
                        format!("读取头像文件失败: {error}"),
                    )
                })?
                .to_vec(),
        );
    }

    let content = content
        .ok_or_else(|| AppError::bad_request("file.missing_field", "缺少上传文件字段 file"))?;
    let mime = crate::utils::mime::detect_image_mime(&content).ok_or_else(|| {
        AppError::bad_request(
            "user.avatar_type_invalid",
            "头像必须是 PNG / JPEG / GIF / WebP / BMP 图片",
        )
    })?;

    let view = super::file::service(&state)
        .upload_avatar(
            &caller,
            &FileDraft {
                name,
                mime: Some(mime.to_string()),
                content,
                storage_id: None,
            },
        )
        .await?;
    let avatar = id_json::id_text(view.record.id);
    if !state
        .repos
        .users
        .update_avatar(current.id, Some(&avatar))
        .await?
    {
        return Err(AppError::not_found("user.not_found", "用户不存在"));
    }
    Ok(Json(ApiResponse::ok(json!({
        "avatar": avatar,
        "avatarUrl": view.url,
        "avatarExpiresAt": view.url_expires_at,
    }))))
}

/// 修改本人密码：校验原密码后写入新哈希；令牌版本提升，需重新登录。
pub async fn change_password(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let user = state
        .repos
        .users
        .find_by_id(current.id)
        .await?
        .ok_or_else(|| AppError::not_found("user.not_found", "用户不存在"))?;
    if !verify_password(&user.password_hash, &req.old_password) {
        return Err(AppError::bad_request(
            "user.password_incorrect",
            "原密码错误",
        ));
    }
    validate_new_password(&req.new_password)?;
    let password_hash = hash_password(&req.new_password)?;
    // 自助改密只作用于本人，不依赖角色数据范围
    let updated = state
        .repos
        .users
        .update_password(
            current.id,
            &password_hash,
            false,
            current.id,
            &ScopeCondition::SelfOnly {
                user_id: current.id,
            },
        )
        .await?;
    if !updated {
        return Err(AppError::not_found("user.not_found", "用户不存在"));
    }
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 新密码长度约束与用户管理保持一致。
fn validate_new_password(password: &str) -> Result<(), AppError> {
    if !(6..=64).contains(&password.chars().count()) {
        return Err(AppError::bad_request(
            "user.password_length",
            "密码长度须为 6-64 位",
        ));
    }
    Ok(())
}

/// 动态路由：仅输出目录/菜单节点，按钮不进入路由
pub async fn routes(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let roles = state.repos.roles.roles_of_user(current.id).await?;
    let is_super = roles.iter().any(|r| r.code == "super");

    let menus = if is_super {
        state.repos.menus.list_navigation().await?
    } else {
        state
            .repos
            .menus
            .list_navigation_for_user(current.id)
            .await?
    };

    let routes: Vec<Value> = menus.into_iter().map(menu_to_row_route).collect();
    Ok(Json(ApiResponse::ok(json!(routes))))
}

async fn profile_payload(state: &AppState, user: &User) -> Result<Value, AppError> {
    let roles = state.repos.roles.roles_of_user(user.id).await?;
    let role_codes: Vec<String> = roles.into_iter().map(|r| r.code).collect();
    let is_super = role_codes.iter().any(|code| code == "super");

    let tools = if is_super {
        state.repos.tools.list_registered().await?
    } else {
        state.repos.tools.list_for_user(user.id).await?
    };
    let tool_names: Vec<String> = tools.into_iter().map(|t| t.name).collect();
    let dept_name = state
        .repos
        .depts
        .find(user.dept_id)
        .await?
        .map(|dept| dept.name);
    let post_name = match user.post_id {
        Some(post_id) => state.repos.posts.find(post_id).await?.map(|post| post.name),
        None => None,
    };

    Ok(json!({
        "id": id_json::id_text(user.id),
        "deptId": id_json::id_text(user.dept_id),
        "deptName": dept_name,
        "postId": id_json::opt_id_text(user.post_id),
        "postName": post_name,
        "userName": user.user_name,
        "nickname": user.nickname,
        "avatar": user.avatar,
        "gender": user.gender,
        "email": user.email,
        "tel": user.tel,
        "status": user.status,
        "mustChangePassword": user.must_change_password,
        "remark": user.remark,
        "role": role_codes,
        "tools": tool_names,
    }))
}

/// 将菜单节点转换为 nova-admin 的 RowRoute 结构（meta 字段平铺到顶层）
fn menu_to_row_route(menu: Menu) -> Value {
    let mut obj = Map::new();
    obj.insert("id".into(), json!(id_json::id_text(menu.id)));
    obj.insert("pid".into(), json!(id_json::opt_id_text(menu.pid)));
    obj.insert("name".into(), json!(menu.name));
    obj.insert("path".into(), json!(menu.path));
    obj.insert("componentPath".into(), json!(menu.component_path));
    obj.insert("title".into(), json!(menu.title));
    obj.insert("icon".into(), json!(menu.icon));
    obj.insert("order".into(), json!(menu.sort));
    obj.insert("requiresAuth".into(), json!(true));
    obj.insert(
        "menuType".into(),
        json!(if menu.kind == "dir" { "dir" } else { "page" }),
    );
    if let Some(meta) = menu.meta.as_object() {
        for (key, value) in meta {
            obj.insert(key.clone(), value.clone());
        }
    }
    Value::Object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_password_length_matches_user_management() {
        assert!(validate_new_password("12345").is_err());
        assert!(validate_new_password("123456").is_ok());
        assert!(validate_new_password(&"a".repeat(64)).is_ok());
        assert!(validate_new_password(&"a".repeat(65)).is_err());
    }
}
