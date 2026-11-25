use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::Value;

use crate::auth::CurrentUser;
use crate::domain::ConfigPageQuery;
use crate::error::AppError;
use crate::service::config::{
    ConfigDraft, ConfigEditDraft, ConfigService, config_json, config_page_json,
};
use crate::shared::response::ApiResponse;
use crate::state::AppState;

/// 参数清单查询：按参数键 / 名称模糊筛选，可按状态过滤。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ConfigListParams {
    page: Option<i64>,
    page_size: Option<i64>,
    keyword: Option<String>,
    status: Option<i16>,
}

/// 新增参数入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigCreateRequest {
    key: String,
    name: String,
    #[serde(default)]
    value: String,
    #[serde(default)]
    remark: Option<String>,
    #[serde(default = "default_status")]
    status: i16,
}

impl ConfigCreateRequest {
    fn into_draft(self) -> ConfigDraft {
        ConfigDraft {
            key: self.key,
            name: self.name,
            value: self.value,
            remark: self.remark,
            status: self.status,
        }
    }
}

/// 编辑参数入参：参数键不可修改。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigUpdateRequest {
    name: String,
    #[serde(default)]
    value: String,
    #[serde(default)]
    remark: Option<String>,
    #[serde(default = "default_status")]
    status: i16,
}

impl ConfigUpdateRequest {
    fn into_draft(self) -> ConfigEditDraft {
        ConfigEditDraft {
            name: self.name,
            value: self.value,
            remark: self.remark,
            status: self.status,
        }
    }
}

fn default_status() -> i16 {
    1
}

fn config_service(state: &AppState) -> ConfigService<'_> {
    ConfigService::new(
        state.repos.configs.as_ref(),
        state.repos.tools.as_ref(),
        state.cache.as_ref(),
    )
}

/// 参数清单：GET /api/v1/system/configs
pub async fn page(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<ConfigListParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let query = ConfigPageQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: params.page_size.unwrap_or(10).clamp(1, 100),
        keyword: params
            .keyword
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        status: params.status,
    };
    let result = config_service(&state).page(&caller, &query).await?;
    Ok(Json(ApiResponse::ok(config_page_json(&result))))
}

/// 按 key 查询启用中的参数：GET /api/v1/system/configs/{key}
pub async fn get_by_key(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(key): Path<String>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let item = config_service(&state).get_by_key(&caller, &key).await?;
    Ok(Json(ApiResponse::ok(config_json(&item))))
}

/// 新增参数：POST /api/v1/system/configs
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<ConfigCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let item = config_service(&state)
        .create(&caller, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(config_json(&item))))
}

/// 编辑参数：PUT /api/v1/system/configs/{id}（参数键不可修改）
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<ConfigUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let item = config_service(&state)
        .update(&caller, id, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(config_json(&item))))
}

/// 删除参数：DELETE /api/v1/system/configs/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    config_service(&state).delete(&caller, id).await?;
    Ok(Json(ApiResponse::ok(Value::Null)))
}
