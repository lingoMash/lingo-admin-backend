use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 岗位：公共配置，不归属部门，不参与数据范围。
#[derive(Debug, Clone)]
pub struct Post {
    /// 主键
    pub id: i64,
    /// 岗位名称（唯一）
    pub name: String,
    /// 岗位说明（必填）
    pub description: String,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 岗位写入参数。
#[derive(Debug, Clone)]
pub struct PostInput {
    /// 岗位名称（唯一）
    pub name: String,
    /// 岗位说明（必填）
    pub description: String,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 岗位仓储：公共配置岗位的读写。
#[async_trait]
pub trait PostRepository: Send + Sync {
    /// 全部岗位（按排序与 id）。
    async fn list_all(&self) -> anyhow::Result<Vec<Post>>;

    /// 按 id 集合查询（列表批量补齐岗位名称）。
    async fn list_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<Post>>;

    /// 按 id 查询岗位。
    async fn find(&self, id: i64) -> anyhow::Result<Option<Post>>;

    /// 岗位名称是否已存在。
    async fn name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool>;

    /// 岗位下用户数（含已删除账号），删除前校验。
    async fn count_users(&self, id: i64) -> anyhow::Result<i64>;

    /// 创建岗位。
    async fn create(&self, input: &PostInput) -> anyhow::Result<Post>;

    /// 更新岗位。
    async fn update(&self, id: i64, input: &PostInput) -> anyhow::Result<Option<Post>>;

    /// 按 id 删除岗位，返回是否命中。
    async fn delete(&self, id: i64) -> anyhow::Result<bool>;
}
