use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};

use crate::domain::ScopeCondition;

/// 财务科目类别：收入与费用两类，报表只按这两类汇总。
pub const FINANCE_CATEGORIES: [&str; 2] = ["revenue", "expense"];

/// 财务科目：全局配置，不参与数据范围。
#[derive(Debug, Clone)]
pub struct FinAccount {
    /// 主键
    pub id: i64,
    /// 科目编码
    pub code: String,
    /// 科目名称
    pub name: String,
    /// revenue | expense
    pub category: String,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 财务凭证（单行分录）：部门归属，读取受调用者数据范围约束。
#[derive(Debug, Clone)]
pub struct FinVoucher {
    /// 主键
    pub id: i64,
    /// 凭证号，全局唯一
    pub voucher_no: String,
    /// 归属部门 id
    pub dept_id: i64,
    /// 归属部门名称
    pub dept_name: String,
    /// 会计期间 YYYY-MM
    pub period: String,
    /// 入账日期
    pub voucher_date: NaiveDate,
    /// 科目 id
    pub account_id: i64,
    /// 科目编码
    pub account_code: String,
    /// 科目名称
    pub account_name: String,
    /// 科目类别 revenue | expense
    pub category: String,
    /// 摘要
    pub summary: String,
    /// 借方金额（分）
    pub debit_cents: i64,
    /// 贷方金额（分）
    pub credit_cents: i64,
    /// 创建人（本人归属字段）
    pub created_by: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
}

/// 凭证查询条件；分页字段由调用方归一化。
#[derive(Debug, Clone)]
pub struct FinVoucherQuery {
    /// 页码，从 1 开始
    pub page: i64,
    /// 每页数量
    pub page_size: i64,
    /// 会计期间筛选
    pub period: Option<String>,
    /// 部门筛选
    pub dept_id: Option<i64>,
    /// 科目类别筛选
    pub category: Option<String>,
}

/// 凭证分页结果。
#[derive(Debug, Clone)]
pub struct FinVoucherPage {
    /// 命中总数
    pub total: i64,
    /// 当前页
    pub list: Vec<FinVoucher>,
}

/// 部门预算：按部门 + 期间 + 类别唯一。
#[derive(Debug, Clone)]
pub struct FinBudget {
    /// 主键
    pub id: i64,
    /// 部门 id
    pub dept_id: i64,
    /// 部门名称
    pub dept_name: String,
    /// 会计期间 YYYY-MM
    pub period: String,
    /// revenue | expense
    pub category: String,
    /// 预算金额（分）
    pub amount_cents: i64,
}

/// 单个部门的财务汇总。
#[derive(Debug, Clone, Default)]
pub struct DeptFinanceReport {
    /// 部门 id；合计行固定为 0
    pub dept_id: i64,
    /// 部门名称
    pub dept_name: String,
    /// 会计期间
    pub period: String,
    /// 收入（分）
    pub revenue_cents: i64,
    /// 费用（分）
    pub expense_cents: i64,
    /// 利润（分）
    pub profit_cents: i64,
    /// 收入预算（分）
    pub revenue_budget_cents: i64,
    /// 费用预算（分）
    pub expense_budget_cents: i64,
    /// 收入差异 = 实际 - 预算（分）
    pub revenue_variance_cents: i64,
    /// 费用差异 = 实际 - 预算（分）
    pub expense_variance_cents: i64,
    /// 凭证条数
    pub voucher_count: i64,
}

/// 财务仓储：科目、凭证、预算与部门汇总。
///
/// 凭证与预算的读取必须叠加仓储解析后的范围条件；业务层不得自行拼范围。
#[async_trait]
pub trait FinanceRepository: Send + Sync {
    /// 全部启用科目。
    async fn list_accounts(&self) -> anyhow::Result<Vec<FinAccount>>;

    /// 分页查询凭证（叠加范围条件）。
    async fn vouchers(
        &self,
        query: &FinVoucherQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<FinVoucherPage>;

    /// 按 id 查询凭证；范围外按不存在返回。
    async fn voucher(&self, id: i64, scope: &ScopeCondition) -> anyhow::Result<Option<FinVoucher>>;

    /// 查询部门预算（叠加范围条件）。
    async fn budgets(
        &self,
        period: &str,
        dept_id: Option<i64>,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<FinBudget>>;

    /// 按部门汇总收入、费用、利润与预算执行（叠加范围条件）。
    async fn dept_reports(
        &self,
        period: &str,
        dept_id: Option<i64>,
        scope: &ScopeCondition,
    ) -> anyhow::Result<Vec<DeptFinanceReport>>;
}
