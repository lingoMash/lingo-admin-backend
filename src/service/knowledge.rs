//! 知识库服务：空间、目录、文档与四档空间授权。
//!
//! 边界：
//! - 工具授权决定“能做什么”，空间等级决定“能在哪个空间做”，两者取交集；
//! - 空间可见性与等级由仓储层 SQL 下推，业务层只做动作门槛判断；
//! - 个人空间禁止授权；写 / 管理永远不是部门或公司基线。

use crate::config::KbQuotaConfig;
use crate::domain::{
    FileRepository, KB_JOB_COMPILE, KB_JOB_INGEST, KB_JOB_REINDEX, KbAccess, KbDocument,
    KbDocumentDraft, KbDocumentPage, KbDocumentQuery, KbDocumentUpdate, KbFolder, KbFolderDraft,
    KbFolderUpdate, KbGrantLevel, KbIngestJob, KbSpace, KbSpaceDraft, KbSpaceGrant, KbSpaceQuery,
    KbSpaceType, KbSummarySave, KnowledgeRepository, OperLogEntry, RoleRepository, ToolRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::service::audit::AuditSink;
use crate::service::knowledge_ingest::{infer_doc_type, is_supported_doc_type};

/// 空间名称长度上限。
const SPACE_NAME_MAX_CHARS: usize = 128;
/// 目录名称长度上限。
const FOLDER_NAME_MAX_CHARS: usize = 128;
/// 文档标题长度上限。
const DOCUMENT_TITLE_MAX_CHARS: usize = 256;
/// 文档类型长度上限。
const DOCUMENT_TYPE_MAX_CHARS: usize = 32;
/// 空间描述长度上限。
const SPACE_DESCRIPTION_MAX_CHARS: usize = 1000;
/// 文档分页上限。
const PAGE_SIZE_MAX: i64 = 100;
/// 目录概要人工编辑长度上限。
const SUMMARY_MAX_CHARS: usize = 4000;

/// 知识库管理服务依赖。
pub struct KnowledgeService<'a> {
    knowledge: &'a dyn KnowledgeRepository,
    roles: &'a dyn RoleRepository,
    tools: &'a dyn ToolRepository,
    files: &'a dyn FileRepository,
    /// 结构化审计：授权变更、重建等高风险操作写入参数与操作人
    audit: Option<&'a dyn AuditSink>,
    /// 配额上限：0 表示不限
    quota: KbQuotaConfig,
}

impl<'a> KnowledgeService<'a> {
    /// 绑定知识库、角色、工具、文件仓储与可选审计。
    pub fn new(
        knowledge: &'a dyn KnowledgeRepository,
        roles: &'a dyn RoleRepository,
        tools: &'a dyn ToolRepository,
        files: &'a dyn FileRepository,
        audit: Option<&'a dyn AuditSink>,
        quota: KbQuotaConfig,
    ) -> Self {
        Self {
            knowledge,
            roles,
            tools,
            files,
            audit,
            quota,
        }
    }

    /// 写入结构化审计：失败只告警，不影响主流程。
    async fn record_audit(
        &self,
        caller: &CallerContext,
        action: &str,
        method: &str,
        path: String,
        params: serde_json::Value,
        result: &str,
    ) {
        let Some(audit) = self.audit else {
            return;
        };
        let entry = OperLogEntry {
            user_id: Some(caller.user_id),
            dept_id: caller.dept_id,
            module: "kb".to_string(),
            action: action.to_string(),
            method: Some(method.to_string()),
            path: Some(path),
            params: Some(params),
            result: Some(result.to_string()),
            cost_ms: 0,
        };
        if let Err(error) = audit.record(entry).await {
            tracing::warn!(%error, action, "知识库结构化审计写入失败");
        }
    }

    /// 构造 SQL 下推用的调用者身份：部门子树 + 有效角色。
    async fn access(&self, caller: &CallerContext) -> Result<KbAccess, AppError> {
        build_kb_access(self.roles, caller).await
    }

    /// 读取调用者可见空间并校验最低等级。
    async fn space_at(
        &self,
        caller: &CallerContext,
        space_id: i64,
        level: KbGrantLevel,
    ) -> Result<(KbSpace, KbAccess), AppError> {
        let access = self.access(caller).await?;
        let space = self
            .knowledge
            .find_space(&access, space_id)
            .await?
            .ok_or_else(|| {
                AppError::not_found("knowledge.space_forbidden", "知识空间不存在或无权访问")
            })?;
        if space.grant_level < level {
            return Err(AppError::forbidden(
                "common.forbidden",
                format!("需要知识空间「{}」的{}权限", space.name, level.label()),
            ));
        }
        Ok((space, access))
    }

    /// 空间列表：按调用者可见空间过滤。
    pub async fn list_spaces(
        &self,
        caller: &CallerContext,
        query: &KbSpaceQuery,
    ) -> Result<Vec<KbSpace>, AppError> {
        ensure_tool(caller, self.tools, "kb.read").await?;
        let access = self.access(caller).await?;
        Ok(self.knowledge.list_spaces(&access, query).await?)
    }

    /// 空间详情。
    pub async fn get_space(
        &self,
        caller: &CallerContext,
        space_id: i64,
    ) -> Result<KbSpace, AppError> {
        ensure_tool(caller, self.tools, "kb.read").await?;
        let (space, _) = self.space_at(caller, space_id, KbGrantLevel::Read).await?;
        Ok(space)
    }

    /// 新建空间：个人库自助创建，部门 / 公司库需要空间管理工具。
    pub async fn create_space(
        &self,
        caller: &CallerContext,
        draft: &KbSpaceDraft,
    ) -> Result<KbSpace, AppError> {
        let name = normalize_name(draft.name.as_str(), "空间名称", SPACE_NAME_MAX_CHARS)?;
        let description = normalize_optional(
            draft.description.as_deref(),
            "空间描述",
            SPACE_DESCRIPTION_MAX_CHARS,
        )?;
        if self.quota.max_spaces_per_user > 0 {
            let owned = self.knowledge.count_spaces_by_owner(caller.user_id).await?;
            if owned >= self.quota.max_spaces_per_user {
                return Err(AppError::bad_request(
                    "common.invalid_param",
                    format!(
                        "已拥有的知识库数量达到上限 {}",
                        self.quota.max_spaces_per_user
                    ),
                ));
            }
        }
        let (space_type, dept_id) = match draft.space_type {
            KbSpaceType::Personal => {
                ensure_tool(caller, self.tools, "kb.read").await?;
                (KbSpaceType::Personal, None)
            }
            KbSpaceType::Department => {
                ensure_tool(caller, self.tools, "kb.space.manage").await?;
                let dept_id = draft.dept_id.ok_or_else(|| {
                    AppError::bad_request("knowledge.dept_required", "部门空间必须指定部门")
                })?;
                if !caller.is_super && !in_dept_subtree(caller, dept_id) {
                    return Err(AppError::forbidden(
                        "knowledge.dept_scope_forbidden",
                        "只能在本人部门及下级创建部门空间",
                    ));
                }
                (KbSpaceType::Department, Some(dept_id))
            }
            KbSpaceType::Company => {
                ensure_tool(caller, self.tools, "kb.space.manage").await?;
                (KbSpaceType::Company, None)
            }
        };
        Ok(self
            .knowledge
            .create_space(
                &KbSpaceDraft {
                    name,
                    description,
                    space_type,
                    dept_id,
                },
                caller.user_id,
            )
            .await?)
    }

    /// 编辑空间名称与描述。
    pub async fn update_space(
        &self,
        caller: &CallerContext,
        space_id: i64,
        name: &str,
        description: Option<&str>,
    ) -> Result<KbSpace, AppError> {
        ensure_tool(caller, self.tools, "kb.space.manage").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        let name = normalize_name(name, "空间名称", SPACE_NAME_MAX_CHARS)?;
        let description = normalize_optional(description, "空间描述", SPACE_DESCRIPTION_MAX_CHARS)?;
        self.knowledge
            .update_space(space_id, &name, description.as_deref(), caller.user_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.space_not_found", "知识空间不存在"))
    }

    /// 启用 / 归档空间。
    pub async fn set_space_status(
        &self,
        caller: &CallerContext,
        space_id: i64,
        status: i16,
    ) -> Result<KbSpace, AppError> {
        ensure_tool(caller, self.tools, "kb.space.manage").await?;
        if status != 1 && status != 2 {
            return Err(AppError::bad_request(
                "knowledge.space_status_invalid",
                "空间状态只能为 1（启用）或 2（归档）",
            ));
        }
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        self.knowledge
            .set_space_status(space_id, status, caller.user_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.space_not_found", "知识空间不存在"))
    }

    /// 删除空间：同步软删目录、文档并清空授权。
    pub async fn delete_space(
        &self,
        caller: &CallerContext,
        space_id: i64,
    ) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "kb.space.manage").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        if !self
            .knowledge
            .delete_space(space_id, caller.user_id)
            .await?
        {
            return Err(AppError::not_found(
                "knowledge.space_not_found",
                "知识空间不存在",
            ));
        }
        Ok(())
    }

    /// 目录树。
    pub async fn folder_tree(
        &self,
        caller: &CallerContext,
        space_id: i64,
    ) -> Result<Vec<KbFolderNode>, AppError> {
        ensure_tool(caller, self.tools, "kb.read").await?;
        self.space_at(caller, space_id, KbGrantLevel::Read).await?;
        let folders = self.knowledge.list_folders(space_id).await?;
        Ok(build_folder_tree(folders))
    }

    /// 新建目录。
    pub async fn create_folder(
        &self,
        caller: &CallerContext,
        space_id: i64,
        parent_id: Option<i64>,
        name: &str,
        sort: i32,
    ) -> Result<KbFolder, AppError> {
        ensure_tool(caller, self.tools, "kb.folder.manage").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        let name = normalize_name(name, "目录名称", FOLDER_NAME_MAX_CHARS)?;
        if let Some(parent_id) = parent_id
            && self
                .knowledge
                .find_folder(space_id, parent_id)
                .await?
                .is_none()
        {
            return Err(AppError::bad_request(
                "knowledge.dir_parent_missing",
                "父目录不存在",
            ));
        }
        self.ensure_folder_name(space_id, parent_id, &name, None)
            .await?;
        Ok(self
            .knowledge
            .create_folder(
                space_id,
                &KbFolderDraft {
                    parent_id,
                    name,
                    sort,
                },
                caller.user_id,
            )
            .await?)
    }

    /// 重命名 / 移动目录。
    pub async fn update_folder(
        &self,
        caller: &CallerContext,
        space_id: i64,
        folder_id: i64,
        parent_id: Option<i64>,
        name: &str,
        sort: i32,
    ) -> Result<KbFolder, AppError> {
        ensure_tool(caller, self.tools, "kb.folder.manage").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        let current = self
            .knowledge
            .find_folder(space_id, folder_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.dir_not_found", "目录不存在"))?;
        let name = normalize_name(name, "目录名称", FOLDER_NAME_MAX_CHARS)?;
        if let Some(parent_id) = parent_id {
            let parent = self
                .knowledge
                .find_folder(space_id, parent_id)
                .await?
                .ok_or_else(|| {
                    AppError::bad_request("knowledge.dir_parent_missing", "父目录不存在")
                })?;
            if parent_id == folder_id || parent.ancestors.contains(&format!("/{folder_id}/")) {
                return Err(AppError::bad_request(
                    "knowledge.dir_move_invalid",
                    "不能移动到自身或下级目录",
                ));
            }
        }
        if current.name != name || current.parent_id != parent_id {
            self.ensure_folder_name(space_id, parent_id, &name, Some(folder_id))
                .await?;
        }
        self.knowledge
            .update_folder(
                space_id,
                folder_id,
                &KbFolderUpdate {
                    parent_id,
                    name,
                    sort,
                },
                caller.user_id,
            )
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.dir_not_found", "目录不存在"))
    }

    /// 删除空目录：存在子目录或文档时拒绝。
    pub async fn delete_folder(
        &self,
        caller: &CallerContext,
        space_id: i64,
        folder_id: i64,
    ) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "kb.folder.manage").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        if self
            .knowledge
            .find_folder(space_id, folder_id)
            .await?
            .is_none()
        {
            return Err(AppError::not_found("knowledge.dir_not_found", "目录不存在"));
        }
        if self
            .knowledge
            .count_child_folders(space_id, folder_id)
            .await?
            > 0
        {
            return Err(AppError::conflict(
                "knowledge.dir_has_children",
                "目录下仍有子目录，不能删除",
            ));
        }
        if self
            .knowledge
            .count_documents_in_folder(space_id, folder_id)
            .await?
            > 0
        {
            return Err(AppError::conflict(
                "knowledge.dir_has_docs",
                "目录下仍有文档，不能删除",
            ));
        }
        if !self
            .knowledge
            .delete_folder(space_id, folder_id, caller.user_id)
            .await?
        {
            return Err(AppError::not_found("knowledge.dir_not_found", "目录不存在"));
        }
        Ok(())
    }

    /// 文档分页。
    pub async fn page_documents(
        &self,
        caller: &CallerContext,
        space_id: i64,
        mut query: KbDocumentQuery,
    ) -> Result<KbDocumentPage, AppError> {
        ensure_tool(caller, self.tools, "kb.read").await?;
        self.space_at(caller, space_id, KbGrantLevel::Read).await?;
        normalize_page(&mut query);
        if let Some(folder_id) = query.folder_id
            && self
                .knowledge
                .find_folder(space_id, folder_id)
                .await?
                .is_none()
        {
            return Err(AppError::not_found("knowledge.dir_not_found", "目录不存在"));
        }
        Ok(self.knowledge.page_documents(space_id, &query).await?)
    }

    /// 文档详情。
    pub async fn get_document(
        &self,
        caller: &CallerContext,
        space_id: i64,
        document_id: i64,
    ) -> Result<KbDocument, AppError> {
        ensure_tool(caller, self.tools, "kb.read").await?;
        self.space_at(caller, space_id, KbGrantLevel::Read).await?;
        self.knowledge
            .find_document(space_id, document_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.doc_not_found", "文档不存在"))
    }

    /// 新建文档记录；正文解析与索引由 L2 摄取任务完成。
    pub async fn create_document(
        &self,
        caller: &CallerContext,
        space_id: i64,
        draft: &KbDocumentDraft,
    ) -> Result<KbDocument, AppError> {
        ensure_tool(caller, self.tools, "kb.doc.create").await?;
        self.space_at(caller, space_id, KbGrantLevel::Write).await?;
        let title = normalize_name(draft.title.as_str(), "文档标题", DOCUMENT_TITLE_MAX_CHARS)?;
        let doc_type =
            normalize_name(draft.doc_type.as_str(), "文档类型", DOCUMENT_TYPE_MAX_CHARS)?;
        if self
            .knowledge
            .find_folder(space_id, draft.folder_id)
            .await?
            .is_none()
        {
            return Err(AppError::bad_request(
                "knowledge.dir_not_found",
                "目录不存在",
            ));
        }
        let source_type = draft.source_type.trim();
        let source_type = if source_type.is_empty() {
            "upload".to_string()
        } else {
            source_type.to_string()
        };
        Ok(self
            .knowledge
            .create_document(
                space_id,
                &KbDocumentDraft {
                    folder_id: draft.folder_id,
                    title,
                    doc_type,
                    file_id: draft.file_id,
                    source_type,
                    content_hash: None,
                },
                caller.user_id,
            )
            .await?)
    }

    /// 更新文档标题与所属目录。
    pub async fn update_document(
        &self,
        caller: &CallerContext,
        space_id: i64,
        document_id: i64,
        folder_id: i64,
        title: &str,
    ) -> Result<KbDocument, AppError> {
        ensure_tool(caller, self.tools, "kb.doc.update").await?;
        self.space_at(caller, space_id, KbGrantLevel::Write).await?;
        let title = normalize_name(title, "文档标题", DOCUMENT_TITLE_MAX_CHARS)?;
        if self
            .knowledge
            .find_document(space_id, document_id)
            .await?
            .is_none()
        {
            return Err(AppError::not_found("knowledge.doc_not_found", "文档不存在"));
        }
        if self
            .knowledge
            .find_folder(space_id, folder_id)
            .await?
            .is_none()
        {
            return Err(AppError::bad_request(
                "knowledge.dir_not_found",
                "目录不存在",
            ));
        }
        self.knowledge
            .update_document(
                space_id,
                document_id,
                &KbDocumentUpdate { folder_id, title },
                caller.user_id,
            )
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.doc_not_found", "文档不存在"))
    }

    /// 删除文档：同步删除切片并回写目录计数。
    pub async fn delete_document(
        &self,
        caller: &CallerContext,
        space_id: i64,
        document_id: i64,
    ) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "kb.doc.delete").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        if !self
            .knowledge
            .delete_document(space_id, document_id, caller.user_id)
            .await?
        {
            return Err(AppError::not_found("knowledge.doc_not_found", "文档不存在"));
        }
        Ok(())
    }

    /// 上传文件入库：创建文档记录并入队摄取。
    ///
    /// 内容哈希在空间内去重；文件必须落在调用者数据范围内。
    pub async fn ingest(
        &self,
        caller: &CallerContext,
        space_id: i64,
        folder_id: i64,
        file_id: i64,
        title: Option<&str>,
        doc_type: Option<&str>,
    ) -> Result<(KbDocument, KbIngestJob), AppError> {
        ensure_tool(caller, self.tools, "kb.ingest").await?;
        self.space_at(caller, space_id, KbGrantLevel::Write).await?;
        if self
            .knowledge
            .find_folder(space_id, folder_id)
            .await?
            .is_none()
        {
            return Err(AppError::bad_request(
                "knowledge.dir_not_found",
                "目录不存在",
            ));
        }
        if self.quota.max_documents_per_space > 0 {
            let documents = self.knowledge.count_documents_in_space(space_id).await?;
            if documents >= self.quota.max_documents_per_space {
                return Err(AppError::bad_request(
                    "common.invalid_param",
                    format!(
                        "空间文档数量达到上限 {}",
                        self.quota.max_documents_per_space
                    ),
                ));
            }
        }
        let file = self
            .files
            .find_scoped(file_id, &caller.scope)
            .await?
            .ok_or_else(|| {
                AppError::not_found("file.not_found_or_forbidden", "文件不存在或无权访问")
            })?;
        let doc_type = match doc_type.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => normalize_name(value, "文档类型", DOCUMENT_TYPE_MAX_CHARS)?,
            None => infer_doc_type(&file.name, file.mime.as_deref())
                .ok_or_else(|| {
                    AppError::bad_request(
                        "knowledge.doc_type_invalid",
                        "仅支持 Markdown / TXT / PDF / DOCX / XLSX 文件入库",
                    )
                })?
                .to_string(),
        };
        if !is_supported_doc_type(&doc_type) {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("暂不支持文档类型 {doc_type}，当前支持 Markdown / TXT / PDF / DOCX / XLSX"),
            ));
        }
        if let Some(existing) = self
            .knowledge
            .find_document_by_hash(space_id, &file.content_hash)
            .await?
        {
            return Err(AppError::conflict(
                "common.conflict",
                format!("相同内容的文档已存在：{}", existing.title),
            ));
        }
        let title = match title.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => normalize_name(value, "文档标题", DOCUMENT_TITLE_MAX_CHARS)?,
            None => normalize_name(&file.name, "文档标题", DOCUMENT_TITLE_MAX_CHARS)?,
        };
        let document = self
            .knowledge
            .create_document(
                space_id,
                &KbDocumentDraft {
                    folder_id,
                    title,
                    doc_type,
                    file_id: Some(file_id),
                    source_type: "upload".to_string(),
                    content_hash: Some(file.content_hash),
                },
                caller.user_id,
            )
            .await?;
        let job = self
            .knowledge
            .enqueue_job(Some(document.id), None, KB_JOB_INGEST)
            .await?;
        self.record_audit(
            caller,
            "kb.document.ingest",
            "POST",
            "/api/v1/kb/ingest".to_string(),
            serde_json::json!({
                "spaceId": space_id.to_string(),
                "folderId": folder_id.to_string(),
                "fileId": file_id.to_string(),
                "documentId": document.id.to_string(),
                "jobId": job.id.to_string(),
            }),
            "200",
        )
        .await;
        Ok((document, job))
    }

    /// 重建文档切片：复用已关联文件重新解析。
    pub async fn reindex_document(
        &self,
        caller: &CallerContext,
        space_id: i64,
        document_id: i64,
    ) -> Result<KbIngestJob, AppError> {
        ensure_tool(caller, self.tools, "kb.ingest").await?;
        self.space_at(caller, space_id, KbGrantLevel::Write).await?;
        let document = self
            .knowledge
            .find_document(space_id, document_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.doc_not_found", "文档不存在"))?;
        if document.file_id.is_none() {
            return Err(AppError::bad_request(
                "knowledge.doc_file_missing",
                "文档未关联文件，无法重建切片",
            ));
        }
        self.knowledge
            .set_document_status(document_id, 0, None)
            .await?;
        let job = self
            .knowledge
            .enqueue_job(Some(document_id), None, KB_JOB_REINDEX)
            .await?;
        self.record_audit(
            caller,
            "kb.document.reindex",
            "POST",
            format!("/api/v1/kb/spaces/{space_id}/documents/{document_id}/reindex"),
            serde_json::json!({
                "spaceId": space_id.to_string(),
                "documentId": document_id.to_string(),
                "jobId": job.id.to_string(),
            }),
            "200",
        )
        .await;
        Ok(job)
    }

    /// 人工编辑目录概要：版本号乐观锁，编辑后标记为已编译。
    pub async fn update_folder_summary(
        &self,
        caller: &CallerContext,
        space_id: i64,
        folder_id: i64,
        summary: &str,
        expected_version: i32,
    ) -> Result<KbFolder, AppError> {
        ensure_tool(caller, self.tools, "kb.summary.edit").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        self.knowledge
            .find_folder(space_id, folder_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.dir_not_found", "目录不存在"))?;
        let summary = normalize_name(summary, "目录概要", SUMMARY_MAX_CHARS)?;
        self.knowledge
            .save_folder_summary(
                folder_id,
                &KbSummarySave {
                    summary: Some(summary),
                    status: 2,
                    source: 2,
                    prompt_version: None,
                    compiled_at: Some(chrono::Utc::now()),
                    bump_version: true,
                    expected_version: Some(expected_version),
                },
                Some(caller.user_id),
            )
            .await?
            .ok_or_else(|| {
                AppError::conflict("knowledge.doc_conflict", "目录概要已被修改，请刷新后重试")
            })
    }

    /// 管理员重建目录概要：入队异步编译。
    pub async fn rebuild_folder_summary(
        &self,
        caller: &CallerContext,
        space_id: i64,
        folder_id: i64,
    ) -> Result<KbIngestJob, AppError> {
        ensure_tool(caller, self.tools, "kb.summary.edit").await?;
        self.space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        self.knowledge
            .find_folder(space_id, folder_id)
            .await?
            .ok_or_else(|| AppError::not_found("knowledge.dir_not_found", "目录不存在"))?;
        self.knowledge.set_summary_status(folder_id, 1).await?;
        let job = self
            .knowledge
            .enqueue_job(None, Some(folder_id), KB_JOB_COMPILE)
            .await?;
        self.record_audit(
            caller,
            "kb.summary.rebuild",
            "POST",
            format!("/api/v1/kb/spaces/{space_id}/folders/{folder_id}/summary/rebuild"),
            serde_json::json!({
                "spaceId": space_id.to_string(),
                "folderId": folder_id.to_string(),
                "jobId": job.id.to_string(),
            }),
            "200",
        )
        .await;
        Ok(job)
    }

    /// 空间授权列表。
    pub async fn list_grants(
        &self,
        caller: &CallerContext,
        space_id: i64,
    ) -> Result<Vec<KbSpaceGrant>, AppError> {
        ensure_tool(caller, self.tools, "kb.grant.manage").await?;
        let (space, _) = self
            .space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        if space.space_type == KbSpaceType::Personal {
            return Err(AppError::bad_request(
                "knowledge.personal_grant_forbidden",
                "个人空间不允许授权",
            ));
        }
        Ok(self.knowledge.list_grants(space_id).await?)
    }

    /// 整体替换空间授权：不能授予高于自身的等级，目标角色必须具备对应工具。
    pub async fn replace_grants(
        &self,
        caller: &CallerContext,
        space_id: i64,
        grants: &[(i64, i16)],
    ) -> Result<Vec<KbSpaceGrant>, AppError> {
        ensure_tool(caller, self.tools, "kb.grant.manage").await?;
        let (space, _) = self
            .space_at(caller, space_id, KbGrantLevel::Manage)
            .await?;
        if space.space_type == KbSpaceType::Personal {
            return Err(AppError::bad_request(
                "knowledge.personal_grant_forbidden",
                "个人空间不允许授权",
            ));
        }

        let mut normalized: Vec<(i64, i16)> = Vec::with_capacity(grants.len());
        let registered = self.tools.list_registered().await?;
        for (role_id, level) in grants {
            let level = KbGrantLevel::from_i16(*level).ok_or_else(|| {
                AppError::bad_request("knowledge.grant_level_invalid", "授权等级只能为 1..4")
            })?;
            if level > space.grant_level {
                return Err(AppError::forbidden(
                    "common.forbidden",
                    format!("不能授予高于自身的{}等级", space.grant_level.label()),
                ));
            }
            if normalized.iter().any(|(existing, _)| existing == role_id) {
                return Err(AppError::bad_request(
                    "knowledge.grant_duplicate",
                    "同一角色只能授权一次",
                ));
            }
            let role = self.roles.find(*role_id).await?.ok_or_else(|| {
                AppError::bad_request("common.invalid_param", format!("角色 {role_id} 不存在"))
            })?;
            if role.status != 1 {
                return Err(AppError::bad_request(
                    "common.invalid_param",
                    format!("角色「{}」已停用，不能授权", role.name),
                ));
            }
            let role_tools = self.roles.grants(*role_id).await?.tool_ids;
            for tool_name in level.required_tools() {
                let tool = registered
                    .iter()
                    .find(|tool| tool.name == *tool_name)
                    .ok_or_else(|| {
                        AppError::bad_request(
                            "common.invalid_param",
                            format!("工具 {tool_name} 尚未注册，无法授权"),
                        )
                    })?;
                if !role_tools.contains(&tool.id) {
                    return Err(AppError::bad_request(
                        "common.invalid_param",
                        format!(
                            "角色「{}」缺少工具 {tool_name}，不能授予{}等级",
                            role.name,
                            level.label()
                        ),
                    ));
                }
            }
            normalized.push((*role_id, level.as_i16()));
        }
        let saved = self
            .knowledge
            .replace_grants(space_id, &normalized, caller.user_id)
            .await?;
        self.record_audit(
            caller,
            "kb.grant.replace",
            "PUT",
            format!("/api/v1/kb/spaces/{space_id}/grants"),
            serde_json::json!({
                "spaceId": space_id.to_string(),
                "operatorId": caller.user_id.to_string(),
                "grants": normalized
                    .iter()
                    .map(|(role_id, grant_level)| serde_json::json!({
                        "roleId": role_id.to_string(),
                        "grantLevel": grant_level,
                    }))
                    .collect::<Vec<_>>(),
            }),
            "200",
        )
        .await;
        Ok(saved)
    }

    /// 同父目录下名称唯一。
    async fn ensure_folder_name(
        &self,
        space_id: i64,
        parent_id: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> Result<(), AppError> {
        if self
            .knowledge
            .folder_name_exists(space_id, parent_id, name, exclude_id)
            .await?
        {
            return Err(AppError::conflict(
                "common.conflict",
                format!("同级目录已存在「{name}」"),
            ));
        }
        Ok(())
    }
}

/// 构造 SQL 下推用的调用者身份：部门子树 + 有效角色。
///
/// 管理端与检索端共用，保证可见性口径一致。
pub(crate) async fn build_kb_access(
    roles: &dyn RoleRepository,
    caller: &CallerContext,
) -> Result<KbAccess, AppError> {
    let roles = roles.roles_of_user(caller.user_id).await?;
    Ok(KbAccess {
        user_id: caller.user_id,
        dept_ids: caller.dept_subtree.clone().unwrap_or_default(),
        role_ids: roles.into_iter().map(|role| role.id).collect(),
        is_super: caller.is_super,
    })
}

/// 目录树节点。
#[derive(Debug, Clone)]
pub struct KbFolderNode {
    /// 目录
    pub folder: KbFolder,
    /// 子目录
    pub children: Vec<KbFolderNode>,
}

/// 把平铺目录组装为树；父目录缺失的孤儿节点按根节点展示。
pub fn build_folder_tree(folders: Vec<KbFolder>) -> Vec<KbFolderNode> {
    fn take_children(parent: Option<i64>, slots: &mut [Option<KbFolder>]) -> Vec<KbFolderNode> {
        let mut nodes = Vec::new();
        let mut index = 0;
        while index < slots.len() {
            let matched = slots[index]
                .as_ref()
                .map(|folder| folder.parent_id == parent)
                .unwrap_or(false);
            if matched {
                let folder = slots[index].take().expect("已判定存在");
                let children = take_children(Some(folder.id), slots);
                nodes.push(KbFolderNode { folder, children });
            }
            index += 1;
        }
        nodes
    }

    let mut slots: Vec<Option<KbFolder>> = folders.into_iter().map(Some).collect();
    let mut roots = take_children(None, &mut slots);
    roots.extend(slots.into_iter().flatten().map(|folder| KbFolderNode {
        folder,
        children: Vec::new(),
    }));
    roots
}

/// 名称归一化：去空白、非空、限长。
fn normalize_name(value: &str, label: &str, max: usize) -> Result<String, AppError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("{label}不能为空"),
        ));
    }
    if value.chars().count() > max {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("{label}长度不能超过 {max} 个字符"),
        ));
    }
    Ok(value.to_string())
}

/// 可选文本归一化：空白视为 None，限长。
fn normalize_optional(
    value: Option<&str>,
    label: &str,
    max: usize,
) -> Result<Option<String>, AppError> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > max {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("{label}长度不能超过 {max} 个字符"),
        ));
    }
    Ok(Some(value.to_string()))
}

/// 分页参数归一化：页号至少 1，每页 1..=100。
fn normalize_page(query: &mut KbDocumentQuery) {
    query.page = query.page.max(1);
    query.page_size = query.page_size.clamp(1, PAGE_SIZE_MAX);
}

/// 部门是否在调用者管理范围内。
fn in_dept_subtree(caller: &CallerContext, dept_id: i64) -> bool {
    match &caller.dept_subtree {
        None => true,
        Some(ids) => ids.contains(&dept_id),
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    fn folder(id: i64, parent_id: Option<i64>, name: &str) -> KbFolder {
        KbFolder {
            id,
            space_id: 1,
            parent_id,
            name: name.to_string(),
            ancestors: String::new(),
            summary: None,
            summary_status: 0,
            summary_version: 0,
            summary_source: 0,
            summary_prompt_version: None,
            summary_compiled_at: None,
            doc_count: 0,
            sort: 0,
            created_by: 1,
            created_at: Utc::now(),
            updated_by: None,
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn builds_folder_tree_and_keeps_orphans_as_roots() {
        let tree = build_folder_tree(vec![
            folder(1, None, "根"),
            folder(2, Some(1), "子目录"),
            folder(3, Some(2), "孙目录"),
            folder(4, Some(99), "孤儿"),
        ]);
        assert_eq!(tree.len(), 2, "根节点 + 孤儿节点");
        assert_eq!(tree[0].folder.id, 1);
        assert_eq!(tree[0].children[0].folder.id, 2);
        assert_eq!(tree[0].children[0].children[0].folder.id, 3);
        assert_eq!(tree[1].folder.id, 4);
    }

    #[test]
    fn normalizes_names_and_pages() {
        assert_eq!(
            normalize_name("  售后手册  ", "目录名称", 8).unwrap(),
            "售后手册"
        );
        assert!(normalize_name("   ", "目录名称", 8).is_err());
        assert!(normalize_name("超过长度上限", "目录名称", 3).is_err());

        let mut query = KbDocumentQuery {
            page: 0,
            page_size: 1000,
            ..KbDocumentQuery::default()
        };
        normalize_page(&mut query);
        assert_eq!(query.page, 1);
        assert_eq!(query.page_size, PAGE_SIZE_MAX);
    }
}
