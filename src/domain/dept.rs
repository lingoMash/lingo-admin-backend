use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 部门节点：树形组织单元，`dept_type` 为宽松标签（不约束父子组合）。
#[derive(Debug, Clone)]
pub struct Dept {
    /// 主键
    pub id: i64,
    /// 父部门 id；为空表示根节点
    pub pid: Option<i64>,
    /// 祖先路径：根为 `0`，子节点为 `0,父id,...`
    // 数据访问层内部用于子树查询与移动重建，业务层不直接读取
    #[allow(dead_code)]
    pub ancestors: String,
    /// 部门显示名称
    pub name: String,
    /// group | department | project | team
    pub dept_type: String,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 部门负责人姓名
    pub leader: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 直属用户数（只统计未删除用户）
    pub user_count: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 部门写入参数。
#[derive(Debug, Clone)]
pub struct DeptInput {
    /// 父部门 id；为空表示根节点
    pub pid: Option<i64>,
    /// 部门显示名称
    pub name: String,
    /// 部门类型标签：group | department | project | team
    pub dept_type: String,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 部门负责人姓名
    pub leader: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 部门仓储：部门树的读写与子树范围查询。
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

    /// 按 id 查询部门。
    async fn find(&self, id: i64) -> anyhow::Result<Option<Dept>>;

    /// 按 id 集合批量查询部门。
    async fn list_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<Dept>>;

    /// 同一父级下名称是否重复；`pid` 为 None 表示根层级。
    async fn name_exists(
        &self,
        pid: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool>;

    /// 直接子部门数量（删除前校验）。
    async fn count_children(&self, id: i64) -> anyhow::Result<i64>;

    /// 直属用户数（只统计未删除用户），删除前校验。
    async fn count_users(&self, id: i64) -> anyhow::Result<i64>;

    /// 目标节点是否为指定祖先的后代（用于移动时防环）。
    async fn is_descendant_of(&self, node_id: i64, ancestor_id: i64) -> anyhow::Result<bool>;

    /// 创建部门，返回落库后的记录。
    async fn create(&self, input: &DeptInput) -> anyhow::Result<Dept>;

    /// 更新节点；父级变化时同步重建整棵子树的祖先路径。
    async fn update(&self, id: i64, input: &DeptInput) -> anyhow::Result<Option<Dept>>;

    /// 按 id 删除部门，返回是否命中。
    async fn delete(&self, id: i64) -> anyhow::Result<bool>;
}
