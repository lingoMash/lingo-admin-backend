use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::Menu;
use crate::error::AppError;
use crate::service::menu::{MenuDraft, MenuService};
use crate::shared::{id_json, response::ApiResponse};
use crate::state::AppState;

/// 菜单节点新增 / 编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuRequest {
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    pid: Option<i64>,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    title: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    component_path: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    sort: i32,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    tool_id: Option<i64>,
    #[serde(default)]
    meta: Option<Value>,
    #[serde(default = "default_status")]
    status: i16,
}

impl MenuRequest {
    fn into_draft(self) -> MenuDraft {
        MenuDraft {
            pid: self.pid,
            kind: self.kind,
            name: self.name,
            title: self.title,
            path: self.path,
            component_path: self.component_path,
            icon: self.icon,
            sort: self.sort,
            tool_id: self.tool_id,
            meta: self.meta,
            status: self.status,
        }
    }
}

fn default_status() -> i16 {
    1
}

/// 菜单管理列表：GET /api/v1/system/menus（目录 / 菜单 / 按钮全量节点）
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let menus = MenuService::new(state.repos.menus.as_ref(), state.repos.tools.as_ref())
        .list(&caller)
        .await?;
    let list: Vec<Value> = menus.into_iter().map(menu_json).collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}

/// 新增菜单节点：POST /api/v1/system/menus
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<MenuRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let created = MenuService::new(state.repos.menus.as_ref(), state.repos.tools.as_ref())
        .create(&caller, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(menu_json(created))))
}

/// 编辑菜单节点：PUT /api/v1/system/menus/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<MenuRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let updated = MenuService::new(state.repos.menus.as_ref(), state.repos.tools.as_ref())
        .update(&caller, id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(menu_json(updated))))
}

/// 删除菜单节点：DELETE /api/v1/system/menus/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    MenuService::new(state.repos.menus.as_ref(), state.repos.tools.as_ref())
        .delete(&caller, id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

fn menu_json(menu: Menu) -> Value {
    json!({
        "id": id_json::id_text(menu.id),
        "pid": id_json::opt_id_text(menu.pid),
        "type": menu.kind,
        "name": menu.name,
        "title": menu.title,
        "path": menu.path,
        "componentPath": menu.component_path,
        "icon": menu.icon,
        "sort": menu.sort,
        "toolId": id_json::opt_id_text(menu.tool_id),
        "meta": menu.meta,
        "status": menu.status,
        "menuType": if menu.kind == "dir" { "dir" } else { "page" },
        "order": menu.sort,
        "requiresAuth": true,
    })
}
