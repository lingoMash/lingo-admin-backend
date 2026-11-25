use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::{User, UserPageQuery, UserProfileInput};
use crate::error::AppError;
use crate::service::user::{UserCreateDraft, UserEditDraft, UserService};
use crate::shared::{id_json, response::ApiResponse, time::unix_millis};
use crate::state::AppState;

/// 用户分页查询条件。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPageParams {
    page: Option<i64>,
    page_size: Option<i64>,
    user_name: Option<String>,
    status: Option<i16>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    dept_id: Option<i64>,
}

/// 新增用户入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserCreateRequest {
    user_name: String,
    password: String,
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    gender: Option<i16>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    tel: Option<String>,
    #[serde(default)]
    remark: Option<String>,
    #[serde(deserialize_with = "id_json::deserialize_id")]
    dept_id: i64,
    #[serde(deserialize_with = "id_json::deserialize_id")]
    post_id: i64,
    #[serde(default, deserialize_with = "id_json::deserialize_ids")]
    role_ids: Vec<i64>,
    #[serde(default = "default_status")]
    status: i16,
}

/// 编辑用户入参：资料全量覆盖，部门 / 角色 / 状态可选变更。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserUpdateRequest {
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    gender: Option<i16>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    tel: Option<String>,
    #[serde(default)]
    remark: Option<String>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    dept_id: Option<i64>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    post_id: Option<i64>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    role_ids: Option<Vec<i64>>,
    #[serde(default)]
    status: Option<i16>,
}

/// 启停入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserStatusRequest {
    status: i16,
}

/// 重置密码入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetPasswordRequest {
    password: String,
}

fn default_status() -> i16 {
    1
}

/// 用户分页：GET /api/v1/system/users
pub async fn page(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<UserPageParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let query = UserPageQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: params.page_size.unwrap_or(10).clamp(1, 100),
        keyword: params
            .user_name
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        status: params.status,
        dept_ids: None,
    };

    let result = user_service(&state)
        .page(&caller, query, params.dept_id)
        .await?;

    let list: Vec<Value> = result
        .list
        .into_iter()
        .map(|item| {
            let roles: Vec<Value> = item
                .roles
                .iter()
                .map(|role| role_brief_json(role.role_id, &role.role_code, &role.role_name))
                .collect();
            user_to_json(
                &item.user,
                item.dept_name.as_deref(),
                item.post_name.as_deref(),
                roles,
            )
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 新增用户：POST /api/v1/system/users
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<UserCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let user = user_service(&state)
        .create(
            &caller,
            &UserCreateDraft {
                user_name: req.user_name,
                password: req.password,
                nickname: req.nickname,
                gender: req.gender,
                email: req.email,
                tel: req.tel,
                remark: req.remark,
                dept_id: req.dept_id,
                post_id: req.post_id,
                role_ids: req.role_ids,
                status: req.status,
            },
        )
        .await?;
    respond_with_user(&state, user).await
}

/// 编辑用户：PUT /api/v1/system/users/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<UserUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let user = user_service(&state)
        .update(
            &caller,
            id,
            &UserEditDraft {
                profile: UserProfileInput {
                    nickname: req.nickname,
                    gender: req.gender,
                    email: req.email,
                    tel: req.tel,
                    remark: req.remark,
                },
                dept_id: req.dept_id,
                post_id: req.post_id,
                role_ids: req.role_ids,
                status: req.status,
            },
        )
        .await?;
    respond_with_user(&state, user).await
}

/// 启停用户：PUT /api/v1/system/users/{id}/status
pub async fn update_status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<UserStatusRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    user_service(&state)
        .update_status(&caller, id, req.status)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 删除用户：DELETE /api/v1/system/users/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    user_service(&state).delete(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 重置用户密码：PUT /api/v1/system/users/{id}/password/reset
pub async fn reset_password(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<ResetPasswordRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    user_service(&state)
        .reset_password(&caller, id, &req.password)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

fn user_service(state: &AppState) -> UserService<'_> {
    UserService::new(
        state.repos.users.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.depts.as_ref(),
        state.repos.posts.as_ref(),
    )
}

/// 新增 / 编辑后补齐部门名称与角色，前端可直接回填。
async fn respond_with_user(
    state: &AppState,
    user: User,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let roles: Vec<Value> = state
        .repos
        .roles
        .roles_of_user(user.id)
        .await?
        .iter()
        .map(|role| role_brief_json(role.id, &role.code, &role.name))
        .collect();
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
    Ok(Json(ApiResponse::ok(user_to_json(
        &user,
        dept_name.as_deref(),
        post_name.as_deref(),
        roles,
    ))))
}

fn role_brief_json(id: i64, code: &str, name: &str) -> Value {
    json!({
        "id": id_json::id_text(id),
        "code": code,
        "name": name,
    })
}

/// 用户对外 JSON 白名单：不含密码哈希等内部字段。
fn user_to_json(
    user: &User,
    dept_name: Option<&str>,
    post_name: Option<&str>,
    roles: Vec<Value>,
) -> Value {
    json!({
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
        "remark": user.remark,
        "roles": roles,
        "createdAt": unix_millis(user.create_time),
        "updatedAt": unix_millis(user.update_time),
    })
}
