use sqlx::{Postgres, QueryBuilder};

use crate::domain::{DeptRepository, KbAccess, KbGrantLevel, ScopeCondition};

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

/// 把 LLM 运行表的范围条件写入查询构建器（别名固定为 `r`）。
///
/// 归属字段：`llm_run.dept_id` 表达部门归属，`llm_run.user_id` 表达本人归属。
pub fn push_llm_run_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("r.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("r.user_id = ").push_bind(*user_id);
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_llm_run_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

/// 把 LLM 用量表的范围条件写入查询构建器（别名固定为 `g`）。
///
/// 归属字段：`llm_usage_daily.dept_id` 表达部门归属，`llm_usage_daily.user_id` 表达本人归属。
pub fn push_llm_usage_scope(qb: &mut QueryBuilder<'_, Postgres>, scope: &ResolvedScope) {
    match scope {
        ResolvedScope::All => {
            qb.push("TRUE");
        }
        ResolvedScope::Depts(ids) => {
            if ids.is_empty() {
                qb.push("FALSE");
            } else {
                qb.push("g.dept_id = ANY(").push_bind(ids.clone()).push(")");
            }
        }
        ResolvedScope::SelfOnly(user_id) => {
            qb.push("g.user_id = ").push_bind(*user_id);
        }
        ResolvedScope::Union(parts) => {
            qb.push("(");
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    qb.push(" OR ");
                }
                push_llm_usage_scope(qb, part);
            }
            qb.push(")");
        }
        ResolvedScope::Empty => {
            qb.push("FALSE");
        }
    }
}

/// 把知识库空间的有效等级表达式写入查询构建器（别名固定为 `s`）。
///
/// 有效等级 = max(基线, 角色授权)：
/// - 个人空间：owner 为 4，其余 0，禁止 grant；
/// - 部门空间：本部门及下级基线为 2（问），其余 0；
/// - 公司空间：全员基线为 2（问）；
/// - 角色授权：`kb_space_grant.grant_level`，个人空间不参与。
pub fn push_kb_level_expr(qb: &mut QueryBuilder<'_, Postgres>, access: &KbAccess) {
    if access.is_super {
        qb.push("4::smallint");
        return;
    }
    qb.push(
        "GREATEST(
            CASE
                WHEN s.owner_id = ",
    )
    .push_bind(access.user_id)
    .push(
        " THEN 4
                WHEN s.space_type = 3 THEN 2
                WHEN s.space_type = 2 AND s.dept_id = ANY(",
    )
    .push_bind(access.dept_ids.clone())
    .push(
        ") THEN 2
                ELSE 0
            END,
            CASE
                WHEN s.space_type = 1 THEN 0
                ELSE COALESCE((
                    SELECT MAX(g.grant_level)::smallint
                    FROM kb_space_grant g
                    WHERE g.space_id = s.id AND g.role_id = ANY(",
    )
    .push_bind(access.role_ids.clone())
    .push(
        ")
                ), 0)
            END
        )::smallint",
    );
}

/// 把知识库空间可见条件写入查询构建器（别名固定为 `s`）。
///
/// `level` 为所需最低等级；可见性完全由 SQL 判定，调用方不得先取全量再裁剪。
pub fn push_kb_scope(qb: &mut QueryBuilder<'_, Postgres>, access: &KbAccess, level: KbGrantLevel) {
    if access.is_super {
        qb.push("TRUE");
        return;
    }
    qb.push("(");
    push_kb_level_expr(qb, access);
    qb.push(") >= ").push_bind(level.as_i16());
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
    fn llm_scopes_use_owner_columns() {
        let mut run = QueryBuilder::new("SELECT 1 FROM llm_run r WHERE ");
        push_llm_run_scope(
            &mut run,
            &ResolvedScope::Union(vec![
                ResolvedScope::Depts(vec![10]),
                ResolvedScope::SelfOnly(42),
            ]),
        );
        assert_eq!(
            run.sql(),
            "SELECT 1 FROM llm_run r WHERE (r.dept_id = ANY($1) OR r.user_id = $2)"
        );

        let mut usage = QueryBuilder::new("SELECT 1 FROM llm_usage_daily g WHERE ");
        push_llm_usage_scope(
            &mut usage,
            &ResolvedScope::Union(vec![
                ResolvedScope::Depts(vec![10]),
                ResolvedScope::SelfOnly(42),
            ]),
        );
        assert_eq!(
            usage.sql(),
            "SELECT 1 FROM llm_usage_daily g WHERE (g.dept_id = ANY($1) OR g.user_id = $2)"
        );

        let mut empty = QueryBuilder::new("SELECT 1 FROM llm_run r WHERE ");
        push_llm_run_scope(&mut empty, &ResolvedScope::Empty);
        assert_eq!(empty.sql(), "SELECT 1 FROM llm_run r WHERE FALSE");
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

    fn kb_access() -> KbAccess {
        KbAccess {
            user_id: 42,
            dept_ids: vec![10, 11],
            role_ids: vec![7],
            is_super: false,
        }
    }

    #[test]
    fn super_sees_every_kb_space() {
        let mut qb = QueryBuilder::new("SELECT 1 FROM kb_space s WHERE ");
        push_kb_scope(
            &mut qb,
            &KbAccess {
                is_super: true,
                ..kb_access()
            },
            KbGrantLevel::Manage,
        );
        assert_eq!(qb.sql(), "SELECT 1 FROM kb_space s WHERE TRUE");
    }

    #[test]
    fn kb_scope_pushes_baseline_and_grants_to_sql() {
        let mut qb = QueryBuilder::new("SELECT 1 FROM kb_space s WHERE ");
        push_kb_scope(&mut qb, &kb_access(), KbGrantLevel::Ask);
        let sql = qb.sql();
        assert!(sql.contains("s.owner_id = $1"), "{sql}");
        assert!(sql.contains("s.space_type = 3"), "{sql}");
        assert!(sql.contains("s.dept_id = ANY($2)"), "{sql}");
        assert!(sql.contains("g.role_id = ANY($3)"), "{sql}");
        assert!(sql.contains("s.space_type = 1 THEN 0"), "{sql}");
        assert!(sql.contains(") >= $4"), "{sql}");
    }

    #[test]
    fn kb_level_expr_uses_owner_baseline_and_grants() {
        let mut qb = QueryBuilder::new("SELECT ");
        push_kb_level_expr(&mut qb, &kb_access());
        qb.push(" FROM kb_space s");
        let sql = qb.sql();
        assert!(sql.starts_with("SELECT GREATEST("), "{sql}");
        assert!(sql.contains("WHEN s.owner_id = $1 THEN 4"), "{sql}");
        assert!(sql.contains("WHEN s.space_type = 3 THEN 2"), "{sql}");
        assert!(sql.contains("MAX(g.grant_level)"), "{sql}");
    }
}
