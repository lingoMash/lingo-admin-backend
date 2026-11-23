use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::Post;
use crate::error::AppError;
use crate::service::post::{PostDraft, PostService};
use crate::shared::{id_json, response::ApiResponse, time::unix_millis};
use crate::state::AppState;

/// 岗位新增 / 编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostRequest {
    name: String,
    description: String,
    #[serde(default)]
    sort: i32,
    #[serde(default = "default_status")]
    status: i16,
}

impl PostRequest {
    fn into_draft(self) -> PostDraft {
        PostDraft {
            name: self.name,
            description: self.description,
            sort: self.sort,
            status: self.status,
        }
    }
}

fn default_status() -> i16 {
    1
}

/// 岗位清单（公共数据，需 post.list 授权）：GET /api/v1/system/posts
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let posts = PostService::new(state.repos.posts.as_ref(), state.repos.tools.as_ref())
        .list(&caller)
        .await?;
    let data: Vec<Value> = posts.into_iter().map(post_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 新增岗位：POST /api/v1/system/posts
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<PostRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let post = PostService::new(state.repos.posts.as_ref(), state.repos.tools.as_ref())
        .create(&caller, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(post_json(post))))
}

/// 编辑岗位：PUT /api/v1/system/posts/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<PostRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let post = PostService::new(state.repos.posts.as_ref(), state.repos.tools.as_ref())
        .update(&caller, id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(post_json(post))))
}

/// 删除岗位：DELETE /api/v1/system/posts/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    PostService::new(state.repos.posts.as_ref(), state.repos.tools.as_ref())
        .delete(&caller, id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

fn post_json(post: Post) -> Value {
    json!({
        "id": id_json::id_text(post.id),
        "name": post.name,
        "description": post.description,
        "sort": post.sort,
        "status": post.status,
        "createdAt": unix_millis(post.created_at),
        "updatedAt": unix_millis(post.updated_at),
    })
}
