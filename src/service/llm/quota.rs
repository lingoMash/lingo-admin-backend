//! 起跑前用量配额判定：只读当日汇总，不修改任何状态。
//!
//! 口径与 `llm_usage_daily` 写入一致：按自然日（Asia/Shanghai）聚合，
//! 上限为 0 表示不限；命中任一维度即拒绝本次运行。

use crate::config::LlmQuotaConfig;
use crate::domain::llm::UsageTotals;

/// 触发配额的维度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaBreach {
    /// 个人 token 用量
    UserTokens,
    /// 部门 token 用量
    DeptTokens,
    /// 个人成本额度
    UserCost,
    /// 部门成本额度
    DeptCost,
}

impl QuotaBreach {
    /// 面向用户的提示文案。
    pub fn message(self) -> &'static str {
        match self {
            Self::UserTokens => "今日个人 token 用量已达上限，请稍后再试",
            Self::DeptTokens => "今日部门 token 用量已达上限，请联系管理员",
            Self::UserCost => "今日个人成本额度已达上限，请稍后再试",
            Self::DeptCost => "今日部门成本额度已达上限，请联系管理员",
        }
    }
}

/// 判定当日用量是否仍可起跑；返回第一个触发的维度。
pub fn check(config: &LlmQuotaConfig, usage: UsageTotals) -> Result<(), QuotaBreach> {
    if config.daily_tokens_per_user > 0 && usage.user_tokens >= config.daily_tokens_per_user {
        return Err(QuotaBreach::UserTokens);
    }
    if config.daily_tokens_per_dept > 0 && usage.dept_tokens >= config.daily_tokens_per_dept {
        return Err(QuotaBreach::DeptTokens);
    }
    if config.daily_cost_micros_per_user > 0
        && usage.user_cost_micros >= config.daily_cost_micros_per_user
    {
        return Err(QuotaBreach::UserCost);
    }
    if config.daily_cost_micros_per_dept > 0
        && usage.dept_cost_micros >= config.daily_cost_micros_per_dept
    {
        return Err(QuotaBreach::DeptCost);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quota() -> LlmQuotaConfig {
        LlmQuotaConfig {
            daily_tokens_per_user: 100,
            daily_tokens_per_dept: 200,
            daily_cost_micros_per_user: 300,
            daily_cost_micros_per_dept: 400,
        }
    }

    #[test]
    fn zero_limit_is_unlimited() {
        let usage = UsageTotals {
            user_tokens: i64::MAX,
            user_cost_micros: i64::MAX,
            dept_tokens: i64::MAX,
            dept_cost_micros: i64::MAX,
        };
        assert!(check(&LlmQuotaConfig::default(), usage).is_ok());
        assert!(!LlmQuotaConfig::default().enabled());
    }

    #[test]
    fn user_token_limit_is_checked_first() {
        let usage = UsageTotals {
            user_tokens: 100,
            ..UsageTotals::default()
        };
        assert_eq!(check(&quota(), usage), Err(QuotaBreach::UserTokens));
    }

    #[test]
    fn dept_and_cost_dimensions_are_independent() {
        let usage = UsageTotals {
            dept_tokens: 200,
            ..UsageTotals::default()
        };
        assert_eq!(check(&quota(), usage), Err(QuotaBreach::DeptTokens));

        let usage = UsageTotals {
            user_cost_micros: 300,
            ..UsageTotals::default()
        };
        assert_eq!(check(&quota(), usage), Err(QuotaBreach::UserCost));

        let usage = UsageTotals {
            dept_cost_micros: 400,
            ..UsageTotals::default()
        };
        assert_eq!(check(&quota(), usage), Err(QuotaBreach::DeptCost));
    }

    #[test]
    fn below_all_limits_passes() {
        let usage = UsageTotals {
            user_tokens: 99,
            dept_tokens: 199,
            user_cost_micros: 299,
            dept_cost_micros: 399,
        };
        assert!(check(&quota(), usage).is_ok());
    }
}
