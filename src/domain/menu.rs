use async_trait::async_trait;

/// 菜单节点领域模型（目录 / 菜单 / 按钮）
// tool_id / status 随菜单与工具管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Menu {
    pub id: i64,
    pub pid: Option<i64>,
    /// dir | menu | button
    pub kind: String,
    pub name: String,
    pub title: String,
    pub path: Option<String>,
    pub component_path: Option<String>,
    pub icon: Option<String>,
    pub sort: i32,
    pub tool_id: Option<i64>,
    pub meta: serde_json::Value,
    pub status: i16,
}

#[async_trait]
pub trait MenuRepository: Send + Sync {
    /// 全部导航节点（目录 / 菜单），用于超管
    async fn list_navigation(&self) -> anyhow::Result<Vec<Menu>>;

    /// 用户经角色授权可见的导航节点（目录 / 菜单）
    async fn list_navigation_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Menu>>;
}
