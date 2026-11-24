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

/// 菜单写入参数（目录 / 菜单 / 按钮共用）
#[derive(Debug, Clone)]
pub struct MenuInput {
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

    /// 菜单管理：全部节点（目录 / 菜单 / 按钮）
    async fn list_menus(&self) -> anyhow::Result<Vec<Menu>>;

    async fn find_menu(&self, id: i64) -> anyhow::Result<Option<Menu>>;

    /// 按绑定的工具反查菜单节点（工具与菜单一一绑定）。
    async fn find_by_tool(&self, tool_id: i64) -> anyhow::Result<Option<Menu>>;

    async fn menu_name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool>;

    async fn create_menu(&self, input: &MenuInput) -> anyhow::Result<Menu>;

    async fn update_menu(&self, id: i64, input: &MenuInput) -> anyhow::Result<Option<Menu>>;

    async fn delete_menu(&self, id: i64) -> anyhow::Result<bool>;

    /// 直接子节点数量（删除前校验）
    async fn count_menu_children(&self, id: i64) -> anyhow::Result<i64>;

    /// 引用指定工具的菜单节点数量（删除工具前校验）
    async fn count_by_tool(&self, tool_id: i64) -> anyhow::Result<i64>;
}
