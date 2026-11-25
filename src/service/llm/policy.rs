//! 工具风险策略与执行限流：把 `[llm]` 配置收敛为工具桥入参。
//!
//! 风险分级本身由 `domain::llm::classify_risk` 决定；本模块只负责把配置开关
//! 与超时 / 截断 / 并发边界映射成可执行参数。

use std::time::Duration;

use crate::config::LlmConfig;
use crate::domain::llm::RiskPolicy;

/// 工具执行的边界参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolLimits {
    /// 单个工具执行超时
    pub timeout: Duration,
    /// 单个结果回填的字节上限
    pub max_result_bytes: usize,
    /// 一轮工具调用的最大并发数
    pub concurrency: usize,
}

impl Default for ToolLimits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(20),
            max_result_bytes: 16 * 1024,
            concurrency: 4,
        }
    }
}

/// 风险策略：高危工具是否进入模型可见候选。
pub fn risk_policy(config: &LlmConfig) -> RiskPolicy {
    RiskPolicy {
        expose_high_risk: config.expose_high_risk,
    }
}

/// 由配置生成工具执行边界。
pub fn tool_limits(config: &LlmConfig) -> ToolLimits {
    ToolLimits {
        timeout: Duration::from_secs(config.tool_timeout_seconds),
        max_result_bytes: config.tool_result_max_bytes,
        concurrency: config.tool_concurrency,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_policy_follows_config() {
        let config = LlmConfig::default();
        assert!(!risk_policy(&config).expose_high_risk, "默认不暴露高危工具");
        let config = LlmConfig {
            expose_high_risk: true,
            ..LlmConfig::default()
        };
        assert!(risk_policy(&config).expose_high_risk);
    }

    #[test]
    fn tool_limits_follow_config() {
        let config = LlmConfig {
            tool_timeout_seconds: 5,
            tool_result_max_bytes: 1024,
            tool_concurrency: 2,
            ..LlmConfig::default()
        };
        let limits = tool_limits(&config);
        assert_eq!(limits.timeout, Duration::from_secs(5));
        assert_eq!(limits.max_result_bytes, 1024);
        assert_eq!(limits.concurrency, 2);
    }

    #[test]
    fn defaults_are_conservative() {
        let limits = ToolLimits::default();
        assert_eq!(limits.timeout, Duration::from_secs(20));
        assert_eq!(limits.max_result_bytes, 16 * 1024);
        assert_eq!(limits.concurrency, 4);
    }
}
