use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::service::storage_admin::{StorageDraft, StorageService, setting_json, storage_json};
use crate::shared::response::ApiResponse;
use crate::state::AppState;

/// 存储连接新增 / 编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRequest {
    name: String,
    /// local | s3
    driver: String,
    #[serde(default)]
    root_path: Option<String>,
    #[serde(default)]
    endpoint: Option<String>,
    #[serde(default)]
    region: Option<String>,
    #[serde(default)]
    bucket: Option<String>,
    #[serde(default)]
    access_key: Option<String>,
    /// 编辑时留空表示保持原值
    #[serde(default)]
    secret_key: Option<String>,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    remark: Option<String>,
}

fn default_status() -> i16 {
    1
}

impl StorageRequest {
    fn into_draft(self) -> StorageDraft {
        StorageDraft {
            name: self.name,
            driver: self.driver,
            root_path: self.root_path,
            endpoint: self.endpoint,
            region: self.region,
            bucket: self.bucket,
            access_key: self.access_key,
            secret_key: self.secret_key,
            status: self.status,
            remark: self.remark,
        }
    }
}

/// 全局上传设置入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSettingsRequest {
    /// 单文件上传上限（MB）
    max_upload_mb: i64,
}

/// 全局上传设置：GET /api/v1/system/storages/settings
pub async fn settings(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let setting = service(&state).settings(&caller).await?;
    Ok(Json(ApiResponse::ok(setting_json(&setting))))
}

/// 修改全局上传设置：PUT /api/v1/system/storages/settings
pub async fn save_settings(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<StorageSettingsRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let setting = service(&state)
        .save_settings(&caller, req.max_upload_mb)
        .await?;
    Ok(Json(ApiResponse::ok(setting_json(&setting))))
}

/// 存储连接清单：GET /api/v1/system/storages
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let storages = service(&state).list(&caller).await?;
    let data: Vec<Value> = storages.iter().map(storage_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 新增存储连接：POST /api/v1/system/storages
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<StorageRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let storage = service(&state).create(&caller, &req.into_draft()).await?;
    Ok(Json(ApiResponse::ok(storage_json(&storage))))
}

/// 编辑存储连接：PUT /api/v1/system/storages/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<StorageRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let storage = service(&state)
        .update(&caller, id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(storage_json(&storage))))
}

/// 删除存储连接：DELETE /api/v1/system/storages/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state).delete(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 设为默认连接：PUT /api/v1/system/storages/{id}/default
pub async fn set_default(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let storage = service(&state).set_default(&caller, id).await?;
    Ok(Json(ApiResponse::ok(storage_json(&storage))))
}

/// 测试连接：POST /api/v1/system/storages/{id}/test
pub async fn test(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state).test(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!({ "ok": true }))))
}

fn service(state: &AppState) -> StorageService<'_> {
    StorageService::new(
        state.repos.storages.as_ref(),
        state.repos.tools.as_ref(),
        state.storage_policy.as_ref(),
    )
}
