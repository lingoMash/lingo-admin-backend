use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::Role;
use crate::error::AppError;
use crate::service::role::{
    MenuGrantNode, RoleConfigDraft, RoleConfigOptions, RoleDraft, RoleEditDraft, RoleGrantsView,
    RoleService, RoleView,
};
use crate::shared::{id_json, response::ApiResponse, time::unix_millis};
use crate::state::AppState;

/// 新增角色入参：基本信息、授权与数据范围一次提交。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleCreateRequest {
    code: String,
    name: String,
    #[serde(default = "default_data_scope")]
    data_scope: String,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    remark: Option<String>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    menu_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    tool_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    dept_ids: Option<Vec<i64>>,
}

impl RoleCreateRequest {
    fn into_draft(self) -> (RoleDraft, RoleConfigDraft) {
        (
            RoleDraft {
                code: self.code,
                name: self.name,
                data_scope: self.data_scope,
                status: self.status,
                remark: self.remark,
            },
            RoleConfigDraft {
                data_scope: None,
                dept_ids: self.dept_ids,
                menu_ids: self.menu_ids,
                tool_ids: self.tool_ids,
            },
        )
    }
}

/// 编辑角色入参：基本信息必填，授权与数据范围按需提交。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleUpdateRequest {
    code: String,
    name: String,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    remark: Option<String>,
    #[serde(default)]
    data_scope: Option<String>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    menu_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    tool_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_ids")]
    dept_ids: Option<Vec<i64>>,
}

impl RoleUpdateRequest {
    fn into_draft(self) -> (RoleEditDraft, RoleConfigDraft) {
        (
            RoleEditDraft {
                code: self.code,
                name: self.name,
                status: self.status,
                remark: self.remark,
            },
            RoleConfigDraft {
                data_scope: self.data_scope,
                dept_ids: self.dept_ids,
                menu_ids: self.menu_ids,
                tool_ids: self.tool_ids,
            },
        )
    }
}

/// 菜单与工具授权提交。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantsRequest {
    #[serde(default, deserialize_with = "id_json::deserialize_ids")]
    menu_ids: Vec<i64>,
    #[serde(default, deserialize_with = "id_json::deserialize_ids")]
    tool_ids: Vec<i64>,
}

/// 数据范围提交。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataScopeRequest {
    data_scope: String,
    #[serde(default, deserialize_with = "id_json::deserialize_ids")]
    dept_ids: Vec<i64>,
}

fn default_status() -> i16 {
    1
}

fn default_data_scope() -> String {
    "self".to_string()
}

/// 角色列表：GET /api/v1/system/roles
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let views = role_service(&state).list(&caller).await?;
    let list: Vec<Value> = views.into_iter().map(role_view_json).collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}

/// 新增角色：POST /api/v1/system/roles
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<RoleCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let (draft, config) = req.into_draft();
    let role = role_service(&state)
        .create(&caller, &draft, &config)
        .await?;
    Ok(Json(ApiResponse::ok(role_json(role))))
}

/// 编辑角色：PUT /api/v1/system/roles/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<RoleUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let (draft, config) = req.into_draft();
    let role = role_service(&state)
        .update(&caller, id, &draft, &config)
        .await?;
    Ok(Json(ApiResponse::ok(role_json(role))))
}

/// 新建角色候选配置：GET /api/v1/system/roles/config-options
pub async fn config_options(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let options = role_service(&state).config_options(&caller).await?;
    Ok(Json(ApiResponse::ok(config_options_json(options))))
}

/// 删除角色：DELETE /api/v1/system/roles/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    role_service(&state).delete(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 授权配置：GET /api/v1/system/roles/{id}/grants
pub async fn grants(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let view = role_service(&state).grants(&caller, id).await?;
    Ok(Json(ApiResponse::ok(grants_json(view))))
}

/// 保存授权：PUT /api/v1/system/roles/{id}/grants
pub async fn replace_grants(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<GrantsRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    role_service(&state)
        .replace_grants(&caller, id, &req.menu_ids, &req.tool_ids)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 保存数据范围：PUT /api/v1/system/roles/{id}/data-scope
pub async fn save_data_scope(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<DataScopeRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let role = role_service(&state)
        .save_data_scope(&caller, id, &req.data_scope, &req.dept_ids)
        .await?;
    Ok(Json(ApiResponse::ok(role_json(role))))
}

fn role_service(state: &AppState) -> RoleService<'_> {
    RoleService::new(
        state.repos.roles.as_ref(),
        state.repos.menus.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.depts.as_ref(),
    )
}

fn role_json(role: Role) -> Value {
    json!({
        "id": id_json::id_text(role.id),
        "code": role.code,
        "name": role.name,
        "dataScope": role.data_scope,
        "status": role.status,
        "remark": role.remark,
        "createdAt": unix_millis(role.created_at),
        "updatedAt": unix_millis(role.updated_at),
    })
}

fn role_view_json(view: RoleView) -> Value {
    let mut value = role_json(view.role);
    if let Value::Object(map) = &mut value {
        map.insert("menuCount".into(), json!(view.menu_count));
        map.insert("toolCount".into(), json!(view.tool_count));
        map.insert("editable".into(), json!(view.editable));
    }
    value
}

fn grants_json(view: RoleGrantsView) -> Value {
    json!({
        "role": role_json(view.role),
        "editable": view.editable,
        "menus": view.menus.into_iter().map(menu_node_json).collect::<Vec<Value>>(),
        "menuIds": view.menu_ids.into_iter().map(id_json::id_text).collect::<Vec<String>>(),
        "toolIds": view.tool_ids.into_iter().map(id_json::id_text).collect::<Vec<String>>(),
        "deptTree": view.dept_tree.into_iter().map(super::dept::dept_node_json).collect::<Vec<Value>>(),
        "deptIds": view.dept_ids.into_iter().map(id_json::id_text).collect::<Vec<String>>(),
    })
}

fn config_options_json(options: RoleConfigOptions) -> Value {
    json!({
        "menus": options.menus.into_iter().map(menu_node_json).collect::<Vec<Value>>(),
        "deptTree": options.dept_tree.into_iter().map(super::dept::dept_node_json).collect::<Vec<Value>>(),
    })
}

fn menu_node_json(node: MenuGrantNode) -> Value {
    json!({
        "id": id_json::id_text(node.id),
        "pid": id_json::opt_id_text(node.pid),
        "type": node.kind,
        "name": node.name,
        "title": node.title,
        "toolId": id_json::opt_id_text(node.tool_id),
        "children": node.children.into_iter().map(menu_node_json).collect::<Vec<Value>>(),
    })
}
