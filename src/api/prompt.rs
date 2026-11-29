use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::{PromptDraft, PromptQuery};
use crate::error::AppError;
use crate::service::prompt::PromptService;
use crate::service::view;
use crate::state::AppState;
use crate::utils::response::ApiResponse;

/// 提示词新增 / 编辑入参；编辑时 `versionNo` 必填。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRequest {
    #[serde(default)]
    code: Option<String>,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    system_content: String,
    #[serde(default)]
    user_content: String,
    #[serde(default)]
    custom_variables: BTreeMap<String, String>,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    version_no: Option<i32>,
}

impl PromptRequest {
    fn into_draft(self) -> PromptDraft {
        PromptDraft {
            code: self.code,
            name: self.name,
            description: self.description,
            system_content: self.system_content,
            user_content: self.user_content,
            custom_variables: self.custom_variables,
            status: self.status,
        }
    }
}

fn default_status() -> i16 {
    1
}

/// 列表筛选参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptListQuery {
    keyword: Option<String>,
    status: Option<i16>,
}

/// 启停入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptStatusRequest {
    status: i16,
}

/// 回滚入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRollbackRequest {
    version_no: i32,
}

fn service(state: &AppState) -> PromptService<'_> {
    PromptService::new(
        state.repos.prompts.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.users.as_ref(),
        state.repos.depts.as_ref(),
        state.repos.posts.as_ref(),
        state.config.llm.eval.clone(),
    )
}

/// 提示词列表：GET /api/v1/system/prompts
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<PromptListQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let query = PromptQuery {
        keyword: params.keyword,
        status: params.status,
    };
    let prompts = service(&state).list(&caller, &query).await?;
    let data: Vec<Value> = prompts.iter().map(view::prompt_summary_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 新增提示词：POST /api/v1/system/prompts
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<PromptRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state).create(&caller, &req.into_draft()).await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 提示词详情：GET /api/v1/system/prompts/{id}
pub async fn get(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state).get(&caller, id).await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 编辑提示词：PUT /api/v1/system/prompts/{id}
pub async fn update(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<PromptRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let version_no = req
        .version_no
        .ok_or_else(|| AppError::BadRequest("缺少提示词版本号".into()))?;
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state)
        .update(&caller, id, version_no, &req.into_draft())
        .await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 删除提示词：DELETE /api/v1/system/prompts/{id}
pub async fn delete(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state).delete(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 设为默认：PUT /api/v1/system/prompts/{id}/default
pub async fn set_default(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let outcome = service(&state).set_default(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!({
        "prompt": view::prompt_json(&outcome.prompt),
        "warnings": outcome.warnings,
    }))))
}

/// 启停：PUT /api/v1/system/prompts/{id}/status
pub async fn set_status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<PromptStatusRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state).set_status(&caller, id, req.status).await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 版本历史：GET /api/v1/system/prompts/{id}/versions
pub async fn versions(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let versions = service(&state).versions(&caller, id).await?;
    let data: Vec<Value> = versions.iter().map(view::prompt_version_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 回滚：POST /api/v1/system/prompts/{id}/rollback
pub async fn rollback(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<PromptRollbackRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state)
        .rollback(&caller, id, req.version_no)
        .await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 内置变量元数据：GET /api/v1/system/prompts/variables
pub async fn variables(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let variables = service(&state).variables(&caller).await?;
    let data: Vec<Value> = variables
        .iter()
        .map(|variable| {
            json!({
                "name": variable.name,
                "label": variable.label,
                "example": variable.example,
                "source": match variable.source {
                    crate::domain::VariableSource::User => "user",
                    crate::domain::VariableSource::Time => "time",
                },
                "systemAllowed": variable.system_allowed,
                "description": variable.description,
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 预览：POST /api/v1/system/prompts/preview
pub async fn preview(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<PromptRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let outcome = service(&state).preview(&caller, &req.into_draft()).await?;
    Ok(Json(ApiResponse::ok(json!({
        "system": outcome.system,
        "user": outcome.user,
        "systemTokens": outcome.system_tokens,
        "userTokens": outcome.user_tokens,
        "variables": outcome.variables.iter().map(|variable| json!({
            "name": variable.name,
            "label": variable.label,
            "value": variable.value,
            "custom": variable.custom,
            "systemAllowed": variable.system_allowed,
        })).collect::<Vec<_>>(),
    }))))
}

/// 显式评测：POST /api/v1/system/prompts/{id}/eval
///
/// 同步调用真实模型；报告归档后供切换默认时做门禁校验。
pub async fn eval(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let service = service(&state);
    service.ensure_eval(&caller).await?;
    let Some(model) = state.llm.clone() else {
        return Err(AppError::BadRequest("模型调用未启用，无法运行评测".into()));
    };
    let (prompt, version, rendered) = service.render_current(&caller, id).await?;
    let report = crate::service::llm::eval::run_eval(&state.config.llm, model, &rendered)
        .await
        .map_err(|error| AppError::BadRequest(format!("评测执行失败：{error}")))?;
    let archived = service
        .save_eval(&caller, &prompt, &version, &report)
        .await?;
    Ok(Json(ApiResponse::ok(view::prompt_eval_json(&archived))))
}

/// 评测历史：GET /api/v1/system/prompts/{id}/evals
pub async fn evals(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let reports = service(&state).eval_history(&caller, id).await?;
    let data: Vec<Value> = reports.iter().map(view::prompt_eval_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}
