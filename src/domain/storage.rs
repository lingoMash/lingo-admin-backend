use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 存储连接：全局配置对象，不参与数据范围约束。
#[derive(Debug, Clone)]
pub struct Storage {
    /// 主键
    pub id: i64,
    /// 连接名称（唯一）
    pub name: String,
    /// local | s3
    pub driver: String,
    /// 本地存储根目录（driver=local）
    pub root_path: Option<String>,
    /// S3 兼容端点（driver=s3）
    pub endpoint: Option<String>,
    /// S3 区域（driver=s3）
    pub region: Option<String>,
    /// S3 存储桶（driver=s3）
    pub bucket: Option<String>,
    /// S3 访问密钥 id（driver=s3）
    pub access_key: Option<String>,
    /// S3 私密密钥（driver=s3）
    pub secret_key: Option<String>,
    /// 是否默认连接：上传未指定连接时使用
    pub is_default: bool,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 全局存储设置（单行）：跨连接统一生效的上传参数。
#[derive(Debug, Clone)]
pub struct StorageSetting {
    /// 单文件上传上限（MB）
    pub max_upload_mb: i64,
    /// 最后修改人；启动初始化时为空
    pub update_by: Option<i64>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 存储连接写入参数；编辑时 `secret_key` 为 None 表示保持原值。
#[derive(Debug, Clone)]
pub struct StorageInput {
    /// 连接名称（唯一）
    pub name: String,
    /// local | s3
    pub driver: String,
    /// 本地存储根目录（driver=local）
    pub root_path: Option<String>,
    /// S3 兼容端点（driver=s3）
    pub endpoint: Option<String>,
    /// S3 区域（driver=s3）
    pub region: Option<String>,
    /// S3 存储桶（driver=s3）
    pub bucket: Option<String>,
    /// S3 访问密钥 id（driver=s3）
    pub access_key: Option<String>,
    /// S3 私密密钥（driver=s3）
    pub secret_key: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
}

/// 存储连接仓储：连接与全局上传设置的读写。
#[async_trait]
pub trait StorageRepository: Send + Sync {
    /// 全部存储连接（默认连接排前）。
    async fn list_all(&self) -> anyhow::Result<Vec<Storage>>;

    /// 按 id 查询存储连接。
    async fn find(&self, id: i64) -> anyhow::Result<Option<Storage>>;

    /// 当前默认连接。
    async fn find_default(&self) -> anyhow::Result<Option<Storage>>;

    /// 连接名称是否已存在。
    async fn name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool>;

    /// 创建存储连接。
    async fn create(&self, input: &StorageInput) -> anyhow::Result<Storage>;

    /// 更新存储连接。
    async fn update(&self, id: i64, input: &StorageInput) -> anyhow::Result<Option<Storage>>;

    /// 删除；默认连接不会被删除。
    async fn delete(&self, id: i64) -> anyhow::Result<bool>;

    /// 设为默认连接（同一事务清除其它默认标记）。
    async fn set_default(&self, id: i64) -> anyhow::Result<bool>;

    /// 连接下文件数量（删除前校验）。
    async fn count_files(&self, id: i64) -> anyhow::Result<i64>;

    /// 读取全局上传设置；尚未初始化时返回 None，由调用方回退到配置默认值。
    async fn find_setting(&self) -> anyhow::Result<Option<StorageSetting>>;

    /// 写入全局上传设置（单行 upsert），返回最新值。
    async fn save_setting(
        &self,
        max_upload_mb: i64,
        update_by: Option<i64>,
    ) -> anyhow::Result<StorageSetting>;
}
