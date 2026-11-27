use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::dept::{DeptDraft, DeptService};
use crate::service::view;
use crate::state::AppState;
use crate::utils::{id_json, response::ApiResponse};

/// 部门新增 / 编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeptRequest {
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    pid: Option<i64>,
    name: String,
    dept_type: String,
    #[serde(default)]
    sort: i32,
    #[serde(default)]
    leader: Option<String>,
    #[serde(default = "default_status")]
    status: i16,
}

impl DeptRequest {
    fn into_draft(self) -> DeptDraft {
        DeptDraft {
            pid: self.pid,
            name: self.name,
            dept_type: self.dept_type,
            sort: self.sort,
            leader: self.leader,
            status: self.status,
        }
    }
}

fn default_status() -> i16 {
    1
}

/// 部门树：GET /api/v1/system/depts
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let tree = DeptService::new(state.repos.depts.as_ref(), state.repos.tools.as_ref())
        .tree(&caller)
        .await?;
    let data: Vec<Value> = tree.iter().map(view::dept_node_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 新增部门：POST /api/v1/system/depts
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<DeptRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let dept = DeptService::new(state.repos.depts.as_ref(), state.repos.tools.as_ref())
        .create(&caller, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(view::dept_json(&dept))))
}

/// 编辑部门：PUT /api/v1/system/depts/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<DeptRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let dept = DeptService::new(state.repos.depts.as_ref(), state.repos.tools.as_ref())
        .update(&caller, id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(view::dept_json(&dept))))
}

/// 删除部门：DELETE /api/v1/system/depts/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    DeptService::new(state.repos.depts.as_ref(), state.repos.tools.as_ref())
        .delete(&caller, id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}
