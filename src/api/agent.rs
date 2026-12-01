use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::llm::{Agent, AgentDraft, AgentVersion, AgentVersionDraft};
use crate::error::AppError;
use crate::service::llm::agent::AgentService;
use crate::state::AppState;
use crate::utils::id_json;
use crate::utils::response::ApiResponse;
use crate::utils::time::unix_millis;

/// Agent 创建入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCreateRequest {
    code: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
}

/// Agent 版本创建入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentVersionCreateRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    prompt_version_id: i64,
    #[serde(default)]
    tool_whitelist: Option<Vec<String>>,
    #[serde(default, deserialize_with = "id_json::deserialize_ids")]
    kb_space_ids: Vec<i64>,
    #[serde(default)]
    model_config: Value,
}

/// 回滚入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRollbackRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    version_id: i64,
}

fn service(state: &AppState) -> AgentService<'_> {
    AgentService::new(
        state.repos.agents.as_ref(),
        state.repos.prompts.as_ref(),
        state.repos.tools.as_ref(),
        Some(state.audit.as_ref()),
    )
}

/// Agent 列表：GET /api/v1/llm/agents
pub async fn list(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let agents = service(&state).list(&caller).await?;
    let data: Vec<Value> = agents.iter().map(agent_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 创建 Agent：POST /api/v1/llm/agents
pub async fn create(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<AgentCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let agent = service(&state)
        .create(
            &caller,
            &AgentDraft {
                code: req.code,
                name: req.name,
                description: req.description,
            },
        )
        .await?;
    Ok(Json(ApiResponse::ok(agent_json(&agent))))
}

/// Agent 详情：GET /api/v1/llm/agents/{id}
pub async fn get(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let agent = service(&state).get(&caller, id).await?;
    Ok(Json(ApiResponse::ok(agent_json(&agent))))
}

/// 版本列表：GET /api/v1/llm/agents/{id}/versions
pub async fn versions(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let versions = service(&state).versions(&caller, id).await?;
    let data: Vec<Value> = versions.iter().map(version_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 创建草稿版本：POST /api/v1/llm/agents/{id}/versions
pub async fn create_version(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<AgentVersionCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let version = service(&state)
        .create_version(
            &caller,
            id,
            &AgentVersionDraft {
                prompt_version_id: req.prompt_version_id,
                tool_whitelist: req.tool_whitelist,
                kb_space_ids: (!req.kb_space_ids.is_empty()).then_some(req.kb_space_ids),
                model_config: req.model_config,
            },
        )
        .await?;
    Ok(Json(ApiResponse::ok(version_json(&version))))
}

/// 发布版本：POST /api/v1/llm/agents/{id}/versions/{vid}/publish
pub async fn publish(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((id, version_id)): Path<(i64, i64)>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let agent = service(&state).publish(&caller, id, version_id).await?;
    Ok(Json(ApiResponse::ok(agent_json(&agent))))
}

/// 回滚：POST /api/v1/llm/agents/{id}/rollback
pub async fn rollback(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<AgentRollbackRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let agent = service(&state)
        .rollback(&caller, id, req.version_id)
        .await?;
    Ok(Json(ApiResponse::ok(agent_json(&agent))))
}

/// 停用：POST /api/v1/llm/agents/{id}/disable
pub async fn disable(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let agent = service(&state).disable(&caller, id).await?;
    Ok(Json(ApiResponse::ok(agent_json(&agent))))
}

/// Agent JSON。
fn agent_json(agent: &Agent) -> Value {
    json!({
        "id": id_json::id_text(agent.id),
        "code": agent.code,
        "name": agent.name,
        "description": agent.description,
        "status": agent.status.as_i16(),
        "statusName": agent.status.label(),
        "currentVersionId": id_json::opt_id_text(agent.current_version_id),
        "createdAt": unix_millis(agent.created_at),
        "updatedAt": unix_millis(agent.updated_at),
    })
}

/// Agent 版本 JSON。
fn version_json(version: &AgentVersion) -> Value {
    json!({
        "id": id_json::id_text(version.id),
        "agentId": id_json::id_text(version.agent_id),
        "versionNo": version.version_no,
        "promptVersionId": id_json::id_text(version.prompt_version_id),
        "toolWhitelist": version.tool_whitelist,
        "kbSpaceIds": version.kb_space_ids.as_ref().map(|ids| ids.iter().map(|id| id_json::id_text(*id)).collect::<Vec<_>>()),
        "modelConfig": version.model_config,
        "status": version.status.as_i16(),
        "publishedAt": version.published_at.map(unix_millis),
        "createdAt": unix_millis(version.created_at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_request_accepts_text_ids() {
        let request: AgentVersionCreateRequest = serde_json::from_value(json!({
            "promptVersionId": "42",
            "toolWhitelist": ["kb.search"],
            "kbSpaceIds": ["1", 2],
            "modelConfig": {"temperature": 0.2}
        }))
        .unwrap();
        assert_eq!(request.prompt_version_id, 42);
        assert_eq!(request.tool_whitelist.unwrap(), vec!["kb.search"]);
        assert_eq!(request.kb_space_ids, vec![1, 2]);
        assert_eq!(request.model_config["temperature"], 0.2);
    }
}
