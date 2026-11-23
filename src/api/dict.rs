use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::domain::{DictItem, DictType};
use crate::error::AppError;
use crate::service::dict::{DictItemDraft, DictService, DictTypeDraft};
use crate::shared::{id_json, response::ApiResponse, time::unix_millis};
use crate::state::AppState;

/// 字典项消费查询：按字典编码返回启用项
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictQuery {
    code: Option<String>,
}

/// 管理端字典项查询：按字典类型 id 返回全部项
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictItemQuery {
    type_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictTypeRequest {
    code: String,
    name: String,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    remark: Option<String>,
}

impl DictTypeRequest {
    fn into_draft(self) -> DictTypeDraft {
        DictTypeDraft {
            code: self.code,
            name: self.name,
            status: self.status,
            remark: self.remark,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictItemRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    type_id: i64,
    label: String,
    value: String,
    #[serde(default)]
    sort: i32,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    remark: Option<String>,
}

impl DictItemRequest {
    fn into_draft(self) -> DictItemDraft {
        DictItemDraft {
            type_id: self.type_id,
            label: self.label,
            value: self.value,
            sort: self.sort,
            status: self.status,
            remark: self.remark,
        }
    }
}

fn default_status() -> i16 {
    1
}

/// 字典类型列表：GET /api/v1/system/dict-types
pub async fn list_types(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let types = DictService::new(state.repos.dicts.as_ref())
        .list_types()
        .await?;
    let list: Vec<Value> = types.into_iter().map(dict_type_json).collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}

/// 新增字典类型：POST /api/v1/system/dict-types
pub async fn create_type(
    State(state): State<AppState>,
    Json(req): Json<DictTypeRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let created = DictService::new(state.repos.dicts.as_ref())
        .create_type(&req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(dict_type_json(created))))
}

/// 编辑字典类型：PUT /api/v1/system/dict-types/{id}
pub async fn update_type(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<DictTypeRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let updated = DictService::new(state.repos.dicts.as_ref())
        .update_type(id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(dict_type_json(updated))))
}

/// 删除字典类型（级联删除字典项）：DELETE /api/v1/system/dict-types/{id}
pub async fn delete_type(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    DictService::new(state.repos.dicts.as_ref())
        .delete_type(id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 全部启用字典（按字典编码聚合）：GET /api/v1/system/dicts/bundle
pub async fn bundle(State(state): State<AppState>) -> Result<Json<ApiResponse<Value>>, AppError> {
    let entries = DictService::new(state.repos.dicts.as_ref())
        .list_enabled_entries()
        .await?;
    let mut bundle: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for entry in entries {
        bundle
            .entry(entry.type_code)
            .or_default()
            .push(dict_item_json(entry.item));
    }
    Ok(Json(ApiResponse::ok(json!(bundle))))
}

/// 字典项消费入口：GET /api/v1/system/dicts?code=gender
pub async fn list_by_code(
    State(state): State<AppState>,
    Query(query): Query<DictQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let items = DictService::new(state.repos.dicts.as_ref())
        .list_by_code(query.code.as_deref())
        .await?;
    let list: Vec<Value> = items.into_iter().map(dict_item_json).collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}

/// 管理端字典项列表：GET /api/v1/system/dict-items?typeId=1
pub async fn list_items(
    State(state): State<AppState>,
    Query(query): Query<DictItemQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let type_id = query
        .type_id
        .ok_or_else(|| AppError::BadRequest("字典类型 id 不能为空".into()))?;
    let items = DictService::new(state.repos.dicts.as_ref())
        .list_items(type_id)
        .await?;
    let list: Vec<Value> = items.into_iter().map(dict_item_json).collect();
    Ok(Json(ApiResponse::ok(json!(list))))
}

/// 新增字典项：POST /api/v1/system/dict-items
pub async fn create_item(
    State(state): State<AppState>,
    Json(req): Json<DictItemRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let created = DictService::new(state.repos.dicts.as_ref())
        .create_item(&req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(dict_item_json(created))))
}

/// 编辑字典项：PUT /api/v1/system/dict-items/{id}
pub async fn update_item(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<DictItemRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let updated = DictService::new(state.repos.dicts.as_ref())
        .update_item(id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(dict_item_json(updated))))
}

/// 删除字典项：DELETE /api/v1/system/dict-items/{id}
pub async fn delete_item(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    DictService::new(state.repos.dicts.as_ref())
        .delete_item(id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

fn dict_type_json(entry: DictType) -> Value {
    json!({
        "id": id_json::id_text(entry.id),
        "code": entry.code,
        "name": entry.name,
        "status": entry.status,
        "remark": entry.remark,
        "itemCount": entry.item_count,
        "createdAt": unix_millis(entry.created_at),
        "updatedAt": unix_millis(entry.updated_at),
    })
}

fn dict_item_json(entry: DictItem) -> Value {
    json!({
        "id": id_json::id_text(entry.id),
        "typeId": id_json::id_text(entry.type_id),
        "label": entry.label,
        "value": entry.value,
        "sort": entry.sort,
        "status": entry.status,
        "remark": entry.remark,
        "createdAt": unix_millis(entry.created_at),
        "updatedAt": unix_millis(entry.updated_at),
    })
}
