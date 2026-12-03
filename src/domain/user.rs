use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::scope::ScopeCondition;

/// 用户领域模型（不含任何数据库驱动类型）
#[derive(Debug, Clone)]
pub struct User {
    /// 用户 id
    pub id: i64,
    /// 所属部门 id
    pub dept_id: i64,
    /// 所属岗位（历史数据可为空；新增用户必填）
    pub post_id: Option<i64>,
    /// 登录账号
    pub user_name: String,
    /// 密码哈希
    pub password_hash: String,
    /// 昵称
    pub nickname: Option<String>,
    /// 头像文件 id
    pub avatar: Option<String>,
    /// 性别：0 女 / 1 男
    pub gender: Option<i16>,
    /// 邮箱
    pub email: Option<String>,
    /// 联系电话
    pub tel: Option<String>,
    /// 1 启用 / 0 禁用
    pub status: i16,
    /// 是否必须先修改初始密码（首次登录 / 管理员重置后）
    pub must_change_password: bool,
    /// 备注
    pub remark: Option<String>,
    /// 创建人 id（持久化审计字段，当前业务不读取）
    #[allow(dead_code)]
    pub create_by: Option<i64>,
    /// 创建时间
    pub create_time: DateTime<Utc>,
    /// 更新人 id（持久化审计字段，当前业务不读取）
    #[allow(dead_code)]
    pub update_by: Option<i64>,
    /// 更新时间
    pub update_time: DateTime<Utc>,
}

/// 用户分页结果。
#[derive(Debug, Clone)]
pub struct UserPage {
    /// 总条数
    pub total: i64,
    /// 当前页用户
    pub list: Vec<User>,
}

/// 出口翻译所需的用户展示信息：只含用户名与昵称，不携带任何敏感字段。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserLabel {
    /// 用户 id
    pub id: i64,
    /// 用户名（登录账号）
    pub user_name: String,
    /// 昵称
    pub nickname: Option<String>,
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
    /// 登录账号
    pub user_name: String,
    /// 密码哈希
    pub password_hash: String,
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
    /// 所属部门 id
    pub dept_id: i64,
    /// 所属岗位（新增用户必填）
    pub post_id: i64,
    /// 初始角色 id 列表
    pub role_ids: Vec<i64>,
    /// 1 启用 / 0 禁用
    pub status: i16,
    /// 是否要求首次登录修改密码
    pub must_change_password: bool,
    /// 创建人 id
    pub create_by: Option<i64>,
}

/// 用户编辑参数：资料全量覆盖，部门 / 岗位 / 角色为可选变更。
#[derive(Debug, Clone, Default)]
pub struct UserUpdateInput {
    /// 资料字段（全量覆盖语义）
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
    /// 页号
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 关键字：用户名 / 昵称
    pub keyword: Option<String>,
    /// 1 启用 / 0 禁用；None 表示不限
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
    /// 是否必须先修改初始密码
    pub must_change_password: bool,
}

/// 用户仓储：提供账号查询、认证状态读取与用户增改等持久化操作。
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

    /// 批量查询出口翻译所需的展示信息。
    ///
    /// 默认实现逐个读取未删除用户；PostgreSQL 实现单次批量查询，并包含已逻辑删除用户，
    /// 以便历史日志仍能显示归属人名称。
    async fn list_labels_by_ids(&self, ids: &[i64]) -> anyhow::Result<Vec<UserLabel>> {
        let mut labels = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(user) = self.find_by_id(*id).await? {
                labels.push(UserLabel {
                    id: user.id,
                    user_name: user.user_name,
                    nickname: user.nickname,
                });
            }
        }
        Ok(labels)
    }

    /// 批量读取范围内未删除用户的展示信息；用于在线列表按数据范围收窄。
    async fn visible_labels(
        &self,
        ids: &[i64],
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<UserLabel>>;

    /// 提升令牌版本（强制下线）并返回新版本；目标不存在或越出范围返回 None。
    async fn bump_token_version(
        &self,
        id: i64,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Option<i64>>;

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

    /// 按角色编码为用户分配角色。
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
    ///
    /// `must_change_password` 用于区分本人改密（false）与管理员重置（true）。
    async fn update_password(
        &self,
        id: i64,
        password_hash: &str,
        must_change_password: bool,
        update_by: i64,
        scope: &ScopeCondition,
    ) -> anyhow::Result<bool>;

    /// 更新头像文件 id（本人自助操作：只按 id 更新，不叠加范围条件）。
    ///
    /// 头像列存文件 id，出口翻译层按文件 id 生成带时效的访问链接。
    async fn update_avatar(&self, id: i64, avatar: Option<&str>) -> anyhow::Result<bool>;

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
