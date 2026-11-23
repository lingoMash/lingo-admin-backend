#![allow(dead_code)]
// TODO(03): 调用者身份与范围解析接入后移除 dead_code 豁免。

/// 一次调用的数据范围条件。生成后不可变，读与写共用同一份。
///
/// 对应规范 02「范围条件单一可信源」：只由生成器产出，仓储只负责落成查询条件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeCondition {
    /// 不附加任何行级条件
    All,
    /// 指定部门集合；include_descendants 为 true 时包含子树
    Depts {
        /// 是否包含部门子树
        include_descendants: bool,
        /// 部门 id 集合
        ids: Vec<i64>,
    },
    /// 仅本人：按资源的「本人归属」字段比较
    SelfOnly {
        /// 调用者用户 id
        user_id: i64,
    },
    /// 多角色并集
    Union(Vec<ScopeCondition>),
    /// 空集：任何行都不可见、不可写
    Empty,
}

/// 生成范围条件所需的单个角色授权信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleScopeGrant {
    /// 角色编码，用于识别 super
    pub code: String,
    /// 数据范围：all / dept / dept_and_children / self / custom
    pub data_scope: String,
    /// custom 范围下的自定义部门，不含子树
    pub dept_ids: Vec<i64>,
}

/// 调用者身份：部门与有效角色。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerScope {
    /// 调用者用户 id
    pub user_id: i64,
    /// 调用者所属部门；无部门时部门范围退化为空集
    pub dept_id: Option<i64>,
    /// 调用者的有效角色
    pub roles: Vec<RoleScopeGrant>,
}

/// 超级管理员角色编码，命中时范围条件直接为全部。
pub const SUPER_ROLE_CODE: &str = "super";

/// 由调用者的有效角色生成范围条件。
///
/// 规则：super 直接全部；任一角色为 all 直接全部；否则逐角色展开后取并集；
/// 无有效角色、无部门、未知范围值均退化为空集（失败关闭）。
pub fn generate_scope(caller: &CallerScope) -> ScopeCondition {
    if caller.roles.iter().any(|r| r.code == SUPER_ROLE_CODE) {
        return ScopeCondition::All;
    }

    let mut parts = Vec::new();
    for role in &caller.roles {
        let part = match role.data_scope.as_str() {
            "all" => return ScopeCondition::All,
            "dept" => caller
                .dept_id
                .map(|dept_id| ScopeCondition::Depts {
                    include_descendants: false,
                    ids: vec![dept_id],
                })
                .unwrap_or(ScopeCondition::Empty),
            "dept_and_children" => caller
                .dept_id
                .map(|dept_id| ScopeCondition::Depts {
                    include_descendants: true,
                    ids: vec![dept_id],
                })
                .unwrap_or(ScopeCondition::Empty),
            "self" => ScopeCondition::SelfOnly {
                user_id: caller.user_id,
            },
            "custom" => {
                let ids = normalize_ids(&role.dept_ids);
                if ids.is_empty() {
                    ScopeCondition::Empty
                } else {
                    ScopeCondition::Depts {
                        include_descendants: false,
                        ids,
                    }
                }
            }
            _ => ScopeCondition::Empty,
        };

        if part != ScopeCondition::Empty {
            parts.push(part);
        }
    }

    match parts.len() {
        0 => ScopeCondition::Empty,
        1 => parts.pop().unwrap_or(ScopeCondition::Empty),
        _ => ScopeCondition::Union(parts),
    }
}

fn normalize_ids(ids: &[i64]) -> Vec<i64> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(code: &str, scope: &str, depts: &[i64]) -> RoleScopeGrant {
        RoleScopeGrant {
            code: code.to_string(),
            data_scope: scope.to_string(),
            dept_ids: depts.to_vec(),
        }
    }

    fn caller(dept_id: Option<i64>, roles: Vec<RoleScopeGrant>) -> CallerScope {
        CallerScope {
            user_id: 42,
            dept_id,
            roles,
        }
    }

    #[test]
    fn super_wins_even_with_other_roles() {
        let scope = generate_scope(&caller(
            Some(10),
            vec![role("user", "self", &[]), role("super", "self", &[])],
        ));
        assert_eq!(scope, ScopeCondition::All);
    }

    #[test]
    fn all_role_wins() {
        let scope = generate_scope(&caller(
            Some(10),
            vec![role("admin", "dept", &[]), role("boss", "all", &[])],
        ));
        assert_eq!(scope, ScopeCondition::All);
    }

    #[test]
    fn dept_scope_uses_callers_dept() {
        let scope = generate_scope(&caller(Some(10), vec![role("manager", "dept", &[])]));
        assert_eq!(
            scope,
            ScopeCondition::Depts {
                include_descendants: false,
                ids: vec![10],
            }
        );
    }

    #[test]
    fn dept_and_children_scope_includes_descendants() {
        let scope = generate_scope(&caller(
            Some(10),
            vec![role("manager", "dept_and_children", &[])],
        ));
        assert_eq!(
            scope,
            ScopeCondition::Depts {
                include_descendants: true,
                ids: vec![10],
            }
        );
    }

    #[test]
    fn self_scope_uses_caller_id() {
        let scope = generate_scope(&caller(Some(10), vec![role("user", "self", &[])]));
        assert_eq!(scope, ScopeCondition::SelfOnly { user_id: 42 });
    }

    #[test]
    fn custom_scope_normalizes_ids_and_excludes_descendants() {
        let scope = generate_scope(&caller(
            Some(10),
            vec![role("collab", "custom", &[30, 20, 30])],
        ));
        assert_eq!(
            scope,
            ScopeCondition::Depts {
                include_descendants: false,
                ids: vec![20, 30],
            }
        );
    }

    #[test]
    fn multiple_roles_are_unioned() {
        let scope = generate_scope(&caller(
            Some(10),
            vec![role("manager", "dept", &[]), role("user", "self", &[])],
        ));
        assert_eq!(
            scope,
            ScopeCondition::Union(vec![
                ScopeCondition::Depts {
                    include_descendants: false,
                    ids: vec![10],
                },
                ScopeCondition::SelfOnly { user_id: 42 },
            ])
        );
    }

    #[test]
    fn no_roles_is_empty() {
        assert_eq!(
            generate_scope(&caller(Some(10), vec![])),
            ScopeCondition::Empty
        );
    }

    #[test]
    fn dept_scope_without_dept_is_empty() {
        let scope = generate_scope(&caller(None, vec![role("manager", "dept", &[])]));
        assert_eq!(scope, ScopeCondition::Empty);
    }

    #[test]
    fn dept_and_children_scope_without_dept_is_empty() {
        let scope = generate_scope(&caller(
            None,
            vec![role("manager", "dept_and_children", &[])],
        ));
        assert_eq!(scope, ScopeCondition::Empty);
    }

    #[test]
    fn self_scope_without_dept_still_works() {
        let scope = generate_scope(&caller(None, vec![role("user", "self", &[])]));
        assert_eq!(scope, ScopeCondition::SelfOnly { user_id: 42 });
    }

    #[test]
    fn empty_custom_depts_is_empty() {
        let scope = generate_scope(&caller(Some(10), vec![role("collab", "custom", &[])]));
        assert_eq!(scope, ScopeCondition::Empty);
    }

    #[test]
    fn unknown_scope_fails_closed() {
        let scope = generate_scope(&caller(Some(10), vec![role("odd", "whatever", &[])]));
        assert_eq!(scope, ScopeCondition::Empty);
    }

    #[test]
    fn empty_parts_are_dropped_from_union() {
        let scope = generate_scope(&caller(
            Some(10),
            vec![role("collab", "custom", &[]), role("user", "self", &[])],
        ));
        assert_eq!(scope, ScopeCondition::SelfOnly { user_id: 42 });
    }
}
