//! LLM 模型调用入口：状态查询与在线测试（仅超级管理员）。

use std::collections::HashMap;
use std::time::Duration;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use chrono::{Duration as ChronoDuration, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::Storage;
use crate::domain::llm::{
    ChatMessage, ChatRequest, MemoryScopeKind, ModelError, ModelErrorKind, Role, RunQuery,
    RunStatus, RunSummary, UsageGroupBy, UsageQuery, collect,
};
use crate::error::AppError;
use crate::service::file::signed_url;
use crate::state::AppState;
use crate::utils::response::ApiResponse;
use crate::utils::{id_json, time};

/// 一次链接刷新允许的文件数量上限。
const MAX_LINK_REFRESH: usize = 50;

/// 附件链接刷新请求。
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AttachmentLinksRequest {
    /// 需要刷新签名链接的文件 id（字符串契约）
    pub file_ids: Vec<String>,
}

/// 在线测试请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRequest {
    /// 用户输入
    pub prompt: String,
    /// 覆盖系统提示；缺省使用 `llm.system_prompt`
    #[serde(default)]
    pub system: Option<String>,
    /// 覆盖默认模型
    #[serde(default)]
    pub model: Option<String>,
}

/// 模型调用状态：GET /api/v1/system/llm/status
///
/// 只返回提供方与默认模型，不暴露端点与密钥环境变量。
pub async fn status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    ensure_super(&state, current.id).await?;

    let data = match state.llm.as_ref() {
        Some(model) => {
            let models: Vec<Value> = state
                .llm_catalog
                .as_ref()
                .map(|catalog| {
                    catalog
                        .list()
                        .iter()
                        .map(|spec| {
                            json!({
                                "name": spec.name,
                                "provider": spec.provider_or(model.provider()),
                                "priceInputMicros": spec.price_input_micros,
                                "priceOutputMicros": spec.price_output_micros,
                                "fallbackOrder": spec.fallback_order,
                                "enabled": spec.enabled,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "enabled": true,
                "provider": model.provider(),
                "model": model.model(),
                "models": models,
            })
        }
        None => json!({ "enabled": false, "models": [] }),
    };
    Ok(Json(ApiResponse::ok(data)))
}

/// 在线测试：POST /api/v1/system/llm/test
///
/// 直接走一次非流式聚合调用，用于验证端点、密钥与模型是否可用。
pub async fn test(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<TestRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    ensure_super(&state, current.id).await?;

    if req.prompt.trim().is_empty() {
        return Err(AppError::bad_request(
            "llm.prompt_required",
            "prompt 不能为空",
        ));
    }

    let model = state
        .llm
        .as_ref()
        .ok_or_else(|| AppError::bad_request("llm.disabled", "LLM 能力未启用"))?;

    let system = req.system.or_else(|| {
        let prompt = state.config.llm.system_prompt.trim();
        (!prompt.is_empty()).then(|| prompt.to_string())
    });
    let requested = req.model.clone();
    let request = ChatRequest {
        model: req.model,
        system,
        messages: vec![ChatMessage {
            role: Role::User,
            content: req.prompt,
        }],
        temperature: None,
        max_tokens: None,
        tools: Vec::new(),
        rounds: Vec::new(),
    };

    let timeout = Duration::from_secs(state.config.llm.timeout_seconds.max(1));
    let stream = model.stream(request).await.map_err(llm_error)?;
    let completion = tokio::time::timeout(timeout, collect(stream))
        .await
        .map_err(|_| AppError::Internal(anyhow::anyhow!("模型调用超时")))?
        .map_err(llm_error)?;

    // 实际模型以结束事件为准；在线测试传了覆盖模型时也如实回显
    let used_model = completion
        .model
        .clone()
        .or(requested)
        .unwrap_or_else(|| model.model().to_string());
    let provider = state
        .llm_catalog
        .as_ref()
        .and_then(|catalog| catalog.find(&used_model))
        .map(|spec| spec.provider_or(model.provider()).to_string())
        .unwrap_or_else(|| model.provider().to_string());

    let tool_calls: Vec<Value> = completion
        .tool_calls
        .into_iter()
        .map(|call| {
            json!({
                "id": call.id,
                "name": call.name,
                "arguments": call.arguments,
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "provider": provider,
        "model": used_model,
        "content": completion.content,
        "reasoning": completion.reasoning,
        "finishReason": completion.finish_reason,
        "usage": {
            "input": completion.usage.input,
            "output": completion.usage.output,
            "total": completion.usage.total,
        },
        "toolCalls": tool_calls,
    }))))
}

/// 附件链接刷新：POST /api/v1/llm/attachments/links
///
/// 只对调用者数据范围内的文件签发链接；范围外或已删除的项不出现在返回中。
pub async fn attachment_links(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<AttachmentLinksRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;

    let mut ids: Vec<i64> = Vec::new();
    for raw in req.file_ids.iter() {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let id: i64 = raw
            .parse()
            .map_err(|_| AppError::bad_request("file.identifier_invalid", "文件标识不合法"))?;
        if id <= 0 {
            return Err(AppError::bad_request(
                "file.identifier_invalid",
                "文件标识不合法",
            ));
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.len() > MAX_LINK_REFRESH {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("一次最多刷新 {MAX_LINK_REFRESH} 个附件"),
        ));
    }

    // 只对调用者数据范围内的文件签发；范围外或已删除的项不返回
    let refs = state
        .repos
        .files
        .list_refs_by_ids_scoped(&ids, &caller.scope)
        .await?;
    let mut storages: HashMap<i64, Option<Storage>> = HashMap::new();
    let mut files = Vec::with_capacity(refs.len());
    for reference in refs {
        if let std::collections::hash_map::Entry::Vacant(entry) =
            storages.entry(reference.storage_id)
        {
            entry.insert(state.repos.storages.find(reference.storage_id).await?);
        }
        let Some(Some(storage)) = storages.get(&reference.storage_id) else {
            continue;
        };
        let (url, expires_at) = signed_url(
            state.storage_policy.as_ref(),
            storage,
            reference.id,
            &reference.content_hash,
            reference.mime.as_deref(),
        )
        .await?;
        files.push(json!({
            "fileId": id_json::id_text(reference.id),
            "url": url,
            "expiresAt": expires_at,
        }));
    }
    Ok(Json(ApiResponse::ok(json!({ "files": files }))))
}

/// 通用分页参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageParams {
    /// 页码，从 1 开始
    page: Option<i64>,
    /// 每页条数
    page_size: Option<i64>,
}

impl PageParams {
    /// 规范分页：页码最小 1，每页 1..=100。
    fn normalize(&self) -> (i64, i64) {
        (
            self.page.unwrap_or(1).max(1),
            self.page_size.unwrap_or(20).clamp(1, 100),
        )
    }
}

/// 我的会话分页：GET /api/v1/llm/conversations
pub async fn conversations(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<PageParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let (page, page_size) = params.normalize();
    let result = state
        .repos
        .conversations
        .page_by_user(current.id, page, page_size)
        .await?;
    let list: Vec<Value> = result
        .list
        .into_iter()
        .map(|conversation| {
            json!({
                "id": id_json::id_text(conversation.id),
                "agentId": conversation.agent_id.map(id_json::id_text),
                "title": conversation.title,
                "lastMessageAt": time::unix_millis(conversation.last_message_at),
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 我的会话消息分页：GET /api/v1/llm/conversations/{id}/messages
///
/// 先校验会话归属；消息按 seq 倒序返回，第 1 页为最新。
pub async fn conversation_messages(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let conversation = state
        .repos
        .conversations
        .find(current.id, id)
        .await?
        .ok_or_else(|| AppError::not_found("llm.conversation_not_found", "会话不存在或无权限"))?;

    let (page, page_size) = params.normalize();
    let result = state
        .repos
        .conversations
        .page_messages(conversation.id, page, page_size)
        .await?;

    // 一次性补齐本页附件，避免逐条查询
    let message_ids: Vec<i64> = result.list.iter().map(|message| message.id).collect();
    let attachments = state
        .repos
        .conversations
        .list_attachments_by_message_ids(&message_ids)
        .await?;
    let mut by_message: HashMap<i64, Vec<Value>> = HashMap::new();
    for attachment in attachments {
        by_message
            .entry(attachment.message_id)
            .or_default()
            .push(json!({
                "fileId": id_json::id_text(attachment.file_id),
                "name": attachment.name,
                "mime": attachment.mime,
                "size": attachment.size,
                "path": attachment.path,
            }));
    }

    let list: Vec<Value> = result
        .list
        .into_iter()
        .map(|message| {
            json!({
                "id": id_json::id_text(message.id),
                "seq": message.seq,
                "role": message.role.as_str(),
                "content": message.content,
                "createdAt": time::unix_millis(message.created_at),
                "attachments": by_message.remove(&message.id).unwrap_or_default(),
            })
        })
        .collect();

    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 我的长期记忆分页：GET /api/v1/llm/memories
///
/// 只返回用户级与本人会话级的记忆；已删除记录不再出现。
pub async fn memories(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<PageParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let (page, page_size) = params.normalize();
    let result = state
        .repos
        .memories
        .page_for_user(current.id, page, page_size)
        .await?;
    let list: Vec<Value> = result
        .list
        .iter()
        .map(|memory| {
            let conversation_id = (memory.scope_kind == MemoryScopeKind::Conversation)
                .then(|| id_json::id_text(memory.scope_id));
            json!({
                "id": id_json::id_text(memory.id),
                "scope": memory.scope_kind.as_str(),
                "conversationId": conversation_id,
                "kind": memory.kind.as_str(),
                "content": memory.content,
                "source": memory.source.as_str(),
                "confidence": memory.confidence,
                "importance": memory.importance,
                "status": memory.status.as_str(),
                "createdAt": time::unix_millis(memory.created_at),
                "updatedAt": time::unix_millis(memory.updated_at),
                "expiresAt": memory.expires_at.map(time::unix_millis),
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 删除我的长期记忆：DELETE /api/v1/llm/memories/{id}
///
/// 软删除并级联失效派生记忆；越权与不存在统一返回 404。
pub async fn delete_memory(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let deleted = state
        .repos
        .memories
        .soft_delete_cascade(id, current.id)
        .await?;
    if deleted == 0 {
        return Err(AppError::not_found(
            "llm.memory_not_found",
            "记忆不存在或无权限",
        ));
    }
    Ok(Json(ApiResponse::ok(json!({ "deleted": deleted }))))
}

/// 运行分页参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunParams {
    page: Option<i64>,
    page_size: Option<i64>,
    /// 状态：queued / running / waiting_approval / completed / failed / cancelled
    status: Option<String>,
    /// 按会话过滤
    conversation_id: Option<i64>,
}

/// 运行分页：GET /api/v1/llm/runs
///
/// 按当前用户角色的数据范围过滤；普通用户只能看到自己的运行。
pub async fn runs(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<RunParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let status = match params.status.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(
            RunStatus::from_db(raw)
                .ok_or_else(|| AppError::bad_request("llm.status_invalid", "运行状态不合法"))?,
        ),
    };
    let query = RunQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: params.page_size.unwrap_or(20).clamp(1, 100),
        status,
        conversation_id: params.conversation_id.filter(|id| *id > 0),
    };
    let result = state.repos.runs.page_scoped(&caller.scope, &query).await?;
    let list: Vec<Value> = result.list.iter().map(run_json).collect();
    Ok(Json(ApiResponse::ok(json!({
        "total": result.total,
        "list": list,
    }))))
}

/// 运行详情：GET /api/v1/llm/runs/{id}
///
/// 范围外与不存在统一 404，不泄露资源是否存在。
pub async fn run_detail(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let run = state
        .repos
        .runs
        .find_scoped(&caller.scope, id)
        .await?
        .ok_or_else(|| AppError::not_found("llm.run_not_found", "运行不存在或无权限"))?;
    let steps = state.repos.runs.step_details(run.id).await?;
    let steps: Vec<Value> = steps
        .into_iter()
        .map(|step| {
            json!({
                "seq": step.seq,
                "kind": step.kind.as_str(),
                "status": step.status,
                "model": step.model,
                "inputTokens": step.input_tokens,
                "outputTokens": step.output_tokens,
                "costMicros": step.cost_micros,
                "latencyMs": step.latency_ms,
                "firstTokenMs": step.first_token_ms,
                "error": step.error,
                "createdAt": time::unix_millis(step.created_at),
                "request": step.request,
                "response": step.response,
            })
        })
        .collect();
    let mut data = run_json(&run);
    if let Some(object) = data.as_object_mut() {
        object.insert("steps".to_string(), Value::Array(steps));
    }
    Ok(Json(ApiResponse::ok(data)))
}

/// 用量查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageParams {
    /// 起始自然日 YYYY-MM-DD；缺省近 30 天
    from: Option<String>,
    /// 结束自然日 YYYY-MM-DD；缺省今天
    to: Option<String>,
    /// 聚合维度：day / model，缺省 day
    group_by: Option<String>,
}

/// 用量汇总：GET /api/v1/llm/usage
///
/// 按当前用户角色的数据范围聚合，返回合计与分组明细。
pub async fn usage(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<UsageParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let today = Utc::now().date_naive();
    let from = match params.from.as_deref().map(str::trim) {
        None | Some("") => today - ChronoDuration::days(29),
        Some(raw) => parse_day(raw)?,
    };
    let to = match params.to.as_deref().map(str::trim) {
        None | Some("") => today,
        Some(raw) => parse_day(raw)?,
    };
    if to < from || (to - from).num_days() > 365 {
        return Err(AppError::bad_request(
            "llm.usage_range_invalid",
            "日期范围不合法：结束日不能早于起始日，且跨度不超过 366 天",
        ));
    }
    let group_by = match params.group_by.as_deref().map(str::trim) {
        None | Some("") | Some("day") => UsageGroupBy::Day,
        Some("model") => UsageGroupBy::Model,
        Some(_) => {
            return Err(AppError::bad_request(
                "llm.usage_group_invalid",
                "聚合维度只能为 day / model",
            ));
        }
    };
    let summary = state
        .repos
        .runs
        .usage_scoped(&caller.scope, &UsageQuery { from, to, group_by })
        .await?;
    let items: Vec<Value> = summary
        .items
        .into_iter()
        .map(|item| {
            json!({
                "bucket": item.bucket,
                "calls": item.calls,
                "inputTokens": item.input_tokens,
                "outputTokens": item.output_tokens,
                "costMicros": item.cost_micros,
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(json!({
        "calls": summary.calls,
        "inputTokens": summary.input_tokens,
        "outputTokens": summary.output_tokens,
        "costMicros": summary.cost_micros,
        "items": items,
    }))))
}

/// 运行摘要 JSON：列表与详情共用。
fn run_json(run: &RunSummary) -> Value {
    json!({
        "id": id_json::id_text(run.id),
        "conversationId": id_json::id_text(run.conversation_id),
        "userId": id_json::id_text(run.user_id),
        "deptId": run.dept_id.map(id_json::id_text),
        "status": run.status.as_str(),
        "stopReason": run.stop_reason,
        "stepCount": run.step_count,
        "toolCallCount": run.tool_call_count,
        "inputTokens": run.input_tokens,
        "outputTokens": run.output_tokens,
        "costMicros": run.cost_micros,
        "attempt": run.attempt,
        "traceId": run.trace_id,
        "promptVersionId": run.prompt_version_id.map(id_json::id_text),
        "createdAt": time::unix_millis(run.created_at),
        "startedAt": run.started_at.map(time::unix_millis),
        "finishedAt": run.finished_at.map(time::unix_millis),
    })
}

/// 解析 YYYY-MM-DD 日期。
fn parse_day(raw: &str) -> Result<NaiveDate, AppError> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| AppError::bad_request("llm.usage_range_invalid", "日期格式应为 YYYY-MM-DD"))
}

/// 模型相关入口只对超级管理员开放。
async fn ensure_super(state: &AppState, user_id: i64) -> Result<(), AppError> {
    let caller = super::resolve_caller(state, user_id).await?;
    if !caller.is_super {
        return Err(AppError::forbidden(
            "llm.config_forbidden",
            "仅超级管理员可操作模型配置",
        ));
    }
    Ok(())
}

/// 领域模型错误映射为接口错误：配置类问题返回 400，上游问题返回 500。
fn llm_error(error: ModelError) -> AppError {
    match error.kind {
        ModelErrorKind::Auth
        | ModelErrorKind::InvalidRequest
        | ModelErrorKind::ContextLength
        | ModelErrorKind::NotImplemented => {
            AppError::bad_request("llm.invalid_request", error.message)
        }
        ModelErrorKind::RateLimited
        | ModelErrorKind::Timeout
        | ModelErrorKind::Upstream
        | ModelErrorKind::Other => AppError::Internal(anyhow::anyhow!(error.message)),
    }
}
