use axum::{Extension, Json, extract::State};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::auth::{CurrentUser, decode_token, issue_pair, revoke, verify_password};
use crate::domain::{Menu, User};
use crate::error::AppError;
use crate::shared::{id_json, response::ApiResponse};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    user_name: String,
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    refresh_token: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LogoutRequest {
    refresh_token: Option<String>,
}

/// 登录：校验密码后签发双令牌，返回用户信息、角色与可调用工具清单
pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let user = state
        .repos
        .users
        .find_by_username(&req.user_name)
        .await?
        .ok_or_else(|| AppError::BadRequest("用户名或密码错误".into()))?;

    if !verify_password(&user.password_hash, &req.password) {
        return Err(AppError::BadRequest("用户名或密码错误".into()));
    }
    if user.status != 1 {
        return Err(AppError::Forbidden("账号已禁用".into()));
    }

    let tokens = issue_pair(&state.config.auth, user.id, &user.user_name)?;
    let mut payload = profile_payload(&state, &user).await?;
    if let Value::Object(map) = &mut payload {
        map.insert("accessToken".into(), json!(tokens.access_token));
        map.insert("refreshToken".into(), json!(tokens.refresh_token));
    }
    Ok(Json(ApiResponse::ok(payload)))
}

/// 刷新令牌：校验 refreshToken 后轮换双令牌，旧 refresh 立即失效
pub async fn refresh(
    State(state): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let claims = decode_token(&state.config.auth, &req.refresh_token)?;
    if claims.typ != "refresh" {
        return Err(AppError::Unauthorized("令牌类型错误".into()));
    }

    // 刷新令牌一次性使用：已轮换或已登出的 refresh 一律拒绝
    let revoked: Option<bool> = state
        .cache
        .get(&format!("auth:revoked:{}", claims.jti))
        .await
        .map_err(AppError::Cache)?;
    if revoked.unwrap_or(false) {
        return Err(AppError::Unauthorized("刷新令牌已失效".into()));
    }

    let user = state
        .repos
        .users
        .find_by_id(claims.uid)
        .await?
        .ok_or_else(|| AppError::Unauthorized("用户不存在".into()))?;
    if user.status != 1 {
        return Err(AppError::Forbidden("账号已禁用".into()));
    }

    revoke(&state, &claims.jti, claims.exp).await?;
    let tokens = issue_pair(&state.config.auth, user.id, &user.user_name)?;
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
        .ok_or_else(|| AppError::NotFound("用户不存在".into()))?;
    Ok(Json(ApiResponse::ok(profile_payload(&state, &user).await?)))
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

    Ok(json!({
        "id": id_json::id_text(user.id),
        "userName": user.user_name,
        "nickname": user.nickname,
        "avatar": user.avatar,
        "gender": user.gender,
        "email": user.email,
        "tel": user.tel,
        "status": user.status,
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
