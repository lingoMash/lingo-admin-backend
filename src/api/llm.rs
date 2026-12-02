//! LLM 模型调用入口：状态查询与在线测试（仅超级管理员）。

use std::collections::HashMap;
use std::time::Duration;

use axum::{Extension, Json, extract::State};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::Storage;
use crate::domain::llm::{ChatMessage, ChatRequest, ModelError, ModelErrorKind, Role, collect};
use crate::error::AppError;
use crate::service::file::signed_url;
use crate::state::AppState;
use crate::utils::id_json;
use crate::utils::response::ApiResponse;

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
        Some(model) => json!({
            "enabled": true,
            "provider": model.provider(),
            "model": model.model(),
        }),
        None => json!({ "enabled": false }),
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
        "provider": model.provider(),
        "model": model.model(),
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
