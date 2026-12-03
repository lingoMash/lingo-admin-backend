//! 运行状态机与循环决策：纯函数，不连库、不做 I/O。
//!
//! 编排层（L3.2 起）每轮读库得到 [`RunSnapshot`]，先经 [`should_stop`] 判定硬上限，
//! 再由 [`decide_next`] 四选一决定下一步动作。

#![allow(dead_code)] // L3.2 起由 runner 驱动；契约先行，避免未接入前的未使用告警

use chrono::{DateTime, Utc};

use super::intent::{IntentHint, Relevance, is_relevant_completion};
use super::model::{Completion, TokenUsage, ToolCall, estimate_text_tokens};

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

impl ToolResult {
    /// 失败输出以固定标签开头；用于剪枝时保留错误信息。
    pub fn is_error(&self) -> bool {
        const ERROR_PREFIXES: &[&str] = &[
            "参数错：",
            "权限错：",
            "下游错：",
            "超时：",
            "工具不可用：",
            "工具执行失败：",
        ];
        ERROR_PREFIXES
            .iter()
            .any(|prefix| self.output.starts_with(prefix))
    }
}

/// 工具结果剪枝预算：单条、总量与轮次数三重上限。
#[derive(Debug, Clone, Copy)]
pub struct ToolResultBudget {
    /// 单条结果 token 上限
    pub max_result_tokens: usize,
    /// 全部工具结果 token 上限
    pub total_tokens: usize,
    /// 最多保留的完整轮次数
    pub max_rounds: usize,
}

/// 剪枝结果：保留的轮次与丢弃 / 截断统计。
#[derive(Debug, Clone, Default)]
pub struct ToolRoundPrune {
    /// 保留的工具轮次（按时间正序）
    pub rounds: Vec<ToolRound>,
    /// 被丢弃的轮次数
    pub dropped_rounds: usize,
    /// 被截断的结果条数
    pub truncated_results: usize,
}

/// 剪枝工具轮次：保留最新轮次，单条 head + tail，错误信息优先保留。
///
/// - 最新轮次必定保留，即使超出总量；
/// - 超出轮次数上限时，额外保留最多一轮最近的错误轮次；
/// - 只剪裁发给模型的副本，不改 run 状态里已落库的结果。
pub fn prune_tool_rounds(rounds: &[ToolRound], budget: ToolResultBudget) -> ToolRoundPrune {
    let per_result = budget.max_result_tokens.max(1);
    let total_cap = budget.total_tokens.max(1);
    let max_rounds = budget.max_rounds.max(1);
    let mut kept: Vec<ToolRound> = Vec::new();
    let mut total = 0usize;
    let mut dropped_rounds = 0usize;
    let mut truncated_results = 0usize;
    let mut error_kept = false;
    for round in rounds.iter().rev() {
        if round.results.is_empty() {
            continue;
        }
        let mut truncated = 0usize;
        let results: Vec<ToolResult> = round
            .results
            .iter()
            .map(|result| {
                // 错误信息给双倍预算，避免把排查线索截掉
                let cap = if result.is_error() {
                    per_result.saturating_mul(2)
                } else {
                    per_result
                };
                let output = truncate_head_tail(&result.output, cap);
                if output != result.output {
                    truncated += 1;
                }
                ToolResult {
                    call: result.call.clone(),
                    output,
                }
            })
            .collect();
        let has_error = round.results.iter().any(|result| result.is_error());
        let round_tokens: usize = results
            .iter()
            .map(|result| {
                usize::try_from(estimate_text_tokens(&result.output)).unwrap_or(usize::MAX)
            })
            .sum();
        let over_count = kept.len() >= max_rounds;
        let over_total = !kept.is_empty() && total.saturating_add(round_tokens) > total_cap;
        // 轮次数已满但还未保留错误时，允许额外保留一轮最近的错误
        let extra_error = over_count && !over_total && has_error && !error_kept;
        if (over_count || over_total) && !extra_error {
            dropped_rounds = dropped_rounds.saturating_add(1);
            if over_total {
                break;
            }
            continue;
        }
        total = total.saturating_add(round_tokens);
        truncated_results = truncated_results.saturating_add(truncated);
        if has_error {
            error_kept = true;
        }
        kept.push(ToolRound { results });
    }
    kept.reverse();
    ToolRoundPrune {
        rounds: kept,
        dropped_rounds,
        truncated_results,
    }
}

/// 保留首尾、省略中间，避免长工具结果占满上下文。
fn truncate_head_tail(text: &str, max_tokens: usize) -> String {
    if max_tokens == 0 {
        return String::new();
    }
    if estimate_text_tokens(text) <= i64::try_from(max_tokens).unwrap_or(i64::MAX) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let marker_budget = 16usize.min(max_tokens.saturating_sub(1));
    let available = max_tokens.saturating_sub(marker_budget);
    let head_chars = (available * 3 / 4).max(1).min(chars.len());
    let tail_chars = available
        .saturating_sub(head_chars)
        .min(chars.len().saturating_sub(head_chars));
    let omitted = chars.len().saturating_sub(head_chars + tail_chars);
    if omitted == 0 {
        return text.to_string();
    }
    let head: String = chars.iter().take(head_chars).collect();
    let tail: String = chars.iter().skip(chars.len() - tail_chars).collect();
    format!("{head}\n（工具结果过长，已省略中间 {omitted} 字符）\n{tail}")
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
/// 3. 模型给出有效工具调用且仍有未执行的调用 → `ExecuteTools`（只执行缺失的部分；空名调用忽略）；
/// 4. 工具结果已齐 → `CallModel`，把结果回填给模型；
/// 5. 无工具调用：空输出交给连续空输出上限兜底后继续 `CallModel`；
/// 6. 动作意图且本轮未执行工具、回复也不相关 → 重试一次，仍不相关则 `Finish(IrrelevantContent)`；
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

    // 空名调用是模型 / 适配器噪声：不执行、不落 step、不占工具配额
    let valid_calls: Vec<ToolCall> = completion
        .tool_calls
        .iter()
        .filter(|call| !call.name.trim().is_empty())
        .cloned()
        .collect();
    if !valid_calls.is_empty() {
        let pending: Vec<ToolCall> = valid_calls
            .into_iter()
            .filter(|call| !tool_results.iter().any(|result| result.call.id == call.id))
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

    match is_relevant_completion(&snapshot.intent, completion, !tool_results.is_empty()) {
        Relevance::Irrelevant if retry_prompt_count < limits.max_retry_prompt => {
            NextAction::RetryWithPrompt
        }
        Relevance::Irrelevant => NextAction::Finish(StopReason::IrrelevantContent),
        Relevance::Relevant => NextAction::Finish(StopReason::Completed),
    }
}

/// 一次 run 的循环状态：决策输入、工具轮次与计数只在此处变更。
///
/// 编排层只负责 I/O（读库、调模型、执行工具、落库），状态推进与重置规则集中在这里，
/// 避免上一轮输出、工具结果与重试计数散落在调用方，重置时各清一半。
#[derive(Debug)]
pub struct RunState {
    snapshot: RunSnapshot,
    completion: Option<Completion>,
    tool_results: Vec<ToolResult>,
    rounds: Vec<ToolRound>,
    retry_prompt_count: u8,
    contract_retried: bool,
    retry_directive: Option<String>,
    last_tool_signature: Option<String>,
}

impl RunState {
    /// 以初始快照建立状态。
    pub fn new(snapshot: RunSnapshot) -> Self {
        Self {
            snapshot,
            completion: None,
            tool_results: Vec::new(),
            rounds: Vec::new(),
            retry_prompt_count: 0,
            contract_retried: false,
            retry_directive: None,
            last_tool_signature: None,
        }
    }

    /// 从已完成步骤还原：续跑时复用上一轮输出与工具轮次。
    pub fn restore(
        &mut self,
        completion: Option<Completion>,
        tool_results: Vec<ToolResult>,
        rounds: Vec<ToolRound>,
    ) {
        self.completion = completion;
        self.tool_results = tool_results;
        self.rounds = rounds;
    }

    /// 当前运行快照：计数的权威值来自 run 行。
    pub fn snapshot(&self) -> &RunSnapshot {
        &self.snapshot
    }

    /// 上一轮模型输出。
    pub fn completion(&self) -> Option<&Completion> {
        self.completion.as_ref()
    }

    /// 已完成工具轮次，供下一轮回填给模型。
    pub fn rounds(&self) -> &[ToolRound] {
        &self.rounds
    }

    /// 刷新当轮观测时间。
    pub fn tick(&mut self, now: DateTime<Utc>) {
        self.snapshot.now = now;
    }

    /// 以持久事实刷新取消与状态；其余计数保持当轮观测值。
    pub fn sync_persisted(&mut self, cancel_requested: bool, status: RunStatus) {
        self.snapshot.cancel_requested = cancel_requested;
        self.snapshot.status = status;
    }

    /// 决策：硬上限优先，其次按上一轮输出与工具结果四选一。
    pub fn decide(&self, limits: &RunLimits) -> NextAction {
        decide_next(
            &self.snapshot,
            self.completion.as_ref(),
            &self.tool_results,
            limits,
            self.retry_prompt_count,
        )
    }

    /// 进入纠偏重试：清空上一轮回复、工具结果与轮次，避免半轮结果进入下一轮。
    pub fn begin_retry(&mut self) {
        self.retry_prompt_count = self.retry_prompt_count.saturating_add(1);
        self.retry_directive = None;
        self.completion = None;
        self.tool_results.clear();
        self.rounds.clear();
    }

    /// 是否已触发纠偏重试：决定系统提示是否追加纠偏指令。
    pub fn retry_requested(&self) -> bool {
        self.retry_prompt_count > 0
    }

    /// 输出契约失败后是否还能纠偏一次。
    pub fn can_retry_contract(&self) -> bool {
        !self.contract_retried
    }

    /// 进入输出契约纠偏重试：只允许一次，并带上校验摘要。
    pub fn begin_contract_retry(&mut self, error: String) {
        self.contract_retried = true;
        self.retry_directive = Some(contract_retry_directive(&error));
        self.completion = None;
        self.tool_results.clear();
        self.rounds.clear();
    }

    /// 当前重试附带的纠偏指令；无则返回 None。
    pub fn retry_directive(&self) -> Option<&str> {
        self.retry_directive.as_deref()
    }

    /// 记录一次模型输出：更新连续空输出计数并保存本轮结果。
    pub fn record_model_output(&mut self, completion: Completion) {
        // 只有「既无正文也无有效工具调用」才算空输出；空名调用不构成有效动作
        let has_valid_tool_call = completion
            .tool_calls
            .iter()
            .any(|call| !call.name.trim().is_empty());
        if completion.content.trim().is_empty() && !has_valid_tool_call {
            self.snapshot.empty_outputs = self.snapshot.empty_outputs.saturating_add(1);
        } else {
            self.snapshot.empty_outputs = 0;
        }
        self.completion = Some(completion);
    }

    /// 记录一批工具执行：更新重复调用计数，并把结果与轮次并入状态。
    pub fn record_tool_batch(&mut self, calls: &[ToolCall], results: Vec<ToolResult>) {
        let signature = tool_signature(calls);
        self.snapshot.repeated_tool_calls =
            if self.last_tool_signature.as_deref() == Some(signature.as_str()) {
                self.snapshot.repeated_tool_calls.saturating_add(1)
            } else {
                1
            };
        self.last_tool_signature = Some(signature);
        self.tool_results.extend(results.iter().cloned());
        self.rounds.push(ToolRound { results });
    }

    /// 用 run 行的权威计数覆盖快照。
    pub fn apply_counters(&mut self, counters: RunCounters) {
        self.snapshot.step_count = counters.step_count;
        self.snapshot.tool_call_count = counters.tool_call_count;
        self.snapshot.input_tokens = counters.input_tokens;
        self.snapshot.output_tokens = counters.output_tokens;
    }

    /// 无运行仓储或步骤落库失败时：按本地计数推进一次工具步骤。
    pub fn count_local_tool_step(&mut self) {
        self.snapshot.tool_call_count = self.snapshot.tool_call_count.saturating_add(1);
        self.snapshot.step_count = self.snapshot.step_count.saturating_add(1);
    }

    /// 无运行仓储或步骤落库失败时：按本地计数推进一次模型步骤。
    pub fn count_local_model_step(&mut self, usage: &TokenUsage) {
        self.snapshot.step_count = self.snapshot.step_count.saturating_add(1);
        self.snapshot.input_tokens = self.snapshot.input_tokens.saturating_add(usage.input);
        self.snapshot.output_tokens = self.snapshot.output_tokens.saturating_add(usage.output);
    }
}

/// 输出契约纠偏指令：明确要求只输出 JSON，并附校验摘要。
fn contract_retry_directive(error: &str) -> String {
    format!(
        "上一次回复不符合输出契约：{error}。请只输出符合约定 JSON Schema 的 JSON，不要添加解释或代码围栏。"
    )
}

/// 工具调用批次签名：同工具同参数视为重复。
fn tool_signature(calls: &[ToolCall]) -> String {
    calls
        .iter()
        .map(|call| format!("{}:{}", call.name, call.arguments))
        .collect::<Vec<_>>()
        .join("|")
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
    fn begin_retry_clears_previous_outputs_and_rounds() {
        let mut state = RunState::new(snapshot());
        let call = tool_call("a", "user.list");
        state.restore(
            Some(Completion {
                tool_calls: vec![call.clone()],
                ..Completion::default()
            }),
            vec![ToolResult {
                call: call.clone(),
                output: "[]".to_string(),
            }],
            vec![ToolRound {
                results: vec![ToolResult {
                    call,
                    output: "[]".to_string(),
                }],
            }],
        );

        assert!(!state.retry_requested());
        state.begin_retry();

        assert!(state.retry_requested(), "重试计数应推进");
        assert!(state.completion().is_none(), "上一轮回复应丢弃");
        assert!(state.rounds().is_empty(), "工具轮次应清空");
        assert_eq!(state.decide(&RunLimits::default()), NextAction::CallModel);
    }

    #[test]
    fn repeated_tool_batches_increment_and_reset_on_change() {
        let mut state = RunState::new(snapshot());
        let first = vec![tool_call("a", "user.list")];
        let second = vec![tool_call("b", "role.list")];

        state.record_tool_batch(&first, results(&first));
        assert_eq!(state.snapshot().repeated_tool_calls, 1);
        state.record_tool_batch(&first, results(&first));
        assert_eq!(state.snapshot().repeated_tool_calls, 2);
        // 换一批调用后重复计数回到起点
        state.record_tool_batch(&second, results(&second));
        assert_eq!(state.snapshot().repeated_tool_calls, 1);
        assert_eq!(state.rounds().len(), 3);
    }

    #[test]
    fn empty_outputs_count_consecutively_and_reset_on_success() {
        let mut state = RunState::new(snapshot());
        state.record_model_output(Completion::default());
        state.record_model_output(Completion::default());
        assert_eq!(state.snapshot().empty_outputs, 2);
        state.record_model_output(completion("已有结果"));
        assert_eq!(state.snapshot().empty_outputs, 0);
        assert_eq!(
            state.completion().map(|item| item.content.as_str()),
            Some("已有结果")
        );
    }

    fn results(calls: &[ToolCall]) -> Vec<ToolResult> {
        calls
            .iter()
            .map(|call| ToolResult {
                call: call.clone(),
                output: "[]".to_string(),
            })
            .collect()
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
    fn ignores_empty_name_tool_calls() {
        let completion = Completion {
            tool_calls: vec![
                tool_call("a", "user.list"),
                tool_call("call_0", ""),
                tool_call("call_1", "   "),
            ],
            ..Completion::default()
        };
        // 空名与纯空白名都不是有效调用：只执行正常的 user.list
        match decide_next(
            &snapshot(),
            Some(&completion),
            &[],
            &RunLimits::default(),
            0,
        ) {
            NextAction::ExecuteTools(calls) => {
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].id, "a");
            }
            other => panic!("期望 ExecuteTools，实际 {other:?}"),
        }
    }

    #[test]
    fn calls_model_when_only_invalid_tool_calls_remain() {
        let completion = Completion {
            tool_calls: vec![tool_call("call_0", "")],
            ..Completion::default()
        };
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
    }

    #[test]
    fn ignores_invalid_tool_calls_after_valid_results_arrive() {
        let completion = Completion {
            tool_calls: vec![tool_call("a", "user.list"), tool_call("call_0", "")],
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
    fn invalid_tool_calls_count_as_empty_outputs() {
        let mut state = RunState::new(snapshot());
        state.record_model_output(Completion {
            tool_calls: vec![tool_call("call_0", "")],
            ..Completion::default()
        });
        assert_eq!(state.snapshot().empty_outputs, 1);

        state.record_model_output(Completion {
            tool_calls: vec![tool_call("a", "user.list")],
            ..Completion::default()
        });
        assert_eq!(state.snapshot().empty_outputs, 0, "有效工具调用应清零");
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
    fn executed_tool_results_skip_irrelevant_keyword_check() {
        let snap = RunSnapshot {
            intent: understand_intent("删除用户 3"),
            ..snapshot()
        };
        let reply = completion("今天天气不错");
        let results = vec![ToolResult {
            call: tool_call("call-1", "user.list"),
            output: "[]".to_string(),
        }];
        assert_eq!(
            decide_next(&snap, Some(&reply), &results, &RunLimits::default(), 0),
            NextAction::Finish(StopReason::Completed),
            "已执行工具时，最终总结不应再按关键词判为不相关"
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

    fn tool_round(id: &str, output: &str) -> ToolRound {
        ToolRound {
            results: vec![ToolResult {
                call: tool_call(id, "user.list"),
                output: output.to_string(),
            }],
        }
    }

    #[test]
    fn prunes_old_tool_rounds_when_total_exceeded() {
        let rounds = vec![
            tool_round("old", &"旧".repeat(100)),
            tool_round("new", &"新".repeat(100)),
        ];
        let pruned = prune_tool_rounds(
            &rounds,
            ToolResultBudget {
                max_result_tokens: 200,
                total_tokens: 120,
                max_rounds: 8,
            },
        );
        assert_eq!(pruned.rounds.len(), 1);
        assert_eq!(pruned.rounds[0].results[0].call.id, "new");
        assert_eq!(pruned.dropped_rounds, 1);
    }

    #[test]
    fn keeps_only_latest_rounds_by_count() {
        let rounds: Vec<ToolRound> = (0..5)
            .map(|index| tool_round(&format!("r{index}"), "[]"))
            .collect();
        let pruned = prune_tool_rounds(
            &rounds,
            ToolResultBudget {
                max_result_tokens: 100,
                total_tokens: 1000,
                max_rounds: 2,
            },
        );
        assert_eq!(pruned.rounds.len(), 2);
        assert_eq!(pruned.rounds[0].results[0].call.id, "r3");
        assert_eq!(pruned.rounds[1].results[0].call.id, "r4");
        assert_eq!(pruned.dropped_rounds, 3);
    }

    #[test]
    fn keeps_one_recent_error_beyond_round_limit() {
        let rounds = vec![
            tool_round("err", "下游错：权限不足"),
            tool_round("ok1", "[]"),
            tool_round("ok2", "[]"),
        ];
        let pruned = prune_tool_rounds(
            &rounds,
            ToolResultBudget {
                max_result_tokens: 100,
                total_tokens: 1000,
                max_rounds: 1,
            },
        );
        assert_eq!(pruned.rounds.len(), 2, "最近错误额外保留一轮");
        assert_eq!(pruned.rounds[0].results[0].call.id, "err");
        assert_eq!(pruned.rounds[1].results[0].call.id, "ok2");
        assert_eq!(pruned.dropped_rounds, 1);
    }

    #[test]
    fn truncates_long_tool_result_head_and_tail() {
        let rounds = vec![tool_round("a", &"中".repeat(200))];
        let pruned = prune_tool_rounds(
            &rounds,
            ToolResultBudget {
                max_result_tokens: 40,
                total_tokens: 1000,
                max_rounds: 8,
            },
        );
        let output = &pruned.rounds[0].results[0].output;
        assert!(output.contains("工具结果过长"));
        assert!(output.starts_with('中'));
        assert!(output.ends_with('中'));
        assert!(estimate_text_tokens(output) < 80, "应显著小于原文");
        assert_eq!(pruned.truncated_results, 1);
    }

    #[test]
    fn recognizes_error_output_and_keeps_newest_over_budget() {
        let error = ToolResult {
            call: tool_call("a", "user.list"),
            output: "下游错：权限不足".to_string(),
        };
        assert!(error.is_error());
        let ok = ToolResult {
            call: tool_call("b", "user.list"),
            output: "[]".to_string(),
        };
        assert!(!ok.is_error());

        let pruned = prune_tool_rounds(
            &[tool_round("a", &"中".repeat(200))],
            ToolResultBudget {
                max_result_tokens: 400,
                total_tokens: 10,
                max_rounds: 8,
            },
        );
        assert_eq!(pruned.rounds.len(), 1, "最新一轮即使超总量也必须保留");
    }
}
