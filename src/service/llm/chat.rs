//! 运行参数映射：把 `[llm]` 配置收敛成单 run 的循环上限。
//!
//! 上下文装配已收敛到 [`super::context`]，本模块只保留配置到领域值的转换。

use crate::config::LlmConfig;
use crate::domain::llm::RunLimits;

/// 由 `[llm]` 配置生成单 run 上限；未配置的循环项沿用领域默认值。
pub fn run_limits(config: &LlmConfig) -> RunLimits {
    RunLimits {
        max_steps: config.max_steps,
        max_tool_calls: config.max_tool_calls,
        max_total_tokens: config.max_total_tokens,
        ..RunLimits::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_limits_follow_config_and_keep_domain_defaults() {
        let config = LlmConfig {
            max_steps: 5,
            max_tool_calls: 6,
            max_total_tokens: 7,
            ..LlmConfig::default()
        };
        let limits = run_limits(&config);
        assert_eq!(limits.max_steps, 5);
        assert_eq!(limits.max_tool_calls, 6);
        assert_eq!(limits.max_total_tokens, 7);
        // 未进入配置的循环项保持领域默认
        let defaults = RunLimits::default();
        assert_eq!(
            limits.max_repeated_tool_calls,
            defaults.max_repeated_tool_calls
        );
        assert_eq!(limits.max_empty_outputs, defaults.max_empty_outputs);
        assert_eq!(limits.max_retry_prompt, defaults.max_retry_prompt);
    }
}
