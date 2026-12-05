use std::collections::{HashMap, HashSet};

use crate::auth::hash_password;
use crate::domain::{
    DeptRepository, PostRepository, RoleRepository, ToolRepository, User, UserCreateInput,
    UserPageQuery, UserProfileInput, UserRepository, UserRole, UserUpdateInput,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool, in_dept_subtree};
use crate::service::role::assignable_role_ids;

/// 超级管理员角色编码，命中时跳过工具授权判定。
const SUPER_ROLE_CODE: &str = "super";
/// 新增用户所需的工具。
const TOOL_USER_CREATE: &str = "user.create";
/// 编辑用户资料、部门、角色与状态所需的工具。
const TOOL_USER_UPDATE: &str = "user.update";
/// 删除用户所需的工具。
const TOOL_USER_DELETE: &str = "user.delete";
/// 重置用户密码所需的工具。
const TOOL_RESET_PASSWORD: &str = "user.reset_password";

const USER_NAME_MIN: usize = 3;
const USER_NAME_MAX: usize = 32;
const NICKNAME_MAX: usize = 32;
const EMAIL_MAX: usize = 128;
const TEL_MAX: usize = 32;
const REMARK_MAX: usize = 500;
const PASSWORD_MIN: usize = 6;
const PASSWORD_MAX: usize = 64;

/// 新增用户草稿。
#[derive(Debug, Clone)]
pub struct UserCreateDraft {
    /// 登录用户名，3-32 位
    pub user_name: String,
    /// 初始登录密码，6-64 位
    pub password: String,
    /// 昵称，可为空
    pub nickname: Option<String>,
    /// 性别取值，可为空
    pub gender: Option<i16>,
    /// 邮箱，可为空
    pub email: Option<String>,
    /// 联系电话，可为空
    pub tel: Option<String>,
    /// 备注，可为空
    pub remark: Option<String>,
    /// 所属部门 id
    pub dept_id: i64,
    /// 所属岗位（新增用户必填）
    pub post_id: i64,
    /// 授予的角色 id 集合
    pub role_ids: Vec<i64>,
    /// 状态：1 启用，0 停用
    pub status: i16,
}

/// 编辑用户草稿：资料全量覆盖，部门 / 岗位 / 角色 / 状态按需变更。
#[derive(Debug, Clone)]
pub struct UserEditDraft {
    /// 全量覆盖的资料字段
    pub profile: UserProfileInput,
    /// 所属部门，None 表示不变更
    pub dept_id: Option<i64>,
    /// None 表示不变更岗位
    pub post_id: Option<i64>,
    /// 角色 id 集合，None 表示不变更
    pub role_ids: Option<Vec<i64>>,
    /// 状态：1 启用，0 停用，None 表示不变更
    pub status: Option<i16>,
}

/// 用户列表项：附带部门名称、岗位名称与角色。
#[derive(Debug, Clone)]
pub struct UserListItem {
    /// 用户实体
    pub user: User,
    /// 所属部门名称，部门缺失时为空
    pub dept_name: Option<String>,
    /// 所属岗位名称，岗位缺失时为空
    pub post_name: Option<String>,
    /// 用户已关联的角色
    pub roles: Vec<UserRole>,
}

/// 用户分页结果。
#[derive(Debug, Clone)]
pub struct UserPageView {
    /// 满足条件的记录总数
    pub total: i64,
    /// 当前页用户列表
    pub list: Vec<UserListItem>,
}

/// 用户领域服务：数据范围、超管保护、部门与角色连接集中在此。
pub struct UserService<'a> {
    users: &'a dyn UserRepository,
    roles: &'a dyn RoleRepository,
    tools: &'a dyn ToolRepository,
    depts: &'a dyn DeptRepository,
    posts: &'a dyn PostRepository,
}

impl<'a> UserService<'a> {
    /// 绑定用户、角色、工具、部门与岗位仓储。
    pub fn new(
        users: &'a dyn UserRepository,
        roles: &'a dyn RoleRepository,
        tools: &'a dyn ToolRepository,
        depts: &'a dyn DeptRepository,
        posts: &'a dyn PostRepository,
    ) -> Self {
        Self {
            users,
            roles,
            tools,
            depts,
            posts,
        }
    }

    /// 分页查询：数据范围与部门筛选同时生效。
    pub async fn page(
        &self,
        caller: &CallerContext,
        mut query: UserPageQuery,
        dept_id: Option<i64>,
    ) -> Result<UserPageView, AppError> {
        ensure_tool(caller, self.tools, "user.list").await?;
        if let Some(dept_id) = dept_id {
            if self.depts.find(dept_id).await?.is_none() {
                return Ok(UserPageView {
                    total: 0,
                    list: Vec::new(),
                });
            }
            query.dept_ids = Some(self.depts.subtree_ids(dept_id).await?);
        }

        let page = self.users.page(&query, &caller.scope).await?;
        if page.list.is_empty() {
            return Ok(UserPageView {
                total: page.total,
                list: Vec::new(),
            });
        }

        let user_ids: Vec<i64> = page.list.iter().map(|user| user.id).collect();
        let role_rows = self.roles.roles_of_users(&user_ids).await?;
        let mut roles_by_user: HashMap<i64, Vec<UserRole>> = HashMap::new();
        for row in role_rows {
            roles_by_user.entry(row.user_id).or_default().push(row);
        }

        let dept_ids: Vec<i64> = page
            .list
            .iter()
            .map(|user| user.dept_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let dept_names: HashMap<i64, String> = self
            .depts
            .list_by_ids(&dept_ids)
            .await?
            .into_iter()
            .map(|dept| (dept.id, dept.name))
            .collect();

        let post_ids: Vec<i64> = page
            .list
            .iter()
            .filter_map(|user| user.post_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let post_names: HashMap<i64, String> = self
            .posts
            .list_by_ids(&post_ids)
            .await?
            .into_iter()
            .map(|post| (post.id, post.name))
            .collect();

        let list = page
            .list
            .into_iter()
            .map(|user| UserListItem {
                dept_name: dept_names.get(&user.dept_id).cloned(),
                post_name: user
                    .post_id
                    .and_then(|post_id| post_names.get(&post_id).cloned()),
                roles: roles_by_user.remove(&user.id).unwrap_or_default(),
                user,
            })
            .collect();

        Ok(UserPageView {
            total: page.total,
            list,
        })
    }

    /// 按 id 查询用户详情：读取叠加调用者范围条件，越界按不存在处理。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<UserListItem, AppError> {
        ensure_tool(caller, self.tools, "user.get").await?;
        let user = self
            .users
            .find_by_id_scoped(id, &caller.scope)
            .await?
            .ok_or_else(|| AppError::not_found("user.not_found", "用户不存在"))?;

        let roles = self.roles.roles_of_users(&[id]).await?;
        let dept_name = self.depts.find(user.dept_id).await?.map(|dept| dept.name);
        let post_name = match user.post_id {
            Some(post_id) => self.posts.find(post_id).await?.map(|post| post.name),
            None => None,
        };

        Ok(UserListItem {
            user,
            dept_name,
            post_name,
            roles,
        })
    }

    /// 新增用户：部门与角色都必须落在调用者可授权范围内。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &UserCreateDraft,
    ) -> Result<User, AppError> {
        ensure_tool(caller, self.tools, TOOL_USER_CREATE).await?;

        let user_name = validate_user_name(&draft.user_name)?;
        validate_password(&draft.password)?;
        if self.users.user_name_taken(&user_name).await? {
            return Err(AppError::bad_request(
                "user.username_exists",
                "用户名已存在",
            ));
        }
        if draft.status != 0 && draft.status != 1 {
            return Err(AppError::bad_request(
                "user.status_invalid",
                "状态只能为 0 或 1",
            ));
        }

        let profile = normalize_profile(&UserProfileInput {
            nickname: draft.nickname.clone(),
            gender: draft.gender,
            email: draft.email.clone(),
            tel: draft.tel.clone(),
            remark: draft.remark.clone(),
        })?;

        self.ensure_dept_assignable(caller, draft.dept_id).await?;
        self.ensure_post_exists(draft.post_id).await?;
        let role_ids = clean_ids(&draft.role_ids);
        self.ensure_roles_assignable(caller, &role_ids).await?;

        let password_hash = hash_password(&draft.password)?;
        Ok(self
            .users
            .create(&UserCreateInput {
                user_name,
                password_hash,
                nickname: profile.nickname,
                gender: profile.gender,
                email: profile.email,
                tel: profile.tel,
                remark: profile.remark,
                dept_id: draft.dept_id,
                post_id: draft.post_id,
                role_ids,
                status: draft.status,
                must_change_password: true,
                create_by: Some(caller.user_id),
            })
            .await?)
    }

    /// 编辑用户：资料全量覆盖，部门 / 角色 / 状态可选变更。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &UserEditDraft,
    ) -> Result<User, AppError> {
        self.ensure_can_manage(caller, id, TOOL_USER_UPDATE).await?;
        let profile = normalize_profile(&draft.profile)?;

        if let Some(dept_id) = draft.dept_id {
            self.ensure_dept_assignable(caller, dept_id).await?;
        }
        if let Some(post_id) = draft.post_id {
            self.ensure_post_exists(post_id).await?;
        }
        if let Some(status) = draft.status {
            if status != 0 && status != 1 {
                return Err(AppError::bad_request(
                    "user.status_invalid",
                    "状态只能为 0 或 1",
                ));
            }
            if id == caller.user_id && status == 0 {
                return Err(AppError::bad_request(
                    "user.cannot_disable_self",
                    "不能禁用当前登录账号",
                ));
            }
            if status == 0 {
                self.ensure_not_last_active_super(id).await?;
            }
        }

        let mut role_ids = None;
        if let Some(submitted) = &draft.role_ids {
            let clean = clean_ids(submitted);
            let current_roles = self.roles.roles_of_user(id).await?;
            let mut current: Vec<i64> = current_roles.iter().map(|role| role.id).collect();
            current.sort_unstable();
            if clean != current {
                self.ensure_roles_assignable(caller, &clean).await?;
                if let Some(super_role) = current_roles
                    .iter()
                    .find(|role| role.code == SUPER_ROLE_CODE)
                    && !clean.contains(&super_role.id)
                {
                    self.ensure_not_last_active_super(id).await?;
                }
            }
            role_ids = Some(clean);
        }

        self.users
            .update(
                id,
                &UserUpdateInput {
                    profile,
                    dept_id: draft.dept_id,
                    post_id: draft.post_id,
                    role_ids,
                    status: draft.status,
                },
                caller.user_id,
                &caller.scope,
            )
            .await?
            .ok_or_else(|| AppError::forbidden("user.forbidden_modify", "无权修改该用户"))
    }

    /// 启停用户。
    pub async fn update_status(
        &self,
        caller: &CallerContext,
        id: i64,
        status: i16,
    ) -> Result<(), AppError> {
        self.ensure_can_manage(caller, id, TOOL_USER_UPDATE).await?;
        if status != 0 && status != 1 {
            return Err(AppError::bad_request(
                "user.status_invalid",
                "状态只能为 0 或 1",
            ));
        }
        if id == caller.user_id && status == 0 {
            return Err(AppError::bad_request(
                "user.cannot_disable_self",
                "不能禁用当前登录账号",
            ));
        }
        if status == 0 {
            self.ensure_not_last_active_super(id).await?;
        }
        if !self
            .users
            .update_status(id, status, caller.user_id, &caller.scope)
            .await?
        {
            return Err(AppError::forbidden(
                "user.forbidden_modify",
                "无权修改该用户",
            ));
        }
        Ok(())
    }

    /// 逻辑删除用户；账号立即不可登录，日志保留。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        self.ensure_can_manage(caller, id, TOOL_USER_DELETE).await?;
        if id == caller.user_id {
            return Err(AppError::bad_request(
                "user.cannot_delete_self",
                "不能删除当前登录账号",
            ));
        }
        self.ensure_not_last_active_super(id).await?;
        if !self
            .users
            .soft_delete(id, caller.user_id, &caller.scope)
            .await?
        {
            return Err(AppError::forbidden(
                "user.forbidden_delete",
                "无权删除该用户",
            ));
        }
        Ok(())
    }

    /// 管理员重置指定用户的登录密码。
    pub async fn reset_password(
        &self,
        caller: &CallerContext,
        id: i64,
        password: &str,
    ) -> Result<(), AppError> {
        self.ensure_can_manage(caller, id, TOOL_RESET_PASSWORD)
            .await?;
        validate_password(password)?;
        let password_hash = hash_password(password)?;
        if !self
            .users
            .update_password(id, &password_hash, true, caller.user_id, &caller.scope)
            .await?
        {
            return Err(AppError::forbidden(
                "user.forbidden_modify",
                "无权修改该用户",
            ));
        }
        Ok(())
    }

    /// 目标当前是可用超管时，禁止把系统中的可用超管减到 0。
    async fn ensure_not_last_active_super(&self, target_id: i64) -> Result<(), AppError> {
        let target = self
            .users
            .find_by_id(target_id)
            .await?
            .ok_or_else(|| AppError::not_found("user.not_found", "用户不存在"))?;
        if target.status != 1 || !self.roles.has_role_code(target_id, SUPER_ROLE_CODE).await? {
            return Ok(());
        }
        if self.roles.count_active_supers().await? <= 1 {
            return Err(AppError::forbidden(
                "user.super_required",
                "系统必须保留至少一个可用的超级管理员",
            ));
        }
        Ok(())
    }

    /// 校验目标用户存在、具备工具授权、在数据范围内、权限不高于调用者且未触碰超管保护。
    async fn ensure_can_manage(
        &self,
        caller: &CallerContext,
        target_id: i64,
        tool_name: &str,
    ) -> Result<(), AppError> {
        self.users
            .find_by_id(target_id)
            .await?
            .ok_or_else(|| AppError::not_found("user.not_found", "用户不存在"))?;

        if !caller.is_super {
            // 先判能力授权，避免无权用户通过错误差异探测目标是否存在/是否在范围内
            ensure_tool(caller, self.tools, tool_name).await?;
            if self
                .users
                .find_by_id_scoped(target_id, &caller.scope)
                .await?
                .is_none()
            {
                return Err(AppError::forbidden(
                    "user.forbidden_operate",
                    "无权操作该用户",
                ));
            }
            if self.roles.has_role_code(target_id, SUPER_ROLE_CODE).await? {
                return Err(AppError::forbidden(
                    "user.forbidden_super",
                    "无权修改超级管理员",
                ));
            }
            self.ensure_target_within_authority(caller, target_id)
                .await?;
        }

        Ok(())
    }

    /// 目标的有效角色必须都在调用者可分配范围内，防止低权限管理员接管高权限账号。
    async fn ensure_target_within_authority(
        &self,
        caller: &CallerContext,
        target_id: i64,
    ) -> Result<(), AppError> {
        if caller.is_super {
            return Ok(());
        }
        let target_roles = self.roles.roles_of_user(target_id).await?;
        if target_roles.is_empty() {
            return Ok(());
        }
        let assignable = assignable_role_ids(self.roles, self.depts, caller).await?;
        if target_roles
            .iter()
            .any(|role| !assignable.contains(&role.id))
        {
            return Err(AppError::forbidden(
                "user.forbidden_manage_higher",
                "无权管理权限高于自己的用户",
            ));
        }
        Ok(())
    }

    async fn ensure_dept_assignable(
        &self,
        caller: &CallerContext,
        dept_id: i64,
    ) -> Result<(), AppError> {
        if self.depts.find(dept_id).await?.is_none() {
            return Err(AppError::bad_request("dept.not_found", "部门不存在"));
        }
        if !caller.is_super && !in_dept_subtree(caller, dept_id) {
            return Err(AppError::forbidden(
                "user.dept_forbidden",
                "无权把用户调整到该部门",
            ));
        }
        Ok(())
    }

    async fn ensure_post_exists(&self, post_id: i64) -> Result<(), AppError> {
        if self.posts.find(post_id).await?.is_none() {
            return Err(AppError::bad_request("post.not_found", "岗位不存在"));
        }
        Ok(())
    }

    async fn ensure_roles_assignable(
        &self,
        caller: &CallerContext,
        role_ids: &[i64],
    ) -> Result<(), AppError> {
        if role_ids.is_empty() {
            return Ok(());
        }
        let assignable = assignable_role_ids(self.roles, self.depts, caller).await?;
        if role_ids.iter().any(|id| !assignable.contains(id)) {
            return Err(AppError::forbidden(
                "user.roles_unassignable",
                "存在不可分配的角色",
            ));
        }
        Ok(())
    }
}

/// 用户名：3-32 位，字母、数字与下划线。
fn validate_user_name(value: &str) -> Result<String, AppError> {
    let user_name = value.trim();
    if !(USER_NAME_MIN..=USER_NAME_MAX).contains(&user_name.chars().count()) {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("用户名长度须为 {USER_NAME_MIN}-{USER_NAME_MAX} 位"),
        ));
    }
    if !user_name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err(AppError::bad_request(
            "user.username_invalid",
            "用户名只能由字母、数字与下划线组成",
        ));
    }
    Ok(user_name.to_string())
}

/// 归一化资料输入：trim、空白串转 None、长度与性别校验。
fn normalize_profile(input: &UserProfileInput) -> Result<UserProfileInput, AppError> {
    if let Some(gender) = input.gender
        && !(0..=1).contains(&gender)
    {
        return Err(AppError::bad_request(
            "user.gender_invalid",
            "性别取值只能是 0 或 1",
        ));
    }

    Ok(UserProfileInput {
        nickname: normalize_text(input.nickname.as_deref(), NICKNAME_MAX, "昵称")?,
        gender: input.gender,
        email: normalize_text(input.email.as_deref(), EMAIL_MAX, "邮箱")?,
        tel: normalize_text(input.tel.as_deref(), TEL_MAX, "联系电话")?,
        remark: normalize_text(input.remark.as_deref(), REMARK_MAX, "备注")?,
    })
}

fn normalize_text(
    value: Option<&str>,
    max: usize,
    field: &str,
) -> Result<Option<String>, AppError> {
    let Some(text) = value.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > max {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("{field}长度不能超过 {max} 个字符"),
        ));
    }
    Ok(Some(text.to_string()))
}

fn validate_password(password: &str) -> Result<(), AppError> {
    if !(PASSWORD_MIN..=PASSWORD_MAX).contains(&password.chars().count()) {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("密码长度须为 {PASSWORD_MIN}-{PASSWORD_MAX} 位"),
        ));
    }
    Ok(())
}

/// 角色 id 去重排序，保持提交集合稳定。
fn clean_ids(ids: &[i64]) -> Vec<i64> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(
        nickname: Option<&str>,
        gender: Option<i16>,
        email: Option<&str>,
        tel: Option<&str>,
        remark: Option<&str>,
    ) -> UserProfileInput {
        UserProfileInput {
            nickname: nickname.map(str::to_string),
            gender,
            email: email.map(str::to_string),
            tel: tel.map(str::to_string),
            remark: remark.map(str::to_string),
        }
    }

    #[test]
    fn normalize_trims_and_blank_becomes_none() {
        let cases = [
            (Some("  小明  "), Some("小明")),
            (Some("   "), None),
            (Some(""), None),
            (None, None),
        ];
        for (input, expected) in cases {
            let normalized = normalize_profile(&profile(input, Some(1), None, None, None)).unwrap();
            assert_eq!(normalized.nickname.as_deref(), expected);
        }
    }

    #[test]
    fn normalize_validates_lengths() {
        let nickname = "a".repeat(NICKNAME_MAX);
        let email = "a".repeat(EMAIL_MAX);
        let tel = "1".repeat(TEL_MAX);
        let remark = "备".repeat(REMARK_MAX);
        assert!(
            normalize_profile(&profile(
                Some(&nickname),
                None,
                Some(&email),
                Some(&tel),
                Some(&remark)
            ))
            .is_ok()
        );

        let too_long_nickname = "a".repeat(NICKNAME_MAX + 1);
        let too_long_email = "a".repeat(EMAIL_MAX + 1);
        let too_long_tel = "1".repeat(TEL_MAX + 1);
        let too_long_remark = "备".repeat(REMARK_MAX + 1);
        assert!(
            normalize_profile(&profile(Some(&too_long_nickname), None, None, None, None)).is_err()
        );
        assert!(
            normalize_profile(&profile(None, None, Some(&too_long_email), None, None)).is_err()
        );
        assert!(normalize_profile(&profile(None, None, None, Some(&too_long_tel), None)).is_err());
        assert!(
            normalize_profile(&profile(None, None, None, None, Some(&too_long_remark))).is_err()
        );
    }

    #[test]
    fn normalize_rejects_invalid_gender() {
        assert!(normalize_profile(&profile(None, Some(0), None, None, None)).is_ok());
        assert!(normalize_profile(&profile(None, Some(1), None, None, None)).is_ok());
        assert!(normalize_profile(&profile(None, Some(2), None, None, None)).is_err());
        assert!(normalize_profile(&profile(None, Some(-1), None, None, None)).is_err());
    }

    #[test]
    fn password_length_bounds_are_enforced() {
        let cases = [
            ("", false),
            ("12345", false),
            ("123456", true),
            (&"a".repeat(PASSWORD_MAX), true),
            (&"a".repeat(PASSWORD_MAX + 1), false),
        ];
        for (password, expected) in cases {
            assert_eq!(validate_password(password).is_ok(), expected, "{password}");
        }
    }

    #[test]
    fn user_name_rules() {
        assert_eq!(validate_user_name("  admin_01 ").unwrap(), "admin_01");
        assert!(validate_user_name("ab").is_err());
        assert!(validate_user_name("admin-01").is_err());
        assert!(validate_user_name("管理员").is_err());
        assert!(validate_user_name(&"a".repeat(USER_NAME_MAX + 1)).is_err());
    }

    #[test]
    fn clean_ids_dedups_and_sorts() {
        assert_eq!(clean_ids(&[3, 1, 3, 2]), vec![1, 2, 3]);
        assert_eq!(clean_ids(&[]), Vec::<i64>::new());
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, test_db};

    fn super_caller(user_id: i64) -> CallerContext {
        CallerContext {
            user_id,
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        }
    }

    async fn grant_super(pool: &sqlx::PgPool, user_id: i64) {
        sqlx::query(
            "INSERT INTO sys_user_role (user_id, role_id)
             SELECT $1, id FROM sys_role WHERE code = 'super'
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn last_active_super_is_protected() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = UserService::new(&store, &store, &store, &store, &store);
        let caller = super_caller(ids.next_id().unwrap());

        let target = test_db::user_with_tools(&pool, &ids, &[]).await;
        grant_super(&pool, target).await;

        // 让目标成为唯一可用的超管：停用其它超管（含迁移种子与历史用例数据）。
        sqlx::query(
            "UPDATE sys_user SET status = 0, update_time = now()
             WHERE deleted_at IS NULL AND status = 1 AND id <> $1
               AND id IN (
                   SELECT ur.user_id FROM sys_user_role ur
                   JOIN sys_role r ON r.id = ur.role_id
                   WHERE r.code = 'super'
               )",
        )
        .bind(target)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(store.count_active_supers().await.unwrap(), 1);

        // 删除、停用、移除 super 角色都必须被拒绝
        assert!(matches!(
            service.delete(&caller, target).await,
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            service.update_status(&caller, target, 0).await,
            Err(AppError::Forbidden(_))
        ));
        let edit = UserEditDraft {
            profile: UserProfileInput::default(),
            dept_id: None,
            post_id: None,
            role_ids: Some(Vec::new()),
            status: None,
        };
        assert!(matches!(
            service.update(&caller, target, &edit).await,
            Err(AppError::Forbidden(_))
        ));

        // 增加第二个可用超管后，原目标可以删除
        let second = test_db::user_with_tools(&pool, &ids, &[]).await;
        grant_super(&pool, second).await;
        assert_eq!(store.count_active_supers().await.unwrap(), 2);
        service.delete(&caller, target).await.unwrap();
        assert_eq!(store.count_active_supers().await.unwrap(), 1);
    }

    #[tokio::test]
    async fn cannot_manage_higher_privileged_target() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = UserService::new(&store, &store, &store, &store, &store);

        let caller_id = test_db::user_with_tools(&pool, &ids, &["user.reset_password"]).await;
        let target_id = test_db::user_with_tools(&pool, &ids, &[]).await;
        let (dept_id,): (i64,) = sqlx::query_as("SELECT dept_id FROM sys_user WHERE id = $1")
            .bind(caller_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE sys_user SET dept_id = $2 WHERE id = $1")
            .bind(target_id)
            .bind(dept_id)
            .execute(&pool)
            .await
            .unwrap();

        let high_role = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_role (id, code, name, data_scope, status)
             VALUES ($1, $2, '高权限测试', 'all', 1)",
        )
        .bind(high_role)
        .bind(format!("pg_high_{high_role}"))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO sys_user_role (user_id, role_id) VALUES ($1, $2)")
            .bind(target_id)
            .bind(high_role)
            .execute(&pool)
            .await
            .unwrap();

        let caller = CallerContext {
            user_id: caller_id,
            dept_id: Some(dept_id),
            is_super: false,
            scope: ScopeCondition::Depts {
                include_descendants: false,
                ids: vec![dept_id],
            },
            dept_subtree: Some(vec![dept_id]),
            scope_rank: 2,
        };
        assert!(matches!(
            service.reset_password(&caller, target_id, "123456").await,
            Err(AppError::Forbidden(ref message)) if message.as_str() == "无权管理权限高于自己的用户"
        ));

        // 移除高权限角色后即可管理
        sqlx::query("DELETE FROM sys_user_role WHERE user_id = $1 AND role_id = $2")
            .bind(target_id)
            .bind(high_role)
            .execute(&pool)
            .await
            .unwrap();
        service
            .reset_password(&caller, target_id, "123456")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn reads_require_tool_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = UserService::new(&store, &store, &store, &store, &store);
        let query = UserPageQuery {
            page: 1,
            page_size: 10,
            ..Default::default()
        };

        let no_tools = test_db::user_with_tools(&pool, &ids, &[]).await;
        let denied = CallerContext {
            user_id: no_tools,
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: no_tools },
            dept_subtree: Some(Vec::new()),
            scope_rank: 1,
        };
        assert!(matches!(
            service.page(&denied, query.clone(), None).await,
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            service.get(&denied, no_tools).await,
            Err(AppError::Forbidden(_))
        ));

        let reader = test_db::user_with_tools(&pool, &ids, &["user.list", "user.get"]).await;
        let allowed = CallerContext {
            user_id: reader,
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: reader },
            dept_subtree: Some(Vec::new()),
            scope_rank: 1,
        };
        assert!(service.page(&allowed, query, None).await.is_ok());
        assert!(service.get(&allowed, reader).await.is_ok());
    }
}
