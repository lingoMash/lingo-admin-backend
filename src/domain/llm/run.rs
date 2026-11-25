//! 运行状态机与循环决策：纯函数，不连库、不做 I/O。
//!
//! 编排层（L3.2 起）每轮读库得到 [`RunSnapshot`]，先经 [`should_stop`] 判定硬上限，
//! 再由 [`decide_next`] 四选一决定下一步动作。

#![allow(dead_code)] // L3.2 起由 runner 驱动；契约先行，避免未接入前的未使用告警

use chrono::{DateTime, Utc};

use super::intent::{IntentHint, Relevance, is_relevant_completion};
use super::model::{Completion, ToolCall};

/// 一次 run 的生命周期状态，与 `llm_run.status` 落库值一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunStatus {
    /// 已入队，等待 worker 领取
    #[default]
    Queued,
    /// 已被领取，正在执行
    Running,
    /// 等待人工审批（高危工具）
    WaitingApproval,
    /// 正常完成
    Completed,
    /// 失败终止（含硬上限命中）
    Failed,
    /// 被取消
    Cancelled,
}

impl RunStatus {
    /// 落库值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// 从落库值还原；未知值返回 None。
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "waiting_approval" => Some(Self::WaitingApproval),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// 是否终态：终态不再被 worker 驱动。
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// run step 类别：一次模型调用或一次工具执行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// 一次模型调用
    ModelCall,
    /// 一次工具执行
    ToolExecute,
}

impl StepKind {
    /// 落库值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelCall => "model_call",
            Self::ToolExecute => "tool_execute",
        }
    }

    /// 从落库值还原；未知值返回 None。
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "model_call" => Some(Self::ModelCall),
            "tool_execute" => Some(Self::ToolExecute),
            _ => None,
        }
    }
}

/// 循环终止原因：9 种，决定 run 的终态与回执错误码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// 模型给出最终回复，正常结束
    Completed,
    /// 用户取消
    Cancelled,
    /// 超过截止时间
    Deadline,
    /// 超过最大步数
    MaxSteps,
    /// 超过最大工具调用次数
    MaxToolCalls,
    /// 超过单 run token 上限
    TokenBudget,
    /// 同一工具同参数重复调用超限
    RepeatedToolCall,
    /// 模型连续空输出超限
    EmptyOutput,
    /// 动作意图下回复始终与意图不匹配（重试后仍不相关）
    IrrelevantContent,
}

impl StopReason {
    /// 落库与日志值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Deadline => "deadline",
            Self::MaxSteps => "max_steps",
            Self::MaxToolCalls => "max_tool_calls",
            Self::TokenBudget => "token_budget",
            Self::RepeatedToolCall => "repeated_tool_call",
            Self::EmptyOutput => "empty_output",
            Self::IrrelevantContent => "irrelevant_content",
        }
    }

    /// 该停止原因对应的 run 终态。
    pub fn status(self) -> RunStatus {
        match self {
            Self::Completed => RunStatus::Completed,
            Self::Cancelled => RunStatus::Cancelled,
            _ => RunStatus::Failed,
        }
    }
}

/// 单 run 的硬上限；`0` 表示不限。
#[derive(Debug, Clone, Copy)]
pub struct RunLimits {
    /// 最大 step 数
    pub max_steps: u32,
    /// 最大工具调用次数
    pub max_tool_calls: u32,
    /// 单 run 输入 + 输出 token 上限
    pub max_total_tokens: i64,
    /// 同一工具同参数允许的连续重复次数
    pub max_repeated_tool_calls: u32,
    /// 允许的连续空输出次数
    pub max_empty_outputs: u32,
    /// 不相关回复允许的重试次数
    pub max_retry_prompt: u8,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            max_steps: 24,
            max_tool_calls: 48,
            max_total_tokens: 200_000,
            max_repeated_tool_calls: 3,
            max_empty_outputs: 2,
            max_retry_prompt: 1,
        }
    }
}

/// 每轮循环读库得到的运行快照：持久化事实 + 当轮观测时间 + 理解层结果。
#[derive(Debug, Clone)]
pub struct RunSnapshot {
    /// run id
    pub run_id: i64,
    /// 当前状态
    pub status: RunStatus,
    /// 已完成的 step 数
    pub step_count: u32,
    /// 已执行的工具调用次数
    pub tool_call_count: u32,
    /// 累计输入 token
    pub input_tokens: i64,
    /// 累计输出 token
    pub output_tokens: i64,
    /// 调用方是否已请求取消（持久化事实）
    pub cancel_requested: bool,
    /// 截止时间；None 表示不限
    pub deadline_at: Option<DateTime<Utc>>,
    /// 同一工具同参数的连续重复次数
    pub repeated_tool_calls: u32,
    /// 模型连续空输出次数
    pub empty_outputs: u32,
    /// 本轮观测时间：用于判定截止时间，保证纯函数可测
    pub now: DateTime<Utc>,
    /// 本轮理解层输出
    pub intent: IntentHint,
}

impl RunSnapshot {
    /// 累计 token 数。
    pub fn total_tokens(&self) -> i64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// step 落库后的累计计数：来自 run 行的权威值，用于覆盖内存快照。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunCounters {
    /// 已完成 step 数
    pub step_count: u32,
    /// 已执行工具调用次数
    pub tool_call_count: u32,
    /// 累计输入 token
    pub input_tokens: i64,
    /// 累计输出 token
    pub output_tokens: i64,
}

/// 已执行的工具结果：按 `call.id` 与模型给出的工具调用对应。
#[derive(Debug, Clone)]
pub struct ToolResult {
    /// 对应的工具调用
    pub call: ToolCall,
    /// 回填给模型的输出（已按字节上限截断）
    pub output: String,
}

/// 一次已完成的工具轮次：模型给出的调用与对应结果。
///
/// 用于在下一轮模型调用时还原 `assistant(tool_calls)` 与 `tool(response)` 消息，
/// 不改变会话消息模型（`ChatMessage` 只承载角色与正文）。
#[derive(Debug, Clone, Default)]
pub struct ToolRound {
    /// 本轮各调用的执行结果
    pub results: Vec<ToolResult>,
}

/// 决策层四选一结果。
#[derive(Debug, Clone, PartialEq)]
pub enum NextAction {
    /// 调用模型（下一轮）
    CallModel,
    /// 执行尚未落地的工具调用
    ExecuteTools(Vec<ToolCall>),
    /// 结束本次 run
    Finish(StopReason),
    /// 回复与意图不相关：重装配系统提示后重试一次
    RetryWithPrompt,
}

/// 硬上限检查：任一命中即应终止；返回最先命中的原因。
///
/// 只做上限与取消判定，不判断「正常完成」——完成由 [`decide_next`] 给出。
pub fn should_stop(snapshot: &RunSnapshot, limits: &RunLimits) -> Option<StopReason> {
    if snapshot.cancel_requested || snapshot.status == RunStatus::Cancelled {
        return Some(StopReason::Cancelled);
    }
    if snapshot
        .deadline_at
        .is_some_and(|deadline| snapshot.now >= deadline)
    {
        return Some(StopReason::Deadline);
    }
    if limits.max_steps > 0 && snapshot.step_count >= limits.max_steps {
        return Some(StopReason::MaxSteps);
    }
    if limits.max_tool_calls > 0 && snapshot.tool_call_count >= limits.max_tool_calls {
        return Some(StopReason::MaxToolCalls);
    }
    if limits.max_total_tokens > 0 && snapshot.total_tokens() >= limits.max_total_tokens {
        return Some(StopReason::TokenBudget);
    }
    if limits.max_repeated_tool_calls > 0
        && snapshot.repeated_tool_calls >= limits.max_repeated_tool_calls
    {
        return Some(StopReason::RepeatedToolCall);
    }
    if limits.max_empty_outputs > 0 && snapshot.empty_outputs >= limits.max_empty_outputs {
        return Some(StopReason::EmptyOutput);
    }
    None
}

/// 核心决策函数：状态 + 上一轮模型输出 + 已收集工具结果 → 下一步动作。
///
/// 判定顺序：
/// 1. 硬上限命中 → `Finish`；
/// 2. 尚无模型输出 → `CallModel`；
/// 3. 模型给出工具调用且仍有未执行的调用 → `ExecuteTools`（只执行缺失的部分）；
/// 4. 工具结果已齐 → `CallModel`，把结果回填给模型；
/// 5. 无工具调用：空输出交给连续空输出上限兜底后继续 `CallModel`；
/// 6. 动作意图但回复不相关 → 重试一次，仍不相关则 `Finish(IrrelevantContent)`；
/// 7. 其余 → `Finish(Completed)`。
pub fn decide_next(
    snapshot: &RunSnapshot,
    completion: Option<&Completion>,
    tool_results: &[ToolResult],
    limits: &RunLimits,
    retry_prompt_count: u8,
) -> NextAction {
    if let Some(reason) = should_stop(snapshot, limits) {
        return NextAction::Finish(reason);
    }

    let Some(completion) = completion else {
        return NextAction::CallModel;
    };

    if !completion.tool_calls.is_empty() {
        let pending: Vec<ToolCall> = completion
            .tool_calls
            .iter()
            .filter(|call| !tool_results.iter().any(|result| result.call.id == call.id))
            .cloned()
            .collect();
        if pending.is_empty() {
            // 结果已齐：回填给模型，由模型决定下一步
            return NextAction::CallModel;
        }
        return NextAction::ExecuteTools(pending);
    }

    if completion.content.trim().is_empty() {
        // 空输出不立即判死：连续空输出达到上限时由 should_stop 终止
        return NextAction::CallModel;
    }

    match is_relevant_completion(&snapshot.intent, completion) {
        Relevance::Irrelevant if retry_prompt_count < limits.max_retry_prompt => {
            NextAction::RetryWithPrompt
        }
        Relevance::Irrelevant => NextAction::Finish(StopReason::IrrelevantContent),
        Relevance::Relevant => NextAction::Finish(StopReason::Completed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::llm::intent::understand_intent;

    fn snapshot() -> RunSnapshot {
        RunSnapshot {
            run_id: 1,
            status: RunStatus::Running,
            step_count: 0,
            tool_call_count: 0,
            input_tokens: 0,
            output_tokens: 0,
            cancel_requested: false,
            deadline_at: None,
            repeated_tool_calls: 0,
            empty_outputs: 0,
            now: Utc::now(),
            intent: IntentHint::default(),
        }
    }

    fn completion(content: &str) -> Completion {
        Completion {
            content: content.to_string(),
            ..Completion::default()
        }
    }

    fn tool_call(id: &str, name: &str) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            arguments: serde_json::json!({ "id": "1" }),
        }
    }

    #[test]
    fn status_and_step_kind_round_trip() {
        for status in [
            RunStatus::Queued,
            RunStatus::Running,
            RunStatus::WaitingApproval,
            RunStatus::Completed,
            RunStatus::Failed,
            RunStatus::Cancelled,
        ] {
            assert_eq!(RunStatus::from_db(status.as_str()), Some(status));
        }
        assert!(RunStatus::Completed.is_terminal());
        assert!(RunStatus::Cancelled.is_terminal());
        assert!(!RunStatus::Running.is_terminal());

        for kind in [StepKind::ModelCall, StepKind::ToolExecute] {
            assert_eq!(StepKind::from_db(kind.as_str()), Some(kind));
        }
        assert_eq!(StepKind::from_db("unknown"), None);
    }

    #[test]
    fn nine_stop_reasons_have_distinct_values_and_terminal_status() {
        let reasons = [
            StopReason::Completed,
            StopReason::Cancelled,
            StopReason::Deadline,
            StopReason::MaxSteps,
            StopReason::MaxToolCalls,
            StopReason::TokenBudget,
            StopReason::RepeatedToolCall,
            StopReason::EmptyOutput,
            StopReason::IrrelevantContent,
        ];
        assert_eq!(reasons.len(), 9);
        let mut labels: Vec<&str> = reasons.iter().map(|reason| reason.as_str()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), 9, "停止原因的落库值必须唯一");

        assert_eq!(StopReason::Completed.status(), RunStatus::Completed);
        assert_eq!(StopReason::Cancelled.status(), RunStatus::Cancelled);
        assert_eq!(StopReason::Deadline.status(), RunStatus::Failed);
        assert_eq!(StopReason::IrrelevantContent.status(), RunStatus::Failed);
    }

    #[test]
    fn should_stop_covers_every_hard_limit() {
        let limits = RunLimits::default();
        // 表驱动：构造命中条件，校验返回对应原因
        let cases: Vec<(RunSnapshot, StopReason)> = vec![
            (
                RunSnapshot {
                    cancel_requested: true,
                    ..snapshot()
                },
                StopReason::Cancelled,
            ),
            (
                RunSnapshot {
                    status: RunStatus::Cancelled,
                    ..snapshot()
                },
                StopReason::Cancelled,
            ),
            (
                RunSnapshot {
                    deadline_at: Some(Utc::now() - chrono::Duration::seconds(1)),
                    ..snapshot()
                },
                StopReason::Deadline,
            ),
            (
                RunSnapshot {
                    step_count: limits.max_steps,
                    ..snapshot()
                },
                StopReason::MaxSteps,
            ),
            (
                RunSnapshot {
                    tool_call_count: limits.max_tool_calls,
                    ..snapshot()
                },
                StopReason::MaxToolCalls,
            ),
            (
                RunSnapshot {
                    input_tokens: limits.max_total_tokens,
                    ..snapshot()
                },
                StopReason::TokenBudget,
            ),
            (
                RunSnapshot {
                    repeated_tool_calls: limits.max_repeated_tool_calls,
                    ..snapshot()
                },
                StopReason::RepeatedToolCall,
            ),
            (
                RunSnapshot {
                    empty_outputs: limits.max_empty_outputs,
                    ..snapshot()
                },
                StopReason::EmptyOutput,
            ),
        ];
        for (snap, expected) in cases {
            assert_eq!(should_stop(&snap, &limits), Some(expected));
        }
        assert_eq!(should_stop(&snapshot(), &limits), None);
    }

    #[test]
    fn zero_limits_mean_unbounded() {
        let limits = RunLimits {
            max_steps: 0,
            max_tool_calls: 0,
            max_total_tokens: 0,
            max_repeated_tool_calls: 0,
            max_empty_outputs: 0,
            max_retry_prompt: 0,
        };
        let snap = RunSnapshot {
            step_count: 999,
            tool_call_count: 999,
            input_tokens: 1_000_000,
            repeated_tool_calls: 9,
            empty_outputs: 9,
            ..snapshot()
        };
        assert_eq!(should_stop(&snap, &limits), None);
    }

    #[test]
    fn decides_call_model_without_previous_completion() {
        assert_eq!(
            decide_next(&snapshot(), None, &[], &RunLimits::default(), 0),
            NextAction::CallModel
        );
    }

    #[test]
    fn decides_execute_tools_for_pending_calls() {
        let completion = Completion {
            tool_calls: vec![tool_call("a", "user.list"), tool_call("b", "role.list")],
            ..Completion::default()
        };
        let results = [ToolResult {
            call: tool_call("a", "user.list"),
            output: "[]".to_string(),
        }];
        // 只执行尚未落地的调用：已完成的 a 不在待执行集合里
        match decide_next(
            &snapshot(),
            Some(&completion),
            &results,
            &RunLimits::default(),
            0,
        ) {
            NextAction::ExecuteTools(calls) => {
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].id, "b");
            }
            other => panic!("期望 ExecuteTools，实际 {other:?}"),
        }
    }

    #[test]
    fn decides_call_model_once_all_tool_results_arrive() {
        let completion = Completion {
            content: String::new(),
            tool_calls: vec![tool_call("a", "user.list")],
            ..Completion::default()
        };
        let results = [ToolResult {
            call: tool_call("a", "user.list"),
            output: "[]".to_string(),
        }];
        assert_eq!(
            decide_next(
                &snapshot(),
                Some(&completion),
                &results,
                &RunLimits::default(),
                0
            ),
            NextAction::CallModel
        );
    }

    #[test]
    fn empty_output_retries_until_limit() {
        let completion = completion("   ");
        assert_eq!(
            decide_next(
                &snapshot(),
                Some(&completion),
                &[],
                &RunLimits::default(),
                0
            ),
            NextAction::CallModel
        );
        let capped = RunSnapshot {
            empty_outputs: RunLimits::default().max_empty_outputs,
            ..snapshot()
        };
        assert_eq!(
            decide_next(&capped, Some(&completion), &[], &RunLimits::default(), 0),
            NextAction::Finish(StopReason::EmptyOutput)
        );
    }

    #[test]
    fn finishes_completed_when_reply_is_relevant() {
        assert_eq!(
            decide_next(
                &snapshot(),
                Some(&completion("今天的天气不错")),
                &[],
                &RunLimits::default(),
                0
            ),
            NextAction::Finish(StopReason::Completed)
        );
    }

    #[test]
    fn retries_once_then_fails_on_irrelevant_reply() {
        let snap = RunSnapshot {
            intent: understand_intent("删除用户 3"),
            ..snapshot()
        };
        let reply = completion("今天天气不错");
        assert_eq!(
            decide_next(&snap, Some(&reply), &[], &RunLimits::default(), 0),
            NextAction::RetryWithPrompt
        );
        assert_eq!(
            decide_next(&snap, Some(&reply), &[], &RunLimits::default(), 1),
            NextAction::Finish(StopReason::IrrelevantContent)
        );
    }

    #[test]
    fn hard_limit_wins_over_pending_tool_calls() {
        let limits = RunLimits {
            max_tool_calls: 2,
            ..RunLimits::default()
        };
        let snap = RunSnapshot {
            tool_call_count: 2,
            ..snapshot()
        };
        let completion = Completion {
            tool_calls: vec![tool_call("a", "user.list")],
            ..Completion::default()
        };
        assert_eq!(
            decide_next(&snap, Some(&completion), &[], &limits, 0),
            NextAction::Finish(StopReason::MaxToolCalls)
        );
    }
}
