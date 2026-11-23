use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::Dept;
use crate::error::AppError;
use crate::service::dept::{DeptDraft, DeptNode, DeptService};
use crate::shared::{id_json, response::ApiResponse, time::unix_millis};
use crate::state::AppState;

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
    let data: Vec<Value> = tree.into_iter().map(dept_node_json).collect();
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
    Ok(Json(ApiResponse::ok(dept_json(dept))))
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
    Ok(Json(ApiResponse::ok(dept_json(dept))))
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

/// 部门树节点 JSON（角色数据范围的部门树共用）。
pub(crate) fn dept_node_json(node: DeptNode) -> Value {
    let dept = node.dept;
    json!({
        "id": id_json::id_text(dept.id),
        "pid": id_json::opt_id_text(dept.pid),
        "name": dept.name,
        "deptType": dept.dept_type,
        "sort": dept.sort,
        "leader": dept.leader,
        "status": dept.status,
        "userCount": dept.user_count,
        "createdAt": unix_millis(dept.created_at),
        "updatedAt": unix_millis(dept.updated_at),
        "children": node.children.into_iter().map(dept_node_json).collect::<Vec<Value>>(),
    })
}

/// 单个部门 JSON。
pub(crate) fn dept_json(dept: Dept) -> Value {
    json!({
        "id": id_json::id_text(dept.id),
        "pid": id_json::opt_id_text(dept.pid),
        "name": dept.name,
        "deptType": dept.dept_type,
        "sort": dept.sort,
        "leader": dept.leader,
        "status": dept.status,
        "userCount": dept.user_count,
        "createdAt": unix_millis(dept.created_at),
        "updatedAt": unix_millis(dept.updated_at),
    })
}
