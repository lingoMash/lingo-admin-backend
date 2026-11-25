//! 可观测性领域投影：成本换算纯函数与队列指标只读快照。
//!
//! 单价以「每百万 token 的微元数」表达，成本按整数运算向下取整，
//! 避免浮点在跨库聚合时出现尾差（规范 07）。

use super::model::TokenUsage;

/// 单价的计量基数：每百万 token。
pub const MICROS_PER_MILLION: i64 = 1_000_000;

/// 按输入 / 输出单价计算一次调用的成本（微元）。
///
/// 单价为负或 usage 为负时按 0 处理；结果按微元向下取整。
pub fn cost_micros(usage: &TokenUsage, price_input_micros: i64, price_output_micros: i64) -> i64 {
    let input = usage.input.max(0).saturating_mul(price_input_micros.max(0)) / MICROS_PER_MILLION;
    let output = usage
        .output
        .max(0)
        .saturating_mul(price_output_micros.max(0))
        / MICROS_PER_MILLION;
    input.saturating_add(output)
}

/// 队列健康度快照：按状态计数 + 重试 / 死信 / 领取延迟。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueMetrics {
    /// 排队中
    pub queued: i64,
    /// 执行中
    pub running: i64,
    /// 等待人工审批
    pub waiting_approval: i64,
    /// 正常完成
    pub completed: i64,
    /// 失败（含死信）
    pub failed: i64,
    /// 已取消
    pub cancelled: i64,
    /// 死信：领取次数达到上限仍失败的运行
    pub dead_letters: i64,
    /// 重试次数：累计 `attempt - 1`
    pub retries: i64,
    /// 领取延迟均值（毫秒）：`started_at - created_at`
    pub claim_latency_avg_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: i64, output: i64) -> TokenUsage {
        TokenUsage {
            input,
            output,
            total: input.saturating_add(output),
        }
    }

    #[test]
    fn cost_follows_per_million_prices() {
        // 输入 0.5 元 / 百万 token、输出 2 元 / 百万 token（按微元表达）
        let price_in = 500_000;
        let price_out = 2_000_000;
        assert_eq!(
            cost_micros(&usage(1_000_000, 0), price_in, price_out),
            500_000
        );
        assert_eq!(
            cost_micros(&usage(0, 1_000_000), price_in, price_out),
            2_000_000
        );
        assert_eq!(cost_micros(&usage(1_000, 500), price_in, price_out), 1_500);
    }

    #[test]
    fn zero_and_negative_prices_cost_nothing() {
        assert_eq!(cost_micros(&usage(1000, 1000), 0, 0), 0);
        assert_eq!(cost_micros(&usage(1000, 1000), -1, -1), 0);
        assert_eq!(cost_micros(&usage(-10, -10), 500_000, 2_000_000), 0);
    }

    #[test]
    fn large_usage_does_not_overflow() {
        let cost = cost_micros(&usage(i64::MAX, i64::MAX), i64::MAX, i64::MAX);
        // 乘法走饱和，除以百万后两侧相加仍不溢出
        assert_eq!(cost, (i64::MAX / MICROS_PER_MILLION) * 2);
    }
}
