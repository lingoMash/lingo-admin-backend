use std::collections::{HashMap, HashSet};

use crate::domain::{
    DeptRepository, Menu, MenuRepository, Role, RoleInput, RoleRepository, Tool, ToolRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool, in_dept_subtree, rank_data_scope};
use crate::service::dept::{DeptNode, build_dept_tree};

/// 超级管理员角色编码
pub const SUPER_ROLE_CODE: &str = "super";
/// 内置角色：不可删除，编码不可修改
pub const BUILTIN_ROLE_CODES: [&str; 3] = ["super", "admin", "user"];
/// 数据范围取值
pub const DATA_SCOPES: [&str; 5] = ["all", "dept", "dept_and_children", "self", "custom"];
/// 可见范围取值：谁能看到并选用该角色本身
pub const VISIBILITY_SCOPES: [&str; 3] = ["all", "dept", "dept_and_children"];
/// 新建角色的默认可见范围：本部门及以下，鼓励下级复用、避免重复建角
pub const DEFAULT_VISIBILITY_SCOPE: &str = "dept_and_children";

const CODE_MAX: usize = 32;
const NAME_MAX: usize = 32;
const REMARK_MAX: usize = 200;

/// 新增角色草稿。
#[derive(Debug, Clone)]
pub struct RoleDraft {
    /// 角色编码，全局唯一
    pub code: String,
    /// 角色名称
    pub name: String,
    /// 数据范围取值，限于 DATA_SCOPES
    pub data_scope: String,
    /// 可见范围取值，限于 VISIBILITY_SCOPES
    pub visibility_scope: String,
    /// 状态：1 启用，0 停用
    pub status: i16,
    /// 备注，可为空
    pub remark: Option<String>,
}

/// 编辑角色草稿：编码仅自定义角色可改，数据范围走独立入口。
#[derive(Debug, Clone)]
pub struct RoleEditDraft {
    /// 角色编码，内置角色不可修改
    pub code: String,
    /// 角色名称
    pub name: String,
    /// 可见范围取值，限于 VISIBILITY_SCOPES；归属部门不可变更
    pub visibility_scope: String,
    /// 状态：1 启用，0 停用
    pub status: i16,
    /// 备注，可为空
    pub remark: Option<String>,
}

/// 角色配置段：授权与数据范围均可选，None 表示不变更。
#[derive(Debug, Clone, Default)]
pub struct RoleConfigDraft {
    /// 数据范围取值，None 表示不变更
    pub data_scope: Option<String>,
    /// 自定义数据范围的部门 id，仅 custom 时生效
    pub dept_ids: Option<Vec<i64>>,
    /// 菜单授权 id 集合，None 表示不变更
    pub menu_ids: Option<Vec<i64>>,
    /// 工具授权 id 集合，None 表示不变更
    pub tool_ids: Option<Vec<i64>>,
}

/// 角色列表项：附带授权数量与可编辑标记。
#[derive(Debug, Clone)]
pub struct RoleView {
    /// 角色实体
    pub role: Role,
    /// 已授权菜单数量
    pub menu_count: usize,
    /// 已授权工具数量
    pub tool_count: usize,
    /// 是否允许编辑，超级管理员角色为否
    pub editable: bool,
}

/// 授权树节点（按钮节点携带 tool_id）。
#[derive(Debug, Clone)]
pub struct MenuGrantNode {
    /// 菜单节点 id
    pub id: i64,
    /// 父节点 id，None 表示根节点
    pub pid: Option<i64>,
    /// 节点类型：dir / menu / button
    pub kind: String,
    /// 菜单名称
    pub name: String,
    /// 展示标题
    pub title: String,
    /// 按钮节点绑定的工具 id
    pub tool_id: Option<i64>,
    /// 子节点
    pub children: Vec<MenuGrantNode>,
}

/// 角色授权配置视图。
#[derive(Debug, Clone)]
pub struct RoleGrantsView {
    /// 角色实体
    pub role: Role,
    /// 候选授权树，限于调用者可用范围
    pub menus: Vec<MenuGrantNode>,
    /// 当前已授权的菜单 id
    pub menu_ids: Vec<i64>,
    /// 当前已授权的工具 id
    pub tool_ids: Vec<i64>,
    /// 候选部门树，限于调用者可见范围
    pub dept_tree: Vec<DeptNode>,
    /// 当前自定义数据范围的部门 id
    pub dept_ids: Vec<i64>,
    /// 是否允许编辑，超级管理员角色为否
    pub editable: bool,
}

/// 新建角色弹窗的候选配置（尚未落库，无当前授权）。
#[derive(Debug, Clone)]
pub struct RoleConfigOptions {
    /// 候选授权树，限于调用者可用范围
    pub menus: Vec<MenuGrantNode>,
    /// 候选部门树，限于调用者可见范围
    pub dept_tree: Vec<DeptNode>,
}

/// 候选授权集合：授予者自身可见 / 可调用的范围。
struct CandidateGrants {
    /// 可提交的目录 / 菜单 id
    menu_ids: HashSet<i64>,
    /// 可提交的工具 id
    tool_ids: HashSet<i64>,
    /// 用于展示的菜单（含必要的祖先节点）
    display_menus: Vec<Menu>,
}

/// 角色领域服务：不越权、内置角色保护与授权写入集中在此。
pub struct RoleService<'a> {
    roles: &'a dyn RoleRepository,
    menus: &'a dyn MenuRepository,
    tools: &'a dyn ToolRepository,
    depts: &'a dyn DeptRepository,
}

impl<'a> RoleService<'a> {
    /// 绑定角色、菜单、工具与部门仓储。
    pub fn new(
        roles: &'a dyn RoleRepository,
        menus: &'a dyn MenuRepository,
        tools: &'a dyn ToolRepository,
        depts: &'a dyn DeptRepository,
    ) -> Self {
        Self {
            roles,
            menus,
            tools,
            depts,
        }
    }

    /// 调用者可见的角色集合（不越权过滤 + 可见范围过滤）。
    pub async fn list(&self, caller: &CallerContext) -> Result<Vec<RoleView>, AppError> {
        ensure_tool(caller, self.tools, "role.list").await?;
        visible_roles(self.roles, self.depts, caller).await
    }

    /// 按 id 查询角色详情；不可见或越权按不存在处理。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<RoleView, AppError> {
        ensure_tool(caller, self.tools, "role.get").await?;
        let role = self
            .roles
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))?;
        if !caller.is_super && role.code == SUPER_ROLE_CODE {
            return Err(AppError::not_found("role.not_found", "角色不存在"));
        }
        if !role_visible(self.roles, self.depts, caller, &role).await? {
            return Err(AppError::not_found("role.not_found", "角色不存在"));
        }

        let grants = self.roles.grants(id).await?;
        Ok(RoleView {
            editable: role_editable(caller, &role),
            role,
            menu_count: grants.menu_ids.len(),
            tool_count: grants.tool_ids.len(),
        })
    }

    /// 新建角色并一次写入菜单 / 工具授权与自定义数据范围。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &RoleDraft,
        config: &RoleConfigDraft,
    ) -> Result<Role, AppError> {
        ensure_tool(caller, self.tools, "role.create").await?;
        validate_role(draft)?;

        let code = draft.code.trim().to_string();
        let name = draft.name.trim().to_string();
        let data_scope = draft.data_scope.trim().to_string();
        let visibility_scope = draft.visibility_scope.trim().to_string();

        if code == SUPER_ROLE_CODE && !caller.is_super {
            return Err(AppError::forbidden(
                "role.super_create_forbidden",
                "只有超级管理员可创建 super 角色",
            ));
        }
        if !caller.is_super && rank_data_scope(&data_scope) > caller.scope_rank {
            return Err(AppError::forbidden(
                "role.scope_exceed",
                "不能创建数据范围超过自身的角色",
            ));
        }
        // 仅超管可把角色设为全部部门可见，防止下级把本部门角色扩散到全公司
        if !caller.is_super && visibility_scope == "all" {
            return Err(AppError::forbidden(
                "role.visibility_exceed",
                "只有超级管理员可创建全部可见的角色",
            ));
        }
        if self.roles.code_exists(&code, None).await? {
            return Err(AppError::bad_request("role.code_exists", "角色编码已存在"));
        }

        // 非默认数据范围与授权段各自需要对应工具授权
        if data_scope != "self" {
            ensure_tool(caller, self.tools, "role.data_scope").await?;
        }
        let (clean_menus, clean_tools) = match (&config.menu_ids, &config.tool_ids) {
            (None, None) => (Vec::new(), Vec::new()),
            (menus, tools) => {
                ensure_tool(caller, self.tools, "role.grant").await?;
                self.validate_grants(
                    caller,
                    menus.as_deref().unwrap_or(&[]),
                    tools.as_deref().unwrap_or(&[]),
                )
                .await?
            }
        };
        let clean_depts = if data_scope == "custom" {
            self.validate_scope(
                caller,
                &data_scope,
                config.dept_ids.as_deref().unwrap_or(&[]),
            )
            .await?
        } else {
            Vec::new()
        };

        Ok(self
            .roles
            .create_with_config(
                &RoleInput {
                    code,
                    name,
                    data_scope,
                    visibility_scope,
                    status: draft.status,
                    remark: normalize_optional(draft.remark.as_deref()),
                },
                caller.dept_id,
                &clean_menus,
                &clean_tools,
                &clean_depts,
            )
            .await?)
    }

    /// 编辑角色：基本信息、数据范围与授权在同一事务内提交。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &RoleEditDraft,
        config: &RoleConfigDraft,
    ) -> Result<Role, AppError> {
        ensure_tool(caller, self.tools, "role.update").await?;
        let existing = self
            .roles
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))?;
        if existing.code == SUPER_ROLE_CODE {
            return Err(AppError::forbidden(
                "role.super_immutable",
                "超级管理员角色不可编辑",
            ));
        }
        self.ensure_visible(caller, &existing).await?;
        // 共享角色仅归属部门或超管可编辑，下级只能查看与分配
        self.ensure_editable(caller, &existing)?;

        validate_role_edit(draft)?;
        let code = draft.code.trim().to_string();
        let name = draft.name.trim().to_string();
        let visibility_scope = draft.visibility_scope.trim().to_string();
        // 仅超管可把角色改为全部部门可见
        if !caller.is_super && visibility_scope == "all" {
            return Err(AppError::forbidden(
                "role.visibility_exceed",
                "只有超级管理员可设置全部可见的角色",
            ));
        }

        if code != existing.code {
            if BUILTIN_ROLE_CODES.contains(&existing.code.as_str()) {
                return Err(AppError::bad_request(
                    "role.builtin_code_immutable",
                    "内置角色编码不可修改",
                ));
            }
            if code == SUPER_ROLE_CODE && !caller.is_super {
                return Err(AppError::forbidden(
                    "role.super_create_forbidden",
                    "只有超级管理员可创建 super 角色",
                ));
            }
            if self.roles.code_exists(&code, Some(id)).await? {
                return Err(AppError::bad_request("role.code_exists", "角色编码已存在"));
            }
        }

        let (final_scope, scope_change) = match config.data_scope.as_deref() {
            Some(scope) => {
                ensure_tool(caller, self.tools, "role.data_scope").await?;
                let clean_depts = self
                    .validate_scope(caller, scope, config.dept_ids.as_deref().unwrap_or(&[]))
                    .await?;
                (scope.trim().to_string(), Some(clean_depts))
            }
            None => (existing.data_scope.clone(), None),
        };

        let grants = if config.menu_ids.is_some() || config.tool_ids.is_some() {
            ensure_tool(caller, self.tools, "role.grant").await?;
            let current = self.roles.grants(id).await?;
            let menu_input = config
                .menu_ids
                .as_deref()
                .unwrap_or(current.menu_ids.as_slice());
            let tool_input = config
                .tool_ids
                .as_deref()
                .unwrap_or(current.tool_ids.as_slice());
            let (clean_menus, clean_tools) =
                self.validate_grants(caller, menu_input, tool_input).await?;
            Some((clean_menus, clean_tools))
        } else {
            None
        };

        let input = RoleInput {
            code,
            name,
            data_scope: final_scope,
            visibility_scope,
            status: draft.status,
            remark: normalize_optional(draft.remark.as_deref()),
        };
        let grants_ref = grants
            .as_ref()
            .map(|(menus, tools)| (menus.as_slice(), tools.as_slice()));
        let scope_ref = scope_change
            .as_ref()
            .map(|depts| (input.data_scope.as_str(), depts.as_slice()));

        self.roles
            .update_with_config(id, &input, grants_ref, scope_ref)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))
    }

    /// 新建角色弹窗的候选菜单与部门树。
    pub async fn config_options(
        &self,
        caller: &CallerContext,
    ) -> Result<RoleConfigOptions, AppError> {
        ensure_tool(caller, self.tools, "role.list").await?;
        let candidate = self.candidate_grants(caller).await?;
        Ok(RoleConfigOptions {
            menus: build_menu_tree(candidate.display_menus),
            dept_tree: self.dept_tree(caller).await?,
        })
    }

    /// 删除角色；内置角色不可删除，已分配用户时拒绝。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "role.delete").await?;
        let role = self
            .roles
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))?;
        if BUILTIN_ROLE_CODES.contains(&role.code.as_str()) {
            return Err(AppError::forbidden(
                "role.builtin_delete_forbidden",
                "内置角色不可删除",
            ));
        }
        self.ensure_visible(caller, &role).await?;
        self.ensure_editable(caller, &role)?;
        if self.roles.count_users(id).await? > 0 {
            return Err(AppError::bad_request(
                "role.assigned",
                "角色已分配给用户，请先解除关联",
            ));
        }
        if !self.roles.delete(id).await? {
            if self.roles.count_users(id).await? > 0 {
                return Err(AppError::bad_request(
                    "role.assigned",
                    "角色已分配给用户，请先解除关联",
                ));
            }
            return Err(AppError::not_found("role.not_found", "角色不存在"));
        }
        Ok(())
    }

    /// 授权配置：候选菜单 / 工具只返回授予者自身可用范围。
    pub async fn grants(
        &self,
        caller: &CallerContext,
        id: i64,
    ) -> Result<RoleGrantsView, AppError> {
        ensure_tool(caller, self.tools, "role.get").await?;
        let role = self
            .roles
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))?;
        self.ensure_visible(caller, &role).await?;

        let candidate = self.candidate_grants(caller).await?;
        let current = self.roles.grants(id).await?;
        let is_super_role = role.code == SUPER_ROLE_CODE;

        let menu_ids = if is_super_role {
            candidate.menu_ids.iter().copied().collect()
        } else {
            current.menu_ids
        };
        let tool_ids = if is_super_role {
            candidate.tool_ids.iter().copied().collect()
        } else {
            current.tool_ids
        };

        let dept_tree = self.dept_tree(caller).await?;

        Ok(RoleGrantsView {
            editable: role_editable(caller, &role),
            role,
            menus: build_menu_tree(candidate.display_menus),
            menu_ids,
            tool_ids,
            dept_tree,
            dept_ids: current.dept_ids,
        })
    }

    /// 一次提交菜单与工具授权；超出授予者范围时整体拒绝。
    pub async fn replace_grants(
        &self,
        caller: &CallerContext,
        id: i64,
        menu_ids: &[i64],
        tool_ids: &[i64],
    ) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, "role.grant").await?;
        let role = self
            .roles
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))?;
        if role.code == SUPER_ROLE_CODE {
            return Err(AppError::forbidden(
                "role.super_implicit_all",
                "超级管理员角色隐式拥有全部授权，无需配置",
            ));
        }
        self.ensure_visible(caller, &role).await?;
        self.ensure_editable(caller, &role)?;

        let (clean_menus, clean_tools) = self.validate_grants(caller, menu_ids, tool_ids).await?;

        self.roles
            .replace_grants(id, &clean_menus, &clean_tools)
            .await?;
        Ok(())
    }

    /// 配置数据范围与自定义部门；自定义部门必须在授予者子树内。
    pub async fn save_data_scope(
        &self,
        caller: &CallerContext,
        id: i64,
        data_scope: &str,
        dept_ids: &[i64],
    ) -> Result<Role, AppError> {
        ensure_tool(caller, self.tools, "role.data_scope").await?;
        let role = self
            .roles
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))?;
        if role.code == SUPER_ROLE_CODE {
            return Err(AppError::forbidden(
                "role.super_implicit_all",
                "超级管理员角色隐式拥有全部数据",
            ));
        }
        self.ensure_visible(caller, &role).await?;
        self.ensure_editable(caller, &role)?;

        let data_scope = data_scope.trim();
        let clean_depts = self.validate_scope(caller, data_scope, dept_ids).await?;

        self.roles
            .save_data_scope(id, data_scope, &clean_depts)
            .await?
            .ok_or_else(|| AppError::not_found("role.not_found", "角色不存在"))
    }

    /// 校验角色在调用者可见范围内（super 视为全部可见）。
    async fn ensure_visible(&self, caller: &CallerContext, role: &Role) -> Result<(), AppError> {
        if caller.is_super {
            return Ok(());
        }
        if role.code == SUPER_ROLE_CODE
            || !role_visible(self.roles, self.depts, caller, role).await?
        {
            return Err(AppError::forbidden("role.forbidden", "无权操作该角色"));
        }
        Ok(())
    }

    /// 校验调用者可编辑该角色（归属部门或超管）；共享角色对非归属部门只读。
    fn ensure_editable(&self, caller: &CallerContext, role: &Role) -> Result<(), AppError> {
        if role_editable(caller, role) {
            return Ok(());
        }
        Err(AppError::forbidden(
            "role.not_owner",
            "仅角色归属部门或超级管理员可编辑该角色",
        ))
    }

    /// 授予者自身的候选授权集合。
    async fn candidate_grants(&self, caller: &CallerContext) -> Result<CandidateGrants, AppError> {
        let all_menus = self.menus.list_menus().await?;
        let registered_tools = self.tools.list_registered().await?;

        if caller.is_super {
            let menu_ids = all_menus
                .iter()
                .filter(|menu| menu.kind != "button")
                .map(|menu| menu.id)
                .collect();
            let visible_tools: Vec<Tool> = registered_tools
                .into_iter()
                .filter(|tool| !tool.super_only)
                .collect();
            let tool_ids = visible_tools.iter().map(|tool| tool.id).collect();
            return Ok(CandidateGrants {
                menu_ids,
                tool_ids,
                display_menus: all_menus,
            });
        }

        let caller_menus: HashSet<i64> = self
            .roles
            .menu_ids_of_user(caller.user_id)
            .await?
            .into_iter()
            .collect();
        let caller_tools: HashSet<i64> = self
            .roles
            .tool_ids_of_user(caller.user_id)
            .await?
            .into_iter()
            .collect();

        let visible_tools: Vec<Tool> = registered_tools
            .into_iter()
            .filter(|tool| caller_tools.contains(&tool.id) && !tool.super_only)
            .collect();
        let tool_ids: HashSet<i64> = visible_tools.iter().map(|tool| tool.id).collect();

        let mut menu_ids = HashSet::new();
        let mut keep = HashSet::new();
        for menu in &all_menus {
            match menu.kind.as_str() {
                "button" => {
                    if menu
                        .tool_id
                        .is_some_and(|tool_id| tool_ids.contains(&tool_id))
                    {
                        keep.insert(menu.id);
                    }
                }
                _ => {
                    if caller_menus.contains(&menu.id) {
                        keep.insert(menu.id);
                        menu_ids.insert(menu.id);
                    }
                }
            }
        }

        // 展示树补齐祖先节点，避免候选菜单失去父级
        let display_ids = include_ancestors(&all_menus, &keep);
        let display_menus = all_menus
            .iter()
            .filter(|menu| display_ids.contains(&menu.id))
            .cloned()
            .collect();

        Ok(CandidateGrants {
            menu_ids,
            tool_ids,
            display_menus,
        })
    }

    /// 候选部门树：super 全量，其余为调用者部门子树。
    async fn dept_tree(&self, caller: &CallerContext) -> Result<Vec<DeptNode>, AppError> {
        if caller.is_super {
            return Ok(build_dept_tree(self.depts.list_all().await?));
        }
        match caller.dept_id {
            Some(root) => Ok(build_dept_tree(self.depts.list_subtree(root).await?)),
            None => Ok(Vec::new()),
        }
    }

    /// 校验并归一化菜单 / 工具授权；超出授予者范围时整体拒绝。
    async fn validate_grants(
        &self,
        caller: &CallerContext,
        menu_ids: &[i64],
        tool_ids: &[i64],
    ) -> Result<(Vec<i64>, Vec<i64>), AppError> {
        let candidate = self.candidate_grants(caller).await?;
        let all_menus: HashMap<i64, Menu> = self
            .menus
            .list_menus()
            .await?
            .into_iter()
            .map(|menu| (menu.id, menu))
            .collect();

        let mut clean_menus = Vec::new();
        for menu_id in menu_ids {
            let menu = all_menus
                .get(menu_id)
                .ok_or_else(|| AppError::bad_request("menu.not_found", "菜单节点不存在"))?;
            if menu.kind == "button" {
                return Err(AppError::bad_request(
                    "role.button_grant_invalid",
                    "按钮授权请通过工具提交，菜单只提交目录 / 菜单",
                ));
            }
            if !candidate.menu_ids.contains(menu_id) {
                return Err(AppError::forbidden(
                    "role.grant_menu_exceed",
                    "不能授予超出自身范围的菜单",
                ));
            }
            clean_menus.push(*menu_id);
        }

        let mut clean_tools = Vec::new();
        for tool_id in tool_ids {
            if !candidate.tool_ids.contains(tool_id) {
                return Err(AppError::forbidden(
                    "role.grant_tool_exceed",
                    "不能授予超出自身范围的工具",
                ));
            }
            clean_tools.push(*tool_id);
        }

        clean_menus.sort_unstable();
        clean_menus.dedup();
        clean_tools.sort_unstable();
        clean_tools.dedup();
        Ok((clean_menus, clean_tools))
    }

    /// 校验并归一化数据范围；自定义部门必须在授予者子树内。
    async fn validate_scope(
        &self,
        caller: &CallerContext,
        data_scope: &str,
        dept_ids: &[i64],
    ) -> Result<Vec<i64>, AppError> {
        let data_scope = data_scope.trim();
        if !DATA_SCOPES.contains(&data_scope) {
            return Err(AppError::bad_request(
                "role.scope_invalid",
                "数据范围只能为 all / dept / dept_and_children / self / custom",
            ));
        }

        let mut clean_depts = if data_scope == "custom" {
            if dept_ids.is_empty() {
                return Err(AppError::bad_request(
                    "role.custom_dept_required",
                    "自定义数据范围必须选择部门",
                ));
            }
            let mut ids = dept_ids.to_vec();
            ids.sort_unstable();
            ids.dedup();
            ids
        } else {
            Vec::new()
        };

        if !caller.is_super {
            if rank_data_scope(data_scope) > caller.scope_rank {
                return Err(AppError::forbidden(
                    "role.scope_exceed",
                    "不能配置超过自身的数据范围",
                ));
            }
            for dept_id in &clean_depts {
                if !in_dept_subtree(caller, *dept_id) {
                    return Err(AppError::forbidden(
                        "role.dept_scope_exceed",
                        "自定义部门超出本人管理范围",
                    ));
                }
            }
        }

        // 部门必须真实存在，避免写入悬空授权
        let existing = self.depts.list_by_ids(&clean_depts).await?;
        if existing.len() != clean_depts.len() {
            return Err(AppError::bad_request("role.dept_invalid", "存在无效的部门"));
        }
        clean_depts = existing.iter().map(|dept| dept.id).collect();
        clean_depts.sort_unstable();
        Ok(clean_depts)
    }
}

/// 调用者可见角色：授权集合不超过自身、数据范围不宽于自身，且角色声明的可见范围覆盖调用者部门。
pub async fn visible_roles(
    roles: &dyn RoleRepository,
    depts: &dyn DeptRepository,
    caller: &CallerContext,
) -> Result<Vec<RoleView>, AppError> {
    let all = roles.list_all().await?;
    // 一次取全量授权与调用者授权集合，避免逐角色重复查询（角色数量多时是 N+1）。
    let grants_by_role = roles.all_grants().await?;
    let caller_sets = if caller.is_super {
        None
    } else {
        Some(caller_grant_sets(roles, caller).await?)
    };
    // 预计算调用者祖先集合（含自身），供「部门以下可见」判定逐角色 O(1) 使用。
    let caller_ancestors = if caller.is_super {
        HashSet::new()
    } else {
        caller_ancestor_set(depts, caller).await?
    };
    let mut views = Vec::new();

    for role in all {
        let grants = grants_by_role.get(&role.id).cloned().unwrap_or_default();
        if caller.is_super {
            let editable = role.code != SUPER_ROLE_CODE;
            views.push(RoleView {
                role,
                menu_count: grants.menu_ids.len(),
                tool_count: grants.tool_ids.len(),
                editable,
            });
            continue;
        }
        if role.code == SUPER_ROLE_CODE {
            continue;
        }
        let Some(caller_sets) = caller_sets.as_ref() else {
            continue;
        };
        if !role_visible_with_grants(caller, &role, &grants, caller_sets, &caller_ancestors) {
            continue;
        }
        let editable = role_editable(caller, &role);
        views.push(RoleView {
            role,
            menu_count: grants.menu_ids.len(),
            tool_count: grants.tool_ids.len(),
            editable,
        });
    }

    Ok(views)
}

/// 用户管理可分配的角色 id：super 全量，其余为不越权、可见范围内且启用的角色。
pub async fn assignable_role_ids(
    roles: &dyn RoleRepository,
    depts: &dyn DeptRepository,
    caller: &CallerContext,
) -> Result<HashSet<i64>, AppError> {
    let views = visible_roles(roles, depts, caller).await?;
    Ok(views
        .into_iter()
        .filter(|view| view.role.status == 1)
        .map(|view| view.role.id)
        .collect())
}

/// 调用者的有效授权集合：列表与单角色判定共用，避免重复查询。
struct CallerGrantSets {
    menus: HashSet<i64>,
    tools: HashSet<i64>,
    depts: HashSet<i64>,
}

async fn caller_grant_sets(
    roles: &dyn RoleRepository,
    caller: &CallerContext,
) -> Result<CallerGrantSets, AppError> {
    let menus = roles
        .menu_ids_of_user(caller.user_id)
        .await?
        .into_iter()
        .collect();
    let tools = roles
        .tool_ids_of_user(caller.user_id)
        .await?
        .into_iter()
        .collect();
    let depts = caller
        .dept_subtree
        .clone()
        .unwrap_or_default()
        .into_iter()
        .collect();
    Ok(CallerGrantSets {
        menus,
        tools,
        depts,
    })
}

async fn role_visible(
    roles: &dyn RoleRepository,
    depts: &dyn DeptRepository,
    caller: &CallerContext,
    role: &Role,
) -> Result<bool, AppError> {
    if caller.is_super {
        return Ok(true);
    }
    let grants = roles.grants(role.id).await?;
    let caller_sets = caller_grant_sets(roles, caller).await?;
    let caller_ancestors = caller_ancestor_set(depts, caller).await?;
    Ok(role_visible_with_grants(
        caller,
        role,
        &grants,
        &caller_sets,
        &caller_ancestors,
    ))
}

fn role_visible_with_grants(
    caller: &CallerContext,
    role: &Role,
    grants: &crate::domain::RoleGrants,
    caller_sets: &CallerGrantSets,
    caller_ancestors: &HashSet<i64>,
) -> bool {
    if caller.is_super {
        return true;
    }
    if rank_data_scope(&role.data_scope) > caller.scope_rank {
        return false;
    }

    let menu_ok = grants
        .menu_ids
        .iter()
        .all(|id| caller_sets.menus.contains(id));
    let tool_ok = grants
        .tool_ids
        .iter()
        .all(|id| caller_sets.tools.contains(id));
    let dept_ok = grants
        .dept_ids
        .iter()
        .all(|id| caller_sets.depts.contains(id));
    // 不越权过滤通过后，叠加角色声明的可见范围（AND 关系）：
    // 可见范围放宽不会突破权限底线，收窄则让本来可见的角色对调用者隐藏。
    menu_ok && tool_ok && dept_ok && visibility_visible(role, caller.dept_id, caller_ancestors)
}

/// 调用者是否可编辑该角色：超管可编辑除 super 外的全部角色；
/// 非超管仅能编辑本部门创建（归属部门匹配）的角色，共享角色只读。
fn role_editable(caller: &CallerContext, role: &Role) -> bool {
    if caller.is_super {
        return role.code != SUPER_ROLE_CODE;
    }
    caller.dept_id.is_some() && caller.dept_id == role.owner_dept_id
}

/// 角色声明的可见范围是否覆盖调用者部门。
/// - all：任意部门可见；
/// - dept：仅归属部门自身可见；
/// - dept_and_children：归属部门及其子树可见（即 owner 是 caller 的祖先或自身）。
///
/// 调用者无部门（dept_id=None）或角色无归属（owner=None 且非 all）时不可见。
fn visibility_visible(
    role: &Role,
    caller_dept_id: Option<i64>,
    caller_ancestors: &HashSet<i64>,
) -> bool {
    match role.visibility_scope.as_str() {
        "all" => true,
        "dept" => caller_dept_id.is_some() && caller_dept_id == role.owner_dept_id,
        "dept_and_children" => role
            .owner_dept_id
            .is_some_and(|owner| caller_ancestors.contains(&owner)),
        _ => false,
    }
}

/// 加载全量部门，构建调用者部门的祖先集合（含自身）。
/// 用于判定「部门以下可见」角色：owner 出现在该集合中即表示调用者在 owner 子树内。
/// 调用者无部门时返回空集（仅 all 角色可见）。
async fn caller_ancestor_set(
    depts: &dyn DeptRepository,
    caller: &CallerContext,
) -> Result<HashSet<i64>, AppError> {
    let Some(root) = caller.dept_id else {
        return Ok(HashSet::new());
    };
    let all = depts.list_all().await?;
    let parent_of: HashMap<i64, Option<i64>> = all.iter().map(|d| (d.id, d.pid)).collect();
    let mut ancestors = HashSet::new();
    let mut current = Some(root);
    while let Some(id) = current {
        if !ancestors.insert(id) {
            break; // 数据异常出现环时终止，避免死循环
        }
        current = parent_of.get(&id).copied().flatten();
    }
    Ok(ancestors)
}

/// 补齐全量菜单中给定节点的祖先，保证展示树的父级完整。
fn include_ancestors(all: &[Menu], keep: &HashSet<i64>) -> HashSet<i64> {
    let parent_of: HashMap<i64, Option<i64>> = all.iter().map(|menu| (menu.id, menu.pid)).collect();
    let mut result = HashSet::new();
    for id in keep {
        let mut current = Some(*id);
        while let Some(menu_id) = current {
            if !result.insert(menu_id) {
                break;
            }
            current = parent_of.get(&menu_id).copied().flatten();
        }
    }
    result
}

/// 平铺菜单转授权树；父节点缺失的节点作为根。
pub fn build_menu_tree(menus: Vec<Menu>) -> Vec<MenuGrantNode> {
    let ids: HashSet<i64> = menus.iter().map(|menu| menu.id).collect();
    let mut grouped: HashMap<Option<i64>, Vec<Menu>> = HashMap::new();
    for menu in menus {
        let parent = menu.pid.filter(|pid| ids.contains(pid));
        grouped.entry(parent).or_default().push(menu);
    }

    fn take(
        parent: Option<i64>,
        grouped: &mut HashMap<Option<i64>, Vec<Menu>>,
    ) -> Vec<MenuGrantNode> {
        let mut nodes: Vec<MenuGrantNode> = grouped
            .remove(&parent)
            .unwrap_or_default()
            .into_iter()
            .map(|menu| MenuGrantNode {
                id: menu.id,
                pid: menu.pid,
                kind: menu.kind,
                name: menu.name,
                title: menu.title,
                tool_id: menu.tool_id,
                children: Vec::new(),
            })
            .collect();
        for node in &mut nodes {
            node.children = take(Some(node.id), grouped);
        }
        nodes
    }

    take(None, &mut grouped)
}

/// 角色字段校验（新增）。
pub fn validate_role(draft: &RoleDraft) -> Result<(), AppError> {
    validate_code(&draft.code)?;
    validate_name(&draft.name)?;
    if !DATA_SCOPES.contains(&draft.data_scope.trim()) {
        return Err(AppError::bad_request(
            "role.scope_invalid",
            "数据范围只能为 all / dept / dept_and_children / self / custom",
        ));
    }
    validate_visibility_scope(&draft.visibility_scope)?;
    validate_status(draft.status)?;
    validate_remark(draft.remark.as_deref())
}

/// 角色字段校验（编辑）。
pub fn validate_role_edit(draft: &RoleEditDraft) -> Result<(), AppError> {
    validate_code(&draft.code)?;
    validate_name(&draft.name)?;
    validate_visibility_scope(&draft.visibility_scope)?;
    validate_status(draft.status)?;
    validate_remark(draft.remark.as_deref())
}

fn validate_visibility_scope(scope: &str) -> Result<(), AppError> {
    if !VISIBILITY_SCOPES.contains(&scope.trim()) {
        return Err(AppError::bad_request(
            "role.visibility_invalid",
            "可见范围只能为 all / dept / dept_and_children",
        ));
    }
    Ok(())
}

fn validate_code(code: &str) -> Result<(), AppError> {
    let code = code.trim();
    if code.is_empty() || code.chars().count() > CODE_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("角色编码长度须为 1-{CODE_MAX} 位"),
        ));
    }
    let mut chars = code.chars();
    let first = chars.next().unwrap_or('_');
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(AppError::bad_request(
            "role.code_invalid",
            "角色编码只能由小写字母、数字与下划线组成",
        ));
    }
    if !chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_') {
        return Err(AppError::bad_request(
            "role.code_invalid",
            "角色编码只能由小写字母、数字与下划线组成",
        ));
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), AppError> {
    if name.trim().is_empty() {
        return Err(AppError::bad_request(
            "role.name_required",
            "角色名称不能为空",
        ));
    }
    if name.trim().chars().count() > NAME_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("角色名称长度不能超过 {NAME_MAX} 个字符"),
        ));
    }
    Ok(())
}

fn validate_status(status: i16) -> Result<(), AppError> {
    if status != 0 && status != 1 {
        return Err(AppError::bad_request(
            "user.status_invalid",
            "状态只能为 0 或 1",
        ));
    }
    Ok(())
}

fn validate_remark(remark: Option<&str>) -> Result<(), AppError> {
    if remark
        .map(str::trim)
        .is_some_and(|text| text.chars().count() > REMARK_MAX)
    {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("备注长度不能超过 {REMARK_MAX} 个字符"),
        ));
    }
    Ok(())
}

fn normalize_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(code: &str, name: &str, data_scope: &str) -> RoleDraft {
        RoleDraft {
            code: code.into(),
            name: name.into(),
            data_scope: data_scope.into(),
            visibility_scope: "all".into(),
            status: 1,
            remark: None,
        }
    }

    fn menu(id: i64, pid: Option<i64>, kind: &str) -> Menu {
        Menu {
            id,
            pid,
            kind: kind.into(),
            name: format!("m{id}"),
            title: format!("M{id}"),
            path: None,
            component_path: None,
            icon: None,
            sort: 0,
            tool_id: None,
            meta: serde_json::json!({}),
            status: 1,
        }
    }

    #[test]
    fn role_code_rules() {
        assert!(validate_role(&draft("ops_manager", "运营", "dept")).is_ok());
        assert!(validate_role(&draft("Ops", "运营", "dept")).is_err());
        assert!(validate_role(&draft("ops-manager", "运营", "dept")).is_err());
        assert!(validate_role(&draft("", "运营", "dept")).is_err());
    }

    #[test]
    fn role_data_scope_and_status_rules() {
        assert!(validate_role(&draft("ops", "运营", "dept_and_children")).is_ok());
        assert!(validate_role(&draft("ops", "运营", "everything")).is_err());
        let mut value = draft("ops", "运营", "self");
        value.status = 3;
        assert!(validate_role(&value).is_err());
    }

    #[test]
    fn builds_menu_tree_with_buttons() {
        let mut button = menu(3, Some(2), "button");
        button.tool_id = Some(9);
        let tree = build_menu_tree(vec![menu(1, None, "dir"), menu(2, Some(1), "menu"), button]);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children.len(), 1);
        assert_eq!(tree[0].children[0].children[0].tool_id, Some(9));
    }

    #[test]
    fn includes_all_ancestors_of_kept_nodes() {
        let all = vec![
            menu(1, None, "dir"),
            menu(2, Some(1), "menu"),
            menu(3, Some(2), "button"),
            menu(4, None, "dir"),
        ];
        let keep: HashSet<i64> = [3, 4].into_iter().collect();
        let result = include_ancestors(&all, &keep);
        assert_eq!(result, [1, 2, 3, 4].into_iter().collect());
    }

    #[test]
    fn role_visibility_requires_subset_of_caller_grants() {
        let caller = CallerContext {
            user_id: 1,
            dept_id: Some(10),
            is_super: false,
            scope: crate::domain::ScopeCondition::Depts {
                include_descendants: true,
                ids: vec![10],
            },
            dept_subtree: Some(vec![10, 11]),
            scope_rank: rank_data_scope("dept_and_children"),
        };
        let caller_sets = CallerGrantSets {
            menus: [1, 2].into_iter().collect(),
            tools: [5].into_iter().collect(),
            depts: [10, 11].into_iter().collect(),
        };
        let caller_ancestors: HashSet<i64> = [10].into_iter().collect();
        let role = Role {
            id: 9,
            code: "ops".into(),
            name: "运营".into(),
            data_scope: "dept".into(),
            owner_dept_id: None,
            visibility_scope: "all".into(),
            status: 1,
            remark: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };

        let allowed = crate::domain::RoleGrants {
            menu_ids: vec![1],
            tool_ids: vec![5],
            dept_ids: vec![10],
        };
        assert!(role_visible_with_grants(
            &caller,
            &role,
            &allowed,
            &caller_sets,
            &caller_ancestors
        ));

        let menu_out_of_scope = crate::domain::RoleGrants {
            menu_ids: vec![1, 3],
            ..allowed.clone()
        };
        assert!(!role_visible_with_grants(
            &caller,
            &role,
            &menu_out_of_scope,
            &caller_sets,
            &caller_ancestors
        ));

        let wider_role = Role {
            data_scope: "all".into(),
            ..role
        };
        assert!(!role_visible_with_grants(
            &caller,
            &wider_role,
            &allowed,
            &caller_sets,
            &caller_ancestors
        ));
    }

    fn role_with(owner_dept_id: Option<i64>, visibility_scope: &str) -> Role {
        Role {
            id: 9,
            code: "ops".into(),
            name: "运营".into(),
            data_scope: "dept".into(),
            owner_dept_id,
            visibility_scope: visibility_scope.into(),
            status: 1,
            remark: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }
    }

    fn caller_with(dept_id: Option<i64>) -> CallerContext {
        CallerContext {
            user_id: 1,
            dept_id,
            is_super: false,
            scope: crate::domain::ScopeCondition::All,
            dept_subtree: None,
            scope_rank: rank_data_scope("all"),
        }
    }

    #[test]
    fn visibility_all_is_visible_to_any_dept() {
        let ancestors: HashSet<i64> = [10, 11].into_iter().collect();
        // all 角色忽略 owner，任意部门（含无部门）可见
        assert!(visibility_visible(
            &role_with(None, "all"),
            Some(99),
            &ancestors
        ));
        assert!(visibility_visible(
            &role_with(Some(10), "all"),
            Some(99),
            &ancestors
        ));
        assert!(visibility_visible(
            &role_with(None, "all"),
            None,
            &HashSet::new()
        ));
    }

    #[test]
    fn visibility_dept_only_matches_owner() {
        let ancestors: HashSet<i64> = [10, 11].into_iter().collect();
        let role = role_with(Some(10), "dept");
        assert!(visibility_visible(&role, Some(10), &ancestors));
        // 子部门不可见本部门角色
        assert!(!visibility_visible(&role, Some(11), &ancestors));
        // 无 owner 的 dept 角色不可见（安全兜底）
        assert!(!visibility_visible(
            &role_with(None, "dept"),
            Some(10),
            &ancestors
        ));
        // 无部门调用者不可见
        assert!(!visibility_visible(&role, None, &HashSet::new()));
    }

    #[test]
    fn visibility_dept_and_children_covers_subtree() {
        // 部门树：1 -> 10 -> 11；调用者在 11，祖先集合含自身与全部祖先 {1, 10, 11}
        let ancestors: HashSet<i64> = [1, 10, 11].into_iter().collect();
        // owner 是祖先或自身 → 可见
        assert!(visibility_visible(
            &role_with(Some(1), "dept_and_children"),
            Some(11),
            &ancestors
        ));
        assert!(visibility_visible(
            &role_with(Some(10), "dept_and_children"),
            Some(11),
            &ancestors
        ));
        assert!(visibility_visible(
            &role_with(Some(11), "dept_and_children"),
            Some(11),
            &ancestors
        ));
        // owner 是平级 / 不在祖先链 → 不可见
        assert!(!visibility_visible(
            &role_with(Some(12), "dept_and_children"),
            Some(11),
            &ancestors
        ));
        // 上级调用者不能看到下级创建的部门以下角色
        let caller_at_10: HashSet<i64> = [1, 10].into_iter().collect();
        assert!(!visibility_visible(
            &role_with(Some(11), "dept_and_children"),
            Some(10),
            &caller_at_10
        ));
        // 无 owner 不可见
        assert!(!visibility_visible(
            &role_with(None, "dept_and_children"),
            Some(11),
            &ancestors
        ));
    }

    #[test]
    fn visibility_unknown_scope_is_invisible() {
        let ancestors: HashSet<i64> = [10].into_iter().collect();
        assert!(!visibility_visible(
            &role_with(Some(10), "bogus"),
            Some(10),
            &ancestors
        ));
    }

    #[test]
    fn role_editable_rules() {
        let owned = role_with(Some(10), "dept_and_children");
        let other_dept = role_with(Some(20), "dept_and_children");
        // 非 super：仅归属部门匹配可编辑，共享角色只读
        assert!(role_editable(&caller_with(Some(10)), &owned));
        assert!(!role_editable(&caller_with(Some(10)), &other_dept));
        assert!(!role_editable(&caller_with(None), &owned));
        // super：可编辑除 super 外的全部角色
        let super_caller = CallerContext {
            is_super: true,
            ..caller_with(None)
        };
        assert!(role_editable(&super_caller, &owned));
        let super_role = Role {
            code: SUPER_ROLE_CODE.into(),
            ..owned
        };
        assert!(!role_editable(&super_caller, &super_role));
    }

    #[test]
    fn validate_visibility_scope_accepts_known_rejects_unknown() {
        for scope in VISIBILITY_SCOPES {
            assert!(
                validate_visibility_scope(scope).is_ok(),
                "{scope} should be valid"
            );
        }
        // 允许两端空白（trim 后判定）
        assert!(validate_visibility_scope(" all ").is_ok());
        assert!(validate_visibility_scope("everything").is_err());
        assert!(validate_visibility_scope("").is_err());
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, test_db};

    #[tokio::test]
    async fn super_only_tool_is_rejected_from_role_grants() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = RoleService::new(&store, &store, &store, &store);

        let dept_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_dept (id, pid, name, sort, status, ancestors)
             VALUES ($1, NULL, $2, 0, 1, '0')",
        )
        .bind(dept_id)
        .bind(format!("测试部门{dept_id}"))
        .execute(&pool)
        .await
        .unwrap();

        let role_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_role (id, code, name, data_scope, status)
             VALUES ($1, $2, '测试角色', 'self', 1)",
        )
        .bind(role_id)
        .bind(format!("pg_role_{role_id}"))
        .execute(&pool)
        .await
        .unwrap();

        let super_tool_id = ids.next_id().unwrap();
        let normal_tool_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_tool
                (id, name, description, input_schema, source, version, status, super_only)
             VALUES
                ($1, $3, '超管专用工具', '{}'::jsonb, 'manual', '0.1.0', 'registered', TRUE),
                ($2, $4, '普通工具', '{}'::jsonb, 'manual', '0.1.0', 'registered', FALSE)",
        )
        .bind(super_tool_id)
        .bind(normal_tool_id)
        .bind(format!("pg_super_{super_tool_id}"))
        .bind(format!("pg_normal_{normal_tool_id}"))
        .execute(&pool)
        .await
        .unwrap();

        let caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: Some(dept_id),
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };

        let denied = service
            .replace_grants(&caller, role_id, &[], &[super_tool_id])
            .await;
        assert!(
            matches!(denied, Err(AppError::Forbidden(_))),
            "super_only 工具不得进入角色授权集"
        );

        service
            .replace_grants(&caller, role_id, &[], &[normal_tool_id])
            .await
            .unwrap();
        let (granted,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sys_role_tool WHERE role_id = $1 AND tool_id = $2",
        )
        .bind(role_id)
        .bind(normal_tool_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(granted, 1);

        // 停用角色不再授予工具
        sqlx::query("UPDATE sys_role SET status = 0 WHERE id = $1")
            .bind(role_id)
            .execute(&pool)
            .await
            .unwrap();
        let granted_tools = store.tool_ids_of_user(caller.user_id).await.unwrap();
        assert!(
            !granted_tools.contains(&normal_tool_id),
            "停用角色不得继续授权"
        );
    }
}
