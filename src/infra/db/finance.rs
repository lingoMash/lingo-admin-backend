use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};

use crate::domain::{
    DeptFinanceReport, FinAccount, FinBudget, FinVoucher, FinVoucherPage, FinVoucherQuery,
    FinanceRepository, ScopeCondition,
};

use super::PgStore;
use super::scope_sql::{ResolvedScope, push_finance_budget_scope, push_finance_voucher_scope};

#[derive(Debug, FromRow)]
struct AccountRow {
    id: i64,
    code: String,
    name: String,
    category: String,
    status: i16,
}

impl From<AccountRow> for FinAccount {
    fn from(row: AccountRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            category: row.category,
            status: row.status,
        }
    }
}

#[derive(Debug, FromRow)]
struct VoucherRow {
    id: i64,
    voucher_no: String,
    dept_id: i64,
    dept_name: String,
    period: String,
    voucher_date: NaiveDate,
    account_id: i64,
    account_code: String,
    account_name: String,
    category: String,
    summary: String,
    debit_cents: i64,
    credit_cents: i64,
    created_by: i64,
    created_at: DateTime<Utc>,
}

impl From<VoucherRow> for FinVoucher {
    fn from(row: VoucherRow) -> Self {
        Self {
            id: row.id,
            voucher_no: row.voucher_no,
            dept_id: row.dept_id,
            dept_name: row.dept_name,
            period: row.period,
            voucher_date: row.voucher_date,
            account_id: row.account_id,
            account_code: row.account_code,
            account_name: row.account_name,
            category: row.category,
            summary: row.summary,
            debit_cents: row.debit_cents,
            credit_cents: row.credit_cents,
            created_by: row.created_by,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct BudgetRow {
    id: i64,
    dept_id: i64,
    dept_name: String,
    period: String,
    category: String,
    amount_cents: i64,
}

impl From<BudgetRow> for FinBudget {
    fn from(row: BudgetRow) -> Self {
        Self {
            id: row.id,
            dept_id: row.dept_id,
            dept_name: row.dept_name,
            period: row.period,
            category: row.category,
            amount_cents: row.amount_cents,
        }
    }
}

#[derive(Debug, FromRow)]
struct DeptReportRow {
    dept_id: i64,
    dept_name: String,
    period: String,
    revenue_cents: i64,
    expense_cents: i64,
    profit_cents: i64,
    revenue_budget_cents: i64,
    expense_budget_cents: i64,
    revenue_variance_cents: i64,
    expense_variance_cents: i64,
    voucher_count: i64,
}

impl From<DeptReportRow> for DeptFinanceReport {
    fn from(row: DeptReportRow) -> Self {
        Self {
            dept_id: row.dept_id,
            dept_name: row.dept_name,
            period: row.period,
            revenue_cents: row.revenue_cents,
            expense_cents: row.expense_cents,
            profit_cents: row.profit_cents,
            revenue_budget_cents: row.revenue_budget_cents,
            expense_budget_cents: row.expense_budget_cents,
            revenue_variance_cents: row.revenue_variance_cents,
            expense_variance_cents: row.expense_variance_cents,
            voucher_count: row.voucher_count,
        }
    }
}

/// 财务表结构：存量库增量补齐；空库在快照之后同样执行一次。
///
/// 只建表与索引，不写业务数据；种子数据由 `sql/finance_module.sql` 幂等脚本负责。
pub(crate) async fn ensure_schema(pool: &PgPool) -> anyhow::Result<()> {
    // 并行测试会同时触发迁移：用事务级 advisory lock 串行化建表，避免 IF NOT EXISTS 竞态
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(20261129)")
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS public.fin_account (
             id bigint PRIMARY KEY,
             code text NOT NULL UNIQUE,
             name text NOT NULL,
             category text NOT NULL CHECK (category = ANY (ARRAY['revenue'::text, 'expense'::text])),
             status smallint NOT NULL DEFAULT 1,
             created_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE TABLE IF NOT EXISTS public.fin_voucher (
             id bigint PRIMARY KEY,
             voucher_no text NOT NULL UNIQUE,
             dept_id bigint NOT NULL REFERENCES public.sys_dept (id),
             period text NOT NULL,
             voucher_date date NOT NULL,
             account_id bigint NOT NULL REFERENCES public.fin_account (id),
             summary text NOT NULL,
             debit_cents bigint NOT NULL DEFAULT 0,
             credit_cents bigint NOT NULL DEFAULT 0,
             created_by bigint NOT NULL,
             created_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE INDEX IF NOT EXISTS idx_fin_voucher_period_dept
             ON public.fin_voucher (period, dept_id);
         CREATE INDEX IF NOT EXISTS idx_fin_voucher_created_by
             ON public.fin_voucher (created_by);
         CREATE TABLE IF NOT EXISTS public.fin_budget (
             id bigint PRIMARY KEY,
             dept_id bigint NOT NULL REFERENCES public.sys_dept (id),
             period text NOT NULL,
             category text NOT NULL CHECK (category = ANY (ARRAY['revenue'::text, 'expense'::text])),
             amount_cents bigint NOT NULL DEFAULT 0,
             created_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE UNIQUE INDEX IF NOT EXISTS uq_fin_budget_dept_period_category
             ON public.fin_budget (dept_id, period, category);",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

fn push_voucher_filters(
    qb: &mut QueryBuilder<'_, Postgres>,
    query: &FinVoucherQuery,
    scope: &ResolvedScope,
) {
    qb.push("TRUE");
    if let Some(period) = query.period.as_deref() {
        qb.push(" AND v.period = ").push_bind(period.to_string());
    }
    if let Some(dept_id) = query.dept_id {
        qb.push(" AND v.dept_id = ").push_bind(dept_id);
    }
    if let Some(category) = query.category.as_deref() {
        qb.push(" AND a.category = ")
            .push_bind(category.to_string());
    }
    qb.push(" AND ");
    push_finance_voucher_scope(qb, scope);
}

#[async_trait]
impl FinanceRepository for PgStore {
    async fn list_accounts(&self) -> anyhow::Result<Vec<FinAccount>> {
        let rows = sqlx::query_as::<_, AccountRow>(
            "SELECT id, code, name, category, status
             FROM fin_account WHERE status = 1 ORDER BY code",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn vouchers(
        &self,
        query: &FinVoucherQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<FinVoucherPage> {
        let resolved = self.resolve_scope(scope).await?;

        let mut count_qb = QueryBuilder::new(
            "SELECT COUNT(*) FROM fin_voucher v
             JOIN fin_account a ON a.id = v.account_id
             WHERE ",
        );
        push_voucher_filters(&mut count_qb, query, &resolved);
        let total: i64 = count_qb.build_query_scalar().fetch_one(&self.pool).await?;

        let mut qb = QueryBuilder::new(
            "SELECT v.id, v.voucher_no, v.dept_id, d.name AS dept_name, v.period,
                    v.voucher_date, v.account_id, a.code AS account_code,
                    a.name AS account_name, a.category, v.summary, v.debit_cents,
                    v.credit_cents, v.created_by, v.created_at
             FROM fin_voucher v
             JOIN fin_account a ON a.id = v.account_id
             JOIN sys_dept d ON d.id = v.dept_id
             WHERE ",
        );
        push_voucher_filters(&mut qb, query, &resolved);
        qb.push(" ORDER BY v.voucher_date DESC, v.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page - 1).max(0) * query.page_size);
        let rows = qb
            .build_query_as::<VoucherRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(FinVoucherPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn voucher(&self, id: i64, scope: &ScopeCondition) -> anyhow::Result<Option<FinVoucher>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb = QueryBuilder::new(
            "SELECT v.id, v.voucher_no, v.dept_id, d.name AS dept_name, v.period,
                    v.voucher_date, v.account_id, a.code AS account_code,
                    a.name AS account_name, a.category, v.summary, v.debit_cents,
                    v.credit_cents, v.created_by, v.created_at
             FROM fin_voucher v
             JOIN fin_account a ON a.id = v.account_id
             JOIN sys_dept d ON d.id = v.dept_id
             WHERE v.id = ",
        );
        qb.push_bind(id).push(" AND ");
        push_finance_voucher_scope(&mut qb, &resolved);
        let row = qb
            .build_query_as::<VoucherRow>()
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn budgets(
        &self,
        period: &str,
        dept_id: Option<i64>,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<FinBudget>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb = QueryBuilder::new(
            "SELECT b.id, b.dept_id, d.name AS dept_name, b.period, b.category, b.amount_cents
             FROM fin_budget b
             JOIN sys_dept d ON d.id = b.dept_id
             WHERE b.period = ",
        );
        qb.push_bind(period.to_string());
        if let Some(dept_id) = dept_id {
            qb.push(" AND b.dept_id = ").push_bind(dept_id);
        }
        qb.push(" AND ");
        push_finance_budget_scope(&mut qb, &resolved);
        qb.push(" ORDER BY b.dept_id, b.category");
        let rows = qb
            .build_query_as::<BudgetRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn dept_reports(
        &self,
        period: &str,
        dept_id: Option<i64>,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<DeptFinanceReport>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb = QueryBuilder::new(
            "WITH v AS (
                 SELECT v.dept_id, a.category, v.debit_cents, v.credit_cents
                 FROM fin_voucher v
                 JOIN fin_account a ON a.id = v.account_id
                 WHERE v.period = ",
        );
        qb.push_bind(period.to_string());
        if let Some(dept_id) = dept_id {
            qb.push(" AND v.dept_id = ").push_bind(dept_id);
        }
        qb.push(" AND ");
        push_finance_voucher_scope(&mut qb, &resolved);
        qb.push(
            "), agg AS (
                 SELECT dept_id,
                        COALESCE(SUM(CASE WHEN category = 'revenue'
                                          THEN credit_cents - debit_cents END), 0)::bigint AS revenue_cents,
                        COALESCE(SUM(CASE WHEN category = 'expense'
                                          THEN debit_cents - credit_cents END), 0)::bigint AS expense_cents,
                        COUNT(*)::bigint AS voucher_count
                 FROM v GROUP BY dept_id
             ), bud AS (
                 SELECT b.dept_id,
                        COALESCE(SUM(CASE WHEN b.category = 'revenue'
                                          THEN b.amount_cents END), 0)::bigint AS revenue_budget_cents,
                        COALESCE(SUM(CASE WHEN b.category = 'expense'
                                          THEN b.amount_cents END), 0)::bigint AS expense_budget_cents
                 FROM fin_budget b
                 WHERE b.period = ",
        );
        qb.push_bind(period.to_string());
        if let Some(dept_id) = dept_id {
            qb.push(" AND b.dept_id = ").push_bind(dept_id);
        }
        qb.push(" AND ");
        push_finance_budget_scope(&mut qb, &resolved);
        qb.push(" GROUP BY b.dept_id ) SELECT COALESCE(agg.dept_id, bud.dept_id) AS dept_id, ");
        qb.push_bind(period.to_string())
            .push(" AS period, d.name AS dept_name, ");
        qb.push(
            "COALESCE(agg.revenue_cents, 0)::bigint AS revenue_cents,
             COALESCE(agg.expense_cents, 0)::bigint AS expense_cents,
             (COALESCE(agg.revenue_cents, 0) - COALESCE(agg.expense_cents, 0))::bigint AS profit_cents,
             COALESCE(bud.revenue_budget_cents, 0)::bigint AS revenue_budget_cents,
             COALESCE(bud.expense_budget_cents, 0)::bigint AS expense_budget_cents,
             (COALESCE(agg.revenue_cents, 0) - COALESCE(bud.revenue_budget_cents, 0))::bigint
                 AS revenue_variance_cents,
             (COALESCE(agg.expense_cents, 0) - COALESCE(bud.expense_budget_cents, 0))::bigint
                 AS expense_variance_cents,
             COALESCE(agg.voucher_count, 0)::bigint AS voucher_count
             FROM agg FULL OUTER JOIN bud ON bud.dept_id = agg.dept_id
             JOIN sys_dept d ON d.id = COALESCE(agg.dept_id, bud.dept_id)
             ORDER BY dept_id",
        );
        let rows = qb
            .build_query_as::<DeptReportRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}
