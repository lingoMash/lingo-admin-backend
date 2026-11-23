use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::scope::ScopeCondition;

/// 用户领域模型（不含任何数据库驱动类型）
// 部分字段随用户管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct User {
    pub id: i64,
    pub dept_id: i64,
    /// 所属岗位（历史数据可为空；新增用户必填）
    pub post_id: Option<i64>,
    pub user_name: String,
    pub password_hash: String,
    pub nickname: Option<String>,
    pub avatar: Option<String>,
    pub gender: Option<i16>,
    pub email: Option<String>,
    pub tel: Option<String>,
    pub status: i16,
    pub remark: Option<String>,
    pub create_by: Option<i64>,
    pub create_time: DateTime<Utc>,
    pub update_by: Option<i64>,
    pub update_time: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct UserPage {
    pub total: i64,
    pub list: Vec<User>,
}

/// 可编辑的用户资料（全量覆盖语义：未提供或空串的字段统一写入 NULL）。
#[derive(Debug, Clone, Default)]
pub struct UserProfileInput {
    /// 昵称
    pub nickname: Option<String>,
    /// 性别：0 女 / 1 男
    pub gender: Option<i16>,
    /// 邮箱
    pub email: Option<String>,
    /// 联系电话
    pub tel: Option<String>,
    /// 备注
    pub remark: Option<String>,
}

/// 新增用户参数。
#[derive(Debug, Clone)]
pub struct UserCreateInput {
    pub user_name: String,
    pub password_hash: String,
    pub nickname: Option<String>,
    pub gender: Option<i16>,
    pub email: Option<String>,
    pub tel: Option<String>,
    pub remark: Option<String>,
    pub dept_id: i64,
    /// 所属岗位（新增用户必填）
    pub post_id: i64,
    pub role_ids: Vec<i64>,
    pub status: i16,
    pub create_by: Option<i64>,
}

/// 用户编辑参数：资料全量覆盖，部门 / 岗位 / 角色为可选变更。
#[derive(Debug, Clone, Default)]
pub struct UserUpdateInput {
    pub profile: UserProfileInput,
    /// None 表示不变更部门
    pub dept_id: Option<i64>,
    /// None 表示不变更岗位
    pub post_id: Option<i64>,
    /// None 表示不变更角色
    pub role_ids: Option<Vec<i64>>,
    /// None 表示不变更状态
    pub status: Option<i16>,
}

/// 用户分页查询条件。
#[derive(Debug, Clone, Default)]
pub struct UserPageQuery {
    pub page: i64,
    pub page_size: i64,
    /// 关键字：用户名 / 昵称
    pub keyword: Option<String>,
    pub status: Option<i16>,
    /// 部门筛选（含子树，由服务层展开）
    pub dept_ids: Option<Vec<i64>>,
}

/// 认证守卫所需的用户状态快照：只读未删除用户。
#[derive(Debug, Clone)]
pub struct UserAuthState {
    /// 当前用户名（改名后旧令牌仍能取到最新值）
    pub user_name: String,
    /// 1 启用 / 0 禁用
    pub status: i16,
    /// 令牌版本：改密、启停、删除时递增
    pub token_version: i64,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    /// 按用户名查找未删除用户。
    async fn find_by_username(&self, user_name: &str) -> anyhow::Result<Option<User>>;

    /// 认证状态：用户不存在或已删除时返回 None。
    async fn auth_state(&self, id: i64) -> anyhow::Result<Option<UserAuthState>>;

    /// 用户名是否已被占用（含已逻辑删除账号，避免与唯一约束冲突）。
    async fn user_name_taken(&self, user_name: &str) -> anyhow::Result<bool>;

    /// 按 id 查找未删除用户。
    async fn find_by_id(&self, id: i64) -> anyhow::Result<Option<User>>;

    /// 按 id 在调用者范围条件内查找；不在范围内返回 None（对外按 403 处理）。
    async fn find_by_id_scoped(
        &self,
        id: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<User>>;

    /// 未删除用户总数。
    async fn count(&self) -> anyhow::Result<i64>;

    /// 分页查询：范围条件由仓储落成查询条件，读与写共用同一份。
    async fn page(&self, query: &UserPageQuery, scope: &ScopeCondition)
    -> anyhow::Result<UserPage>;

    /// 新增用户并写入角色关联（同一事务）。
    async fn create(&self, input: &UserCreateInput) -> anyhow::Result<User>;

    async fn assign_role_by_code(&self, user_id: i64, role_code: &str) -> anyhow::Result<()>;

    /// 更新资料、部门、状态与角色（同一事务，写入叠加范围条件）；返回 None 表示目标不存在或越权。
    async fn update(
        &self,
        id: i64,
        input: &UserUpdateInput,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<User>>;

    /// 更新密码哈希（写入叠加范围条件）；返回是否命中目标行。
    async fn update_password(
        &self,
        id: i64,
        password_hash: &str,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool>;

    /// 更新启用状态（写入叠加范围条件）。
    async fn update_status(
        &self,
        id: i64,
        status: i16,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool>;

    /// 逻辑删除：写入 deleted_at，账号立即不可登录（写入叠加范围条件）。
    async fn soft_delete(
        &self,
        id: i64,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool>;
}
