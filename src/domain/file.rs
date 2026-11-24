use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::scope::ScopeCondition;

/// 文件元数据：受控资源，携带部门与上传人归属。
///
/// 业务表只存内容哈希；对象 key 由哈希派生，不存桶名、路径或 URL（规范 04）。
#[derive(Debug, Clone)]
pub struct FileRecord {
    pub id: i64,
    pub storage_id: i64,
    pub storage_name: String,
    pub driver: String,
    pub content_hash: String,
    pub name: String,
    pub ext: Option<String>,
    pub mime: Option<String>,
    pub size: i64,
    pub dept_id: i64,
    pub dept_name: Option<String>,
    pub create_by: i64,
    pub uploader_name: Option<String>,
    pub create_time: DateTime<Utc>,
}

/// 文件分页结果。
#[derive(Debug, Clone)]
pub struct FilePage {
    pub total: i64,
    pub list: Vec<FileRecord>,
}

/// 出口翻译所需的文件引用：只保留签名链接所需的元数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRef {
    /// 文件 id
    pub id: i64,
    /// 所属存储连接 id
    pub storage_id: i64,
    /// 内容哈希（对象 key 由哈希派生）
    pub content_hash: String,
    /// 内容类型：决定链接是否强制下载；旧缓存缺失时按非图片处理
    #[serde(default)]
    pub mime: Option<String>,
}

/// 文件分页查询条件。
#[derive(Debug, Clone, Default)]
pub struct FilePageQuery {
    pub page: i64,
    pub page_size: i64,
    /// 关键字：文件名模糊匹配
    pub keyword: Option<String>,
    pub storage_id: Option<i64>,
    pub mime: Option<String>,
}

/// 文件元数据写入参数：归属字段由服务端按调用者填充。
#[derive(Debug, Clone)]
pub struct FileCreateInput {
    pub storage_id: i64,
    pub content_hash: String,
    pub name: String,
    pub ext: Option<String>,
    pub mime: Option<String>,
    pub size: i64,
    pub dept_id: i64,
    pub create_by: i64,
}

#[async_trait]
pub trait FileRepository: Send + Sync {
    /// 分页查询：范围条件由仓储落成查询条件。
    async fn page(&self, query: &FilePageQuery, scope: &ScopeCondition)
    -> anyhow::Result<FilePage>;

    /// 按 id 查询（供预签名下载使用）。
    async fn find(&self, id: i64) -> anyhow::Result<Option<FileRecord>>;

    /// 批量查询签名所需的文件引用（出口翻译用）。
    ///
    /// 默认实现逐个读取；PostgreSQL 实现单次批量查询。
    async fn list_refs_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<FileRef>> {
        let mut refs = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(record) = self.find(*id).await? {
                refs.push(FileRef {
                    id: record.id,
                    storage_id: record.storage_id,
                    content_hash: record.content_hash,
                    mime: record.mime,
                });
            }
        }
        Ok(refs)
    }

    /// 按 id 在调用者范围条件内查询。
    async fn find_scoped(
        &self,
        id: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<FileRecord>>;

    /// 幂等落库：同一上传人同一内容哈希只保留一行，冲突时返回已有记录。
    async fn create(&self, input: &FileCreateInput) -> anyhow::Result<FileRecord>;

    /// 按上传人与内容哈希查询（上传去重）：命中时直接复用已有文件 id。
    async fn find_by_uploader_hash(
        &self,
        create_by: i64,
        content_hash: &str,
    ) -> anyhow::Result<Option<FileRecord>>;

    /// 条件删除（叠加范围条件）；返回是否命中目标行。
    async fn delete_scoped(&self, id: i64, scope: &ScopeCondition) -> anyhow::Result<bool>;

    /// 同一连接下相同内容的引用数（决定是否物理删除对象）。
    async fn count_by_hash(&self, storage_id: i64, content_hash: &str) -> anyhow::Result<i64>;
}
