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
use crate::service::prompt::{PromptPatch, PromptService};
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
    #[serde(default, deserialize_with = "deserialize_present_id")]
    post_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_present")]
    tool_whitelist: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "deserialize_present")]
    output_schema: Option<Option<Value>>,
    #[serde(default)]
    tool_mode: Option<String>,
    #[serde(default = "default_status")]
    status: i16,
    #[serde(default)]
    version_no: Option<i32>,
}

/// 区分字段缺失与显式 null：缺失保留原值，null 表示清空。
fn deserialize_present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

/// 岗位 id 入参：兼容数字与数字字符串，同时区分缺失与显式 null。
fn deserialize_present_id<'de, D>(deserializer: D) -> Result<Option<Option<i64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum IdValue {
        Number(i64),
        Text(String),
    }

    match Option::<IdValue>::deserialize(deserializer)? {
        None => Ok(Some(None)),
        Some(IdValue::Number(value)) => Ok(Some(Some(value))),
        Some(IdValue::Text(value)) if value.trim().is_empty() => Ok(Some(None)),
        Some(IdValue::Text(value)) => value
            .parse::<i64>()
            .map(|value| Some(Some(value)))
            .map_err(serde::de::Error::custom),
    }
}

impl PromptRequest {
    fn into_draft(self) -> Result<PromptDraft, AppError> {
        Ok(self.into_patch()?.draft)
    }

    fn into_patch(self) -> Result<PromptPatch, AppError> {
        let PromptRequest {
            code,
            name,
            description,
            system_content,
            user_content,
            custom_variables,
            post_id,
            tool_whitelist,
            output_schema,
            tool_mode,
            status,
            version_no: _,
        } = self;
        let tool_mode = match tool_mode.as_deref() {
            None => None,
            Some(value) => Some(crate::domain::ToolMode::parse(value).ok_or_else(|| {
                AppError::bad_request("prompt.tool_mode_invalid", "工具策略只能是 auto 或 none")
            })?),
        };
        Ok(PromptPatch {
            draft: PromptDraft {
                code,
                name,
                description,
                system_content,
                user_content,
                custom_variables,
                post_id: post_id.flatten(),
                tool_whitelist: tool_whitelist.clone().flatten(),
                output_schema: output_schema.clone().flatten(),
                tool_mode: tool_mode.unwrap_or_default(),
                status,
            },
            post_id,
            tool_whitelist,
            output_schema,
            tool_mode,
        })
    }
}

/// 岗位草稿生成入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptGenerateRequest {
    #[serde(deserialize_with = "crate::utils::id_json::deserialize_id")]
    post_id: i64,
    #[serde(default)]
    template_code: Option<String>,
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

/// 灰度入参：目标版本、可选对照版本与比例。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptReleaseRequest {
    version_no: i32,
    #[serde(default)]
    baseline_version_no: Option<i32>,
    percent: i16,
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
    let prompt = service(&state).create(&caller, &req.into_draft()?).await?;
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
        .ok_or_else(|| AppError::bad_request("prompt.version_missing", "缺少提示词版本号"))?;
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state)
        .update(&caller, id, version_no, req.into_patch()?)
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

/// 开启 / 调整灰度：PUT /api/v1/system/prompts/{id}/release
pub async fn set_release(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<PromptReleaseRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state)
        .start_release(
            &caller,
            id,
            req.version_no,
            req.baseline_version_no,
            req.percent,
        )
        .await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 停止灰度：DELETE /api/v1/system/prompts/{id}/release
pub async fn stop_release(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state).stop_release(&caller, id).await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 灰度转正：POST /api/v1/system/prompts/{id}/release/promote
pub async fn promote_release(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state).promote_release(&caller, id).await?;
    Ok(Json(ApiResponse::ok(view::prompt_json(&prompt))))
}

/// 一键回滚：POST /api/v1/system/prompts/{id}/release/rollback
pub async fn rollback_release(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let prompt = service(&state).rollback_release(&caller, id).await?;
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
    let outcome = service(&state).preview(&caller, &req.into_draft()?).await?;
    Ok(Json(ApiResponse::ok(json!({
        "system": outcome.system,
        "user": outcome.user,
        "systemTokens": outcome.system_tokens,
        "userTokens": outcome.user_tokens,
        "outputSchema": outcome.output_schema,
        "toolMode": outcome.tool_mode.as_str(),
        "variables": outcome.variables.iter().map(|variable| json!({
            "name": variable.name,
            "label": variable.label,
            "value": variable.value,
            "custom": variable.custom,
            "systemAllowed": variable.system_allowed,
        })).collect::<Vec<_>>(),
    }))))
}

/// 岗位草稿：POST /api/v1/system/prompts/generate
pub async fn generate(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<PromptGenerateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let outcome = service(&state)
        .generate(&caller, req.post_id, req.template_code.as_deref())
        .await?;
    let candidates: Vec<Value> = outcome
        .candidates
        .iter()
        .map(|candidate| {
            json!({
                "code": candidate.template.code,
                "name": candidate.template.name,
                "summary": candidate.template.summary,
                "score": candidate.score,
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(json!({
        "post": {
            "id": crate::utils::id_json::id_text(outcome.post.id),
            "name": outcome.post.name,
            "description": outcome.post.description,
        },
        "candidates": candidates,
        "draft": view::prompt_draft_json(&outcome.draft),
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
        return Err(AppError::bad_request(
            "llm.disabled",
            "模型调用未启用，无法运行评测",
        ));
    };
    let (prompt, version, rendered) = service.render_current(&caller, id).await?;
    let report = crate::service::llm::eval::run_eval(&state.config.llm, model, &rendered)
        .await
        .map_err(|error| {
            AppError::bad_request("common.invalid_param", format!("评测执行失败：{error}"))
        })?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(value: Value) -> PromptPatch {
        serde_json::from_value::<PromptRequest>(value)
            .unwrap()
            .into_patch()
            .unwrap()
    }

    #[test]
    fn patch_distinguishes_absent_null_and_value() {
        let absent = parse(json!({ "name": "助手" }));
        assert_eq!(absent.post_id, None, "缺失表示保留原值");
        assert_eq!(absent.tool_whitelist, None);
        assert_eq!(absent.draft.post_id, None);

        let cleared = parse(json!({ "name": "助手", "postId": null, "toolWhitelist": null }));
        assert_eq!(cleared.post_id, Some(None), "显式 null 表示清空");
        assert_eq!(cleared.tool_whitelist, Some(None));
        assert_eq!(cleared.draft.post_id, None);

        let set = parse(json!({
            "name": "助手",
            "postId": 9,
            "toolWhitelist": ["user.*"]
        }));
        assert_eq!(set.post_id, Some(Some(9)));
        assert_eq!(set.tool_whitelist, Some(Some(vec!["user.*".to_string()])));
        assert_eq!(set.draft.post_id, Some(9));
        assert_eq!(set.draft.tool_whitelist, Some(vec!["user.*".to_string()]));

        let empty = parse(json!({ "name": "助手", "toolWhitelist": [] }));
        assert_eq!(empty.tool_whitelist, Some(Some(Vec::new())));

        let text_id = parse(json!({ "name": "助手", "postId": "9" }));
        assert_eq!(text_id.post_id, Some(Some(9)), "雪花 id 兼容字符串");
    }

    #[test]
    fn output_contract_patch_distinguishes_absent_null_and_value() {
        let absent = parse(json!({ "name": "助手" }));
        assert_eq!(absent.output_schema, None, "缺失表示保留原值");
        assert_eq!(absent.tool_mode, None);
        assert_eq!(absent.draft.tool_mode, crate::domain::ToolMode::Auto);

        let cleared = parse(json!({ "name": "助手", "outputSchema": null }));
        assert_eq!(cleared.output_schema, Some(None), "显式 null 表示清空");

        let set = parse(json!({
            "name": "助手",
            "outputSchema": { "type": "object" },
            "toolMode": "none"
        }));
        assert_eq!(set.output_schema, Some(Some(json!({ "type": "object" }))));
        assert_eq!(set.tool_mode, Some(crate::domain::ToolMode::None));
        assert_eq!(set.draft.tool_mode, crate::domain::ToolMode::None);

        let invalid = serde_json::from_value::<PromptRequest>(json!({
            "name": "助手",
            "toolMode": "required"
        }))
        .unwrap()
        .into_patch();
        assert!(invalid.is_err(), "未知工具策略应被拒绝");
    }

    #[test]
    fn generate_request_accepts_text_id() {
        let request: PromptGenerateRequest =
            serde_json::from_value(json!({ "postId": "9" })).unwrap();
        assert_eq!(request.post_id, 9);
    }
}
