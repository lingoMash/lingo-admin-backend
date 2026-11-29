use sqlx::{Postgres, QueryBuilder};

use crate::domain::{DeptRepository, ScopeCondition};

use super::PgStore;

/// 展开后的范围条件：部门子树在数据访问层解析为具体 id 集合。
///
/// 业务层只持有 [`ScopeCondition`]，不得自行展开或改写。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedScope {
    /// 不附加行级条件
    All,
    /// 具体部门 id 集合
    Depts(Vec<i64>),
    /// 仅本人
    SelfOnly(i64),
    /// 多角色并集
    Union(Vec<ResolvedScope>),
    /// 空集
    Empty,
}

impl PgStore {
    /// 将范围条件展开为具体部门集合（`include_descendants` 由仓储递归展开）。
    pub async fn resolve_scope(&self, scope: &ScopeCondition) -> anyhow::Result<ResolvedScope> {
        match scope {
            ScopeCondition::All => Ok(ResolvedScope::All),
            ScopeCondition::Depts {
                include_descendants,
                ids,
            } => {
                let mut resolved = Vec::new();
                for id in ids {
                    if *include_descendants {
                        resolved.extend(self.subtree_ids(*id).await?);
                    } else {
                        resolved.push(*id);
                    }
                }
                resolved.sort_unstable();
                resolved.dedup();
                if resolved.is_empty() {
                    Ok(ResolvedScope::Empty)
                } else {
                    Ok(ResolvedScope::Depts(resolved))
                }
            }
            ScopeCondition::SelfOnly { user_id } => Ok(ResolvedScope::SelfOnly(*user_id)),
            ScopeCondition::Union(parts) => {
                let mut resolved = Vec::new();
                for part in parts {
                    match Box::pin(self.resolve_scope(part)).await? {
                        ResolvedScope::Empty => {}
                        other => resolved.push(other),
                    }
                }
                match resolved.len() {
                    0 => Ok(ResolvedScope::Empty),
                    1 => Ok(resolved.pop().unwrap_or(ResolvedScope::Empty)),
                    _ => Ok(ResolvedScope::Union(resolved)),
                }
            }
            ScopeCondition::Empty => Ok(ResolvedScope::Empty),
        }
    }
}

/// 把用户表的范围条件写入查询构建器（别名固定为 `u`）。
///
/// 归属字段：`sys_user.dept_id` 表达部门归属，`sys_user.id` 表达本人归属。
pub fn push_user_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("u.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("u.id = ").push_bind(*user_id);
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_user_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

/// 把日志表的范围条件写入查询构建器（别名固定为 `l`）。
///
/// 归属字段为写入时快照：`l.dept_id` 表达部门归属，`l.create_by` 表达本人归属。
pub fn push_log_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("l.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("l.create_by = ").push_bind(*user_id);
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_log_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

/// 把文件表的范围条件写入查询构建器（别名固定为 `f`）。
///
/// 归属字段：`sys_file.dept_id` 表达部门归属，`sys_file.create_by` 表达本人归属。
pub fn push_file_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("f.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("f.create_by = ").push_bind(*user_id);
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_file_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

/// 把财务凭证表的范围条件写入查询构建器（别名固定为 `v`）。
///
/// 归属字段：`fin_voucher.dept_id` 表达部门归属，`fin_voucher.created_by` 表达本人归属。
pub fn push_finance_voucher_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("v.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("v.created_by = ").push_bind(*user_id);
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_finance_voucher_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

/// 把财务预算表的范围条件写入查询构建器（别名固定为 `b`）。
///
/// 预算只有部门归属；本人范围退化为「本人所属部门的预算」，子查询由数据访问层完成。
pub fn push_finance_budget_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("b.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("b.dept_id = (SELECT dept_id FROM sys_user WHERE id = ")
                .push_bind(*user_id)
                .push(")");
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_finance_budget_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(scope: &ResolvedScope) -> QueryBuilder<'static, Postgres> {
        let mut qb = QueryBuilder::new("SELECT 1 FROM sys_user u WHERE ");
        push_user_scope(&mut qb, scope);
        qb
    }

    #[test]
    fn all_has_no_row_condition() {
        assert_eq!(
            build(&ResolvedScope::All).sql(),
            "SELECT 1 FROM sys_user u WHERE TRUE"
        );
    }

    #[test]
    fn empty_is_false() {
        assert_eq!(
            build(&ResolvedScope::Empty).sql(),
            "SELECT 1 FROM sys_user u WHERE FALSE"
        );
    }

    #[test]
    fn self_only_compares_user_id() {
        assert_eq!(
            build(&ResolvedScope::SelfOnly(42)).sql(),
            "SELECT 1 FROM sys_user u WHERE u.id = $1"
        );
    }

    #[test]
    fn depts_are_bound_as_array() {
        assert_eq!(
            build(&ResolvedScope::Depts(vec![10, 20])).sql(),
            "SELECT 1 FROM sys_user u WHERE u.dept_id = ANY($1)"
        );
    }

    #[test]
    fn union_is_parenthesized() {
        let scope = ResolvedScope::Union(vec![
            ResolvedScope::Depts(vec![10]),
            ResolvedScope::SelfOnly(42),
        ]);
        assert_eq!(
            build(&scope).sql(),
            "SELECT 1 FROM sys_user u WHERE (u.dept_id = ANY($1) OR u.id = $2)"
        );
    }

    #[test]
    fn file_scope_uses_owner_columns() {
        let mut qb = QueryBuilder::new("SELECT 1 FROM sys_file f WHERE ");
        push_file_scope(
            &mut qb,
            &ResolvedScope::Union(vec![
                ResolvedScope::Depts(vec![10]),
                ResolvedScope::SelfOnly(42),
            ]),
        );
        assert_eq!(
            qb.sql(),
            "SELECT 1 FROM sys_file f WHERE (f.dept_id = ANY($1) OR f.create_by = $2)"
        );

        let mut empty = QueryBuilder::new("SELECT 1 FROM sys_file f WHERE ");
        push_file_scope(&mut empty, &ResolvedScope::Empty);
        assert_eq!(empty.sql(), "SELECT 1 FROM sys_file f WHERE FALSE");
    }

    #[test]
    fn log_scope_uses_snapshot_columns() {
        let mut qb = QueryBuilder::new("SELECT 1 FROM sys_login_log l WHERE ");
        push_log_scope(
            &mut qb,
            &ResolvedScope::Union(vec![
                ResolvedScope::Depts(vec![10]),
                ResolvedScope::SelfOnly(42),
            ]),
        );
        assert_eq!(
            qb.sql(),
            "SELECT 1 FROM sys_login_log l WHERE (l.dept_id = ANY($1) OR l.create_by = $2)"
        );

        let mut empty = QueryBuilder::new("SELECT 1 FROM sys_oper_log l WHERE ");
        push_log_scope(&mut empty, &ResolvedScope::Empty);
        assert_eq!(empty.sql(), "SELECT 1 FROM sys_oper_log l WHERE FALSE");
    }

    #[test]
    fn finance_voucher_scope_uses_owner_columns() {
        let mut qb = QueryBuilder::new("SELECT 1 FROM fin_voucher v WHERE ");
        push_finance_voucher_scope(
            &mut qb,
            &ResolvedScope::Union(vec![
                ResolvedScope::Depts(vec![10]),
                ResolvedScope::SelfOnly(42),
            ]),
        );
        assert_eq!(
            qb.sql(),
            "SELECT 1 FROM fin_voucher v WHERE (v.dept_id = ANY($1) OR v.created_by = $2)"
        );

        let mut empty = QueryBuilder::new("SELECT 1 FROM fin_voucher v WHERE ");
        push_finance_voucher_scope(&mut empty, &ResolvedScope::Empty);
        assert_eq!(empty.sql(), "SELECT 1 FROM fin_voucher v WHERE FALSE");
    }

    #[test]
    fn finance_budget_scope_resolves_self_to_own_dept() {
        let mut qb = QueryBuilder::new("SELECT 1 FROM fin_budget b WHERE ");
        push_finance_budget_scope(&mut qb, &ResolvedScope::SelfOnly(42));
        assert_eq!(
            qb.sql(),
            "SELECT 1 FROM fin_budget b WHERE b.dept_id = (SELECT dept_id FROM sys_user WHERE id = $1)"
        );
    }
}
