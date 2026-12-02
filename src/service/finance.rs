use serde_json::{Value, json};

use crate::domain::{
    DeptFinanceReport, FINANCE_CATEGORIES, FinAccount, FinBudget, FinVoucher, FinVoucherPage,
    FinVoucherQuery, FinanceRepository, ToolRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::utils::id_json;

/// 部门财务汇总：逐部门明细 + 本次可见范围的合计。
#[derive(Debug, Clone, Default)]
pub struct DeptReportBundle {
    /// 逐部门汇总，按部门 id 升序
    pub departments: Vec<DeptFinanceReport>,
    /// 合计行（dept_id = 0，dept_name = 合计）
    pub total: DeptFinanceReport,
}

/// 财务领域服务：工具授权、参数归一与报表汇总集中在此。
pub struct FinanceService<'a> {
    finance: &'a dyn FinanceRepository,
    tools: &'a dyn ToolRepository,
}

impl<'a> FinanceService<'a> {
    /// 绑定财务与工具仓储。
    pub fn new(finance: &'a dyn FinanceRepository, tools: &'a dyn ToolRepository) -> Self {
        Self { finance, tools }
    }

    /// 科目清单：全局配置，不做数据范围收窄。
    pub async fn accounts(&self, caller: &CallerContext) -> Result<Vec<FinAccount>, AppError> {
        ensure_tool(caller, self.tools, "finance.account.list").await?;
        Ok(self.finance.list_accounts().await?)
    }

    /// 分页查询凭证：范围条件由仓储注入。
    pub async fn vouchers(
        &self,
        caller: &CallerContext,
        query: &FinVoucherQuery,
    ) -> Result<FinVoucherPage, AppError> {
        ensure_tool(caller, self.tools, "finance.voucher.list").await?;
        let query = normalize_voucher_query(query)?;
        Ok(self.finance.vouchers(&query, &caller.scope).await?)
    }

    /// 按 id 查询凭证：范围外按不存在返回，避免泄露存在性。
    pub async fn voucher(&self, caller: &CallerContext, id: i64) -> Result<FinVoucher, AppError> {
        ensure_tool(caller, self.tools, "finance.voucher.get").await?;
        self.finance
            .voucher(id, &caller.scope)
            .await?
            .ok_or_else(|| AppError::not_found("finance.credential_not_found", "凭证不存在"))
    }

    /// 部门预算清单：范围条件由仓储注入。
    pub async fn budgets(
        &self,
        caller: &CallerContext,
        period: Option<&str>,
        dept_id: Option<i64>,
    ) -> Result<Vec<FinBudget>, AppError> {
        ensure_tool(caller, self.tools, "finance.budget.list").await?;
        let period = normalize_period(period)?;
        Ok(self
            .finance
            .budgets(&period, dept_id, &caller.scope)
            .await?)
    }

    /// 部门财务汇总：收入、费用、利润与预算执行，按调用者范围收窄。
    pub async fn dept_report(
        &self,
        caller: &CallerContext,
        period: Option<&str>,
        dept_id: Option<i64>,
    ) -> Result<DeptReportBundle, AppError> {
        ensure_tool(caller, self.tools, "finance.report.dept_summary").await?;
        let period = normalize_period(period)?;
        let departments = self
            .finance
            .dept_reports(&period, dept_id, &caller.scope)
            .await?;
        Ok(DeptReportBundle {
            total: summarize(&period, &departments),
            departments,
        })
    }
}

/// 合计行：只汇总本次返回的部门，天然受数据范围约束。
fn summarize(period: &str, departments: &[DeptFinanceReport]) -> DeptFinanceReport {
    let mut total = DeptFinanceReport {
        dept_id: 0,
        dept_name: "合计".to_string(),
        period: period.to_string(),
        ..DeptFinanceReport::default()
    };
    for report in departments {
        total.revenue_cents += report.revenue_cents;
        total.expense_cents += report.expense_cents;
        total.profit_cents += report.profit_cents;
        total.revenue_budget_cents += report.revenue_budget_cents;
        total.expense_budget_cents += report.expense_budget_cents;
        total.revenue_variance_cents += report.revenue_variance_cents;
        total.expense_variance_cents += report.expense_variance_cents;
        total.voucher_count += report.voucher_count;
    }
    total
}

/// 归一化凭证查询：分页边界、期间格式与类别枚举。
fn normalize_voucher_query(query: &FinVoucherQuery) -> Result<FinVoucherQuery, AppError> {
    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if let Some(category) = category.as_deref()
        && !FINANCE_CATEGORIES.contains(&category)
    {
        return Err(AppError::bad_request(
            "finance.category_invalid",
            "科目类别只能为 revenue 或 expense",
        ));
    }
    let period = match query.period.as_deref() {
        Some(value) if !value.trim().is_empty() => Some(normalize_period(Some(value))?),
        _ => None,
    };
    Ok(FinVoucherQuery {
        page: query.page.max(1),
        page_size: query.page_size.clamp(1, 100),
        period,
        dept_id: query.dept_id,
        category,
    })
}

/// 会计期间归一：缺省当前月，格式必须为 YYYY-MM。
pub fn normalize_period(period: Option<&str>) -> Result<String, AppError> {
    let value = period
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(current_period);
    let bytes = value.as_bytes();
    let valid_month = bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5].is_ascii_digit()
        && bytes[6].is_ascii_digit()
        && {
            let month = i32::from(bytes[5] - b'0') * 10 + i32::from(bytes[6] - b'0');
            (1..=12).contains(&month)
        };
    if !valid_month {
        return Err(AppError::bad_request(
            "finance.period_invalid",
            "会计期间格式应为 YYYY-MM",
        ));
    }
    Ok(value)
}

fn current_period() -> String {
    chrono::Utc::now().format("%Y-%m").to_string()
}

/// 分转元；报表与工具输出统一以元为单位。
fn yuan(cents: i64) -> f64 {
    (cents as f64) / 100.0
}

/// 科目 JSON。
pub fn account_json(account: &FinAccount) -> Value {
    json!({
        "id": id_json::id_text(account.id),
        "code": account.code,
        "name": account.name,
        "category": account.category,
        "status": account.status,
    })
}

/// 凭证 JSON：金额单位为元。
pub fn voucher_json(voucher: &FinVoucher) -> Value {
    json!({
        "id": id_json::id_text(voucher.id),
        "voucherNo": voucher.voucher_no,
        "deptId": id_json::id_text(voucher.dept_id),
        "deptName": voucher.dept_name,
        "period": voucher.period,
        "voucherDate": voucher.voucher_date.to_string(),
        "accountId": id_json::id_text(voucher.account_id),
        "accountCode": voucher.account_code,
        "accountName": voucher.account_name,
        "category": voucher.category,
        "summary": voucher.summary,
        "debit": yuan(voucher.debit_cents),
        "credit": yuan(voucher.credit_cents),
        "createdBy": id_json::id_text(voucher.created_by),
        "createdAt": crate::utils::time::unix_millis(voucher.created_at),
    })
}

/// 凭证分页 JSON。
pub fn voucher_page_json(page: &FinVoucherPage) -> Value {
    json!({
        "total": page.total,
        "list": page.list.iter().map(voucher_json).collect::<Vec<Value>>(),
    })
}

/// 预算 JSON：金额单位为元。
pub fn budget_json(budget: &FinBudget) -> Value {
    json!({
        "id": id_json::id_text(budget.id),
        "deptId": id_json::id_text(budget.dept_id),
        "deptName": budget.dept_name,
        "period": budget.period,
        "category": budget.category,
        "amount": yuan(budget.amount_cents),
    })
}

/// 单部门报表 JSON：金额单位为元。
pub fn dept_report_json(report: &DeptFinanceReport) -> Value {
    json!({
        "deptId": id_json::id_text(report.dept_id),
        "deptName": report.dept_name,
        "period": report.period,
        "revenue": yuan(report.revenue_cents),
        "expense": yuan(report.expense_cents),
        "profit": yuan(report.profit_cents),
        "revenueBudget": yuan(report.revenue_budget_cents),
        "expenseBudget": yuan(report.expense_budget_cents),
        "revenueVariance": yuan(report.revenue_variance_cents),
        "expenseVariance": yuan(report.expense_variance_cents),
        "voucherCount": report.voucher_count,
    })
}

/// 部门报表汇总 JSON：明细 + 合计，金额单位为元。
pub fn dept_report_bundle_json(bundle: &DeptReportBundle) -> Value {
    json!({
        "period": bundle.total.period,
        "unit": "CNY",
        "note": "每个部门行只统计该部门自身凭证，不含下级部门；需要本部门及下级时不要传 deptId。total 为本次返回部门行之和，已按调用者数据范围收窄。",
        "departments": bundle
            .departments
            .iter()
            .map(dept_report_json)
            .collect::<Vec<Value>>(),
        "total": dept_report_json(&bundle.total),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::db::{PgStore, SystemChannel, test_db};
    use crate::service::tool_catalog;

    #[test]
    fn period_requires_year_month_shape() {
        assert!(normalize_period(Some("2026-11")).is_ok());
        assert!(normalize_period(Some("2026-1")).is_err());
        assert!(normalize_period(Some("2026-13")).is_err());
        assert!(normalize_period(Some("2026/11")).is_err());
        assert!(normalize_period(None).is_ok(), "缺省应回退当前月");
    }

    #[test]
    fn summarize_respects_visible_rows() {
        let rows = vec![
            DeptFinanceReport {
                dept_id: 1,
                dept_name: "A".into(),
                period: "2026-11".into(),
                revenue_cents: 1000,
                expense_cents: 400,
                profit_cents: 600,
                revenue_budget_cents: 1200,
                expense_budget_cents: 500,
                revenue_variance_cents: -200,
                expense_variance_cents: -100,
                voucher_count: 2,
            },
            DeptFinanceReport {
                dept_id: 2,
                dept_name: "B".into(),
                period: "2026-11".into(),
                revenue_cents: 500,
                expense_cents: 200,
                profit_cents: 300,
                revenue_budget_cents: 400,
                expense_budget_cents: 300,
                revenue_variance_cents: 100,
                expense_variance_cents: -100,
                voucher_count: 3,
            },
        ];
        let total = summarize("2026-11", &rows);
        assert_eq!(total.dept_id, 0);
        assert_eq!(total.dept_name, "合计");
        assert_eq!(total.revenue_cents, 1500);
        assert_eq!(total.expense_cents, 600);
        assert_eq!(total.profit_cents, 900);
        assert_eq!(total.revenue_budget_cents, 1600);
        assert_eq!(total.expense_budget_cents, 800);
        assert_eq!(total.voucher_count, 5);
    }

    fn caller(user_id: i64, is_super: bool, scope: crate::domain::ScopeCondition) -> CallerContext {
        CallerContext {
            user_id,
            dept_id: None,
            is_super,
            scope,
            dept_subtree: if is_super { None } else { Some(Vec::new()) },
            scope_rank: if is_super { 4 } else { 0 },
        }
    }

    async fn ensure_catalog(
        pool: &sqlx::PgPool,
        ids: &std::sync::Arc<crate::utils::id::Snowflake>,
    ) {
        let system = SystemChannel::new(pool.clone(), ids.clone());
        system
            .reconcile_tools(&tool_catalog::catalog())
            .await
            .expect("工具对账失败");
    }

    /// 插入部门、科目、凭证与预算，返回 (部门 id, 子部门 id, 其他部门 id)。
    async fn seed_ledger(
        pool: &sqlx::PgPool,
        ids: &std::sync::Arc<crate::utils::id::Snowflake>,
    ) -> (i64, i64, i64, i64) {
        let dept_a = ids.next_id().unwrap();
        let dept_b = ids.next_id().unwrap();
        let dept_c = ids.next_id().unwrap();
        for (id, pid, name, ancestors) in [
            (dept_a, None, format!("财务测试A{dept_a}"), "0".to_string()),
            (
                dept_b,
                Some(dept_a),
                format!("财务测试B{dept_b}"),
                format!("0,{dept_a}"),
            ),
            (dept_c, None, format!("财务测试C{dept_c}"), "0".to_string()),
        ] {
            sqlx::query(
                "INSERT INTO sys_dept (id, pid, name, sort, status, ancestors)
                 VALUES ($1, $2, $3, 0, 1, $4)",
            )
            .bind(id)
            .bind(pid)
            .bind(&name)
            .bind(&ancestors)
            .execute(pool)
            .await
            .expect("插入测试部门");
        }

        let revenue_id = ids.next_id().unwrap();
        let expense_id = ids.next_id().unwrap();
        for (id, code, name, category) in [
            (
                revenue_id,
                format!("T-R-{revenue_id}"),
                "测试收入",
                "revenue",
            ),
            (
                expense_id,
                format!("T-E-{expense_id}"),
                "测试费用",
                "expense",
            ),
        ] {
            sqlx::query(
                "INSERT INTO fin_account (id, code, name, category, status)
                 VALUES ($1, $2, $3, $4, 1)",
            )
            .bind(id)
            .bind(&code)
            .bind(name)
            .bind(category)
            .execute(pool)
            .await
            .expect("插入测试科目");
        }

        let self_user = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_user (id, dept_id, user_name, password_hash, status, create_by)
             VALUES ($1, $2, $3, 'x', 1, $1)",
        )
        .bind(self_user)
        .bind(dept_c)
        .bind(format!("finance_self_{self_user}"))
        .execute(pool)
        .await
        .expect("插入测试用户");

        // (部门, 科目, 借, 贷, 创建人)
        let vouchers = [
            (dept_a, revenue_id, 0, 100_000, 9001),
            (dept_a, expense_id, 40_000, 0, 9001),
            (dept_b, revenue_id, 0, 50_000, 9002),
            (dept_b, expense_id, 20_000, 0, 9002),
            (dept_c, revenue_id, 0, 70_000, 9003),
            (dept_c, expense_id, 30_000, 0, 9003),
            (dept_c, revenue_id, 0, 11_000, self_user),
        ];
        for (index, (dept_id, account_id, debit, credit, created_by)) in
            vouchers.into_iter().enumerate()
        {
            let id = ids.next_id().unwrap();
            sqlx::query(
                "INSERT INTO fin_voucher
                    (id, voucher_no, dept_id, period, voucher_date, account_id, summary,
                     debit_cents, credit_cents, created_by)
                 VALUES ($1, $2, $3, '2099-01', DATE '2099-01-10', $4, $5, $6, $7, $8)",
            )
            .bind(id)
            .bind(format!("T-2099-{id}-{index}"))
            .bind(dept_id)
            .bind(account_id)
            .bind("财务范围测试凭证")
            .bind(debit)
            .bind(credit)
            .bind(created_by)
            .execute(pool)
            .await
            .expect("插入测试凭证");
        }

        for (dept_id, category, amount) in [
            (dept_a, "revenue", 120_000),
            (dept_a, "expense", 50_000),
            (dept_b, "revenue", 40_000),
            (dept_b, "expense", 30_000),
            (dept_c, "revenue", 90_000),
            (dept_c, "expense", 20_000),
        ] {
            let id = ids.next_id().unwrap();
            sqlx::query(
                "INSERT INTO fin_budget (id, dept_id, period, category, amount_cents)
                 VALUES ($1, $2, '2099-01', $3, $4)",
            )
            .bind(id)
            .bind(dept_id)
            .bind(category)
            .bind(amount)
            .execute(pool)
            .await
            .expect("插入测试预算");
        }

        (dept_a, dept_b, dept_c, self_user)
    }

    #[tokio::test]
    async fn finance_reports_are_shaped_by_scope() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let (dept_a, _dept_b, dept_c, self_user) = seed_ledger(&pool, &ids).await;

        // 单部门范围：只看到 A 自己的两笔凭证
        let only_a = crate::domain::ScopeCondition::Depts {
            include_descendants: false,
            ids: vec![dept_a],
        };
        let reports = store.dept_reports("2099-01", None, &only_a).await.unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].dept_id, dept_a);
        assert_eq!(reports[0].revenue_cents, 100_000);
        assert_eq!(reports[0].expense_cents, 40_000);
        assert_eq!(reports[0].profit_cents, 60_000);
        assert_eq!(reports[0].revenue_variance_cents, -20_000);
        assert_eq!(reports[0].expense_variance_cents, -10_000);
        assert_eq!(reports[0].voucher_count, 2);

        // 本部门及下级：A + B，C 不出现
        let subtree = crate::domain::ScopeCondition::Depts {
            include_descendants: true,
            ids: vec![dept_a],
        };
        let reports = store.dept_reports("2099-01", None, &subtree).await.unwrap();
        let ids_in_scope: Vec<i64> = reports.iter().map(|row| row.dept_id).collect();
        assert_eq!(ids_in_scope.len(), 2);
        assert!(ids_in_scope.contains(&dept_a));
        assert!(!ids_in_scope.contains(&dept_c));

        // 部门过滤也不能越出范围：拿 A 的范围查 C 返回空
        let reports = store
            .dept_reports("2099-01", Some(dept_c), &only_a)
            .await
            .unwrap();
        assert!(reports.is_empty());

        // 凭证列表与详情同样受范围约束
        let query = FinVoucherQuery {
            page: 1,
            page_size: 100,
            period: Some("2099-01".into()),
            dept_id: None,
            category: None,
        };
        let page = store.vouchers(&query, &only_a).await.unwrap();
        assert_eq!(page.total, 2);
        assert!(page.list.iter().all(|voucher| voucher.dept_id == dept_a));

        let c_page = store
            .vouchers(
                &FinVoucherQuery {
                    dept_id: Some(dept_c),
                    ..query.clone()
                },
                &only_a,
            )
            .await
            .unwrap();
        assert_eq!(c_page.total, 0);

        let c_voucher = store
            .vouchers(
                &FinVoucherQuery {
                    dept_id: Some(dept_c),
                    ..query.clone()
                },
                &crate::domain::ScopeCondition::All,
            )
            .await
            .unwrap()
            .list
            .first()
            .cloned()
            .expect("全量范围应能看到 C 的凭证");
        assert!(
            store
                .voucher(c_voucher.id, &only_a)
                .await
                .unwrap()
                .is_none(),
            "范围外凭证按不存在返回"
        );

        // 预算同样收窄
        let budgets = store.budgets("2099-01", None, &only_a).await.unwrap();
        assert_eq!(budgets.len(), 2);
        assert!(budgets.iter().all(|budget| budget.dept_id == dept_a));

        // 本人范围：只看到自己创建的凭证；预算退化为本人所在部门预算
        let self_scope = crate::domain::ScopeCondition::SelfOnly { user_id: self_user };
        let self_page = store.vouchers(&query, &self_scope).await.unwrap();
        assert_eq!(self_page.total, 1);
        assert_eq!(self_page.list[0].created_by, self_user);
        assert_eq!(self_page.list[0].dept_id, dept_c);
        let self_budgets = store.budgets("2099-01", None, &self_scope).await.unwrap();
        assert_eq!(self_budgets.len(), 2, "本人范围返回本人部门的两类预算");
        assert!(self_budgets.iter().all(|budget| budget.dept_id == dept_c));

        // 空范围：一律不可见
        let empty = crate::domain::ScopeCondition::Empty;
        assert!(
            store
                .dept_reports("2099-01", None, &empty)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.vouchers(&query, &empty).await.unwrap().total, 0);
        assert!(
            store
                .budgets("2099-01", None, &empty)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn finance_tools_require_role_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        ensure_catalog(&pool, &ids).await;
        let store = PgStore::new(pool.clone(), ids.clone());
        let service = FinanceService::new(&store, &store);

        // 未授权：默认拒绝
        let outsider_id = ids.next_id().unwrap();
        let outsider = caller(
            outsider_id,
            false,
            crate::domain::ScopeCondition::SelfOnly {
                user_id: outsider_id,
            },
        );
        assert!(matches!(
            service
                .vouchers(
                    &outsider,
                    &FinVoucherQuery {
                        page: 1,
                        page_size: 10,
                        period: None,
                        dept_id: None,
                        category: None,
                    },
                )
                .await,
            Err(AppError::Forbidden(_))
        ));

        // 只授予凭证读取：报表工具仍被拒绝
        let granted_id = test_db::user_with_tools(&pool, &ids, &["finance.voucher.list"]).await;
        let granted = caller(
            granted_id,
            false,
            crate::domain::ScopeCondition::SelfOnly {
                user_id: granted_id,
            },
        );
        let page = service
            .vouchers(
                &granted,
                &FinVoucherQuery {
                    page: 1,
                    page_size: 10,
                    period: Some("2099-01".into()),
                    dept_id: None,
                    category: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(page.total, 0, "本人范围且无凭证时应为空");
        assert!(matches!(
            service.dept_report(&granted, Some("2099-01"), None).await,
            Err(AppError::Forbidden(_))
        ));
    }
}
