//! 运行与步骤仓储端口：run 表即队列，step 表保存已完成步骤以支持续跑。
//!
//! 约束：
//! - 运行读取不做用户范围过滤，调用方必须先校验会话归属；
//! - step 序号由仓储在事务内分配，`(run_id, seq)` 唯一保证幂等；
//! - 续跑只依赖 [`StoredStep`]，不重放已成功的工具调用。

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::domain::scope::ScopeCondition;

use super::intent::IntentHint;
use super::model::{Completion, ModelError, ToolCall};
use super::observability::QueueMetrics;
use super::query::{RunQuery, RunStepDetail, RunSummary, RunSummaryPage, UsageQuery, UsageSummary};
use super::run::{
    RunCounters, RunLimits, RunSnapshot, RunStatus, StepKind, StopReason, ToolResult, ToolRound,
};

/// 运行记录：`llm_run` 的读写投影。
#[derive(Debug, Clone)]
pub struct RunRecord {
    /// 运行 id
    pub id: i64,
    /// 所属会话 id
    pub conversation_id: i64,
    /// 发起用户 id
    pub user_id: i64,
    /// 发起用户所属部门 id；用于用量按部门聚合
    #[allow(dead_code)] // 持久化投影字段：当前仅测试断言读取，部门用量展示接入后移除豁免
    pub dept_id: Option<i64>,
    /// 当前状态
    pub status: RunStatus,
    /// 已完成 step 数
    pub step_count: u32,
    /// 已执行工具调用次数
    pub tool_call_count: u32,
    /// 累计输入 token
    pub input_tokens: i64,
    /// 累计输出 token
    pub output_tokens: i64,
    /// 累计成本（微元）
    #[allow(dead_code)] // 持久化投影字段：当前仅测试断言读取，成本展示接入后移除豁免
    pub cost_micros: i64,
    /// 追踪标识：串起 run、模型调用与工具执行
    pub trace_id: Option<String>,
    /// 创建时的最大 step 数
    pub max_steps: u32,
    /// 创建时的最大工具调用次数
    pub max_tool_calls: u32,
    /// 截止时间
    pub deadline_at: Option<DateTime<Utc>>,
    /// 是否已请求取消
    pub cancel_requested: bool,
    /// 最近一次失败原因；用于工作记忆与重试说明
    pub last_error: Option<String>,
    /// 已领取次数
    #[allow(dead_code)] // 持久化投影字段：当前仅测试断言读取，重试展示接入后移除豁免
    pub attempt: u32,
    /// 固定的提示词版本（sys_prompt_history.id）；为空表示使用配置兜底
    pub prompt_version_id: Option<i64>,
    /// 固定的 Agent id；旧 run 为空
    #[allow(dead_code)] // 持久化投影字段：旧 run 回溯排查预留
    pub agent_id: Option<i64>,
    /// 固定的 Agent 版本 id；旧 run 为空
    pub agent_version_id: Option<i64>,
    /// 调用者界面语言（BCP 47）；重试与恢复时据此保持回答语言一致
    pub locale: Option<String>,
}

impl RunRecord {
    /// 转为决策层快照；`now` 与理解层结果由调用方带入。
    pub fn snapshot(&self, now: DateTime<Utc>, intent: IntentHint) -> RunSnapshot {
        RunSnapshot {
            run_id: self.id,
            status: self.status,
            step_count: self.step_count,
            tool_call_count: self.tool_call_count,
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            cancel_requested: self.cancel_requested,
            deadline_at: self.deadline_at,
            repeated_tool_calls: 0,
            empty_outputs: 0,
            now,
            intent,
        }
    }

    /// 以记录中的上限快照覆盖配置上限：续跑时沿用创建时的判定口径。
    pub fn apply_limits(&self, limits: RunLimits) -> RunLimits {
        RunLimits {
            max_steps: self.max_steps,
            max_tool_calls: self.max_tool_calls,
            ..limits
        }
    }
}

/// 新建运行：上限在建表时快照，避免运行中改配置导致判定口径漂移。
#[derive(Debug, Clone)]
pub struct NewRun {
    /// 所属会话 id
    pub conversation_id: i64,
    /// 发起用户 id
    pub user_id: i64,
    /// 发起用户所属部门 id；用于用量按部门聚合
    pub dept_id: Option<i64>,
    /// 最大 step 数
    pub max_steps: u32,
    /// 最大工具调用次数
    pub max_tool_calls: u32,
    /// 最大领取次数：超过后进死信
    pub max_attempts: u32,
    /// 截止时间
    pub deadline_at: Option<DateTime<Utc>>,
    /// 固定的提示词版本（sys_prompt_history.id）；为空表示使用配置兜底
    pub prompt_version_id: Option<i64>,
    /// 固定的 Agent id；为空表示旧路径
    pub agent_id: Option<i64>,
    /// 固定的 Agent 版本 id；为空表示旧路径
    pub agent_version_id: Option<i64>,
    /// 调用者界面语言（BCP 47）；为空表示不追加回答语言约束
    pub locale: Option<String>,
}

/// 待写入的步骤：序号与计数由仓储在同一事务内分配。
#[derive(Debug, Clone)]
pub struct StepInput {
    /// 步骤类别
    pub kind: StepKind,
    /// 请求快照
    pub request: Option<Value>,
    /// 响应快照
    pub response: Option<Value>,
    /// 失败原因
    pub error: Option<String>,
    /// 模型标识
    pub model: Option<String>,
    /// 本次输入 token
    pub input_tokens: i64,
    /// 本次输出 token
    pub output_tokens: i64,
    /// 本次成本（微元）
    pub cost_micros: i64,
    /// 本次耗时
    pub latency_ms: Option<i64>,
    /// 流式首包耗时（毫秒）：模型调用专用
    pub first_token_ms: Option<i64>,
    /// 上下文装配元数据：段 token、记忆/摘要/工作记忆标记
    pub context_meta: Option<Value>,
}

impl StepInput {
    /// 一次成功的模型调用。
    pub fn model_call(completion: &Completion, model: &str, latency_ms: i64) -> Self {
        Self {
            kind: StepKind::ModelCall,
            request: None,
            response: Some(json!({
                "content": completion.content,
                "reasoning": completion.reasoning,
                "toolCalls": completion.tool_calls.iter().map(|call| json!({
                    "id": call.id,
                    "name": call.name,
                    "arguments": call.arguments,
                })).collect::<Vec<_>>(),
                "finishReason": completion.finish_reason,
            })),
            error: None,
            model: Some(model.to_string()),
            input_tokens: completion.usage.input,
            output_tokens: completion.usage.output,
            cost_micros: 0,
            latency_ms: Some(latency_ms),
            first_token_ms: None,
            context_meta: None,
        }
    }

    /// 一次失败的模型调用：保留错误供续跑判定与排障。
    pub fn model_failure(error: &ModelError, model: &str, latency_ms: i64) -> Self {
        Self {
            kind: StepKind::ModelCall,
            request: None,
            response: None,
            error: Some(error.message.clone()),
            model: Some(model.to_string()),
            input_tokens: 0,
            output_tokens: 0,
            cost_micros: 0,
            latency_ms: Some(latency_ms),
            first_token_ms: None,
            context_meta: None,
        }
    }

    /// 一次工具执行结果。
    pub fn tool_execute(result: &ToolResult) -> Self {
        Self {
            kind: StepKind::ToolExecute,
            request: Some(json!({
                "callId": result.call.id,
                "name": result.call.name,
                "arguments": result.call.arguments,
            })),
            response: Some(json!({
                "callId": result.call.id,
                "name": result.call.name,
                "arguments": result.call.arguments,
                "output": result.output,
            })),
            error: None,
            model: None,
            input_tokens: 0,
            output_tokens: 0,
            cost_micros: 0,
            latency_ms: None,
            first_token_ms: None,
            context_meta: None,
        }
    }

    /// 附上成本与首包耗时：单价由配置给出，编排层算好后写入 step。
    pub fn with_cost(mut self, cost_micros: i64, first_token_ms: Option<i64>) -> Self {
        self.cost_micros = cost_micros;
        self.first_token_ms = first_token_ms;
        self
    }

    /// 附上上下文装配元数据：只记结构与估算，不记正文。
    pub fn with_context_meta(mut self, meta: Value) -> Self {
        self.context_meta = Some(meta);
        self
    }
}

/// 已落库步骤：续跑只需要类别、响应与失败原因。
///
/// `seq` 与 `error` 保留用于排障回放，当前重建逻辑只读取 `kind` / `response`。
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct StoredStep {
    /// 运行内序号
    pub seq: u32,
    /// 步骤类别
    pub kind: StepKind,
    /// 执行状态（succeeded / failed）
    pub status: String,
    /// 实际模型标识
    pub model: Option<String>,
    /// 本次输入 token
    pub input_tokens: i64,
    /// 本次输出 token
    pub output_tokens: i64,
    /// 本次成本（微元）
    pub cost_micros: i64,
    /// 本次耗时
    pub latency_ms: Option<i64>,
    /// 流式首包耗时
    pub first_token_ms: Option<i64>,
    /// 响应快照
    pub response: Option<Value>,
    /// 失败原因
    pub error: Option<String>,
    /// 步骤创建时间
    pub created_at: DateTime<Utc>,
}

/// 续跑所需的循环状态：从已完成步骤还原。
#[derive(Debug, Clone, Default)]
pub struct RecoveredRun {
    /// 最后一次模型调用的结果
    pub completion: Option<Completion>,
    /// 已执行的工具结果
    pub tool_results: Vec<ToolResult>,
    /// 已完成的工具轮次
    pub rounds: Vec<ToolRound>,
}

/// 运行仓储：入队、领取、续租、收尾与步骤落库。
#[async_trait]
pub trait RunRepository: Send + Sync {
    /// 新建运行，初始为 `queued`；当前仅供测试构造排队场景，生产在线路径使用 `create_running`。
    #[allow(dead_code)] // 队列入口 API：生产暂未使用，测试用于验证领取与起跑语义
    async fn create(&self, input: NewRun) -> anyhow::Result<RunRecord>;

    /// 新建并立即起跑：在线请求直驱时避免新 run 出现在队列里被 worker 抢走。
    async fn create_running(
        &self,
        input: NewRun,
        owner: &str,
        lease_seconds: i64,
    ) -> anyhow::Result<RunRecord>;

    /// 按 id 读取运行。
    async fn load(&self, run_id: i64) -> anyhow::Result<Option<RunRecord>>;

    /// 领取可执行运行：排队中且已到执行时间；`FOR UPDATE SKIP LOCKED` 避免并发重复领取。
    async fn claim(
        &self,
        owner: &str,
        limit: i64,
        lease_seconds: i64,
    ) -> anyhow::Result<Vec<RunRecord>>;

    /// 领取重试运行：只命中至少领取过一次的排队 run，避免与在线请求直驱的首次执行抢跑。
    async fn claim_retries(
        &self,
        owner: &str,
        limit: i64,
        lease_seconds: i64,
    ) -> anyhow::Result<Vec<RunRecord>>;

    /// 回收租约过期且未超重试上限的运行：置回排队并按 attempt 指数退避；返回回收条数。
    async fn reschedule_expired(
        &self,
        backoff_base_secs: u64,
        backoff_max_secs: u64,
    ) -> anyhow::Result<u64>;

    /// 死信：领取次数达到上限且租约过期的运行置 failed，不再重试；返回条数。
    async fn dead_letter_exhausted(&self) -> anyhow::Result<u64>;

    /// 按 id 起跑：`queued` 或由同一持有者接管；不可执行时返回 None。
    async fn start(
        &self,
        run_id: i64,
        owner: &str,
        lease_seconds: i64,
    ) -> anyhow::Result<Option<RunRecord>>;

    /// 续租：仅持有者可续；返回是否命中。
    async fn renew_lease(
        &self,
        run_id: i64,
        owner: &str,
        lease_seconds: i64,
    ) -> anyhow::Result<bool>;

    /// 置取消标记：持久事实，执行器每步检查。
    async fn request_cancel(&self, run_id: i64) -> anyhow::Result<bool>;

    /// 正常收尾：终态与停止原因一并落库。
    async fn finish(&self, run_id: i64, stop: StopReason) -> anyhow::Result<bool>;

    /// 失败收尾：记录错误并清空租约。
    async fn fail(&self, run_id: i64, message: &str) -> anyhow::Result<bool>;

    /// 追加步骤并累加运行计数；返回累加后的权威计数。
    async fn append_step(&self, run_id: i64, step: &StepInput) -> anyhow::Result<RunCounters>;

    /// 按序号读取已完成步骤。
    async fn steps(&self, run_id: i64) -> anyhow::Result<Vec<StoredStep>>;

    /// 清理早于 `before` 的记忆快照正文；返回处理条数。默认实现不处理。
    async fn purge_memory_snapshots(&self, _before: DateTime<Utc>) -> anyhow::Result<u64> {
        Ok(0)
    }

    /// 队列健康度：按状态计数、重试与死信数、领取延迟均值。
    async fn queue_metrics(&self) -> anyhow::Result<QueueMetrics>;

    /// 按数据范围分页读取运行；默认实现返回空页，供只实现写入路径的测试替身使用。
    async fn page_scoped(
        &self,
        _scope: &ScopeCondition,
        _query: &RunQuery,
    ) -> anyhow::Result<RunSummaryPage> {
        Ok(RunSummaryPage {
            total: 0,
            list: Vec::new(),
        })
    }

    /// 按数据范围读取单条运行；范围外返回 None。默认实现返回 None。
    async fn find_scoped(
        &self,
        _scope: &ScopeCondition,
        _run_id: i64,
    ) -> anyhow::Result<Option<RunSummary>> {
        Ok(None)
    }

    /// 读取运行的步骤明细；默认实现返回空列表。
    async fn step_details(&self, _run_id: i64) -> anyhow::Result<Vec<RunStepDetail>> {
        Ok(Vec::new())
    }

    /// 当日用量合计：按自然日（Asia/Shanghai）统计用户与部门两个维度。
    ///
    /// 供起跑前配额闸门使用；`dept_id` 为空时部门维度返回 0。
    /// 默认实现返回全 0，测试替身无需实现。
    async fn usage_totals(
        &self,
        _user_id: i64,
        _dept_id: Option<i64>,
    ) -> anyhow::Result<super::UsageTotals> {
        Ok(super::UsageTotals::default())
    }

    /// 按数据范围聚合用量；默认实现返回空汇总。
    async fn usage_scoped(
        &self,
        _scope: &ScopeCondition,
        _query: &UsageQuery,
    ) -> anyhow::Result<UsageSummary> {
        Ok(UsageSummary::default())
    }
}

/// 从已完成步骤还原循环状态。
///
/// - 最后一个模型调用还原为 `completion`，避免重启后重复调用模型；
/// - 工具结果按调用 id 保留，`decide_next` 据此跳过已执行的调用；
/// - 只有全部调用都有结果的轮次才进入 `rounds`，避免把半轮结果喂给模型。
pub fn rebuild_from_steps(steps: &[StoredStep]) -> RecoveredRun {
    let mut completion = None;
    let mut tool_results = Vec::new();
    let mut rounds = Vec::new();
    // 当前模型调用发起、尚未闭合的工具轮次
    let mut pending: Option<(Vec<ToolCall>, ToolRound)> = None;

    for step in steps {
        match step.kind {
            StepKind::ModelCall => {
                close_round(&mut pending, &mut rounds);
                let Some(response) = step.response.as_ref() else {
                    // 失败的模型调用不产生可用回复
                    completion = None;
                    continue;
                };
                let parsed = parse_completion(response);
                if parsed.tool_calls.is_empty() {
                    completion = Some(parsed);
                } else {
                    pending = Some((parsed.tool_calls.clone(), ToolRound::default()));
                    completion = Some(parsed);
                }
            }
            StepKind::ToolExecute => {
                let Some(response) = step.response.as_ref() else {
                    continue;
                };
                if let Some(result) = parse_tool_result(response) {
                    tool_results.push(result.clone());
                    if let Some((_, round)) = pending.as_mut() {
                        round.results.push(result);
                    }
                }
            }
        }
    }
    close_round(&mut pending, &mut rounds);

    RecoveredRun {
        completion,
        tool_results,
        rounds,
    }
}

/// 全部调用都有结果时把轮次归档。
fn close_round(pending: &mut Option<(Vec<ToolCall>, ToolRound)>, rounds: &mut Vec<ToolRound>) {
    let Some((calls, round)) = pending.take() else {
        return;
    };
    let complete = calls
        .iter()
        .all(|call| round.results.iter().any(|result| result.call.id == call.id));
    if complete {
        rounds.push(round);
    }
}

/// 还原模型调用的正文与工具调用。
fn parse_completion(value: &Value) -> Completion {
    Completion {
        model: None,
        content: value
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        reasoning: value
            .get("reasoning")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        tool_calls: value
            .get("toolCalls")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(parse_tool_call).collect())
            .unwrap_or_default(),
        usage: Default::default(),
        finish_reason: value
            .get("finishReason")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

/// 还原一条工具调用。
fn parse_tool_call(value: &Value) -> Option<ToolCall> {
    Some(ToolCall {
        id: value.get("id")?.as_str()?.to_string(),
        name: value.get("name")?.as_str()?.to_string(),
        arguments: value.get("arguments").cloned().unwrap_or(Value::Null),
    })
}

/// 还原一条工具执行结果；工具步骤用 `callId` 标识原始调用。
fn parse_tool_result(value: &Value) -> Option<ToolResult> {
    Some(ToolResult {
        call: ToolCall {
            id: value.get("callId")?.as_str()?.to_string(),
            name: value.get("name")?.as_str()?.to_string(),
            arguments: value.get("arguments").cloned().unwrap_or(Value::Null),
        },
        output: value.get("output")?.as_str()?.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_step(seq: u32, content: Option<&str>, calls: &[(&str, &str)]) -> StoredStep {
        StoredStep {
            seq,
            kind: StepKind::ModelCall,
            status: "succeeded".to_string(),
            model: None,
            input_tokens: 0,
            output_tokens: 0,
            cost_micros: 0,
            latency_ms: None,
            first_token_ms: None,
            created_at: Utc::now(),
            response: Some(json!({
                "content": content.unwrap_or_default(),
                "reasoning": null,
                "toolCalls": calls.iter().map(|(id, name)| json!({
                    "id": id,
                    "name": name,
                    "arguments": {},
                })).collect::<Vec<_>>(),
                "finishReason": if calls.is_empty() { "stop" } else { "tool_calls" },
            })),
            error: None,
        }
    }

    fn tool_step(seq: u32, id: &str, name: &str, output: &str) -> StoredStep {
        StoredStep {
            seq,
            kind: StepKind::ToolExecute,
            status: "succeeded".to_string(),
            model: None,
            input_tokens: 0,
            output_tokens: 0,
            cost_micros: 0,
            latency_ms: None,
            first_token_ms: None,
            created_at: Utc::now(),
            response: Some(json!({
                "callId": id,
                "name": name,
                "arguments": {},
                "output": output,
            })),
            error: None,
        }
    }

    #[test]
    fn rebuilds_completion_and_completed_rounds() {
        let steps = vec![
            model_step(1, None, &[("a", "user.list")]),
            tool_step(2, "a", "user.list", "[]"),
            model_step(3, Some("共有 0 位用户"), &[]),
        ];

        let recovered = rebuild_from_steps(&steps);
        assert_eq!(recovered.rounds.len(), 1);
        assert_eq!(recovered.rounds[0].results[0].output, "[]");
        assert_eq!(recovered.tool_results.len(), 1);
        assert_eq!(
            recovered.completion.unwrap().content,
            "共有 0 位用户",
            "最后一次模型调用应被还原，避免重启后重复调用"
        );
    }

    #[test]
    fn ignores_partial_tool_round() {
        // 模型请求两个工具，但进程在第一个结果落库后终止
        let steps = vec![
            model_step(1, None, &[("a", "user.list"), ("b", "role.list")]),
            tool_step(2, "a", "user.list", "[]"),
        ];

        let recovered = rebuild_from_steps(&steps);
        assert!(recovered.rounds.is_empty(), "半轮结果不能进入上下文");
        assert_eq!(
            recovered.tool_results.len(),
            1,
            "已完成结果仍需保留用于去重"
        );
        assert_eq!(recovered.completion.unwrap().tool_calls.len(), 2);
    }

    #[test]
    fn failed_model_step_clears_completion() {
        let steps = vec![
            model_step(1, Some("旧回复"), &[]),
            StoredStep {
                seq: 2,
                kind: StepKind::ModelCall,
                status: "failed".to_string(),
                model: None,
                input_tokens: 0,
                output_tokens: 0,
                cost_micros: 0,
                latency_ms: None,
                first_token_ms: None,
                created_at: Utc::now(),
                response: None,
                error: Some("超时".to_string()),
            },
        ];
        assert!(rebuild_from_steps(&steps).completion.is_none());
    }

    #[test]
    fn record_snapshot_and_limits_follow_persisted_values() {
        let record = RunRecord {
            id: 9,
            conversation_id: 3,
            user_id: 5,
            dept_id: Some(2),
            status: RunStatus::Running,
            step_count: 2,
            tool_call_count: 1,
            input_tokens: 10,
            output_tokens: 4,
            cost_micros: 120,
            trace_id: Some("trace-9".to_string()),
            max_steps: 7,
            max_tool_calls: 9,
            deadline_at: None,
            cancel_requested: true,
            last_error: Some("上游超时".to_string()),
            attempt: 1,
            prompt_version_id: None,
            agent_id: None,
            agent_version_id: None,
            locale: None,
        };
        let snapshot = record.snapshot(Utc::now(), Default::default());
        assert_eq!(snapshot.run_id, 9);
        assert_eq!(snapshot.step_count, 2);
        assert_eq!(snapshot.total_tokens(), 14);
        assert!(snapshot.cancel_requested);

        let limits = record.apply_limits(RunLimits::default());
        assert_eq!(limits.max_steps, 7);
        assert_eq!(limits.max_tool_calls, 9);
        assert_eq!(
            limits.max_total_tokens,
            RunLimits::default().max_total_tokens
        );
    }
}
