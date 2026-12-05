use chrono::Utc;
use serde_json::{Value, json};

use crate::config::AppConfig;
use crate::domain::{
    FileCreateInput, FilePageQuery, FileRecord, FileReferenceGuard, FileRepository, Storage,
    StorageRepository, ToolRepository,
};
use crate::error::AppError;
use crate::infra::storage;
use crate::service::access::{CallerContext, ensure_tool};
use crate::utils::time::unix_millis;

const NAME_MAX: usize = 255;
const EXT_MAX: usize = 16;
/// 文本读取允许的最大文件字节数：超过时拒绝，避免整文件读入内存。
const TEXT_READ_MAX_BYTES: i64 = 8 * 1024 * 1024;
/// 文本读取默认返回字符数。
const TEXT_READ_DEFAULT_CHARS: usize = 4000;
/// 文本读取单次返回字符数上限。
const TEXT_READ_MAX_CHARS: usize = 12000;
/// 智能体生成文本文件的单文件上限（字节）。
const TEXT_CREATE_MAX_BYTES: usize = 1024 * 1024;

/// 文件策略：由配置装配，业务模块只读取不判断形态。
#[derive(Debug, Clone)]
pub struct StoragePolicy {
    /// 本地存储根目录（连接未配置时的兜底）
    pub local_root: String,
    /// 单文件上传上限（字节）
    pub max_upload_bytes: usize,
    /// 预签名临时链接有效期（秒）
    pub presign_ttl_seconds: i64,
    /// 本地存储预签名链接的外网基地址；为空返回相对路径
    pub public_base_url: String,
    /// 本地存储临时链接签名密钥（与令牌密钥域分离使用）
    pub url_secret: String,
    /// 是否允许 S3 端点使用私网地址；回环、链路本地与云元数据始终拒绝
    pub allow_private_endpoint: bool,
}

impl StoragePolicy {
    /// 由应用配置装配存储策略：上传上限、链接有效期与签名密钥。
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            local_root: config.storage.local_root.clone(),
            max_upload_bytes: (config.storage.max_upload_mb as usize).saturating_mul(1024 * 1024),
            presign_ttl_seconds: config.storage.presign_ttl_seconds,
            public_base_url: config
                .storage
                .public_base_url
                .trim_end_matches('/')
                .to_string(),
            url_secret: config.auth.jwt_secret.clone(),
            allow_private_endpoint: config.storage.allow_private_endpoint,
        }
    }

    /// 全局上传上限的配置默认值（数据库设置缺失时回退）。
    pub fn default_max_upload_mb(&self) -> i64 {
        (self.max_upload_bytes / (1024 * 1024)).max(1) as i64
    }
}

/// 上传草稿：二进制内容由接口层读取，服务层负责校验与落存储。
#[derive(Debug, Clone)]
pub struct FileDraft {
    /// 原始文件名，落库前会做归一化
    pub name: String,
    /// 前端声明的类型，最终以内容魔数为准
    pub mime: Option<String>,
    /// 文件二进制内容
    pub content: Vec<u8>,
    /// 为空时使用默认连接
    pub storage_id: Option<i64>,
}

/// 文件视图：元数据 + 临时下载链接。
#[derive(Debug, Clone)]
pub struct FileView {
    /// 文件元数据（只存内容哈希，不存 URL）
    pub record: FileRecord,
    /// 带时效的临时下载链接
    pub url: String,
    /// 链接失效时间（毫秒时间戳）
    pub url_expires_at: i64,
}

/// 文本读取结果：按字符分页，避免大文件一次性进入模型上下文。
#[derive(Debug, Clone)]
pub struct FileText {
    /// 文件元数据
    pub record: FileRecord,
    /// 实际使用的编码：utf-8 / utf-16le / utf-16be / gbk
    pub encoding: &'static str,
    /// 本次起始字符偏移
    pub offset: usize,
    /// 本次实际返回字符数
    pub limit: usize,
    /// 文件总字符数
    pub total_chars: usize,
    /// 本次返回的文本片段
    pub content: String,
    /// 下一页起始字符偏移；None 表示已到末尾
    pub next_offset: Option<usize>,
}

/// 文件领域服务：上传、列表、删除与临时下载链接。
pub struct FileService<'a> {
    files: &'a dyn FileRepository,
    storages: &'a dyn StorageRepository,
    tools: &'a dyn ToolRepository,
    guard: &'a dyn FileReferenceGuard,
    policy: &'a StoragePolicy,
}

impl<'a> FileService<'a> {
    /// 绑定仓储、引用保护与存储策略。
    pub fn new(
        files: &'a dyn FileRepository,
        storages: &'a dyn StorageRepository,
        tools: &'a dyn ToolRepository,
        guard: &'a dyn FileReferenceGuard,
        policy: &'a StoragePolicy,
    ) -> Self {
        Self {
            files,
            storages,
            tools,
            guard,
            policy,
        }
    }

    /// 分页查询：范围条件由仓储注入，返回结果统一附带临时链接。
    pub async fn page(
        &self,
        caller: &CallerContext,
        query: FilePageQuery,
    ) -> Result<(i64, Vec<FileView>), AppError> {
        ensure_tool(caller, self.tools, "file.list").await?;
        let page = self.files.page(&query, &caller.scope).await?;
        let storages = self.storages.list_all().await?;
        let mut views = Vec::with_capacity(page.list.len());
        for record in &page.list {
            let storage = storages
                .iter()
                .find(|storage| storage.id == record.storage_id)
                .ok_or_else(|| {
                    AppError::bad_request("file.storage_missing", "文件所属存储连接不存在")
                })?;
            views.push(self.build_view(record, storage).await?);
        }
        Ok((page.total, views))
    }

    /// 按 id 读取文件：先按调用者范围校验，再签发临时链接。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<FileView, AppError> {
        ensure_tool(caller, self.tools, "file.get").await?;
        let record = self
            .files
            .find_scoped(id, &caller.scope)
            .await?
            .ok_or_else(|| AppError::not_found("file.not_found", "文件不存在"))?;
        let storage = self.storage_of(&record).await?;
        self.build_view(&record, &storage).await
    }

    /// 上传：按「上传人 + 内容哈希」去重后写入存储，归属取调用者快照。
    ///
    /// 同一上传人再次上传相同内容时直接返回已有文件 id，不新增元数据；
    /// 命中去重时沿用首次上传的存储连接。
    pub async fn upload(
        &self,
        caller: &CallerContext,
        draft: &FileDraft,
    ) -> Result<FileView, AppError> {
        ensure_tool(caller, self.tools, "file.upload").await?;
        self.store(caller, draft).await
    }

    /// 个人头像上传：本人自助能力，不依赖文件管理工具授权。
    pub async fn upload_avatar(
        &self,
        caller: &CallerContext,
        draft: &FileDraft,
    ) -> Result<FileView, AppError> {
        self.store(caller, draft).await
    }

    /// 上传落库：校验、去重与写入存储。
    async fn store(&self, caller: &CallerContext, draft: &FileDraft) -> Result<FileView, AppError> {
        if draft.content.is_empty() {
            return Err(AppError::bad_request("file.empty", "不能上传空文件"));
        }
        let max_upload_bytes = self.upload_limit_bytes().await?;
        if draft.content.len() > max_upload_bytes {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("文件大小不能超过 {} MB", max_upload_bytes / (1024 * 1024)),
            ));
        }
        // 类型以内容魔数为准：拒绝 SVG，活动内容类型回落为八位字节流
        let mime =
            crate::utils::mime::upload_mime(&draft.name, draft.mime.as_deref(), &draft.content)
                .map_err(|message| {
                    AppError::bad_request("file.invalid_mime", message.to_string())
                })?;
        let dept_id = caller
            .dept_id
            .ok_or_else(|| AppError::forbidden("user.dept_missing", "当前用户未归属部门"))?;

        // 先校验目标连接，再按内容哈希判定是否为重复上传
        let storage = self.resolve_storage(draft.storage_id).await?;
        let content_hash = storage::sha256_hex(&draft.content);
        if let Some(existing) = self
            .files
            .find_by_uploader_hash(caller.user_id, &content_hash)
            .await?
        {
            let existing_storage = self.storage_of(&existing).await?;
            return self.build_view(&existing, &existing_storage).await;
        }

        let driver = storage::build(&storage, self.policy.allow_private_endpoint)?;
        let key = storage::object_key(&content_hash);
        if !driver.exists(&key).await? {
            driver.put(&key, &draft.content, Some(&mime)).await?;
        }

        let name = sanitize_name(&draft.name);
        let record = self
            .files
            .create(&FileCreateInput {
                storage_id: storage.id,
                content_hash,
                ext: extension_of(&name),
                name,
                mime: Some(mime),
                size: i64::try_from(draft.content.len()).unwrap_or(i64::MAX),
                dept_id,
                create_by: caller.user_id,
            })
            .await?;
        self.build_view(&record, &storage).await
    }

    /// 删除：先条件删除元数据，再在无引用时清理存储对象。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "file.delete").await?;
        let record = match self.files.find_scoped(id, &caller.scope).await? {
            Some(record) => record,
            None => {
                return if self.files.find(id).await?.is_some() {
                    Err(AppError::forbidden("file.forbidden", "无权操作该文件"))
                } else {
                    Err(AppError::not_found("file.not_found", "文件不存在"))
                };
            }
        };

        // 业务引用优先于同哈希清理：消息附件或未删除的知识文档仍指向该行时禁止删除
        if self.guard.file_referenced(record.id).await? {
            return Err(AppError::bad_request(
                "file.referenced",
                "文件已被会话消息或知识库文档引用，无法删除",
            ));
        }
        // 软删的知识文档仍持有 file_id 外键：先释放悬挂引用再删除，避免外键约束报错
        self.guard.release_soft_deleted(record.id).await?;

        if !self.files.delete_scoped(id, &caller.scope).await? {
            return Err(AppError::not_found("file.not_found", "文件不存在"));
        }
        if self
            .files
            .count_by_hash(record.storage_id, &record.content_hash)
            .await?
            > 0
        {
            return Ok(());
        }
        if let Some(storage) = self.storages.find(record.storage_id).await?
            && let Ok(driver) = storage::build(&storage, self.policy.allow_private_endpoint)
            && let Err(error) = driver
                .delete(&storage::object_key(&record.content_hash))
                .await
        {
            tracing::warn!(error = %error, file_id = record.id, "清理存储对象失败");
        }
        Ok(())
    }

    /// 预签名下载：读取元数据与对象字节（服务端校验签名后调用）。
    pub async fn content(&self, id: i64) -> Result<(FileRecord, Vec<u8>), AppError> {
        let record = self
            .files
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("file.not_found", "文件不存在"))?;
        let storage = self.storage_of(&record).await?;
        let driver = storage::build(&storage, self.policy.allow_private_endpoint)?;
        let bytes = driver
            .read(&storage::object_key(&record.content_hash))
            .await?;
        Ok((record, bytes))
    }

    /// 读取文本文件内容：先按调用者数据范围校验，再按字符分页返回。
    ///
    /// `offset` 与 `limit` 均为字符数；`limit` 缺省 4000，上限 12000。
    pub async fn read_text(
        &self,
        caller: &CallerContext,
        id: i64,
        offset: Option<usize>,
        limit: Option<usize>,
    ) -> Result<FileText, AppError> {
        ensure_tool(caller, self.tools, "file.read").await?;
        let record = self
            .files
            .find_scoped(id, &caller.scope)
            .await?
            .ok_or_else(|| AppError::not_found("file.not_found", "文件不存在"))?;

        if !is_text_file(&record.name, record.mime.as_deref()) {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!(
                    "文件不是文本类型（mime={}），无法按文本读取",
                    record.mime.as_deref().unwrap_or("未知")
                ),
            ));
        }
        if record.size > TEXT_READ_MAX_BYTES {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!(
                    "文件超过 {} MB，不支持按文本读取",
                    TEXT_READ_MAX_BYTES / (1024 * 1024)
                ),
            ));
        }

        let storage = self.storage_of(&record).await?;
        let driver = storage::build(&storage, self.policy.allow_private_endpoint)?;
        let bytes = driver
            .read(&storage::object_key(&record.content_hash))
            .await?;
        let (content, encoding) = decode_text(&bytes)?;

        let total_chars = content.chars().count();
        let start = offset.unwrap_or(0).min(total_chars);
        let limit = limit
            .unwrap_or(TEXT_READ_DEFAULT_CHARS)
            .clamp(1, TEXT_READ_MAX_CHARS);
        let taken = limit.min(total_chars - start);
        let content = content.chars().skip(start).take(taken).collect();
        let next_offset = (start + taken < total_chars).then_some(start + taken);

        Ok(FileText {
            record,
            encoding,
            offset: start,
            limit: taken,
            total_chars,
            content,
            next_offset,
        })
    }

    /// 将文本内容保存为文件：复用上传去重与默认存储连接。
    pub async fn create_text(
        &self,
        caller: &CallerContext,
        name: &str,
        content: &str,
        mime: Option<&str>,
        storage_id: Option<i64>,
    ) -> Result<FileView, AppError> {
        ensure_tool(caller, self.tools, "file.text.create").await?;
        if content.is_empty() {
            return Err(AppError::bad_request("file.text_empty", "文本内容不能为空"));
        }
        if content.len() > TEXT_CREATE_MAX_BYTES {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("文本内容不能超过 {} KB", TEXT_CREATE_MAX_BYTES / 1024),
            ));
        }
        let draft = FileDraft {
            name: name.to_string(),
            mime: Some(mime.unwrap_or("text/plain; charset=utf-8").to_string()),
            content: content.as_bytes().to_vec(),
            storage_id,
        };
        self.store(caller, &draft).await
    }

    /// 校验本地存储临时链接：有效期 + HMAC 签名。
    pub fn verify_local_url(&self, id: i64, expires: i64, signature: &str) -> Result<(), AppError> {
        if expires < Utc::now().timestamp() {
            return Err(AppError::forbidden("file.link_expired", "链接已过期"));
        }
        let expected = sign_file_url(&self.policy.url_secret, id, expires);
        if expected != signature {
            return Err(AppError::forbidden("file.link_invalid", "链接签名无效"));
        }
        Ok(())
    }

    /// 全局上传上限（字节）：数据库设置为准，缺失时回退到配置默认值。
    pub async fn upload_limit_bytes(&self) -> Result<usize, AppError> {
        let max_upload_mb = match self.storages.find_setting().await? {
            Some(setting) => setting.max_upload_mb,
            None => self.policy.default_max_upload_mb(),
        };
        Ok(usize::try_from(max_upload_mb)
            .unwrap_or(usize::MAX)
            .saturating_mul(1024 * 1024))
    }

    async fn resolve_storage(&self, storage_id: Option<i64>) -> Result<Storage, AppError> {
        let storage = match storage_id {
            Some(id) => self.storages.find(id).await?,
            None => self.storages.find_default().await?,
        };
        let storage = storage.ok_or_else(|| {
            AppError::bad_request(
                "storage.not_configured",
                "未配置存储连接，请先在文件管理中新增并设置默认连接",
            )
        })?;
        if storage.status != 1 {
            return Err(AppError::bad_request("storage.disabled", "存储连接已停用"));
        }
        Ok(storage)
    }

    async fn storage_of(&self, record: &FileRecord) -> Result<Storage, AppError> {
        self.storages
            .find(record.storage_id)
            .await?
            .ok_or_else(|| AppError::bad_request("file.storage_missing", "文件所属存储连接不存在"))
    }

    /// 生成临时下载链接：S3 走 SigV4 预签名，本地由服务端签发。
    async fn build_view(
        &self,
        record: &FileRecord,
        storage: &Storage,
    ) -> Result<FileView, AppError> {
        let (url, url_expires_at) = signed_url(
            self.policy,
            storage,
            record.id,
            &record.content_hash,
            record.mime.as_deref(),
        )
        .await?;
        Ok(FileView {
            record: record.clone(),
            url,
            url_expires_at,
        })
    }
}

/// 统一生成文件临时下载链接，返回链接与失效毫秒时间戳。
///
/// 链接携带时效，不进入缓存；文件服务与出口翻译共用同一签名逻辑。
/// 只有白名单栅格图片允许内联，其余内容在对象存储侧通过响应覆盖强制下载。
pub async fn signed_url(
    policy: &StoragePolicy,
    storage: &Storage,
    file_id: i64,
    content_hash: &str,
    mime: Option<&str>,
) -> anyhow::Result<(String, i64)> {
    let expires_at = Utc::now().timestamp_millis() + policy.presign_ttl_seconds * 1000;
    let url = if storage.driver == "s3" {
        let driver = storage::build(storage, policy.allow_private_endpoint)?;
        let force_download = crate::utils::mime::inline_image_mime(mime).is_none();
        driver
            .presign_get(
                &storage::object_key(content_hash),
                policy.presign_ttl_seconds,
                force_download,
            )
            .await?
    } else {
        let expires = expires_at / 1000;
        format!(
            "{}/api/v1/files/{}/content?expires={expires}&signature={}",
            policy.public_base_url,
            file_id,
            sign_file_url(&policy.url_secret, file_id, expires)
        )
    };
    Ok((url, expires_at))
}

fn sign_file_url(secret: &str, id: i64, expires: i64) -> String {
    storage::hmac_sha256_hex(secret, &format!("file:{id}:{expires}"))
}

/// 文本类型判定：MIME 优先，扩展名兜底（上传时活动类型会回落为八位字节流）。
fn is_text_file(name: &str, mime: Option<&str>) -> bool {
    if let Some(mime) = mime {
        let base = mime
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if base.starts_with("text/")
            || matches!(
                base.as_str(),
                "application/json"
                    | "application/xml"
                    | "application/yaml"
                    | "application/x-yaml"
                    | "application/toml"
                    | "application/javascript"
                    | "application/x-javascript"
                    | "application/sql"
                    | "application/x-sh"
            )
            || base.ends_with("+json")
            || base.ends_with("+xml")
            || base.ends_with("+yaml")
        {
            return true;
        }
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "markdown"
            | "log"
            | "csv"
            | "tsv"
            | "json"
            | "jsonl"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "rs"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cs"
            | "rb"
            | "php"
            | "sql"
            | "sh"
            | "bash"
            | "ps1"
            | "bat"
            | "ini"
            | "conf"
            | "cfg"
            | "env"
            | "properties"
    )
}

/// 文本解码：识别 BOM，优先 UTF-8，失败回退 GBK；二进制内容直接拒绝。
pub(crate) fn decode_text(bytes: &[u8]) -> Result<(String, &'static str), AppError> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let text = std::str::from_utf8(rest)
            .map_err(|_| AppError::bad_request("file.text_invalid", "文本不是合法 UTF-8"))?;
        return Ok((text.to_string(), "utf-8"));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (text, had_errors) = encoding_rs::UTF_16LE.decode_without_bom_handling(rest);
        return if had_errors {
            Err(AppError::bad_request(
                "file.text_invalid",
                "UTF-16LE 文本解码失败",
            ))
        } else {
            Ok((text.into_owned(), "utf-16le"))
        };
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (text, had_errors) = encoding_rs::UTF_16BE.decode_without_bom_handling(rest);
        return if had_errors {
            Err(AppError::bad_request(
                "file.text_invalid",
                "UTF-16BE 文本解码失败",
            ))
        } else {
            Ok((text.into_owned(), "utf-16be"))
        };
    }
    if bytes.contains(&0) {
        return Err(AppError::bad_request(
            "file.binary_content",
            "文件含二进制字节，无法按文本读取",
        ));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok((text.to_string(), "utf-8")),
        Err(_) => {
            let (text, _, had_errors) = encoding_rs::GBK.decode(bytes);
            if had_errors {
                Err(AppError::bad_request(
                    "file.encoding_unsupported",
                    "文本编码无法识别（仅支持 UTF-8 / UTF-16 / GBK）",
                ))
            } else {
                Ok((text.into_owned(), "gbk"))
            }
        }
    }
}

/// 文件名归一化：去掉路径与控制字符，限制长度。
fn sanitize_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw)
        .chars()
        .filter(|value| !value.is_control())
        .collect::<String>();
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return "未命名文件".to_string();
    }
    trimmed.chars().take(NAME_MAX).collect()
}

/// 扩展名：取最后一段，仅保留字母数字且不超过 16 个字符。
fn extension_of(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.trim().to_lowercase();
    if ext.is_empty()
        || ext.chars().count() > EXT_MAX
        || !ext.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(ext)
}

/// 文件对外视图：id 与归属统一字符串化，时间输出毫秒时间戳。
pub fn file_json(view: &FileView) -> Value {
    let record = &view.record;
    json!({
        "id": crate::utils::id_json::id_text(record.id),
        "storageId": crate::utils::id_json::id_text(record.storage_id),
        "storageName": record.storage_name,
        "driver": record.driver,
        "hash": record.content_hash,
        "name": record.name,
        "ext": record.ext,
        "mime": record.mime,
        "size": record.size,
        "deptId": crate::utils::id_json::id_text(record.dept_id),
        "deptName": record.dept_name,
        "createBy": crate::utils::id_json::id_text(record.create_by),
        "uploaderName": record.uploader_name,
        "url": view.url,
        "urlExpiresAt": view.url_expires_at,
        "createdAt": unix_millis(record.create_time),
    })
}

/// 文件分页视图。
pub fn file_page_json(total: i64, views: &[FileView]) -> Value {
    json!({
        "total": total,
        "list": views.iter().map(file_json).collect::<Vec<Value>>(),
    })
}

/// 文本读取视图：内容按字符分页，附带续读偏移。
pub fn file_text_json(text: &FileText) -> Value {
    json!({
        "id": crate::utils::id_json::id_text(text.record.id),
        "name": text.record.name,
        "mime": text.record.mime,
        "size": text.record.size,
        "encoding": text.encoding,
        "offset": text.offset,
        "limit": text.limit,
        "totalChars": text.total_chars,
        "content": text.content,
        "truncated": text.next_offset.is_some(),
        "nextOffset": text.next_offset,
    })
}

/// 文本落库视图：只返回必要元数据，不把临时下载链接带进模型上下文。
pub fn file_text_created_json(view: &FileView) -> Value {
    json!({
        "id": crate::utils::id_json::id_text(view.record.id),
        "name": view.record.name,
        "mime": view.record.mime,
        "size": view.record.size,
        "hash": view.record.content_hash,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;
    use crate::domain::{FilePage, ScopeCondition, StorageSetting, Tool, ToolRepository};

    struct FakeFiles {
        records: Mutex<Vec<FileRecord>>,
        next_id: AtomicI64,
    }

    impl FakeFiles {
        fn new() -> Self {
            Self {
                records: Mutex::new(Vec::new()),
                next_id: AtomicI64::new(1),
            }
        }

        fn count(&self) -> usize {
            self.records.lock().unwrap().len()
        }
    }

    #[async_trait::async_trait]
    impl FileRepository for FakeFiles {
        async fn page(
            &self,
            _query: &FilePageQuery,
            _scope: &crate::domain::ScopeCondition,
        ) -> anyhow::Result<FilePage> {
            let records = self.records.lock().unwrap().clone();
            Ok(FilePage {
                total: records.len() as i64,
                list: records,
            })
        }

        async fn find(&self, id: i64) -> anyhow::Result<Option<FileRecord>> {
            Ok(self
                .records
                .lock()
                .unwrap()
                .iter()
                .find(|record| record.id == id)
                .cloned())
        }

        async fn find_scoped(
            &self,
            id: i64,
            _scope: &crate::domain::ScopeCondition,
        ) -> anyhow::Result<Option<FileRecord>> {
            self.find(id).await
        }

        async fn create(&self, input: &FileCreateInput) -> anyhow::Result<FileRecord> {
            let mut records = self.records.lock().unwrap();
            if let Some(existing) = records
                .iter()
                .find(|record| {
                    record.create_by == input.create_by && record.content_hash == input.content_hash
                })
                .cloned()
            {
                return Ok(existing);
            }
            let record = FileRecord {
                id: self.next_id.fetch_add(1, Ordering::SeqCst),
                storage_id: input.storage_id,
                storage_name: "测试存储".into(),
                driver: "local".into(),
                content_hash: input.content_hash.clone(),
                name: input.name.clone(),
                ext: input.ext.clone(),
                mime: input.mime.clone(),
                size: input.size,
                dept_id: input.dept_id,
                dept_name: Some("测试部门".into()),
                create_by: input.create_by,
                uploader_name: Some(format!("用户{}", input.create_by)),
                create_time: Utc::now(),
            };
            records.push(record.clone());
            Ok(record)
        }

        async fn find_by_uploader_hash(
            &self,
            create_by: i64,
            content_hash: &str,
        ) -> anyhow::Result<Option<FileRecord>> {
            Ok(self
                .records
                .lock()
                .unwrap()
                .iter()
                .find(|record| record.create_by == create_by && record.content_hash == content_hash)
                .cloned())
        }

        async fn delete_scoped(
            &self,
            id: i64,
            _scope: &crate::domain::ScopeCondition,
        ) -> anyhow::Result<bool> {
            let mut records = self.records.lock().unwrap();
            let before = records.len();
            records.retain(|record| record.id != id);
            Ok(records.len() != before)
        }

        async fn count_by_hash(&self, storage_id: i64, content_hash: &str) -> anyhow::Result<i64> {
            Ok(self
                .records
                .lock()
                .unwrap()
                .iter()
                .filter(|record| {
                    record.storage_id == storage_id && record.content_hash == content_hash
                })
                .count() as i64)
        }
    }

    struct FakeStorages {
        root: String,
        max_upload_mb: i64,
    }

    impl FakeStorages {
        fn storage(&self) -> Storage {
            Storage {
                id: 1,
                name: "测试存储".into(),
                driver: "local".into(),
                root_path: Some(self.root.clone()),
                endpoint: None,
                region: None,
                bucket: None,
                access_key: None,
                secret_key: None,
                is_default: true,
                status: 1,
                remark: None,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            }
        }
    }

    #[async_trait::async_trait]
    impl StorageRepository for FakeStorages {
        async fn list_all(&self) -> anyhow::Result<Vec<Storage>> {
            Ok(vec![self.storage()])
        }

        async fn find(&self, _id: i64) -> anyhow::Result<Option<Storage>> {
            Ok(Some(self.storage()))
        }

        async fn find_default(&self) -> anyhow::Result<Option<Storage>> {
            Ok(Some(self.storage()))
        }

        async fn name_exists(&self, _name: &str, _exclude_id: Option<i64>) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn create(&self, _input: &crate::domain::StorageInput) -> anyhow::Result<Storage> {
            Ok(self.storage())
        }

        async fn update(
            &self,
            _id: i64,
            _input: &crate::domain::StorageInput,
        ) -> anyhow::Result<Option<Storage>> {
            Ok(Some(self.storage()))
        }

        async fn delete(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn set_default(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(true)
        }

        async fn count_files(&self, _id: i64) -> anyhow::Result<i64> {
            Ok(0)
        }

        async fn find_setting(&self) -> anyhow::Result<Option<StorageSetting>> {
            Ok(Some(StorageSetting {
                max_upload_mb: self.max_upload_mb,
                update_by: None,
                updated_at: Utc::now(),
            }))
        }

        async fn save_setting(
            &self,
            max_upload_mb: i64,
            update_by: Option<i64>,
        ) -> anyhow::Result<StorageSetting> {
            Ok(StorageSetting {
                max_upload_mb,
                update_by,
                updated_at: Utc::now(),
            })
        }
    }

    struct GrantedTools;
    #[async_trait::async_trait]
    impl ToolRepository for GrantedTools {
        async fn list_registered(&self) -> anyhow::Result<Vec<Tool>> {
            Ok(Vec::new())
        }

        async fn page_grouped(
            &self,
            _query: &crate::domain::ToolPageQuery,
        ) -> anyhow::Result<crate::domain::ToolModulePage> {
            Ok(crate::domain::ToolModulePage::default())
        }

        async fn find_tool(&self, _id: i64) -> anyhow::Result<Option<Tool>> {
            Ok(None)
        }

        async fn find_by_name(&self, _name: &str) -> anyhow::Result<Option<Tool>> {
            Ok(None)
        }

        async fn list_for_user(&self, _user_id: i64) -> anyhow::Result<Vec<Tool>> {
            let tool = |name: &str, description: &str| Tool {
                id: 1,
                name: name.into(),
                module: "file".into(),
                description: description.into(),
                input_schema: json!({"type": "object"}),
                output_schema: None,
                exposure: "api".into(),
                route: None,
                source: "macro".into(),
                version: "0.1.0".into(),
                status: "registered".into(),
                super_only: false,
            };
            Ok(vec![
                tool("file.upload", "上传文件"),
                tool("file.list", "查询文件"),
                tool("file.get", "文件详情"),
                tool("file.read", "读取文本文件"),
                tool("file.text.create", "保存文本文件"),
                tool("file.delete", "删除文件"),
            ])
        }

        async fn update_status(&self, _id: i64, _status: &str) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn delete(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }
    }

    /// 默认无业务引用的保护桩：除专门用例外的删除行为保持不变。
    struct NoReferences;

    #[async_trait::async_trait]
    impl FileReferenceGuard for NoReferences {
        async fn file_referenced(&self, _file_id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn release_soft_deleted(&self, _file_id: i64) -> anyhow::Result<u64> {
            Ok(0)
        }
    }

    /// 始终命中引用的保护桩：验证被引用文件禁止删除。
    struct AlwaysReferenced;

    #[async_trait::async_trait]
    impl FileReferenceGuard for AlwaysReferenced {
        async fn file_referenced(&self, _file_id: i64) -> anyhow::Result<bool> {
            Ok(true)
        }

        async fn release_soft_deleted(&self, _file_id: i64) -> anyhow::Result<u64> {
            Ok(0)
        }
    }

    fn caller(user_id: i64) -> CallerContext {
        CallerContext {
            user_id,
            dept_id: Some(1),
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id },
            dept_subtree: Some(vec![1]),
            scope_rank: 1,
        }
    }

    fn draft(content: &[u8]) -> FileDraft {
        FileDraft {
            name: "报告.txt".into(),
            mime: Some("text/plain".into()),
            content: content.to_vec(),
            storage_id: None,
        }
    }

    fn named_draft(name: &str, mime: Option<&str>, content: &[u8]) -> FileDraft {
        FileDraft {
            name: name.into(),
            mime: mime.map(str::to_string),
            content: content.to_vec(),
            storage_id: None,
        }
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
    const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";

    #[tokio::test]
    async fn upload_reuses_file_id_for_same_uploader_and_hash() {
        let root = std::env::temp_dir().join(format!("lingo-file-svc-{}", uuid::Uuid::new_v4()));
        let files = FakeFiles::new();
        let storages = FakeStorages {
            root: root.to_string_lossy().to_string(),
            max_upload_mb: 1,
        };
        let policy = StoragePolicy {
            local_root: storages.root.clone(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };
        let service = FileService::new(&files, &storages, &GrantedTools, &NoReferences, &policy);
        let owner = caller(7);

        let first = service.upload(&owner, &draft(b"same")).await.unwrap();
        let again = service.upload(&owner, &draft(b"same")).await.unwrap();
        assert_eq!(first.record.id, again.record.id);
        assert_eq!(files.count(), 1, "同一上传人同一哈希不重复落库");

        let other = service.upload(&caller(8), &draft(b"same")).await.unwrap();
        assert_ne!(
            other.record.id, first.record.id,
            "不同上传人各自保留文件 id"
        );

        let changed = service.upload(&owner, &draft(b"other")).await.unwrap();
        assert_ne!(changed.record.id, first.record.id, "内容不同则生成新文件");

        let oversized = vec![0u8; 1024 * 1024 + 1];
        assert!(
            service.upload(&owner, &draft(&oversized)).await.is_err(),
            "超过全局上限的上传被拒绝"
        );

        let _ = tokio::fs::remove_dir_all(root).await;
    }

    #[tokio::test]
    async fn upload_rejects_svg_even_when_disguised() {
        let root = std::env::temp_dir().join(format!("lingo-file-svg-{}", uuid::Uuid::new_v4()));
        let files = FakeFiles::new();
        let storages = FakeStorages {
            root: root.to_string_lossy().to_string(),
            max_upload_mb: 1,
        };
        let policy = StoragePolicy {
            local_root: storages.root.clone(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };
        let service = FileService::new(&files, &storages, &GrantedTools, &NoReferences, &policy);
        let owner = caller(7);

        let cases: [(&str, Option<&str>, &[u8]); 3] = [
            ("avatar.svg", Some("image/svg+xml"), SVG),
            ("avatar.png", Some("image/png"), SVG),
            ("avatar.bin", Some("application/octet-stream"), SVG),
        ];
        for (name, mime, content) in cases {
            assert!(
                service
                    .upload(&owner, &named_draft(name, mime, content))
                    .await
                    .is_err(),
                "文件上传必须拒绝 SVG: {name}"
            );
            assert!(
                service
                    .upload_avatar(&owner, &named_draft(name, mime, content))
                    .await
                    .is_err(),
                "头像上传必须拒绝 SVG: {name}"
            );
        }
        assert_eq!(files.count(), 0, "被拒绝的上传不落库");

        let _ = tokio::fs::remove_dir_all(root).await;
    }

    #[tokio::test]
    async fn upload_normalizes_mime_and_rejects_spoofed_images() {
        let root = std::env::temp_dir().join(format!("lingo-file-mime-{}", uuid::Uuid::new_v4()));
        let files = FakeFiles::new();
        let storages = FakeStorages {
            root: root.to_string_lossy().to_string(),
            max_upload_mb: 1,
        };
        let policy = StoragePolicy {
            local_root: storages.root.clone(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };
        let service = FileService::new(&files, &storages, &GrantedTools, &NoReferences, &policy);
        let owner = caller(7);

        let image = service
            .upload(&owner, &named_draft("logo.png", Some("image/jpeg"), PNG))
            .await
            .unwrap();
        assert_eq!(
            image.record.mime.as_deref(),
            Some("image/png"),
            "图片类型以实际内容为准"
        );

        assert!(
            service
                .upload(
                    &owner,
                    &named_draft("fake.png", Some("image/png"), b"<html></html>")
                )
                .await
                .is_err(),
            "声明为图片但内容不符时必须拒绝"
        );

        let page = service
            .upload(
                &owner,
                &named_draft("a.html", Some("text/html"), b"<html></html>"),
            )
            .await
            .unwrap();
        assert_eq!(
            page.record.mime.as_deref(),
            Some("application/octet-stream"),
            "活动内容类型回落为八位字节流"
        );

        let _ = tokio::fs::remove_dir_all(root).await;
    }

    #[tokio::test]
    async fn delete_rejects_files_referenced_by_business_data() {
        let root = std::env::temp_dir().join(format!("lingo-file-ref-{}", uuid::Uuid::new_v4()));
        let files = FakeFiles::new();
        let storages = FakeStorages {
            root: root.to_string_lossy().to_string(),
            max_upload_mb: 1,
        };
        let policy = StoragePolicy {
            local_root: storages.root.clone(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };
        let service =
            FileService::new(&files, &storages, &GrantedTools, &AlwaysReferenced, &policy);
        let owner = caller(7);

        let uploaded = service.upload(&owner, &draft(b"referenced")).await.unwrap();
        assert!(
            service.delete(&owner, uploaded.record.id).await.is_err(),
            "业务仍引用时禁止删除"
        );
        assert_eq!(files.count(), 1, "被引用文件保留元数据");

        let _ = tokio::fs::remove_dir_all(root).await;
    }

    #[test]
    fn sanitizes_paths_and_blank_names() {
        assert_eq!(sanitize_name("../../report.pdf"), "report.pdf");
        assert_eq!(sanitize_name("C:\\temp\\a.txt"), "a.txt");
        assert_eq!(sanitize_name("   "), "未命名文件");
        assert_eq!(sanitize_name(&"文".repeat(300)).chars().count(), NAME_MAX);
    }

    #[test]
    fn extracts_safe_extensions_only() {
        assert_eq!(extension_of("report.PDF"), Some("pdf".into()));
        assert_eq!(extension_of("archive.tar.gz"), Some("gz".into()));
        assert_eq!(extension_of("no-extension"), None);
        assert_eq!(extension_of("weird.中文"), None);
        assert_eq!(extension_of("trailing."), None);
    }

    #[test]
    fn local_signature_is_stable_and_scoped() {
        let signature = sign_file_url("secret", 7, 1_700_000_000);
        assert_eq!(signature, sign_file_url("secret", 7, 1_700_000_000));
        assert_ne!(signature, sign_file_url("secret", 8, 1_700_000_000));
        assert_ne!(signature, sign_file_url("secret", 7, 1_700_000_001));
        assert_eq!(signature.len(), 64);
    }

    #[tokio::test]
    async fn local_signed_url_matches_signature_contract() {
        let storage = FakeStorages {
            root: "data/files".into(),
            max_upload_mb: 1,
        }
        .storage();
        let policy = StoragePolicy {
            local_root: storage.root_path.clone().unwrap(),
            max_upload_bytes: 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };

        let (url, expires_at) = signed_url(&policy, &storage, 7, "hash", None)
            .await
            .unwrap();
        let expires = expires_at / 1000;
        assert_eq!(
            url,
            format!(
                "/api/v1/files/7/content?expires={expires}&signature={}",
                sign_file_url("secret", 7, expires)
            ),
            "本地链接由文件 id 与有效期签名生成"
        );
    }

    #[tokio::test]
    async fn read_text_pages_by_chars_and_detects_encoding() {
        let root = std::env::temp_dir().join(format!("lingo-file-read-{}", uuid::Uuid::new_v4()));
        let files = FakeFiles::new();
        let storages = FakeStorages {
            root: root.to_string_lossy().to_string(),
            max_upload_mb: 1,
        };
        let policy = StoragePolicy {
            local_root: storages.root.clone(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };
        let service = FileService::new(&files, &storages, &GrantedTools, &NoReferences, &policy);
        let owner = caller(7);

        let uploaded = service
            .upload(
                &owner,
                &named_draft("note.txt", Some("text/plain"), "你好世界".as_bytes()),
            )
            .await
            .unwrap();
        let first = service
            .read_text(&owner, uploaded.record.id, None, Some(2))
            .await
            .unwrap();
        assert_eq!(first.content, "你好");
        assert_eq!(first.encoding, "utf-8");
        assert_eq!(first.total_chars, 4);
        assert_eq!(first.limit, 2);
        assert_eq!(first.next_offset, Some(2));

        let second = service
            .read_text(&owner, uploaded.record.id, first.next_offset, Some(2))
            .await
            .unwrap();
        assert_eq!(second.content, "世界");
        assert_eq!(second.next_offset, None, "读到末尾不再返回续读偏移");

        let gbk = service
            .upload(
                &owner,
                &named_draft("gbk.txt", Some("text/plain"), &[0xC4, 0xE3, 0xBA, 0xC3]),
            )
            .await
            .unwrap();
        let decoded = service
            .read_text(&owner, gbk.record.id, None, None)
            .await
            .unwrap();
        assert_eq!(decoded.encoding, "gbk");
        assert_eq!(decoded.content, "你好");

        let utf16 = service
            .upload(
                &owner,
                &named_draft(
                    "utf16.txt",
                    Some("text/plain"),
                    &[0xFF, 0xFE, 0x60, 0x4F, 0x7D, 0x59],
                ),
            )
            .await
            .unwrap();
        let decoded = service
            .read_text(&owner, utf16.record.id, None, None)
            .await
            .unwrap();
        assert_eq!(decoded.encoding, "utf-16le");
        assert_eq!(decoded.content, "你好");

        let binary = service
            .upload(&owner, &named_draft("logo.png", Some("image/png"), PNG))
            .await
            .unwrap();
        assert!(
            service
                .read_text(&owner, binary.record.id, None, None)
                .await
                .is_err(),
            "非文本文件不进入文本读取通道"
        );

        let _ = tokio::fs::remove_dir_all(root).await;
    }

    #[tokio::test]
    async fn create_text_saves_content_and_reads_it_back() {
        let root = std::env::temp_dir().join(format!("lingo-file-save-{}", uuid::Uuid::new_v4()));
        let files = FakeFiles::new();
        let storages = FakeStorages {
            root: root.to_string_lossy().to_string(),
            max_upload_mb: 1,
        };
        let policy = StoragePolicy {
            local_root: storages.root.clone(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        };
        let service = FileService::new(&files, &storages, &GrantedTools, &NoReferences, &policy);
        let owner = caller(7);

        let created = service
            .create_text(
                &owner,
                "note.md",
                "# 标题\n正文",
                Some("text/markdown"),
                None,
            )
            .await
            .unwrap();
        assert_eq!(created.record.name, "note.md");
        assert_eq!(created.record.mime.as_deref(), Some("text/markdown"));

        let back = service
            .read_text(&owner, created.record.id, None, None)
            .await
            .unwrap();
        assert_eq!(back.content, "# 标题\n正文");

        assert!(
            service
                .create_text(&owner, "empty.txt", "", None, None)
                .await
                .is_err(),
            "空文本不落库"
        );

        let _ = tokio::fs::remove_dir_all(root).await;
    }
}
