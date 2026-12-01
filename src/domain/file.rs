use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::scope::ScopeCondition;

/// 文件元数据：受控资源，携带部门与上传人归属。
///
/// 业务表只存内容哈希；对象 key 由哈希派生，不存桶名、路径或 URL（规范 04）。
#[derive(Debug, Clone)]
pub struct FileRecord {
    /// 文件 id
    pub id: i64,
    /// 所属存储连接 id
    pub storage_id: i64,
    /// 存储连接名称
    pub storage_name: String,
    /// 存储驱动标识
    pub driver: String,
    /// 内容哈希（对象 key 由哈希派生）
    pub content_hash: String,
    /// 文件名
    pub name: String,
    /// 文件扩展名
    pub ext: Option<String>,
    /// 内容类型
    pub mime: Option<String>,
    /// 字节数
    pub size: i64,
    /// 归属部门 id
    pub dept_id: i64,
    /// 归属部门名称
    pub dept_name: Option<String>,
    /// 上传人用户 id
    pub create_by: i64,
    /// 上传人名称
    pub uploader_name: Option<String>,
    /// 上传时间
    pub create_time: DateTime<Utc>,
}

/// 文件分页结果。
#[derive(Debug, Clone)]
pub struct FilePage {
    /// 总条数
    pub total: i64,
    /// 当前页文件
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
    /// 页号
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 关键字：文件名模糊匹配
    pub keyword: Option<String>,
    /// 存储连接筛选；None 表示不限
    pub storage_id: Option<i64>,
    /// 内容类型筛选；None 表示不限
    pub mime: Option<String>,
}

/// 文件元数据写入参数：归属字段由服务端按调用者填充。
#[derive(Debug, Clone)]
pub struct FileCreateInput {
    /// 所属存储连接 id
    pub storage_id: i64,
    /// 内容哈希
    pub content_hash: String,
    /// 文件名
    pub name: String,
    /// 文件扩展名
    pub ext: Option<String>,
    /// 内容类型
    pub mime: Option<String>,
    /// 字节数
    pub size: i64,
    /// 归属部门 id
    pub dept_id: i64,
    /// 上传人用户 id
    pub create_by: i64,
}

/// 文件引用保护端口：删除前由业务模块判定是否仍被引用，并释放软删记录的悬挂引用。
///
/// 文件模块不依赖具体业务表结构，引用方实现本端口即可（如 LLM 消息附件、知识库文档）。
#[async_trait]
pub trait FileReferenceGuard: Send + Sync {
    /// 该文件是否仍被业务数据引用。
    async fn file_referenced(&self, file_id: i64) -> anyhow::Result<bool>;

    /// 释放已软删业务记录对文件的引用，返回释放条数。
    ///
    /// 软删记录仍持有外键，直接删除文件会触发数据库约束；调用方须先确认
    /// [`file_referenced`](Self::file_referenced) 为 `false`，再调用本方法。
    async fn release_soft_deleted(&self, file_id: i64) -> anyhow::Result<u64>;
}

/// 文件元数据仓储：读取与删除均按调用者的范围条件约束。
#[async_trait]
pub trait FileRepository: Send + Sync {
    /// 分页查询：范围条件由仓储落成查询条件。
    async fn page(&self, query: &FilePageQuery, scope: &ScopeCondition)
    -> anyhow::Result<FilePage>;

    /// 按 id 查询（供预签名下载使用）。
    async fn find(&self, id: i64) -> anyhow::Result<Option<FileRecord>>;

    /// 按 id 在调用者范围条件内批量查询签名引用。
    ///
    /// 默认实现逐个读取；PostgreSQL 实现单次批量查询。
    async fn list_refs_by_ids_scoped(
        &self,
        ids: &[i64],
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<FileRef>> {
        let mut refs = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(record) = self.find_scoped(*id, scope).await? {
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

    /// 按 id 在调用者范围条件内批量读取文件元数据（附件快照用）。
    ///
    /// 默认实现逐个读取；PostgreSQL 实现单次批量查询。
    async fn list_records_by_ids_scoped(
        &self,
        ids: &[i64],
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<FileRecord>> {
        let mut records = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(record) = self.find_scoped(*id, scope).await? {
                records.push(record);
            }
        }
        Ok(records)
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
