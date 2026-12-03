use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::{
    KbDocument, KbDocumentDraft, KbDocumentQuery, KbFolder, KbIngestJob, KbSpace, KbSpaceDraft,
    KbSpaceGrant, KbSpaceQuery, KbSpaceType,
};
use crate::error::AppError;
use crate::service::knowledge::{KbFolderNode, KnowledgeService};
use crate::service::knowledge_search::{KnowledgeSearchService, search_result_json};
use crate::state::AppState;
use crate::utils::id_json;
use crate::utils::response::ApiResponse;
use crate::utils::time::unix_millis;

/// 空间新增入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceCreateRequest {
    name: String,
    #[serde(default)]
    description: Option<String>,
    space_type: String,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    dept_id: Option<i64>,
}

/// 空间编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceUpdateRequest {
    name: String,
    #[serde(default)]
    description: Option<String>,
}

/// 空间状态入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceStatusRequest {
    status: i16,
}

/// 空间列表筛选。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceListQuery {
    keyword: Option<String>,
    space_type: Option<String>,
    status: Option<i16>,
}

/// 目录新增入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCreateRequest {
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    parent_id: Option<i64>,
    name: String,
    #[serde(default)]
    sort: i32,
}

/// 目录编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderUpdateRequest {
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    parent_id: Option<i64>,
    name: String,
    #[serde(default)]
    sort: i32,
}

/// 文档新增入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentCreateRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    folder_id: i64,
    title: String,
    doc_type: String,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    file_id: Option<i64>,
    #[serde(default)]
    source_type: Option<String>,
}

/// 文档编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentUpdateRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    folder_id: i64,
    title: String,
}

/// 文档列表筛选。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentListQuery {
    keyword: Option<String>,
    status: Option<i16>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    folder_id: Option<i64>,
    #[serde(default = "default_page")]
    page: i64,
    #[serde(default = "default_page_size")]
    page_size: i64,
}

/// 单条授权入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantEntryRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    role_id: i64,
    grant_level: i16,
}

/// 整体替换授权入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceGrantsRequest {
    #[serde(default)]
    grants: Vec<GrantEntryRequest>,
}

/// 文件入库入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestRequest {
    #[serde(deserialize_with = "id_json::deserialize_id")]
    space_id: i64,
    #[serde(deserialize_with = "id_json::deserialize_id")]
    folder_id: i64,
    #[serde(deserialize_with = "id_json::deserialize_id")]
    file_id: i64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    doc_type: Option<String>,
}

/// 目录概要人工编辑入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryUpdateRequest {
    summary: String,
    version_no: i32,
}

/// 知识库检索入参。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    query: String,
    #[serde(default, deserialize_with = "id_json::deserialize_ids")]
    space_ids: Vec<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

fn default_page() -> i64 {
    1
}

fn default_page_size() -> i64 {
    20
}

fn service(state: &AppState) -> KnowledgeService<'_> {
    KnowledgeService::new(
        state.repos.knowledge.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.files.as_ref(),
        Some(state.audit.as_ref()),
        state.config.kb.quota.clone(),
    )
}

/// 空间列表：GET /api/v1/kb/spaces
pub async fn list_spaces(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<SpaceListQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let space_type = match params
        .space_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(value) => Some(KbSpaceType::parse(value).ok_or_else(|| {
            AppError::bad_request(
                "knowledge.space_type_invalid",
                "空间类型只能为 personal/department/company",
            )
        })?),
    };
    let query = KbSpaceQuery {
        keyword: params.keyword,
        space_type,
        status: params.status,
    };
    let spaces = service(&state).list_spaces(&caller, &query).await?;
    let data: Vec<Value> = spaces.iter().map(space_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 新建空间：POST /api/v1/kb/spaces
pub async fn create_space(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<SpaceCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let space_type = KbSpaceType::parse(&req.space_type).ok_or_else(|| {
        AppError::bad_request(
            "knowledge.space_type_invalid",
            "空间类型只能为 personal/department/company",
        )
    })?;
    let space = service(&state)
        .create_space(
            &caller,
            &KbSpaceDraft {
                name: req.name,
                description: req.description,
                space_type,
                dept_id: req.dept_id,
            },
        )
        .await?;
    Ok(Json(ApiResponse::ok(space_json(&space))))
}

/// 空间详情：GET /api/v1/kb/spaces/{id}
pub async fn get_space(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let space = service(&state).get_space(&caller, id).await?;
    Ok(Json(ApiResponse::ok(space_json(&space))))
}

/// 编辑空间：PUT /api/v1/kb/spaces/{id}
pub async fn update_space(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<SpaceUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let space = service(&state)
        .update_space(&caller, id, &req.name, req.description.as_deref())
        .await?;
    Ok(Json(ApiResponse::ok(space_json(&space))))
}

/// 启停 / 归档空间：PUT /api/v1/kb/spaces/{id}/status
pub async fn set_space_status(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Json(req): Json<SpaceStatusRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let space = service(&state)
        .set_space_status(&caller, id, req.status)
        .await?;
    Ok(Json(ApiResponse::ok(space_json(&space))))
}

/// 删除空间：DELETE /api/v1/kb/spaces/{id}
pub async fn delete_space(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state).delete_space(&caller, id).await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 目录树：GET /api/v1/kb/spaces/{id}/folders
pub async fn folder_tree(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(space_id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let nodes = service(&state).folder_tree(&caller, space_id).await?;
    let data: Vec<Value> = nodes.iter().map(folder_node_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 新建目录：POST /api/v1/kb/spaces/{id}/folders
pub async fn create_folder(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(space_id): Path<i64>,
    Json(req): Json<FolderCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let folder = service(&state)
        .create_folder(&caller, space_id, req.parent_id, &req.name, req.sort)
        .await?;
    Ok(Json(ApiResponse::ok(folder_json(&folder))))
}

/// 编辑目录：PUT /api/v1/kb/spaces/{id}/folders/{folder_id}
pub async fn update_folder(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, folder_id)): Path<(i64, i64)>,
    Json(req): Json<FolderUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let folder = service(&state)
        .update_folder(
            &caller,
            space_id,
            folder_id,
            req.parent_id,
            &req.name,
            req.sort,
        )
        .await?;
    Ok(Json(ApiResponse::ok(folder_json(&folder))))
}

/// 删除目录：DELETE /api/v1/kb/spaces/{id}/folders/{folder_id}
pub async fn delete_folder(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, folder_id)): Path<(i64, i64)>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state)
        .delete_folder(&caller, space_id, folder_id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 文档分页：GET /api/v1/kb/spaces/{id}/documents
pub async fn page_documents(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(space_id): Path<i64>,
    Query(params): Query<DocumentListQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let query = KbDocumentQuery {
        keyword: params.keyword,
        status: params.status,
        folder_id: params.folder_id,
        page: params.page,
        page_size: params.page_size,
    };
    let page = service(&state)
        .page_documents(&caller, space_id, query)
        .await?;
    let list: Vec<Value> = page.list.iter().map(document_json).collect();
    Ok(Json(ApiResponse::ok(json!({
        "total": page.total,
        "list": list,
    }))))
}

/// 新建文档：POST /api/v1/kb/spaces/{id}/documents
pub async fn create_document(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(space_id): Path<i64>,
    Json(req): Json<DocumentCreateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let document = service(&state)
        .create_document(
            &caller,
            space_id,
            &KbDocumentDraft {
                folder_id: req.folder_id,
                title: req.title,
                doc_type: req.doc_type,
                file_id: req.file_id,
                source_type: req.source_type.unwrap_or_else(|| "upload".to_string()),
                content_hash: None,
            },
        )
        .await?;
    Ok(Json(ApiResponse::ok(document_json(&document))))
}

/// 文档详情：GET /api/v1/kb/spaces/{id}/documents/{doc_id}
pub async fn get_document(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, document_id)): Path<(i64, i64)>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let document = service(&state)
        .get_document(&caller, space_id, document_id)
        .await?;
    Ok(Json(ApiResponse::ok(document_json(&document))))
}

/// 编辑文档：PUT /api/v1/kb/spaces/{id}/documents/{doc_id}
pub async fn update_document(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, document_id)): Path<(i64, i64)>,
    Json(req): Json<DocumentUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let document = service(&state)
        .update_document(&caller, space_id, document_id, req.folder_id, &req.title)
        .await?;
    Ok(Json(ApiResponse::ok(document_json(&document))))
}

/// 删除文档：DELETE /api/v1/kb/spaces/{id}/documents/{doc_id}
pub async fn delete_document(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, document_id)): Path<(i64, i64)>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    service(&state)
        .delete_document(&caller, space_id, document_id)
        .await?;
    Ok(Json(ApiResponse::ok(json!(null))))
}

/// 文件入库：POST /api/v1/kb/ingest
pub async fn ingest(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<IngestRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let (document, job) = service(&state)
        .ingest(
            &caller,
            req.space_id,
            req.folder_id,
            req.file_id,
            req.title.as_deref(),
            req.doc_type.as_deref(),
        )
        .await?;
    Ok(Json(ApiResponse::ok(json!({
        "document": document_json(&document),
        "job": job_json(&job),
    }))))
}

/// 重建文档切片：POST /api/v1/kb/spaces/{id}/documents/{doc_id}/reindex
pub async fn reindex_document(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, document_id)): Path<(i64, i64)>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let job = service(&state)
        .reindex_document(&caller, space_id, document_id)
        .await?;
    Ok(Json(ApiResponse::ok(json!({ "job": job_json(&job) }))))
}

/// 人工编辑目录概要：PUT /api/v1/kb/spaces/{id}/folders/{folder_id}/summary
pub async fn update_folder_summary(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, folder_id)): Path<(i64, i64)>,
    Json(req): Json<SummaryUpdateRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let folder = service(&state)
        .update_folder_summary(&caller, space_id, folder_id, &req.summary, req.version_no)
        .await?;
    Ok(Json(ApiResponse::ok(folder_json(&folder))))
}

/// 重建目录概要：POST /api/v1/kb/spaces/{id}/folders/{folder_id}/summary/rebuild
pub async fn rebuild_folder_summary(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path((space_id, folder_id)): Path<(i64, i64)>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let job = service(&state)
        .rebuild_folder_summary(&caller, space_id, folder_id)
        .await?;
    Ok(Json(ApiResponse::ok(json!({ "job": job_json(&job) }))))
}

/// 知识库检索：POST /api/v1/kb/search
///
/// 按 `[llm.rag].retrieval` 做关键词 / 向量 / 混合检索，空间可见性与等级在 SQL 内下推；
/// 无命中返回固定话术。
pub async fn search(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Json(req): Json<SearchRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let service = KnowledgeSearchService::new(
        state.repos.knowledge.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.tools.as_ref(),
    )
    .with_embedder(state.kb_embedder.as_deref())
    .with_retrieval(
        state.config.llm.rag.retrieval,
        state.config.llm.rag.min_similarity,
    );
    let space_ids = (!req.space_ids.is_empty()).then_some(req.space_ids);
    let result = service
        .search(
            &caller,
            &req.query,
            space_ids,
            req.limit.unwrap_or(8),
            None,
            "kb.ask",
        )
        .await?;
    Ok(Json(ApiResponse::ok(search_result_json(&result))))
}

/// 全局运行指标：GET /api/v1/kb/metrics
///
/// 聚合全库数据，仅超级管理员可见；调用者无空间范围裁剪。
pub async fn metrics(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    if !caller.is_super {
        return Err(AppError::forbidden(
            "knowledge.metrics_forbidden",
            "仅超级管理员可查看知识库指标",
        ));
    }
    let metrics = state.repos.knowledge.kb_metrics().await?;
    Ok(Json(ApiResponse::ok(json!({
        "spaces": metrics.spaces,
        "archivedSpaces": metrics.archived_spaces,
        "folders": metrics.folders,
        "documents": metrics.documents,
        "indexedDocuments": metrics.indexed_documents,
        "failedDocuments": metrics.failed_documents,
        "chunks": metrics.chunks,
        "embeddedChunks": metrics.embedded_chunks,
        "pendingJobs": metrics.pending_jobs,
        "deadJobs": metrics.dead_jobs,
        "queries24h": metrics.queries_24h,
        "noAnswer24h": metrics.no_answer_24h,
        "avgLatencyMs24h": (metrics.avg_latency_ms_24h * 100.0).round() / 100.0,
        "p95LatencyMs24h": metrics.p95_latency_ms_24h,
    }))))
}

/// 授权列表：GET /api/v1/kb/spaces/{id}/grants
pub async fn list_grants(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(space_id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let grants = service(&state).list_grants(&caller, space_id).await?;
    let data: Vec<Value> = grants.iter().map(grant_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 整体替换授权：PUT /api/v1/kb/spaces/{id}/grants
pub async fn replace_grants(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(space_id): Path<i64>,
    Json(req): Json<ReplaceGrantsRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let grants: Vec<(i64, i16)> = req
        .grants
        .iter()
        .map(|grant| (grant.role_id, grant.grant_level))
        .collect();
    let saved = service(&state)
        .replace_grants(&caller, space_id, &grants)
        .await?;
    let data: Vec<Value> = saved.iter().map(grant_json).collect();
    Ok(Json(ApiResponse::ok(json!(data))))
}

/// 空间 JSON：等级随调用者变化，用于前端按钮显隐。
fn space_json(space: &KbSpace) -> Value {
    json!({
        "id": id_json::id_text(space.id),
        "name": space.name,
        "description": space.description,
        "spaceType": space.space_type.as_str(),
        "spaceTypeLabel": space.space_type.label(),
        "ownerId": id_json::id_text(space.owner_id),
        "deptId": id_json::opt_id_text(space.dept_id),
        "status": space.status,
        "grantLevel": space.grant_level.as_i16(),
        "grantLevelName": space.grant_level.as_str(),
        "createdBy": id_json::id_text(space.created_by),
        "updatedBy": id_json::opt_id_text(space.updated_by),
        "createdAt": unix_millis(space.created_at),
        "updatedAt": unix_millis(space.updated_at),
    })
}

/// 目录 JSON。
fn folder_json(folder: &KbFolder) -> Value {
    json!({
        "id": id_json::id_text(folder.id),
        "spaceId": id_json::id_text(folder.space_id),
        "parentId": id_json::opt_id_text(folder.parent_id),
        "name": folder.name,
        "ancestors": folder.ancestors,
        "summary": folder.summary,
        "summaryStatus": folder.summary_status,
        "summaryVersion": folder.summary_version,
        "summarySource": folder.summary_source,
        "summaryPromptVersion": folder.summary_prompt_version,
        "summaryCompiledAt": folder.summary_compiled_at.map(unix_millis),
        "docCount": folder.doc_count,
        "sort": folder.sort,
        "createdAt": unix_millis(folder.created_at),
        "updatedAt": unix_millis(folder.updated_at),
    })
}

/// 目录树节点 JSON：基础字段 + 递归子节点。
fn folder_node_json(node: &KbFolderNode) -> Value {
    let mut value = folder_json(&node.folder);
    if let Value::Object(map) = &mut value {
        map.insert(
            "children".to_string(),
            json!(
                node.children
                    .iter()
                    .map(folder_node_json)
                    .collect::<Vec<Value>>()
            ),
        );
    }
    value
}

/// 文档 JSON。
fn document_json(document: &KbDocument) -> Value {
    json!({
        "id": id_json::id_text(document.id),
        "spaceId": id_json::id_text(document.space_id),
        "folderId": id_json::id_text(document.folder_id),
        "title": document.title,
        "docType": document.doc_type,
        "fileId": id_json::opt_id_text(document.file_id),
        "sourceType": document.source_type,
        "externalId": document.external_id,
        "sourceUrl": document.source_url,
        "contentHash": document.content_hash,
        "status": document.status_str(),
        "statusCode": document.status,
        "chunkCount": document.chunk_count,
        "errorMsg": document.error_msg,
        "createdAt": unix_millis(document.created_at),
        "updatedAt": unix_millis(document.updated_at),
    })
}

/// 授权 JSON。
fn grant_json(grant: &KbSpaceGrant) -> Value {
    json!({
        "id": id_json::id_text(grant.id),
        "spaceId": id_json::id_text(grant.space_id),
        "roleId": id_json::id_text(grant.role_id),
        "roleCode": grant.role_code,
        "roleName": grant.role_name,
        "grantLevel": grant.grant_level.as_i16(),
        "grantLevelName": grant.grant_level.as_str(),
        "createdAt": unix_millis(grant.created_at),
        "updatedAt": unix_millis(grant.updated_at),
    })
}

/// 异步任务 JSON。
fn job_json(job: &KbIngestJob) -> Value {
    let status_name = match job.status {
        1 => "running",
        2 => "success",
        3 => "failed",
        4 => "dead",
        _ => "queued",
    };
    json!({
        "id": id_json::id_text(job.id),
        "docId": id_json::opt_id_text(job.doc_id),
        "folderId": id_json::opt_id_text(job.folder_id),
        "jobType": job.job_type,
        "stage": job.stage,
        "status": job.status,
        "statusName": status_name,
        "attempt": job.attempt,
        "maxAttempts": job.max_attempts,
        "lastError": job.last_error,
        "createdAt": unix_millis(job.created_at),
        "updatedAt": unix_millis(job.updated_at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_request_accepts_text_ids() {
        let request: ReplaceGrantsRequest = serde_json::from_value(json!({
            "grants": [
                {"roleId": "9", "grantLevel": 2},
                {"roleId": 10, "grantLevel": 4}
            ]
        }))
        .unwrap();
        assert_eq!(request.grants.len(), 2);
        assert_eq!(request.grants[0].role_id, 9);
        assert_eq!(request.grants[1].grant_level, 4);
    }

    #[test]
    fn document_query_defaults_paging() {
        let query: DocumentListQuery = serde_json::from_value(json!({})).unwrap();
        assert_eq!(query.page, 1);
        assert_eq!(query.page_size, 20);
    }

    #[test]
    fn space_type_parsing_is_strict() {
        assert_eq!(KbSpaceType::parse("company"), Some(KbSpaceType::Company));
        assert_eq!(KbSpaceType::parse("team"), None);
        assert_eq!(
            crate::domain::KbGrantLevel::from_i16(3),
            Some(crate::domain::KbGrantLevel::Write)
        );
    }
}
