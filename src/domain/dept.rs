use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 部门节点：树形组织单元，`dept_type` 为宽松标签（不约束父子组合）。
#[derive(Debug, Clone)]
pub struct Dept {
    pub id: i64,
    pub pid: Option<i64>,
    /// 祖先路径：根为 `0`，子节点为 `0,父id,...`
    // 数据访问层内部用于子树查询与移动重建，业务层不直接读取
    #[allow(dead_code)]
    pub ancestors: String,
    pub name: String,
    /// group | department | project | team
    pub dept_type: String,
    pub sort: i32,
    pub leader: Option<String>,
    pub status: i16,
    /// 直属用户数（只统计未删除用户）
    pub user_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// 部门写入参数。
#[derive(Debug, Clone)]
pub struct DeptInput {
    pub pid: Option<i64>,
    pub name: String,
    pub dept_type: String,
    pub sort: i32,
    pub leader: Option<String>,
    pub status: i16,
}

#[async_trait]
pub trait DeptRepository: Send + Sync {
    /// 根部门 id，用于系统创建的默认归属。
    async fn root_id(&self) -> anyhow::Result<Option<i64>>;

    /// 全部部门（按排序与 id）。
    async fn list_all(&self) -> anyhow::Result<Vec<Dept>>;

    /// 指定部门子树（含自身）。
    async fn list_subtree(&self, root_id: i64) -> anyhow::Result<Vec<Dept>>;

    /// 指定部门子树的 id 集合（含自身）。
    async fn subtree_ids(&self, root_id: i64) -> anyhow::Result<Vec<i64>>;

    async fn find(&self, id: i64) -> anyhow::Result<Option<Dept>>;

    async fn list_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<Dept>>;

    /// 同一父级下名称是否重复；`pid` 为 None 表示根层级。
    async fn name_exists(
        &self,
        pid: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool>;

    async fn count_children(&self, id: i64) -> anyhow::Result<i64>;

    /// 直属用户数（只统计未删除用户），删除前校验。
    async fn count_users(&self, id: i64) -> anyhow::Result<i64>;

    /// 目标节点是否为指定祖先的后代（用于移动时防环）。
    async fn is_descendant_of(&self, node_id: i64, ancestor_id: i64) -> anyhow::Result<bool>;

    async fn create(&self, input: &DeptInput) -> anyhow::Result<Dept>;

    /// 更新节点；父级变化时同步重建整棵子树的祖先路径。
    async fn update(&self, id: i64, input: &DeptInput) -> anyhow::Result<Option<Dept>>;

    async fn delete(&self, id: i64) -> anyhow::Result<bool>;
}
