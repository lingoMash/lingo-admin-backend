use async_trait::async_trait;

/// 菜单节点领域模型（目录 / 菜单 / 按钮）
// tool_id / status 随菜单与工具管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Menu {
    /// 主键
    pub id: i64,
    /// 父节点 id；为空表示根节点
    pub pid: Option<i64>,
    /// dir | menu | button
    pub kind: String,
    /// 路由名称（唯一）
    pub name: String,
    /// 菜单展示标题
    pub title: String,
    /// 前端路由路径
    pub path: Option<String>,
    /// 前端组件路径
    pub component_path: Option<String>,
    /// 图标标识
    pub icon: Option<String>,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 绑定的工具 id（菜单与工具一一绑定）
    pub tool_id: Option<i64>,
    /// 前端路由元信息
    pub meta: serde_json::Value,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 菜单写入参数（目录 / 菜单 / 按钮共用）
#[derive(Debug, Clone)]
pub struct MenuInput {
    /// 父节点 id；为空表示根节点
    pub pid: Option<i64>,
    /// dir | menu | button
    pub kind: String,
    /// 路由名称（唯一）
    pub name: String,
    /// 菜单展示标题
    pub title: String,
    /// 前端路由路径
    pub path: Option<String>,
    /// 前端组件路径
    pub component_path: Option<String>,
    /// 图标标识
    pub icon: Option<String>,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 绑定的工具 id（菜单与工具一一绑定）
    pub tool_id: Option<i64>,
    /// 前端路由元信息
    pub meta: serde_json::Value,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 菜单仓储：目录 / 菜单 / 按钮节点的读写。
#[async_trait]
pub trait MenuRepository: Send + Sync {
    /// 全部导航节点（目录 / 菜单），用于超管
    async fn list_navigation(&self) -> anyhow::Result<Vec<Menu>>;

    /// 用户经角色授权可见的导航节点（目录 / 菜单）
    async fn list_navigation_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Menu>>;

    /// 菜单管理：全部节点（目录 / 菜单 / 按钮）
    async fn list_menus(&self) -> anyhow::Result<Vec<Menu>>;

    /// 按 id 查询菜单节点。
    async fn find_menu(&self, id: i64) -> anyhow::Result<Option<Menu>>;

    /// 按绑定的工具反查菜单节点（工具与菜单一一绑定）。
    async fn find_by_tool(&self, tool_id: i64) -> anyhow::Result<Option<Menu>>;

    /// 路由名称是否已存在。
    async fn menu_name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool>;

    /// 创建菜单节点。
    async fn create_menu(&self, input: &MenuInput) -> anyhow::Result<Menu>;

    /// 更新菜单节点。
    async fn update_menu(&self, id: i64, input: &MenuInput) -> anyhow::Result<Option<Menu>>;

    /// 按 id 删除菜单节点，返回是否命中。
    async fn delete_menu(&self, id: i64) -> anyhow::Result<bool>;

    /// 直接子节点数量（删除前校验）
    async fn count_menu_children(&self, id: i64) -> anyhow::Result<i64>;

    /// 引用指定工具的菜单节点数量（删除工具前校验）
    async fn count_by_tool(&self, tool_id: i64) -> anyhow::Result<i64>;
}
