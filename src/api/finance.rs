use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::CurrentUser;
use crate::domain::FinVoucherQuery;
use crate::error::AppError;
use crate::service::finance::{
    FinanceService, account_json, budget_json, dept_report_bundle_json, voucher_json,
    voucher_page_json,
};
use crate::state::AppState;
use crate::utils::{id_json, response::ApiResponse};

/// 凭证列表查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoucherParams {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    period: Option<String>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    dept_id: Option<i64>,
    #[serde(default)]
    category: Option<String>,
}

/// 预算与报表查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodParams {
    #[serde(default)]
    period: Option<String>,
    #[serde(default, deserialize_with = "id_json::deserialize_opt_id")]
    dept_id: Option<i64>,
}

/// 科目清单：GET /api/v1/system/finance/accounts
pub async fn accounts(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let accounts = FinanceService::new(state.repos.finance.as_ref(), state.repos.tools.as_ref())
        .accounts(&caller)
        .await?;
    let data: Vec<Value> = accounts.iter().map(account_json).collect();
    Ok(Json(ApiResponse::ok(json!({ "list": data }))))
}

/// 凭证分页：GET /api/v1/system/finance/vouchers
pub async fn vouchers(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<VoucherParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let query = FinVoucherQuery {
        page: params.page.unwrap_or(1).max(1),
        page_size: params.page_size.unwrap_or(10).clamp(1, 100),
        period: params.period,
        dept_id: params.dept_id,
        category: params.category,
    };
    let page = FinanceService::new(state.repos.finance.as_ref(), state.repos.tools.as_ref())
        .vouchers(&caller, &query)
        .await?;
    Ok(Json(ApiResponse::ok(voucher_page_json(&page))))
}

/// 凭证详情：GET /api/v1/system/finance/vouchers/{id}
pub async fn voucher(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let voucher = FinanceService::new(state.repos.finance.as_ref(), state.repos.tools.as_ref())
        .voucher(&caller, id)
        .await?;
    Ok(Json(ApiResponse::ok(voucher_json(&voucher))))
}

/// 部门预算：GET /api/v1/system/finance/budgets
pub async fn budgets(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<PeriodParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let budgets = FinanceService::new(state.repos.finance.as_ref(), state.repos.tools.as_ref())
        .budgets(&caller, params.period.as_deref(), params.dept_id)
        .await?;
    let data: Vec<Value> = budgets.iter().map(budget_json).collect();
    Ok(Json(ApiResponse::ok(json!({ "list": data }))))
}

/// 部门财务汇总：GET /api/v1/system/finance/reports/dept-summary
pub async fn dept_summary(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Query(params): Query<PeriodParams>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let caller = super::resolve_caller(&state, current.id).await?;
    let bundle = FinanceService::new(state.repos.finance.as_ref(), state.repos.tools.as_ref())
        .dept_report(&caller, params.period.as_deref(), params.dept_id)
        .await?;
    Ok(Json(ApiResponse::ok(dept_report_bundle_json(&bundle))))
}
