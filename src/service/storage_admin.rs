use chrono::Utc;
use serde_json::{Value, json};

use crate::config::MAX_UPLOAD_MB;
use crate::domain::{Storage, StorageInput, StorageRepository, StorageSetting, ToolRepository};
use crate::error::AppError;
use crate::infra::{outbound, storage};
use crate::service::access::{CallerContext, ensure_tool};
use crate::service::file::StoragePolicy;
use crate::utils::time::unix_millis;

const NAME_MAX: usize = 64;
const REMARK_MAX: usize = 500;

/// 存储连接写入草稿。
#[derive(Debug, Clone)]
pub struct StorageDraft {
    /// 连接名称，全局唯一
    pub name: String,
    /// local | s3
    pub driver: String,
    /// 本地存储根目录，留空回退配置默认值
    pub root_path: Option<String>,
    /// 对象存储端点（仅 S3 使用）
    pub endpoint: Option<String>,
    /// 对象存储区域（仅 S3 使用，缺省 us-east-1）
    pub region: Option<String>,
    /// 存储桶名称（仅 S3 使用）
    pub bucket: Option<String>,
    /// 访问密钥 ID（仅 S3 使用）
    pub access_key: Option<String>,
    /// 编辑时留空表示保持原值
    pub secret_key: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
}

/// 存储连接领域服务：全局配置对象，不参与数据范围约束。
pub struct StorageService<'a> {
    storages: &'a dyn StorageRepository,
    tools: &'a dyn ToolRepository,
    policy: &'a StoragePolicy,
}

impl<'a> StorageService<'a> {
    /// 绑定仓储、工具授权与存储策略。
    pub fn new(
        storages: &'a dyn StorageRepository,
        tools: &'a dyn ToolRepository,
        policy: &'a StoragePolicy,
    ) -> Self {
        Self {
            storages,
            tools,
            policy,
        }
    }

    /// 连接清单：全局配置，不参与数据范围约束。
    pub async fn list(&self, caller: &CallerContext) -> Result<Vec<Storage>, AppError> {
        ensure_tool(caller, self.tools, "storage.list").await?;
        Ok(self.storages.list_all().await?)
    }

    /// 按 id 读取连接详情。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<Storage, AppError> {
        ensure_tool(caller, self.tools, "storage.get").await?;
        self.storages
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))
    }

    /// 新增连接：首个启用的连接自动成为默认连接。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &StorageDraft,
    ) -> Result<Storage, AppError> {
        ensure_tool(caller, self.tools, "storage.create").await?;
        let input = self.normalize(draft, None)?;
        if self.storages.name_exists(&input.name, None).await? {
            return Err(AppError::bad_request(
                "storage.name_exists",
                "存储连接名称已存在",
            ));
        }
        let mut storage = self.storages.create(&input).await?;
        // 首个连接自动成为默认连接，保证上传无需额外配置即可用
        if self.storages.find_default().await?.is_none() && input.status == 1 {
            self.storages.set_default(storage.id).await?;
            storage.is_default = true;
        }
        Ok(storage)
    }

    /// 编辑连接：已存文件时限制存储类型与地址变更。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &StorageDraft,
    ) -> Result<Storage, AppError> {
        ensure_tool(caller, self.tools, "storage.update").await?;
        let existing = self
            .storages
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))?;
        let input = self.normalize(draft, Some(&existing))?;

        if self.storages.count_files(id).await? > 0
            && (input.driver != existing.driver
                || input.root_path != existing.root_path
                || input.endpoint != existing.endpoint
                || input.region != existing.region
                || input.bucket != existing.bucket)
        {
            return Err(AppError::bad_request(
                "storage.in_use_immutable",
                "该连接下已有文件，不能修改存储类型、根目录、端点或存储桶",
            ));
        }
        if existing.is_default && input.status != 1 {
            return Err(AppError::bad_request(
                "storage.default_no_disable",
                "默认连接不能停用",
            ));
        }
        if self.storages.name_exists(&input.name, Some(id)).await? {
            return Err(AppError::bad_request(
                "storage.name_exists",
                "存储连接名称已存在",
            ));
        }
        self.storages
            .update(id, &input)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))
    }

    /// 删除连接：默认连接与仍有文件的连接不可删除。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "storage.delete").await?;
        let existing = self
            .storages
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))?;
        if existing.is_default {
            return Err(AppError::bad_request(
                "storage.default_no_delete",
                "默认连接不能删除，请先将其它连接设为默认",
            ));
        }
        if self.storages.count_files(id).await? > 0 {
            return Err(AppError::bad_request(
                "storage.has_files",
                "该连接下仍有文件，请先清理文件",
            ));
        }
        if !self.storages.delete(id).await? {
            return Err(AppError::not_found("storage.not_found", "存储连接不存在"));
        }
        Ok(())
    }

    /// 设为默认连接：停用的连接不可设为默认。
    pub async fn set_default(&self, caller: &CallerContext, id: i64) -> Result<Storage, AppError> {
        ensure_tool(caller, self.tools, "storage.set_default").await?;
        let existing = self
            .storages
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))?;
        if existing.status != 1 {
            return Err(AppError::bad_request(
                "storage.disabled_no_default",
                "停用的连接不能设为默认",
            ));
        }
        if !self.storages.set_default(id).await? {
            return Err(AppError::not_found("storage.not_found", "存储连接不存在"));
        }
        self.get_unchecked(id).await
    }

    /// 全局上传设置：查看沿用存储连接查看权限。
    pub async fn settings(&self, caller: &CallerContext) -> Result<StorageSetting, AppError> {
        ensure_tool(caller, self.tools, "storage.list").await?;
        self.current_setting().await
    }

    /// 全局上传设置：修改（全局统一，对全部存储连接生效）。
    pub async fn save_settings(
        &self,
        caller: &CallerContext,
        max_upload_mb: i64,
    ) -> Result<StorageSetting, AppError> {
        ensure_tool(caller, self.tools, "storage.settings.update").await?;
        let max_upload_mb = usize::try_from(max_upload_mb).unwrap_or(0);
        if max_upload_mb == 0 || max_upload_mb > MAX_UPLOAD_MB as usize {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("上传上限须为 1-{MAX_UPLOAD_MB} MB"),
            ));
        }
        Ok(self
            .storages
            .save_setting(max_upload_mb as i64, Some(caller.user_id))
            .await?)
    }

    /// 测试连接可用性。
    pub async fn test(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "storage.test").await?;
        let storage = self
            .storages
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))?;
        let driver = storage::build(&storage, self.policy.allow_private_endpoint)?;
        driver.health().await.map_err(|error| {
            AppError::bad_request("common.invalid_param", format!("连接测试失败: {error}"))
        })
    }

    async fn get_unchecked(&self, id: i64) -> Result<Storage, AppError> {
        self.storages
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("storage.not_found", "存储连接不存在"))
    }

    /// 读取全局设置；未初始化时回退到配置默认值，保证首次启动即可读。
    async fn current_setting(&self) -> Result<StorageSetting, AppError> {
        if let Some(setting) = self.storages.find_setting().await? {
            return Ok(setting);
        }
        Ok(StorageSetting {
            max_upload_mb: self.policy.default_max_upload_mb(),
            update_by: None,
            updated_at: Utc::now(),
        })
    }

    /// 归一化并校验：本地连接落根目录，S3 连接校验端点与凭据。
    fn normalize(
        &self,
        draft: &StorageDraft,
        existing: Option<&Storage>,
    ) -> Result<StorageInput, AppError> {
        let common = self.validate_common(draft)?;
        if common.driver == "local" {
            Ok(self.normalize_local(draft, &common))
        } else {
            self.normalize_s3(draft, existing, &common)
        }
    }

    /// 公共字段校验：名称、状态、驱动、备注与密钥。
    fn validate_common(&self, draft: &StorageDraft) -> Result<NormalizedCommon, AppError> {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err(AppError::bad_request(
                "storage.name_required",
                "存储连接名称不能为空",
            ));
        }
        if name.chars().count() > NAME_MAX {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("存储连接名称长度不能超过 {NAME_MAX} 个字符"),
            ));
        }
        if draft.status != 0 && draft.status != 1 {
            return Err(AppError::bad_request(
                "user.status_invalid",
                "状态只能为 0 或 1",
            ));
        }
        let driver = draft.driver.trim().to_lowercase();
        if driver != "local" && driver != "s3" {
            return Err(AppError::bad_request(
                "storage.type_invalid",
                "存储类型只能为 local 或 s3",
            ));
        }

        let remark = draft
            .remark
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if remark.is_some_and(|value| value.chars().count() > REMARK_MAX) {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("备注长度不能超过 {REMARK_MAX} 个字符"),
            ));
        }

        let secret_key = draft
            .secret_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);

        Ok(NormalizedCommon {
            name: name.to_string(),
            driver,
            status: draft.status,
            remark: remark.map(str::to_string),
            secret_key,
        })
    }

    /// 本地连接：根目录缺省取策略配置。
    fn normalize_local(&self, draft: &StorageDraft, common: &NormalizedCommon) -> StorageInput {
        let root_path = draft
            .root_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(&self.policy.local_root)
            .to_string();

        StorageInput {
            name: common.name.clone(),
            driver: common.driver.clone(),
            root_path: Some(root_path),
            endpoint: None,
            region: None,
            bucket: None,
            access_key: None,
            secret_key: None,
            status: common.status,
            remark: common.remark.clone(),
        }
    }

    /// S3 兼容连接：校验端点、桶、凭据与区域。
    fn normalize_s3(
        &self,
        draft: &StorageDraft,
        existing: Option<&Storage>,
        common: &NormalizedCommon,
    ) -> Result<StorageInput, AppError> {
        let endpoint = required(draft.endpoint.as_deref(), "对象存储端点")?;
        // 统一出站校验：协议、userinfo、回环、链路本地与云元数据地址在此拒绝；
        // 私网地址仅在显式开启内网端点时放行。
        outbound::validate_endpoint(&endpoint, self.policy.allow_private_endpoint)
            .map_err(|message| AppError::bad_request("storage.endpoint_invalid", message))?;
        let bucket = required(draft.bucket.as_deref(), "存储桶名称")?;
        let access_key = required(draft.access_key.as_deref(), "AccessKey")?;
        if common.secret_key.is_none() && existing.is_none() {
            return Err(AppError::bad_request(
                "storage.secret_required",
                "SecretKey 不能为空",
            ));
        }
        let region = draft
            .region
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("us-east-1")
            .to_string();

        Ok(StorageInput {
            name: common.name.clone(),
            driver: common.driver.clone(),
            root_path: None,
            endpoint: Some(endpoint),
            region: Some(region),
            bucket: Some(bucket),
            access_key: Some(access_key),
            secret_key: common.secret_key.clone(),
            status: common.status,
            remark: common.remark.clone(),
        })
    }
}

/// 存储连接的公共校验结果。
struct NormalizedCommon {
    name: String,
    driver: String,
    status: i16,
    remark: Option<String>,
    secret_key: Option<String>,
}

fn required(value: Option<&str>, label: &str) -> Result<String, AppError> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", format!("{label}不能为空")))
}

/// 存储连接对外视图：SecretKey 只暴露是否已配置。
pub fn storage_json(storage: &Storage) -> Value {
    json!({
        "id": crate::utils::id_json::id_text(storage.id),
        "name": storage.name,
        "driver": storage.driver,
        "rootPath": storage.root_path,
        "endpoint": storage.endpoint,
        "region": storage.region,
        "bucket": storage.bucket,
        "accessKey": storage.access_key,
        "secretKeySet": storage.secret_key.as_deref().is_some_and(|value| !value.is_empty()),
        "isDefault": storage.is_default,
        "status": storage.status,
        "remark": storage.remark,
        "createdAt": unix_millis(storage.created_at),
        "updatedAt": unix_millis(storage.updated_at),
    })
}

/// 全局上传设置对外视图。
pub fn setting_json(setting: &StorageSetting) -> Value {
    json!({
        "maxUploadMb": setting.max_upload_mb,
        "updateBy": setting.update_by.map(crate::utils::id_json::id_text),
        "updatedAt": unix_millis(setting.updated_at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopStorageRepo;

    #[async_trait::async_trait]
    impl StorageRepository for NoopStorageRepo {
        async fn list_all(&self) -> anyhow::Result<Vec<Storage>> {
            Ok(Vec::new())
        }
        async fn find(&self, _id: i64) -> anyhow::Result<Option<Storage>> {
            Ok(None)
        }
        async fn find_default(&self) -> anyhow::Result<Option<Storage>> {
            Ok(None)
        }
        async fn name_exists(&self, _name: &str, _exclude_id: Option<i64>) -> anyhow::Result<bool> {
            Ok(false)
        }
        async fn create(&self, _input: &StorageInput) -> anyhow::Result<Storage> {
            unimplemented!()
        }
        async fn update(&self, _id: i64, _input: &StorageInput) -> anyhow::Result<Option<Storage>> {
            Ok(None)
        }
        async fn delete(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }
        async fn set_default(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }
        async fn count_files(&self, _id: i64) -> anyhow::Result<i64> {
            Ok(0)
        }
        async fn find_setting(&self) -> anyhow::Result<Option<StorageSetting>> {
            Ok(None)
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

    struct NoopToolRepo;

    #[async_trait::async_trait]
    impl ToolRepository for NoopToolRepo {
        async fn list_registered(&self) -> anyhow::Result<Vec<crate::domain::Tool>> {
            Ok(Vec::new())
        }
        async fn page_grouped(
            &self,
            _query: &crate::domain::ToolPageQuery,
        ) -> anyhow::Result<crate::domain::ToolModulePage> {
            Ok(crate::domain::ToolModulePage::default())
        }
        async fn find_tool(&self, _id: i64) -> anyhow::Result<Option<crate::domain::Tool>> {
            Ok(None)
        }
        async fn find_by_name(&self, _name: &str) -> anyhow::Result<Option<crate::domain::Tool>> {
            Ok(None)
        }
        async fn list_for_user(&self, _user_id: i64) -> anyhow::Result<Vec<crate::domain::Tool>> {
            Ok(Vec::new())
        }
        async fn update_status(&self, _id: i64, _status: &str) -> anyhow::Result<bool> {
            Ok(false)
        }
        async fn delete(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }
    }

    fn policy() -> StoragePolicy {
        StoragePolicy {
            local_root: "data/files".into(),
            max_upload_bytes: 10 * 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "secret".into(),
            allow_private_endpoint: false,
        }
    }

    fn draft(driver: &str) -> StorageDraft {
        StorageDraft {
            name: " 连接 ".into(),
            driver: driver.into(),
            root_path: None,
            endpoint: None,
            region: None,
            bucket: None,
            access_key: None,
            secret_key: None,
            status: 1,
            remark: None,
        }
    }

    #[test]
    fn local_connection_falls_back_to_configured_root() {
        let storages = NoopStorageRepo;
        let tools = NoopToolRepo;
        let policy = policy();
        let service = StorageService::new(&storages, &tools, &policy);
        let input = service.normalize(&draft("local"), None).unwrap();
        assert_eq!(input.name, "连接");
        assert_eq!(input.root_path.as_deref(), Some("data/files"));
        assert!(input.endpoint.is_none());
        assert!(input.secret_key.is_none());
    }

    #[test]
    fn s3_connection_requires_endpoint_bucket_and_credentials() {
        let storages = NoopStorageRepo;
        let tools = NoopToolRepo;
        let policy = policy();
        let service = StorageService::new(&storages, &tools, &policy);

        let mut value = draft("s3");
        assert!(service.normalize(&value, None).is_err());

        value.endpoint = Some("https://s3.example.com".into());
        value.bucket = Some("lingo".into());
        value.access_key = Some("ak".into());
        value.secret_key = Some("sk".into());
        let input = service.normalize(&value, None).unwrap();
        assert_eq!(input.region.as_deref(), Some("us-east-1"));
        assert_eq!(input.secret_key.as_deref(), Some("sk"));

        value.endpoint = Some("ftp://127.0.0.1".into());
        assert!(service.normalize(&value, None).is_err());

        value.endpoint = Some("http://127.0.0.1:9000".into());
        assert!(
            service.normalize(&value, None).is_err(),
            "回环地址必须始终拒绝"
        );
        value.endpoint = Some("http://169.254.169.254".into());
        assert!(
            service.normalize(&value, None).is_err(),
            "云元数据地址必须始终拒绝"
        );
        value.endpoint = Some("https://user:pass@s3.example.com".into());
        assert!(
            service.normalize(&value, None).is_err(),
            "带 userinfo 的端点必须拒绝"
        );
    }

    fn super_caller() -> CallerContext {
        CallerContext {
            user_id: 1,
            dept_id: Some(1),
            is_super: true,
            scope: crate::domain::ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        }
    }

    #[tokio::test]
    async fn upload_setting_falls_back_and_rejects_out_of_range() {
        let storages = NoopStorageRepo;
        let tools = NoopToolRepo;
        let policy = policy();
        let service = StorageService::new(&storages, &tools, &policy);
        let caller = super_caller();

        let setting = service.settings(&caller).await.unwrap();
        assert_eq!(setting.max_upload_mb, 10, "未初始化时回退到配置默认值");

        assert!(service.save_settings(&caller, 0).await.is_err());
        assert!(service.save_settings(&caller, -1).await.is_err());
        assert!(service.save_settings(&caller, 2048).await.is_err());

        let saved = service.save_settings(&caller, 128).await.unwrap();
        assert_eq!(saved.max_upload_mb, 128);
        assert_eq!(saved.update_by, Some(caller.user_id));
    }

    #[test]
    fn empty_secret_keeps_existing_value() {
        let storages = NoopStorageRepo;
        let tools = NoopToolRepo;
        let policy = policy();
        let service = StorageService::new(&storages, &tools, &policy);
        let existing = Storage {
            id: 1,
            name: "旧连接".into(),
            driver: "s3".into(),
            root_path: None,
            endpoint: Some("https://s3.example.com".into()),
            region: Some("us-east-1".into()),
            bucket: Some("lingo".into()),
            access_key: Some("ak".into()),
            secret_key: Some("sk".into()),
            is_default: false,
            status: 1,
            remark: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        let mut value = draft("s3");
        value.endpoint = Some("https://s3.example.com".into());
        value.bucket = Some("lingo".into());
        value.access_key = Some("ak".into());
        let input = service.normalize(&value, Some(&existing)).unwrap();
        assert!(input.secret_key.is_none(), "未填写时保持原值");
    }
}
