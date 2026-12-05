use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::scope::RoleScopeGrant;

/// 角色领域模型。
#[derive(Debug, Clone)]
pub struct Role {
    /// 主键
    pub id: i64,
    /// 角色编码（唯一）
    pub code: String,
    /// 角色名称
    pub name: String,
    /// all | dept | dept_and_children | self | custom
    pub data_scope: String,
    /// 归属部门 id（创建者部门），可见范围判定锚点；None 表示全局角色
    pub owner_dept_id: Option<i64>,
    /// all | dept | dept_and_children：谁能看到并选用该角色本身
    pub visibility_scope: String,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 角色写入参数。
#[derive(Debug, Clone)]
pub struct RoleInput {
    /// 角色编码（唯一）
    pub code: String,
    /// 角色名称
    pub name: String,
    /// all | dept | dept_and_children | self | custom
    pub data_scope: String,
    /// all | dept | dept_and_children：谁能看到并选用该角色本身
    pub visibility_scope: String,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
}

/// 角色的授权集合。
#[derive(Debug, Clone, Default)]
pub struct RoleGrants {
    /// 目录 / 菜单节点
    pub menu_ids: Vec<i64>,
    /// 工具授权（按钮节点经 tool_id 映射）
    pub tool_ids: Vec<i64>,
    /// 自定义数据范围的部门
    pub dept_ids: Vec<i64>,
}

/// 用户-角色关联（列表展示）。
#[derive(Debug, Clone)]
pub struct UserRole {
    /// 用户 id
    pub user_id: i64,
    /// 角色 id
    pub role_id: i64,
    /// 角色编码
    pub role_code: String,
    /// 角色名称
    pub role_name: String,
}

/// 角色仓储：角色、授权与数据范围的读写。
#[async_trait]
pub trait RoleRepository: Send + Sync {
    /// 用户所属的全部有效角色（授权唯一来源）。
    async fn roles_of_user(&self, user_id: i64) -> anyhow::Result<Vec<Role>>;

    /// 批量取用户角色，供用户列表展示。
    async fn roles_of_users(&self, user_ids: &[i64]) -> anyhow::Result<Vec<UserRole>>;

    /// 用户是否被授予指定编码的角色（不按角色状态过滤，用于超管保护判定）。
    async fn has_role_code(&self, user_id: i64, code: &str) -> anyhow::Result<bool>;

    /// 全部角色。
    async fn list_all(&self) -> anyhow::Result<Vec<Role>>;

    /// 按 id 查询角色。
    async fn find(&self, id: i64) -> anyhow::Result<Option<Role>>;

    /// 角色编码是否已存在。
    async fn code_exists(&self, code: &str, exclude_id: Option<i64>) -> anyhow::Result<bool>;

    /// 创建角色并写入菜单 / 工具授权与自定义部门（同一事务）。
    /// `owner_dept_id` 为角色归属部门（创建者部门），是可见范围判定锚点。
    async fn create_with_config(
        &self,
        input: &RoleInput,
        owner_dept_id: Option<i64>,
        menu_ids: &[i64],
        tool_ids: &[i64],
        dept_ids: &[i64],
    ) -> anyhow::Result<Role>;

    /// 编辑角色并按需替换授权 / 数据范围（同一事务）。
    async fn update_with_config(
        &self,
        id: i64,
        input: &RoleInput,
        grants: Option<(&[i64], &[i64])>,
        data_scope: Option<(&str, &[i64])>,
    ) -> anyhow::Result<Option<Role>>;

    /// 按 id 删除角色，返回是否命中。
    async fn delete(&self, id: i64) -> anyhow::Result<bool>;

    /// 角色的菜单、工具与自定义部门授权。
    async fn grants(&self, role_id: i64) -> anyhow::Result<RoleGrants>;

    /// 全部角色的授权集合：列表页批量判定，避免逐角色查询。
    async fn all_grants(&self) -> anyhow::Result<HashMap<i64, RoleGrants>>;

    /// 一次替换菜单与工具授权（同一事务）。
    async fn replace_grants(
        &self,
        role_id: i64,
        menu_ids: &[i64],
        tool_ids: &[i64],
    ) -> anyhow::Result<()>;

    /// 同一事务内更新数据范围与自定义部门。
    async fn save_data_scope(
        &self,
        role_id: i64,
        data_scope: &str,
        dept_ids: &[i64],
    ) -> anyhow::Result<Option<Role>>;

    /// 用户经角色授权可见的目录 / 菜单 id。
    async fn menu_ids_of_user(&self, user_id: i64) -> anyhow::Result<Vec<i64>>;

    /// 用户经角色授权可调用的工具 id。
    async fn tool_ids_of_user(&self, user_id: i64) -> anyhow::Result<Vec<i64>>;

    /// 用户有效角色的数据范围输入（含自定义部门）。
    async fn scope_grants_of_user(&self, user_id: i64) -> anyhow::Result<Vec<RoleScopeGrant>>;

    /// 角色已分配的用户数，删除前校验。
    async fn count_users(&self, role_id: i64) -> anyhow::Result<i64>;

    /// 可用的超级管理员数量：未删除、启用且持有 super 角色。
    async fn count_active_supers(&self) -> anyhow::Result<i64>;
}
