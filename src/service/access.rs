use crate::domain::scope::{CallerScope, SUPER_ROLE_CODE, generate_scope};
use crate::domain::{
    DeptRepository, RoleRepository, ScopeCondition, ToolRepository, UserRepository,
};
use crate::error::AppError;

/// 一次调用中的调用者上下文：身份、有效数据范围与部门子树。
#[derive(Debug, Clone)]
pub struct CallerContext {
    /// 调用者的用户 id
    pub user_id: i64,
    /// 调用者所属部门 id
    pub dept_id: Option<i64>,
    /// 是否为超级管理员
    pub is_super: bool,
    /// 由全部有效角色合并出的范围条件
    pub scope: ScopeCondition,
    /// 部门管理范围：None 表示全部（super），Some 为调用者部门子树（含自身）
    pub dept_subtree: Option<Vec<i64>>,
    /// 范围条件宽度等级，用于不越权比较
    pub scope_rank: u8,
}

/// 解析调用者身份与范围条件。
pub struct AccessService<'a> {
    users: &'a dyn UserRepository,
    roles: &'a dyn RoleRepository,
    depts: &'a dyn DeptRepository,
}

impl<'a> AccessService<'a> {
    /// 绑定用户、角色与部门仓储。
    pub fn new(
        users: &'a dyn UserRepository,
        roles: &'a dyn RoleRepository,
        depts: &'a dyn DeptRepository,
    ) -> Self {
        Self {
            users,
            roles,
            depts,
        }
    }

    /// 按调用者 id 生成上下文；用户不存在或已删除时返回 401。
    pub async fn resolve(&self, user_id: i64) -> Result<CallerContext, AppError> {
        let user = self
            .users
            .find_by_id(user_id)
            .await?
            .ok_or_else(|| AppError::unauthorized("user.not_found", "用户不存在"))?;

        let roles = self.roles.roles_of_user(user_id).await?;
        let is_super = roles.iter().any(|role| role.code == SUPER_ROLE_CODE);

        let scope_grants = self.roles.scope_grants_of_user(user_id).await?;
        let scope = generate_scope(&CallerScope {
            user_id,
            dept_id: Some(user.dept_id),
            roles: scope_grants,
        });

        let dept_subtree = if is_super {
            None
        } else {
            Some(self.depts.subtree_ids(user.dept_id).await?)
        };

        Ok(CallerContext {
            user_id,
            dept_id: Some(user.dept_id),
            is_super,
            scope_rank: rank_scope_condition(&scope),
            scope,
            dept_subtree,
        })
    }
}

/// 动作级授权：默认拒绝，super 隐式拥有全部工具。
pub async fn ensure_tool(
    caller: &CallerContext,
    tools: &dyn ToolRepository,
    tool_name: &str,
) -> Result<(), AppError> {
    if caller.is_super {
        return Ok(());
    }
    let allowed = tools
        .list_for_user(caller.user_id)
        .await?
        .iter()
        .any(|tool| tool.name == tool_name && !tool.super_only);
    if !allowed {
        return Err(AppError::forbidden("common.forbidden", "无权执行该操作"));
    }
    Ok(())
}

/// 部门是否在调用者管理范围内。
pub fn in_dept_subtree(caller: &CallerContext, dept_id: i64) -> bool {
    match &caller.dept_subtree {
        None => true,
        Some(ids) => ids.contains(&dept_id),
    }
}

/// 数据范围宽度等级：用于阻止向角色授予比自身更宽的范围。
pub fn rank_data_scope(data_scope: &str) -> u8 {
    match data_scope {
        "all" => 4,
        "dept_and_children" => 3,
        "dept" | "custom" => 2,
        "self" => 1,
        _ => 0,
    }
}

/// 范围条件宽度等级：多角色取并集后取最宽。
pub fn rank_scope_condition(scope: &ScopeCondition) -> u8 {
    match scope {
        ScopeCondition::All => 4,
        ScopeCondition::Depts {
            include_descendants: true,
            ..
        } => 3,
        ScopeCondition::Depts {
            include_descendants: false,
            ..
        } => 2,
        ScopeCondition::SelfOnly { .. } => 1,
        ScopeCondition::Union(parts) => parts.iter().map(rank_scope_condition).max().unwrap_or(0),
        ScopeCondition::Empty => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_scope_rank_orders_by_width() {
        assert!(rank_data_scope("all") > rank_data_scope("dept_and_children"));
        assert!(rank_data_scope("dept_and_children") > rank_data_scope("dept"));
        assert_eq!(rank_data_scope("dept"), rank_data_scope("custom"));
        assert!(rank_data_scope("custom") > rank_data_scope("self"));
        assert_eq!(rank_data_scope("unknown"), 0);
    }

    #[test]
    fn condition_rank_matches_data_scope() {
        assert_eq!(rank_scope_condition(&ScopeCondition::All), 4);
        assert_eq!(
            rank_scope_condition(&ScopeCondition::Depts {
                include_descendants: true,
                ids: vec![1],
            }),
            3
        );
        assert_eq!(
            rank_scope_condition(&ScopeCondition::Depts {
                include_descendants: false,
                ids: vec![1],
            }),
            2
        );
        assert_eq!(
            rank_scope_condition(&ScopeCondition::SelfOnly { user_id: 1 }),
            1
        );
        assert_eq!(rank_scope_condition(&ScopeCondition::Empty), 0);
    }

    #[test]
    fn union_takes_the_widest_part() {
        let scope = ScopeCondition::Union(vec![
            ScopeCondition::SelfOnly { user_id: 1 },
            ScopeCondition::Depts {
                include_descendants: true,
                ids: vec![2],
            },
        ]);
        assert_eq!(rank_scope_condition(&scope), 3);
    }
}
