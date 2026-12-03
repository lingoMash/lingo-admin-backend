//! run 循环骨架：三层 Agent Loop 的编排落点（L3.2 起）。
//!
//! 每轮顺序：读库快照 → 硬上限 → 理解层 → 上下文装配 → 决策层 → 执行层。
//! 本阶段边界：
//! - run / step 落库与租约随 L3.4 接入，续跑时从已完成步骤还原工具轮次；
//! - 取消以持久标记为准，同时保留传输层 abort 以立即打断流式读取；
//! - 队列扫描与退避重试随 L4 接入。

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use futures_util::StreamExt;
use serde_json::Value;
use tracing::Instrument;

use crate::config::LlmObservabilityConfig;
use crate::domain::llm::{
    ChatEvent, ChatEventStream, ChatModel, ChatRequest, Completion, ConversationRepository,
    ModelCatalog, ModelError, ModelErrorKind, NextAction, RecoveredRun, RetryPolicy, Role,
    RunCounters, RunLimits, RunRepository, RunSnapshot, RunState, RunStatus, StepInput, StepKind,
    StopReason, SummaryStrategy, TokenUsage, ToolCall, ToolResult, cost_micros,
    escape_context_delimiters, rebuild_from_steps, understand_intent,
};
use crate::domain::prompt::{OutputContract, validate_output};
use crate::infra::export::{RunTrace, StepTrace, TraceExporter};
use crate::infra::observability;
use crate::service::access::CallerContext;
use crate::service::llm::context;
use crate::service::llm::conversation::summarize_title;
use crate::service::llm::memory::{MemoryInjection, MemoryPort};
use crate::service::llm::rag::KnowledgePort;
use crate::service::llm::tool_bridge::{ToolPort, ToolSurface};

/// 工具尚未接入时的回填文案：让模型知道本轮无法得到工具结果。
const TOOL_UNAVAILABLE: &str = "工具执行尚未接入，本轮不可用。请直接说明当前无法完成该操作。";

/// 执行层事件：由编排层转换为具体传输（WS / REST），runner 不感知协议。
#[derive(Debug, Clone)]
pub enum RunEvent {
    /// 正文增量
    Content { text: String },
    /// 推理增量
    Reasoning { text: String },
    /// 模型请求调用工具
    ToolCall { call: ToolCall },
    /// 工具结果（含失败文案）
    ToolResult { call: ToolCall, output: String },
    /// 会话标题已由模型总结并写回
    Title { title: String },
    /// run 正常收尾
    Finished(RunOutcome),
    /// 调用失败：由传输层映射为错误码
    Error { error: ModelError },
}

/// run 收尾结果：传输层据此下发完成回执。
#[derive(Debug, Clone)]
pub struct RunOutcome {
    /// 运行 id
    pub run_id: i64,
    /// 停止原因
    pub stop: StopReason,
    /// 已落库的助手正文；未落库时为空
    // 回执不带正文（正文已随增量下发），保留供 L4 的 run 明细与审计使用
    #[allow(dead_code)]
    pub content: String,
    /// 累计用量
    pub usage: TokenUsage,
    /// 提供方结束原因
    pub finish_reason: Option<String>,
    /// 本次 run 产生的知识库引用（来自 kb.search / kb.ask 工具结果）
    pub citations: Vec<serde_json::Value>,
}

/// 事件出口：实现方负责按用户维度投递，失败只记录不中断 run。
pub trait RunSink: Send + Sync {
    /// 投递一条运行事件。
    fn emit(&self, event: RunEvent);
}

/// 一次 run 的全部输入。
pub struct RunJob {
    /// 运行 id
    pub run_id: i64,
    /// 调用者 id，仅用于日志关联
    pub user_id: i64,
    /// 会话 id
    pub conversation_id: i64,
    /// 触发本轮的最后一条用户消息
    pub user_text: String,
    /// 标题仍为初始值：完成回复后触发模型总结
    pub title_pending: bool,
    /// 模型调用入口
    pub model: Arc<dyn ChatModel>,
    /// 会话仓储：上下文读取与助手消息落库
    pub repo: Arc<dyn ConversationRepository>,
    /// 运行仓储：为空时退化为纯内存模式（单测）
    pub run_repo: Option<Arc<dyn RunRepository>>,
    /// 租约持有者标识：同一 run 只允许一个执行者续租
    pub worker_id: String,
    /// 租约时长（秒）：必须大于单步最长耗时
    pub lease_seconds: i64,
    /// 事件出口
    pub sink: Arc<dyn RunSink>,
    /// 工具桥：为空时模型不可见任何工具，工具调用按不可用回填
    pub bridge: Option<Arc<dyn ToolPort>>,
    /// 记忆注入：为空时不注入长期记忆
    pub memory: Option<Arc<dyn MemoryPort>>,
    /// 知识库预检索：为空时不注入文档片段
    pub knowledge: Option<Arc<dyn KnowledgePort>>,
    /// 语义摘要：为空时使用抽取式摘要
    pub summarizer: Option<Arc<dyn SummaryStrategy>>,
    /// 链路导出：为空时不外发
    pub exporter: Option<Arc<dyn TraceExporter>>,
    /// 上下文 token 预算；0 表示不压缩
    pub context_token_budget: i64,
    /// 单条工具结果 token 上限
    pub tool_result_max_tokens: usize,
    /// 全部工具结果 token 总上限
    pub tool_result_total_tokens: usize,
    /// 最多保留的完整工具轮次数
    pub tool_result_max_rounds: usize,
    /// 调用者上下文：工具桥已绑定，保留供日志与审计关联
    #[allow(dead_code)]
    pub caller: CallerContext,
    /// 单 run 上限
    pub limits: RunLimits,
    /// 单次模型调用总超时
    pub timeout: Duration,
    /// 静态系统提示
    pub system_prompt: String,
    /// 输出契约：最终回复的 JSON Schema 与工具策略；空契约不约束
    pub output_contract: OutputContract,
    /// 调用者界面语言（BCP 47）；用于追加回答语言约束
    pub locale: Option<String>,
    /// 用户提示：每轮前置拼接到最后一条用户消息，仅本次调用生效
    pub user_prompt: Option<String>,
    /// 提示词版本 id；提示词管理未接线时为空
    pub prompt_version: Option<i64>,
    /// 是否注入工作记忆
    pub working_state_enabled: bool,
    /// 最近一次失败原因；用于工作记忆
    pub last_error: Option<String>,
    /// Agent 版本指定的模型名；为空使用适配器默认
    pub model_name: Option<String>,
    /// 模型清单：为空时按适配器默认模型与全局单价运行
    pub catalog: Option<Arc<ModelCatalog>>,
    /// 采样温度
    pub temperature: Option<f64>,
    /// 最大输出 token
    pub max_tokens: Option<u32>,
    /// 追踪标识：与 run 行一致，用于串联 span 与日志
    pub trace_id: Option<String>,
    /// 可观测性：内容采集开关与成本单价
    pub observability: LlmObservabilityConfig,
}

/// 驱动一次 run：循环直到决策层给出终止原因。
///
/// 模型或持久化失败时先投递 `Error` 再返回错误，调用方无需重复处理。
pub async fn run(job: RunJob) -> Result<RunOutcome, ModelError> {
    // span 包裹整个循环：模型与工具子 span 自动成为其子节点
    let span = observability::run_span(
        job.run_id,
        job.user_id,
        job.conversation_id,
        job.trace_id.as_deref(),
    );
    run_inner(job).instrument(span).await
}

async fn run_inner(job: RunJob) -> Result<RunOutcome, ModelError> {
    tracing::debug!(
        run_id = job.run_id,
        user_id = job.user_id,
        conversation_id = job.conversation_id,
        "run 开始"
    );
    let mut state = RunState::new(RunSnapshot {
        run_id: job.run_id,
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
        intent: understand_intent(&job.user_text),
    });
    // 知识库引用：恢复时从已完成工具步骤重建，运行中随工具结果累加
    let mut citations: Vec<serde_json::Value> = Vec::new();

    // 落库模式：先接管 run（排队 → 执行 / 租约过期接管），再从已完成步骤还原状态
    if let Some(repo) = job.run_repo.as_ref() {
        let record = match repo
            .start(job.run_id, &job.worker_id, job.lease_seconds)
            .await
        {
            Ok(Some(record)) => record,
            Ok(None) => {
                tracing::debug!(run_id = job.run_id, "运行不可起跑，跳过");
                return Err(emit_error(&job, "运行不可执行"));
            }
            Err(error) => {
                tracing::warn!(error = %error, run_id = job.run_id, "运行接管失败");
                return Err(emit_error(&job, "运行接管失败"));
            }
        };
        state = RunState::new(record.snapshot(Utc::now(), understand_intent(&job.user_text)));
        let steps = match repo.steps(job.run_id).await {
            Ok(steps) => steps,
            Err(error) => {
                tracing::warn!(error = %error, run_id = job.run_id, "已完成步骤读取失败，按新运行继续");
                Vec::new()
            }
        };
        let RecoveredRun {
            completion,
            tool_results,
            rounds,
        } = rebuild_from_steps(&steps);
        collect_citations(&tool_results, &mut citations);
        state.restore(completion, tool_results, rounds);
    }

    // 长期记忆：本轮起跑召回一次，作为用户消息前的参考数据；不进 system，也不落库
    let mut memory: Option<MemoryInjection> = match job.memory.as_ref() {
        Some(memory) => memory.recall(&job.user_text).await,
        None => None,
    };
    // 压缩后补召回至多一次：旧消息被折叠后，重新按当前问题召回长期记忆
    let mut memory_recalled_after_compaction = false;
    // 知识库：起跑前预检索一次，注入 retrieved 段并并入引用
    let knowledge = match job.knowledge.as_ref() {
        Some(knowledge) => knowledge.retrieve(&job.user_text).await,
        None => None,
    };
    if let Some(retrieval) = knowledge.as_ref() {
        merge_citations(&retrieval.citations, &mut citations);
    }

    loop {
        state.tick(Utc::now());

        // 取消与状态以持久事实为准：每步刷新，重启后仍可见外部取消
        if let Some(repo) = job.run_repo.as_ref() {
            match repo.load(job.run_id).await {
                Ok(Some(record)) => state.sync_persisted(record.cancel_requested, record.status),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(error = %error, run_id = job.run_id, "运行快照刷新失败");
                }
            }
        }

        match state.decide(&job.limits) {
            // 正常完成时先校验输出契约：不合法且仍有额度时带纠偏指令重试一次
            NextAction::Finish(StopReason::Completed) => {
                if let Some(schema) = job.output_contract.schema.as_ref() {
                    let content = state
                        .completion()
                        .map(|completion| completion.content.as_str())
                        .unwrap_or_default();
                    let has_tool_calls = state
                        .completion()
                        .is_some_and(|completion| !completion.tool_calls.is_empty());
                    if !has_tool_calls && !content.trim().is_empty() {
                        match validate_output(schema, content) {
                            Ok(()) => {}
                            Err(error) if state.can_retry_contract() => {
                                tracing::warn!(
                                    run_id = job.run_id,
                                    error = %error,
                                    "输出契约校验失败，追加纠偏指令重试"
                                );
                                state.begin_contract_retry(error);
                                continue;
                            }
                            Err(error) => {
                                tracing::warn!(
                                    run_id = job.run_id,
                                    error = %error,
                                    "输出契约校验失败且已无重试额度"
                                );
                            }
                        }
                    }
                }
                return finish(
                    &job,
                    state.snapshot(),
                    StopReason::Completed,
                    state.completion(),
                    &citations,
                )
                .await;
            }
            NextAction::Finish(stop) => {
                return finish(&job, state.snapshot(), stop, state.completion(), &citations).await;
            }
            NextAction::RetryWithPrompt => state.begin_retry(),
            NextAction::ExecuteTools(calls) => {
                // 空名调用已在决策层忽略；这里只记录一次，便于定位模型 / 适配器噪声
                if let Some(completion) = state.completion() {
                    let ignored = completion
                        .tool_calls
                        .iter()
                        .filter(|call| call.name.trim().is_empty())
                        .count();
                    if ignored > 0 {
                        tracing::warn!(run_id = job.run_id, ignored, "忽略空名工具调用");
                    }
                }
                let results = match job.bridge.as_ref() {
                    Some(bridge) => {
                        let step_span = observability::step_span(
                            state.snapshot().step_count.saturating_add(1),
                            StepKind::ToolExecute.as_str(),
                        );
                        bridge
                            .execute(&calls)
                            .instrument(observability::tool_invoke_span(calls.len()))
                            .instrument(step_span)
                            .await
                    }
                    None => calls
                        .iter()
                        .cloned()
                        .map(|call| ToolResult {
                            call,
                            output: TOOL_UNAVAILABLE.to_string(),
                        })
                        .collect(),
                };

                for result in &results {
                    job.sink.emit(RunEvent::ToolResult {
                        call: result.call.clone(),
                        output: result.output.clone(),
                    });
                    // 先执行后落 step：完成态才可续跑，崩溃时该调用会重试（L4 负责幂等收敛）
                    match persist_step(&job, StepInput::tool_execute(result)).await {
                        Some(counters) => state.apply_counters(counters),
                        None => state.count_local_tool_step(),
                    }
                }
                collect_citations(&results, &mut citations);
                state.record_tool_batch(&calls, results);
                renew_lease(&job).await;
            }
            NextAction::CallModel => {
                // 工作记忆每轮重算；关闭开关时不注入
                let working_state = job
                    .working_state_enabled
                    .then(|| render_working_state(&job, &state));
                let surface = match job.bridge.as_ref() {
                    Some(bridge) => match bridge.surface().await {
                        Ok(surface) => surface,
                        Err(error) => {
                            tracing::warn!(
                                error = %error,
                                run_id = job.run_id,
                                "工具暴露集合读取失败，本轮按无工具继续"
                            );
                            ToolSurface::default()
                        }
                    },
                    None => ToolSurface::default(),
                };
                let exposed = surface.defs;
                let tool_hint = surface.hint;
                // 纠偏指令：相关性重试用固定文案，输出契约失败用校验摘要
                let retry_hint = state.retry_directive();
                let retry = state.retry_requested() || retry_hint.is_some();
                let built = match context::ContextBuilder::new(job.repo.as_ref())
                    .build(context::ContextInput {
                        conversation_id: job.conversation_id,
                        token_budget: job.context_token_budget,
                        system_prompt: &job.system_prompt,
                        locale: job.locale.as_deref(),
                        tool_hint: tool_hint.as_deref(),
                        user_prompt: job.user_prompt.as_deref(),
                        prompt_version: job.prompt_version,
                        retry,
                        retry_hint,
                        retrieved: knowledge.as_ref().map(|retrieval| retrieval.block.as_str()),
                        summarizer: job.summarizer.as_deref(),
                        memory_block: memory.as_ref().map(|memory| memory.block.as_str()),
                        memory_ids: memory
                            .as_ref()
                            .map(|memory| memory.ids.as_slice())
                            .unwrap_or(&[]),
                        memory_hash: memory.as_ref().map(|memory| memory.hash.as_str()),
                        working_state: working_state.as_deref(),
                        tools: &exposed,
                        rounds: state.rounds(),
                        tool_result_max_tokens: job.tool_result_max_tokens,
                        tool_result_total_tokens: job.tool_result_total_tokens,
                        tool_result_max_rounds: job.tool_result_max_rounds,
                    })
                    .await
                {
                    Ok(built) => built,
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            run_id = job.run_id,
                            conversation_id = job.conversation_id,
                            "上下文读取失败"
                        );
                        return Err(fail(
                            &job,
                            ModelError::new(ModelErrorKind::Other, "上下文读取失败"),
                            None,
                        )
                        .await);
                    }
                };
                // 压缩后补召回一次：折叠掉的旧消息可能包含记忆线索；下一次模型调用生效
                if built.compacted && !memory_recalled_after_compaction {
                    memory_recalled_after_compaction = true;
                    if let Some(port) = job.memory.as_ref() {
                        memory = port.recall(&job.user_text).await;
                    }
                }
                let mut context_meta = built.meta;
                // 路由前先解析目标模型：请求与失败记录使用同一名称
                let requested_model = job
                    .catalog
                    .as_ref()
                    .and_then(|catalog| catalog.resolve(job.model_name.as_deref()).ok())
                    .map(|spec| spec.name.clone())
                    .or_else(|| job.model_name.clone());
                let request = ChatRequest {
                    model: requested_model.clone(),
                    system: built.system,
                    messages: built.messages,
                    tools: exposed,
                    rounds: built.rounds,
                    temperature: job.temperature,
                    max_tokens: job.max_tokens,
                };
                let requested_name = requested_model
                    .clone()
                    .unwrap_or_else(|| job.model.model().to_string());

                let started = Instant::now();
                let step_span = observability::step_span(
                    state.snapshot().step_count.saturating_add(1),
                    StepKind::ModelCall.as_str(),
                );
                let model_span =
                    observability::model_call_span(job.model.provider(), &requested_name);
                let next = match call_model(&job, request, started)
                    .instrument(model_span.clone())
                    .instrument(step_span)
                    .await
                {
                    Ok(outcome) => outcome,
                    Err(error) => {
                        let latency = elapsed_ms(started);
                        let step = StepInput::model_failure(&error, &requested_name, latency)
                            .with_context_meta(context_meta.clone());
                        return Err(fail(&job, error, Some(step)).await);
                    }
                };

                let latency = elapsed_ms(started);
                // 实际模型以结束事件为准：路由降级后仍按真实模型计价
                let used_model = next
                    .completion
                    .model
                    .clone()
                    .unwrap_or_else(|| requested_name.clone());
                let (price_input, price_output) = model_prices(&job, &used_model);
                let cost = cost_micros(&next.completion.usage, price_input, price_output);
                observability::record_model_usage(
                    &model_span,
                    &next.completion.usage,
                    latency,
                    next.first_token_ms,
                );
                let completion_meta = observability::content_fingerprint(&next.completion.content);
                // capture_content 关闭时只记长度与指纹，正文不进入日志
                tracing::debug!(
                    run_id = job.run_id,
                    model = %used_model,
                    input_tokens = next.completion.usage.input,
                    output_tokens = next.completion.usage.output,
                    cost_micros = cost,
                    latency_ms = latency,
                    first_token_ms = next.first_token_ms.unwrap_or_default(),
                    content_len = completion_meta.0,
                    content_hash = completion_meta.1,
                    content = observability::content_preview(
                        &next.completion.content,
                        job.observability.capture_content
                    )
                    .unwrap_or("-"),
                    "模型调用完成"
                );

                let first_token_ms = next.first_token_ms;
                let completion = next.completion;
                enrich_context_meta(&mut context_meta, completion.usage.input);
                match persist_step(
                    &job,
                    StepInput::model_call(&completion, &used_model, latency)
                        .with_cost(cost, first_token_ms)
                        .with_context_meta(context_meta),
                )
                .await
                {
                    Some(counters) => state.apply_counters(counters),
                    None => state.count_local_model_step(&completion.usage),
                }
                renew_lease(&job).await;
                state.record_model_output(completion);
            }
        }
    }
}

/// 用实际用量补全上下文估算偏差：只记数字，不记正文。
fn enrich_context_meta(meta: &mut serde_json::Value, actual_input: i64) {
    let estimated = meta
        .get("estimatedTokens")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    if let Some(object) = meta.as_object_mut() {
        object.insert(
            "actualInputTokens".to_string(),
            serde_json::json!(actual_input),
        );
        object.insert(
            "estimateDelta".to_string(),
            serde_json::json!(actual_input.saturating_sub(estimated)),
        );
    }
}

/// 解析模型单价：清单命中时用模型单价，否则回退全局单价。
fn model_prices(job: &RunJob, model: &str) -> (i64, i64) {
    job.catalog
        .as_ref()
        .and_then(|catalog| catalog.find(model))
        .map(|spec| (spec.price_input_micros, spec.price_output_micros))
        .unwrap_or((
            job.observability.price_input_micros,
            job.observability.price_output_micros,
        ))
}

/// 生成最小工作记忆：目标、进度、最近错误、下一步；每轮从运行状态重算。
fn render_working_state(job: &RunJob, state: &RunState) -> String {
    let snapshot = state.snapshot();
    let goal = job.user_text.trim().replace('\n', " ");
    let goal: String = goal.chars().take(200).collect();
    let goal = escape_context_delimiters(&goal);
    let last_error = job
        .last_error
        .as_deref()
        .map(|error| error.trim().replace('\n', " "))
        .unwrap_or_default();
    let last_error: String = last_error.chars().take(120).collect();
    let last_error = if last_error.is_empty() {
        "无".to_string()
    } else {
        escape_context_delimiters(&last_error)
    };
    format!(
        "<working_state>\n目标：{goal}\n进度：已完成 {} 步，工具调用 {} 次\n最近错误：{last_error}\n下一步：继续完成当前任务\n</working_state>",
        snapshot.step_count, snapshot.tool_call_count
    )
}

/// 流式调用的聚合结果：正文与用量之外，记录首包耗时。
#[derive(Debug, Clone)]
pub struct StreamOutcome {
    /// 聚合后的完整回复
    pub completion: Completion,
    /// 首个增量到达的耗时（毫秒）；无任何增量时为空
    pub first_token_ms: Option<i64>,
}

/// 单次模型调用：一次总超时覆盖建连、重试与整段流式读取。
///
/// 建连失败（含 429）按 `RetryPolicy` 做有界重试；流式读取期间不重试，
/// 避免已下发的增量被重复投递。
async fn call_model(
    job: &RunJob,
    request: ChatRequest,
    started: Instant,
) -> Result<StreamOutcome, ModelError> {
    call_model_with_policy(job, request, started, RetryPolicy::default()).await
}

/// 带显式重试策略的模型调用；策略由测试注入，生产走默认值。
async fn call_model_with_policy(
    job: &RunJob,
    request: ChatRequest,
    started: Instant,
    policy: RetryPolicy,
) -> Result<StreamOutcome, ModelError> {
    let deadline = started + job.timeout;
    let mut retries = 0u32;

    loop {
        match job.model.stream(request.clone()).await {
            Ok(stream) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                return match tokio::time::timeout(
                    remaining,
                    stream_with_tracking(stream, job.sink.as_ref(), started),
                )
                .await
                {
                    Ok(result) => result,
                    Err(_) => Err(ModelError::new(ModelErrorKind::Timeout, "模型回复超时")),
                };
            }
            Err(error) => {
                let Some(delay) = policy.delay(&error, retries.saturating_add(1)) else {
                    return Err(with_retries(error, retries));
                };
                let remaining = deadline.saturating_duration_since(Instant::now());
                if delay >= remaining {
                    return Err(with_retries(error, retries));
                }
                retries = retries.saturating_add(1);
                tracing::warn!(
                    run_id = job.run_id,
                    provider = job.model.provider(),
                    model = job.model.model(),
                    kind = ?error.kind,
                    retry = retries,
                    wait_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                    error = %error,
                    "模型建连失败，按策略重试"
                );
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// 在最终错误上补充已重试次数，便于 last_error 与排障。
fn with_retries(error: ModelError, retries: u32) -> ModelError {
    if retries == 0 {
        return error;
    }
    ModelError {
        kind: error.kind,
        message: format!("{}（已重试 {retries} 次）", error.message),
        retry_after: error.retry_after,
    }
}

/// 聚合模型流并逐条投递事件：正文、推理与工具调用都不再丢弃。
pub async fn stream_with_tracking(
    mut stream: ChatEventStream,
    sink: &dyn RunSink,
    started: Instant,
) -> Result<StreamOutcome, ModelError> {
    let mut completion = Completion::default();
    let mut emitted = false;
    let mut first_token_ms: Option<i64> = None;
    // 流式工具参数按调用 id 增量返回：同一调用只保留最新累计值，结束态统一投递与执行
    let mut tool_calls: Vec<ToolCall> = Vec::new();

    while let Some(event) = stream.next().await {
        match event? {
            ChatEvent::ContentDelta(text) => {
                if text.is_empty() {
                    continue;
                }
                mark_first_token(&mut first_token_ms, started);
                completion.content.push_str(&text);
                emitted = true;
                sink.emit(RunEvent::Content { text });
            }
            ChatEvent::ReasoningDelta(text) => {
                if text.is_empty() {
                    continue;
                }
                mark_first_token(&mut first_token_ms, started);
                completion
                    .reasoning
                    .get_or_insert_with(String::new)
                    .push_str(&text);
                sink.emit(RunEvent::Reasoning { text });
            }
            ChatEvent::ToolCall(call) => {
                // 空名调用是模型 / 适配器噪声：不进补全、不投递前端、不参与后续决策
                if call.name.trim().is_empty() {
                    tracing::warn!(tool_id = %call.id, "忽略空名工具调用");
                    continue;
                }
                mark_first_token(&mut first_token_ms, started);
                // 同一 id 的后续片段携带累计参数：覆盖旧值，避免把半截参数交给工具执行
                match tool_calls
                    .iter_mut()
                    .find(|existing| existing.id == call.id)
                {
                    Some(existing) => *existing = call,
                    None => tool_calls.push(call),
                }
            }
            ChatEvent::Heartbeat => {}
            ChatEvent::End {
                model,
                usage,
                finish_reason,
                content,
                reasoning,
            } => {
                if model.is_some() {
                    completion.model = model;
                }
                completion.usage = usage;
                completion.finish_reason = finish_reason;
                // 提供方只在结束态给出完整内容时补发一次增量
                if !emitted && let Some(text) = content.filter(|text| !text.is_empty()) {
                    completion.content = text.clone();
                    mark_first_token(&mut first_token_ms, started);
                    sink.emit(RunEvent::Content { text });
                }
                if completion
                    .reasoning
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
                {
                    completion.reasoning = reasoning.filter(|text| !text.is_empty());
                }
                break;
            }
        }
    }

    // 结束态统一投递工具调用：参数已按 id 合并为完整 JSON，前端与执行层看到同一份
    for mut call in tool_calls {
        // 流式片段是 JSON 文本；收尾时解析为对象，避免回填给模型时二次转义
        if let Value::String(text) = call.arguments.clone() {
            call.arguments = match serde_json::from_str::<Value>(&text) {
                Ok(parsed) => parsed,
                Err(_) if text.trim().is_empty() => Value::Object(Default::default()),
                Err(_) => Value::String(text),
            };
        }
        sink.emit(RunEvent::ToolCall { call: call.clone() });
        completion.tool_calls.push(call);
    }

    Ok(StreamOutcome {
        completion,
        first_token_ms,
    })
}

/// 收尾：先落库再回执；正常完成且标题待生成时顺带总结标题。
///
/// 顺序为「助手消息 → run 终态 → Finished 事件」：崩溃落在消息与终态之间时，
/// 续跑会重复追加同一条助手消息；工具副作用已由 step 幂等覆盖，消息去重随 L4 恢复策略处理。
async fn finish(
    job: &RunJob,
    snapshot: &RunSnapshot,
    stop: StopReason,
    completion: Option<&Completion>,
    citations: &[serde_json::Value],
) -> Result<RunOutcome, ModelError> {
    let content = completion
        .map(|completion| completion.content.clone())
        .unwrap_or_default();
    let finish_reason = completion.and_then(|completion| completion.finish_reason.clone());
    let usage = TokenUsage {
        input: snapshot.input_tokens,
        output: snapshot.output_tokens,
        total: snapshot.total_tokens(),
    };

    let mut persisted = false;
    if stop == StopReason::Completed && !content.is_empty() {
        if let Err(error) = job
            .repo
            .append_message(job.conversation_id, Role::Assistant, &content)
            .await
        {
            tracing::warn!(
                error = %error,
                run_id = job.run_id,
                conversation_id = job.conversation_id,
                "助手消息写入失败"
            );
            return Err(fail(
                job,
                ModelError::new(ModelErrorKind::Other, "回复保存失败"),
                None,
            )
            .await);
        }
        persisted = true;
    }

    if persisted && job.title_pending {
        spawn_title_summary(job, &content);
    }

    // 终态落库先于回执：客户端看到 done 时 run 已可查询
    if let Some(repo) = job.run_repo.as_ref() {
        match repo.finish(job.run_id, stop).await {
            Ok(true) => {}
            Ok(false) => {
                tracing::debug!(run_id = job.run_id, "运行已是终态，跳过收尾");
            }
            Err(error) => {
                tracing::warn!(error = %error, run_id = job.run_id, "运行收尾写入失败");
            }
        }
    }

    let outcome = RunOutcome {
        run_id: job.run_id,
        stop,
        content: if persisted { content } else { String::new() },
        usage,
        finish_reason,
        citations: citations.to_vec(),
    };
    job.sink.emit(RunEvent::Finished(outcome.clone()));
    export_trace(job, &outcome).await;
    Ok(outcome)
}

/// 导出 run / step 轨迹：best-effort，失败只告警。
async fn export_trace(job: &RunJob, outcome: &RunOutcome) {
    let Some(exporter) = job.exporter.as_ref() else {
        return;
    };
    let steps = match job.run_repo.as_ref() {
        Some(repo) => match repo.steps(job.run_id).await {
            Ok(steps) => steps,
            Err(error) => {
                tracing::warn!(error = %error, run_id = job.run_id, "读取 run 步骤失败，仅导出汇总");
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    let finished_at = Utc::now();
    let started_at = steps
        .first()
        .map(|step| step.created_at)
        .unwrap_or(finished_at);
    let trace = RunTrace {
        run_id: job.run_id,
        conversation_id: job.conversation_id,
        user_id: job.user_id,
        trace_id: format!("{:032x}", u64::try_from(job.run_id).unwrap_or(0)),
        model: job.model.model().to_string(),
        status: if outcome.stop == StopReason::Completed {
            "succeeded".to_string()
        } else {
            "stopped".to_string()
        },
        stop_reason: outcome.stop.as_str().to_string(),
        started_at,
        finished_at,
        input_tokens: outcome.usage.input,
        output_tokens: outcome.usage.output,
        cost_micros: steps.iter().map(|step| step.cost_micros).sum(),
        steps: steps
            .iter()
            .map(|step| StepTrace {
                seq: step.seq,
                kind: step.kind.as_str().to_string(),
                status: step.status.clone(),
                model: step.model.clone(),
                input_tokens: step.input_tokens,
                output_tokens: step.output_tokens,
                cost_micros: step.cost_micros,
                latency_ms: step.latency_ms,
                first_token_ms: step.first_token_ms,
                error: step.error.clone(),
                started_at: step.created_at,
            })
            .collect(),
    };
    if let Err(error) = exporter.export(&trace).await {
        tracing::warn!(error = %error, run_id = job.run_id, "链路导出失败");
    }
}

/// 从工具结果中提取知识库引用：按 chunkId 去重，最多保留 20 条。
fn collect_citations(results: &[ToolResult], citations: &mut Vec<serde_json::Value>) {
    const MAX_CITATIONS: usize = 20;
    for result in results {
        if !matches!(result.call.name.as_str(), "kb.search" | "kb.ask") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&result.output) else {
            continue;
        };
        let Some(hits) = value.get("hits").and_then(serde_json::Value::as_array) else {
            continue;
        };
        for hit in hits {
            let Some(chunk_id) = hit.get("chunkId").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let duplicate = citations.iter().any(|existing| {
                existing.get("chunkId").and_then(serde_json::Value::as_str) == Some(chunk_id)
            });
            if duplicate {
                continue;
            }
            citations.push(hit.clone());
            if citations.len() >= MAX_CITATIONS {
                return;
            }
        }
    }
}

/// 合并预检索引用：按 chunkId 去重，最多保留 20 条。
fn merge_citations(incoming: &[Value], citations: &mut Vec<Value>) {
    const MAX_CITATIONS: usize = 20;
    for hit in incoming {
        if citations.len() >= MAX_CITATIONS {
            return;
        }
        let Some(chunk_id) = hit.get("chunkId").and_then(Value::as_str) else {
            continue;
        };
        let duplicate = citations
            .iter()
            .any(|existing| existing.get("chunkId").and_then(Value::as_str) == Some(chunk_id));
        if !duplicate {
            citations.push(hit.clone());
        }
    }
}

/// 标题总结：后台任务执行，慢模型不拖住回复回执；失败保持初始标题。
///
/// 标题按调用者界面语言生成，前端在标题生成前用本地化默认标题兜底。
fn spawn_title_summary(job: &RunJob, assistant_text: &str) {
    let model = job.model.clone();
    let repo = job.repo.clone();
    let sink = job.sink.clone();
    let conversation_id = job.conversation_id;
    let user_text = job.user_text.clone();
    let assistant_text = assistant_text.to_string();
    let locale = job.locale.clone();
    tokio::spawn(async move {
        let Some(title) = summarize_title(
            model.as_ref(),
            &user_text,
            &assistant_text,
            locale.as_deref(),
        )
        .await
        else {
            return;
        };
        match repo
            .update_title_if_default(
                conversation_id,
                &title,
                crate::domain::llm::DEFAULT_CONVERSATION_TITLE,
            )
            .await
        {
            Ok(true) => sink.emit(RunEvent::Title { title }),
            Ok(false) => {}
            Err(error) => tracing::warn!(
                error = %error,
                conversation_id,
                "会话标题写入失败"
            ),
        }
    });
}

/// 统一失败收尾：可选落库失败步骤 → 把 run 置 failed → 投递 Error → 返回可上抛的错误。
///
/// 所有「本次执行失败」的路径都经此处；落库与置 failed 都是尽力而为，不阻断错误上抛。
async fn fail(job: &RunJob, error: ModelError, step: Option<StepInput>) -> ModelError {
    if let Some(step) = step {
        let _ = persist_step(job, step).await;
    }
    fail_run(job, &error.message).await;
    job.sink.emit(RunEvent::Error {
        error: error.clone(),
    });
    error
}

/// 未持有该 run 时只投递错误事件：不能替别的执行者把运行置 failed。
fn emit_error(job: &RunJob, message: &'static str) -> ModelError {
    let error = ModelError::new(ModelErrorKind::Other, message);
    job.sink.emit(RunEvent::Error {
        error: error.clone(),
    });
    error
}

/// 步骤落库：纯内存模式或写入失败返回 None，由调用方退回本地计数。
async fn persist_step(job: &RunJob, step: StepInput) -> Option<RunCounters> {
    let repo = job.run_repo.as_ref()?;
    match repo.append_step(job.run_id, &step).await {
        Ok(counters) => Some(counters),
        Err(error) => {
            tracing::warn!(error = %error, run_id = job.run_id, "步骤写入失败，按本地计数继续");
            None
        }
    }
}

/// 每步完成后续租；失败只记录，租约过期会被新实例接管。
async fn renew_lease(job: &RunJob) {
    let Some(repo) = job.run_repo.as_ref() else {
        return;
    };
    match repo
        .renew_lease(job.run_id, &job.worker_id, job.lease_seconds)
        .await
    {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!(run_id = job.run_id, "续租未命中：运行可能已被接管");
        }
        Err(error) => {
            tracing::warn!(error = %error, run_id = job.run_id, "续租失败");
        }
    }
}

/// 失败收尾：尽力把 run 置 failed，避免残留 running 等待租约过期。
async fn fail_run(job: &RunJob, message: &str) {
    let Some(repo) = job.run_repo.as_ref() else {
        return;
    };
    if let Err(error) = repo.fail(job.run_id, message).await {
        tracing::warn!(error = %error, run_id = job.run_id, "运行失败状态写入失败");
    }
}

/// 单调时钟耗时换算为毫秒，避免系统时间跳变导致负数。
fn elapsed_ms(started: Instant) -> i64 {
    i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX)
}

/// 记录首个增量到达的耗时；已有值时不覆盖。
///
/// 正文、推理、工具调用与 End 补发都经此处，避免首包判定分散在四个分支。
fn mark_first_token(first_token_ms: &mut Option<i64>, started: Instant) {
    if first_token_ms.is_none() {
        *first_token_ms = Some(elapsed_ms(started));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use chrono::Utc;
    use futures_util::stream;
    use serde_json::json;

    use super::*;
    use crate::domain::llm::{ChatRequest, Conversation, ConversationMessage, ModelSpec, ToolDef};
    use crate::domain::scope::ScopeCondition;
    use crate::service::access::CallerContext;
    use crate::service::llm::rag::KnowledgeRetrieval;
    use crate::service::llm::tool_bridge::{ToolPort, ToolSurface};

    /// 固定事件流的模型桩；记录调用次数并可在第 N 次返回工具调用。
    struct StubModel {
        calls: Mutex<usize>,
        /// 每次调用的固定事件；为空时返回 pending 流
        events: Vec<Result<ChatEvent, ModelError>>,
    }

    impl StubModel {
        fn new(events: Vec<Result<ChatEvent, ModelError>>) -> Self {
            Self {
                calls: Mutex::new(0),
                events,
            }
        }

        fn call_count(&self) -> usize {
            *self.calls.lock().unwrap()
        }
    }

    #[async_trait]
    impl ChatModel for StubModel {
        async fn stream(&self, _request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            *self.calls.lock().unwrap() += 1;
            Ok(Box::pin(stream::iter(self.events.clone())))
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub"
        }
    }

    /// 会话仓储桩：上下文固定一条用户消息，记录助手落库。
    #[derive(Default)]
    struct StubRepo {
        messages: Mutex<Vec<ConversationMessage>>,
    }

    #[async_trait]
    impl ConversationRepository for StubRepo {
        async fn list_by_user(&self, _user_id: i64) -> anyhow::Result<Vec<Conversation>> {
            Ok(Vec::new())
        }

        async fn find(&self, _user_id: i64, _id: i64) -> anyhow::Result<Option<Conversation>> {
            Ok(None)
        }

        async fn create(&self, _user_id: i64, _title: &str) -> anyhow::Result<Conversation> {
            anyhow::bail!("测试桩不创建会话")
        }

        async fn delete(&self, _user_id: i64, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn append_message_with_attachments(
            &self,
            _conversation_id: i64,
            role: Role,
            content: &str,
            _attachments: &[crate::domain::llm::AttachmentInput],
        ) -> anyhow::Result<ConversationMessage> {
            let mut messages = self.messages.lock().unwrap();
            let message = ConversationMessage {
                id: messages.len() as i64 + 1,
                role,
                content: content.to_string(),
                created_at: Utc::now(),
            };
            messages.push(message.clone());
            Ok(message)
        }

        async fn recent_messages(
            &self,
            _conversation_id: i64,
            _limit: i64,
        ) -> anyhow::Result<Vec<ConversationMessage>> {
            Ok(vec![ConversationMessage {
                id: 1,
                role: Role::User,
                content: "查一下用户".to_string(),
                created_at: Utc::now(),
            }])
        }

        async fn update_title_if_default(
            &self,
            _conversation_id: i64,
            _title: &str,
            _default_title: &str,
        ) -> anyhow::Result<bool> {
            Ok(false)
        }
    }

    /// 运行仓储桩：起跑即成功，记录失败收尾的文案。
    #[derive(Default)]
    struct RecordingRunRepo {
        failed: Mutex<Vec<String>>,
        /// 已持久化的上下文元数据：校验段顺序与用量偏差
        context_metas: Mutex<Vec<serde_json::Value>>,
    }

    #[async_trait]
    impl RunRepository for RecordingRunRepo {
        async fn create(
            &self,
            _input: crate::domain::llm::NewRun,
        ) -> anyhow::Result<crate::domain::llm::RunRecord> {
            anyhow::bail!("测试桩不创建排队运行")
        }

        async fn create_running(
            &self,
            _input: crate::domain::llm::NewRun,
            _owner: &str,
            _lease_seconds: i64,
        ) -> anyhow::Result<crate::domain::llm::RunRecord> {
            anyhow::bail!("测试桩不创建在线运行")
        }

        async fn load(
            &self,
            _run_id: i64,
        ) -> anyhow::Result<Option<crate::domain::llm::RunRecord>> {
            Ok(None)
        }

        async fn claim(
            &self,
            _owner: &str,
            _limit: i64,
            _lease_seconds: i64,
        ) -> anyhow::Result<Vec<crate::domain::llm::RunRecord>> {
            Ok(Vec::new())
        }

        async fn claim_retries(
            &self,
            _owner: &str,
            _limit: i64,
            _lease_seconds: i64,
        ) -> anyhow::Result<Vec<crate::domain::llm::RunRecord>> {
            Ok(Vec::new())
        }

        async fn reschedule_expired(
            &self,
            _backoff_base_secs: u64,
            _backoff_max_secs: u64,
        ) -> anyhow::Result<u64> {
            Ok(0)
        }

        async fn dead_letter_exhausted(&self) -> anyhow::Result<u64> {
            Ok(0)
        }

        async fn start(
            &self,
            run_id: i64,
            _owner: &str,
            _lease_seconds: i64,
        ) -> anyhow::Result<Option<crate::domain::llm::RunRecord>> {
            Ok(Some(crate::domain::llm::RunRecord {
                id: run_id,
                conversation_id: 7,
                user_id: 1,
                dept_id: Some(1),
                status: RunStatus::Running,
                step_count: 0,
                tool_call_count: 0,
                input_tokens: 0,
                output_tokens: 0,
                cost_micros: 0,
                trace_id: Some("trace".to_string()),
                max_steps: 24,
                max_tool_calls: 48,
                deadline_at: None,
                cancel_requested: false,
                last_error: None,
                attempt: 1,
                prompt_version_id: None,
                agent_id: None,
                agent_version_id: None,
                locale: None,
            }))
        }

        async fn renew_lease(
            &self,
            _run_id: i64,
            _owner: &str,
            _lease_seconds: i64,
        ) -> anyhow::Result<bool> {
            Ok(true)
        }

        async fn request_cancel(&self, _run_id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn finish(&self, _run_id: i64, _stop: StopReason) -> anyhow::Result<bool> {
            Ok(true)
        }

        async fn fail(&self, _run_id: i64, message: &str) -> anyhow::Result<bool> {
            self.failed.lock().unwrap().push(message.to_string());
            Ok(true)
        }

        async fn append_step(&self, _run_id: i64, step: &StepInput) -> anyhow::Result<RunCounters> {
            if let Some(meta) = step.context_meta.as_ref() {
                self.context_metas.lock().unwrap().push(meta.clone());
            }
            Ok(RunCounters::default())
        }

        async fn steps(&self, _run_id: i64) -> anyhow::Result<Vec<crate::domain::llm::StoredStep>> {
            Ok(Vec::new())
        }

        async fn queue_metrics(&self) -> anyhow::Result<crate::domain::llm::QueueMetrics> {
            Ok(crate::domain::llm::QueueMetrics::default())
        }
    }

    /// 事件收集器：按顺序记录，供断言。
    #[derive(Default)]
    struct RecordingSink {
        events: Mutex<Vec<&'static str>>,
        contents: Mutex<Vec<String>>,
    }

    impl RunSink for RecordingSink {
        fn emit(&self, event: RunEvent) {
            let label = match &event {
                RunEvent::Content { text } => {
                    self.contents.lock().unwrap().push(text.clone());
                    "content"
                }
                RunEvent::Reasoning { .. } => "reasoning",
                RunEvent::ToolCall { .. } => "tool_call",
                RunEvent::ToolResult { .. } => "tool_result",
                RunEvent::Title { .. } => "title",
                RunEvent::Finished(_) => "finished",
                RunEvent::Error { .. } => "error",
            };
            self.events.lock().unwrap().push(label);
        }
    }

    fn usage(input: i64, output: i64) -> TokenUsage {
        TokenUsage {
            input,
            output,
            total: input + output,
        }
    }

    fn end(finish_reason: &str) -> ChatEvent {
        ChatEvent::End {
            model: Some("stub".to_string()),
            usage: usage(3, 2),
            finish_reason: Some(finish_reason.to_string()),
            content: None,
            reasoning: None,
        }
    }

    fn caller() -> CallerContext {
        CallerContext {
            user_id: 1,
            dept_id: Some(1),
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: 1 },
            dept_subtree: Some(vec![1]),
            scope_rank: 1,
        }
    }

    fn job(
        model: Arc<dyn ChatModel>,
        repo: Arc<dyn ConversationRepository>,
        sink: Arc<dyn RunSink>,
        limits: RunLimits,
    ) -> RunJob {
        RunJob {
            run_id: 1,
            user_id: 1,
            conversation_id: 7,
            user_text: "查一下用户".to_string(),
            title_pending: false,
            model,
            repo,
            run_repo: None,
            worker_id: "test".to_string(),
            lease_seconds: 60,
            sink,
            bridge: None,
            memory: None,
            knowledge: None,
            summarizer: None,
            exporter: None,
            context_token_budget: 0,
            tool_result_max_tokens: 4000,
            tool_result_total_tokens: 8000,
            tool_result_max_rounds: 4,
            caller: caller(),
            limits,
            timeout: Duration::from_secs(1),
            system_prompt: "你是助手".to_string(),
            output_contract: OutputContract::default(),
            locale: None,
            user_prompt: None,
            prompt_version: None,
            working_state_enabled: true,
            last_error: None,
            model_name: None,
            catalog: None,
            temperature: None,
            max_tokens: None,
            trace_id: None,
            observability: LlmObservabilityConfig::default(),
        }
    }

    #[test]
    fn model_prices_prefer_catalog_then_fall_back_to_global() {
        let mut job = job(
            Arc::new(StubModel::new(vec![])),
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );
        job.observability.price_input_micros = 1;
        job.observability.price_output_micros = 2;
        assert_eq!(model_prices(&job, "missing"), (1, 2));

        job.catalog = Some(Arc::new(ModelCatalog::new(
            "primary",
            vec![ModelSpec {
                name: "primary".to_string(),
                provider: String::new(),
                base_url: String::new(),
                api_key_env: String::new(),
                price_input_micros: 500_000,
                price_output_micros: 2_000_000,
                fallback_order: 0,
                enabled: true,
            }],
        )));
        assert_eq!(model_prices(&job, "primary"), (500_000, 2_000_000));
    }

    #[tokio::test]
    async fn drives_model_reply_persist_and_finish() {
        let model = Arc::new(StubModel::new(vec![
            Ok(ChatEvent::ContentDelta("共有".to_string())),
            Ok(ChatEvent::ContentDelta("3 位用户".to_string())),
            Ok(end("stop")),
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());

        let outcome = run(job(
            model.clone(),
            repo.clone(),
            sink.clone(),
            RunLimits::default(),
        ))
        .await
        .unwrap();

        assert_eq!(outcome.stop, StopReason::Completed);
        assert_eq!(outcome.usage.total, 5);
        assert_eq!(model.call_count(), 1);
        // 先落库再回执
        let messages = repo.messages.lock().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, Role::Assistant);
        assert_eq!(messages[0].content, "共有3 位用户");

        let events = sink.events.lock().unwrap();
        assert_eq!(events.as_slice(), ["content", "content", "finished"]);
    }

    #[tokio::test]
    async fn retries_once_when_reply_violates_output_contract() {
        let model = Arc::new(SequenceModel::new(vec![
            vec![
                Ok(ChatEvent::ContentDelta("不是 JSON".to_string())),
                Ok(end("stop")),
            ],
            vec![
                Ok(ChatEvent::ContentDelta(
                    "```json\n{\"answer\":\"好的\"}\n```".to_string(),
                )),
                Ok(end("stop")),
            ],
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());
        let mut job = job(model.clone(), repo.clone(), sink, RunLimits::default());
        job.output_contract = OutputContract {
            schema: Some(json!({
                "type": "object",
                "required": ["answer"],
                "properties": { "answer": { "type": "string" } }
            })),
            tool_mode: crate::domain::ToolMode::Auto,
        };

        let outcome = run(job).await.unwrap();
        assert_eq!(outcome.stop, StopReason::Completed);
        assert_eq!(model.call_count(), 2, "契约失败只纠偏一次");
        let requests = model.requests();
        let retried = requests[1].messages.last().unwrap().content.as_str();
        assert!(
            retried.contains("不符合输出契约"),
            "重试请求需附带契约纠偏指令：{retried}"
        );
        let messages = repo.messages.lock().unwrap();
        assert_eq!(messages.len(), 1, "只落库最终合法回复");
        assert_eq!(messages[0].content, "```json\n{\"answer\":\"好的\"}\n```");
    }

    #[tokio::test]
    async fn forwards_reasoning_and_tool_calls_without_dropping() {
        let sink = RecordingSink::default();
        let stream: ChatEventStream = Box::pin(stream::iter(vec![
            Ok(ChatEvent::ReasoningDelta("先想一下".to_string())),
            Ok(ChatEvent::ToolCall(ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: json!({ "page": 1 }),
            })),
            Ok(end("tool_calls")),
        ]));

        let outcome = stream_with_tracking(stream, &sink, Instant::now())
            .await
            .unwrap();
        let completion = outcome.completion;

        assert_eq!(completion.tool_calls.len(), 1);
        assert_eq!(completion.tool_calls[0].id, "call-1");
        assert_eq!(
            completion.reasoning.as_deref(),
            Some("先想一下"),
            "推理内容必须保留"
        );
        assert!(
            outcome.first_token_ms.is_some(),
            "收到首个增量时应记录首包耗时"
        );
        assert_eq!(
            sink.events.lock().unwrap().as_slice(),
            ["reasoning", "tool_call"]
        );
    }

    #[tokio::test]
    async fn drops_empty_name_tool_calls() {
        let sink = RecordingSink::default();
        let stream: ChatEventStream = Box::pin(stream::iter(vec![
            Ok(ChatEvent::ToolCall(ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: json!({ "page": 1 }),
            })),
            Ok(ChatEvent::ToolCall(ToolCall {
                id: "call_0".to_string(),
                name: String::new(),
                arguments: json!({}),
            })),
            Ok(end("tool_calls")),
        ]));

        let outcome = stream_with_tracking(stream, &sink, Instant::now())
            .await
            .unwrap();
        let completion = outcome.completion;

        assert_eq!(completion.tool_calls.len(), 1, "空名调用不得进入补全");
        assert_eq!(completion.tool_calls[0].id, "call-1");
        assert_eq!(
            sink.events.lock().unwrap().as_slice(),
            ["tool_call"],
            "空名调用不得投递前端"
        );
    }

    #[test]
    fn first_token_is_recorded_once() {
        let started = Instant::now();
        let mut first_token_ms = None;
        mark_first_token(&mut first_token_ms, started);
        assert!(first_token_ms.is_some(), "首个增量应记录首包耗时");

        let recorded = first_token_ms;
        mark_first_token(&mut first_token_ms, started);
        assert_eq!(first_token_ms, recorded, "后续增量不得覆盖首包耗时");
    }

    #[tokio::test]
    async fn merges_streamed_tool_call_argument_fragments() {
        let fragment = |arguments: serde_json::Value| {
            Ok(ChatEvent::ToolCall(ToolCall {
                id: "call-1".to_string(),
                name: "memory.save".to_string(),
                arguments,
            }))
        };
        let events = vec![
            fragment(json!("")),
            fragment(json!("{\"content\": \"紫罗兰-7\"")),
            fragment(json!("{\"content\": \"紫罗兰-7\", \"kind\": \"fact\"}")),
            Ok(end("tool_calls")),
        ];
        let stream: ChatEventStream = Box::pin(stream::iter(events));
        let sink = RecordingSink::default();

        let outcome = stream_with_tracking(stream, &sink, Instant::now())
            .await
            .unwrap();

        assert_eq!(
            outcome.completion.tool_calls.len(),
            1,
            "同一 id 的流式片段只能合并为一次调用"
        );
        let call = &outcome.completion.tool_calls[0];
        assert_eq!(call.arguments["content"], "紫罗兰-7");
        assert_eq!(call.arguments["kind"], "fact");
        let labels = sink.events.lock().unwrap();
        assert_eq!(
            labels.iter().filter(|label| **label == "tool_call").count(),
            1,
            "前端只应收到合并后的工具调用"
        );
    }

    #[tokio::test]
    async fn executes_tool_branch_then_asks_model_again() {
        // 第一次返回工具调用，第二次给出最终回复
        let model = Arc::new(SequenceModel::new(vec![
            vec![
                Ok(ChatEvent::ToolCall(ToolCall {
                    id: "call-1".to_string(),
                    name: "user.list".to_string(),
                    arguments: json!({}),
                })),
                Ok(end("tool_calls")),
            ],
            vec![
                Ok(ChatEvent::ContentDelta("已确认".to_string())),
                Ok(end("stop")),
            ],
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());

        let outcome = run(job(model.clone(), repo, sink.clone(), RunLimits::default()))
            .await
            .unwrap();

        assert_eq!(outcome.stop, StopReason::Completed);
        assert_eq!(model.call_count(), 2);
        let events = sink.events.lock().unwrap();
        assert!(events.contains(&"tool_result"));
        assert_eq!(events.last().copied(), Some("finished"));
    }

    #[tokio::test]
    async fn exposes_tools_and_feeds_rounds_back_to_model() {
        /// 工具端口桩：暴露一个工具并把调用回填为固定结果。
        struct StubPort;

        #[async_trait]
        impl ToolPort for StubPort {
            async fn surface(&self) -> anyhow::Result<ToolSurface> {
                let defs = vec![ToolDef {
                    name: "user.list".to_string(),
                    description: "用户列表".to_string(),
                    input_schema: json!({ "type": "object" }),
                }];
                Ok(ToolSurface {
                    candidates: defs.clone(),
                    defs,
                    hint: None,
                })
            }

            async fn execute(&self, calls: &[ToolCall]) -> Vec<ToolResult> {
                calls
                    .iter()
                    .cloned()
                    .map(|call| ToolResult {
                        call,
                        output: "{\"total\":2}".to_string(),
                    })
                    .collect()
            }
        }

        let model = Arc::new(SequenceModel::new(vec![
            vec![
                Ok(ChatEvent::ToolCall(ToolCall {
                    id: "call-1".to_string(),
                    name: "user.list".to_string(),
                    arguments: json!({}),
                })),
                Ok(end("tool_calls")),
            ],
            vec![
                Ok(ChatEvent::ContentDelta("共有 2 位用户".to_string())),
                Ok(end("stop")),
            ],
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());
        let mut job = job(model.clone(), repo, sink, RunLimits::default());
        job.bridge = Some(Arc::new(StubPort));

        let outcome = run(job).await.unwrap();
        assert_eq!(outcome.stop, StopReason::Completed);

        let requests = model.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].tools.len(), 1, "首轮就应向模型暴露工具");
        assert!(requests[0].rounds.is_empty());
        assert_eq!(requests[1].rounds.len(), 1, "工具轮次需在下一轮回填");
        let tool_output = &requests[1].rounds[0].results[0].output;
        assert!(tool_output.starts_with("{\"total\":2}"));
        assert!(
            tool_output.ends_with("</working_state>"),
            "工作记忆应挂在最后一个工具结果尾部"
        );
        assert!(
            !requests[1]
                .messages
                .iter()
                .any(|message| message.content.contains("<working_state>")),
            "有工具轮次时工作记忆不重复挂到消息上"
        );
    }

    #[tokio::test]
    async fn stops_on_empty_output_limit() {
        let model = Arc::new(StubModel::new(vec![
            Ok(ChatEvent::ContentDelta("   ".to_string())),
            Ok(end("stop")),
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());
        let limits = RunLimits {
            max_empty_outputs: 1,
            ..RunLimits::default()
        };

        let outcome = run(job(model, repo, sink, limits)).await.unwrap();
        assert_eq!(outcome.stop, StopReason::EmptyOutput);
        assert!(outcome.content.is_empty());
    }

    #[tokio::test]
    async fn stops_on_max_steps_without_extra_model_call() {
        let model = Arc::new(StubModel::new(vec![
            Ok(ChatEvent::ContentDelta(String::new())),
            Ok(end("stop")),
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());
        let limits = RunLimits {
            max_steps: 1,
            ..RunLimits::default()
        };

        let outcome = run(job(model.clone(), repo, sink, limits)).await.unwrap();
        assert_eq!(outcome.stop, StopReason::MaxSteps);
        assert_eq!(model.call_count(), 1);
    }

    #[tokio::test]
    async fn model_error_emits_error_and_skips_persist() {
        let model = Arc::new(StubModel::new(vec![Err(ModelError::new(
            ModelErrorKind::Auth,
            "API Key 不可用",
        ))]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());

        let error = run(job(model, repo.clone(), sink.clone(), RunLimits::default()))
            .await
            .unwrap_err();

        assert_eq!(error.kind, ModelErrorKind::Auth);
        assert_eq!(sink.events.lock().unwrap().as_slice(), ["error"]);
        assert!(repo.messages.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn model_failure_marks_run_failed_through_shared_path() {
        let model = Arc::new(StubModel::new(vec![Err(ModelError::new(
            ModelErrorKind::Auth,
            "API Key 不可用",
        ))]));
        let sink = Arc::new(RecordingSink::default());
        let run_repo = Arc::new(RecordingRunRepo::default());
        let mut job = job(
            model,
            Arc::new(StubRepo::default()),
            sink.clone(),
            RunLimits::default(),
        );
        job.run_repo = Some(run_repo.clone());

        let error = run(job).await.unwrap_err();

        assert_eq!(error.kind, ModelErrorKind::Auth);
        // 失败收尾的公共路径：置 failed 与投递 Error 都必须发生
        assert_eq!(
            run_repo.failed.lock().unwrap().as_slice(),
            ["API Key 不可用"]
        );
        assert_eq!(sink.events.lock().unwrap().as_slice(), ["error"]);
    }

    #[tokio::test]
    async fn irrelevant_reply_retries_once_then_finishes() {
        // 意图为「删除用户」，但模型两次都答非所问
        let model = Arc::new(StubModel::new(vec![
            Ok(ChatEvent::ContentDelta("今天天气不错".to_string())),
            Ok(end("stop")),
        ]));
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());
        let mut job = job(model.clone(), repo, sink, RunLimits::default());
        job.user_text = "删除用户 3".to_string();

        let outcome = run(job).await.unwrap();
        assert_eq!(outcome.stop, StopReason::IrrelevantContent);
        assert_eq!(model.call_count(), 2, "重试一次后终止");
    }

    /// 按调用序号返回不同事件序列的模型桩。
    struct SequenceModel {
        calls: Mutex<usize>,
        sequences: Vec<Vec<Result<ChatEvent, ModelError>>>,
        requests: Mutex<Vec<ChatRequest>>,
    }

    impl SequenceModel {
        fn new(sequences: Vec<Vec<Result<ChatEvent, ModelError>>>) -> Self {
            Self {
                calls: Mutex::new(0),
                sequences,
                requests: Mutex::new(Vec::new()),
            }
        }

        fn call_count(&self) -> usize {
            *self.calls.lock().unwrap()
        }

        fn requests(&self) -> Vec<ChatRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl ChatModel for SequenceModel {
        async fn stream(&self, request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            self.requests.lock().unwrap().push(request);
            let mut calls = self.calls.lock().unwrap();
            let index = (*calls).min(self.sequences.len().saturating_sub(1));
            *calls += 1;
            Ok(Box::pin(stream::iter(self.sequences[index].clone())))
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub"
        }
    }

    /// 建连失败模型桩：按队列返回错误，耗尽后返回固定事件流。
    struct FlakyModel {
        calls: Mutex<usize>,
        failures: Mutex<std::collections::VecDeque<ModelError>>,
        events: Vec<Result<ChatEvent, ModelError>>,
    }

    impl FlakyModel {
        fn new(failures: Vec<ModelError>, events: Vec<Result<ChatEvent, ModelError>>) -> Self {
            Self {
                calls: Mutex::new(0),
                failures: Mutex::new(failures.into()),
                events,
            }
        }

        fn call_count(&self) -> usize {
            *self.calls.lock().unwrap()
        }
    }

    #[async_trait]
    impl ChatModel for FlakyModel {
        async fn stream(&self, _request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            *self.calls.lock().unwrap() += 1;
            if let Some(error) = self.failures.lock().unwrap().pop_front() {
                return Err(error);
            }
            Ok(Box::pin(stream::iter(self.events.clone())))
        }

        fn provider(&self) -> &str {
            "flaky"
        }

        fn model(&self) -> &str {
            "flaky"
        }
    }

    /// 记录请求的模型桩：用于断言注入位置与工作记忆。
    #[derive(Default)]
    struct RequestRecordingModel {
        requests: Mutex<Vec<ChatRequest>>,
    }

    #[async_trait]
    impl ChatModel for RequestRecordingModel {
        async fn stream(&self, request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            self.requests.lock().unwrap().push(request);
            Ok(Box::pin(stream::iter(vec![
                Ok(ChatEvent::ContentDelta("好的".to_string())),
                Ok(end("stop")),
            ])))
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub"
        }
    }

    /// 固定召回块的记忆桩：附带记忆 id 与内容指纹。
    struct StubMemory;

    #[async_trait]
    impl MemoryPort for StubMemory {
        async fn recall(&self, query: &str) -> Option<MemoryInjection> {
            assert_eq!(query, "查一下用户");
            Some(MemoryInjection {
                block: "<memory_context>\n长期记忆：用户偏好中文\n</memory_context>".to_string(),
                ids: vec![7],
                hash: "fingerprint".to_string(),
            })
        }
    }

    /// 记录导出轨迹的桩。
    #[derive(Default)]
    struct RecordingExporter {
        traces: Mutex<Vec<RunTrace>>,
    }

    #[async_trait]
    impl TraceExporter for RecordingExporter {
        async fn export(&self, trace: &RunTrace) -> anyhow::Result<()> {
            self.traces.lock().unwrap().push(trace.clone());
            Ok(())
        }
    }

    /// 固定预检索结果的桩：注入块与一条引用。
    struct StubKnowledge;

    #[async_trait]
    impl KnowledgePort for StubKnowledge {
        async fn retrieve(&self, query: &str) -> Option<KnowledgeRetrieval> {
            assert_eq!(query, "查一下用户");
            Some(KnowledgeRetrieval {
                block: "<knowledge_context>文档片段</knowledge_context>".to_string(),
                citations: vec![json!({"chunkId": "99", "docId": "3"})],
            })
        }
    }

    /// 取最后一条用户消息正文。
    fn last_user_content(request: &ChatRequest) -> String {
        request
            .messages
            .iter()
            .rev()
            .find(|message| message.role == Role::User)
            .map(|message| message.content.clone())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn injects_recalled_memory_into_user_message() {
        let model = Arc::new(RequestRecordingModel::default());
        let repo = Arc::new(StubRepo::default());
        let sink = Arc::new(RecordingSink::default());
        let mut job = job(model.clone(), repo, sink, RunLimits::default());
        job.memory = Some(Arc::new(StubMemory));
        run(job).await.unwrap();

        let requests = model.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        let system = request.system.as_deref().unwrap_or_default();
        assert!(system.contains("你是助手"), "静态提示保留");
        assert!(
            system.contains(crate::domain::llm::CONTEXT_DATA_POLICY),
            "稳定的数据边界策略必须进入 system"
        );
        assert!(!system.contains("用户偏好中文"), "记忆不能进入 system");

        let last_user = request
            .messages
            .iter()
            .rev()
            .find(|message| message.role == Role::User)
            .expect("本轮应有用户消息");
        assert!(last_user.content.contains("<memory_context>"));
        assert!(last_user.content.contains("用户偏好中文"));
    }

    #[tokio::test]
    async fn injects_prefetched_knowledge_and_reports_citations() {
        let model = Arc::new(RequestRecordingModel::default());
        let sink = Arc::new(RecordingSink::default());
        let mut job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            sink,
            RunLimits::default(),
        );
        job.knowledge = Some(Arc::new(StubKnowledge));
        let outcome = run(job).await.unwrap();

        let requests = model.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let last_user = last_user_content(&requests[0]);
        assert!(
            last_user.contains("<knowledge_context>"),
            "预检索块应注入本轮用户消息"
        );
        assert!(last_user.contains("文档片段"));
        assert!(
            outcome
                .citations
                .iter()
                .any(|citation| citation["chunkId"] == "99"),
            "预检索引用应随 run 收尾下发"
        );
    }

    #[tokio::test]
    async fn exports_run_trace_after_finish() {
        let model = Arc::new(RequestRecordingModel::default());
        let exporter = Arc::new(RecordingExporter::default());
        let mut job = job(
            model,
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );
        job.exporter = Some(exporter.clone());
        let outcome = run(job).await.unwrap();

        let traces = exporter.traces.lock().unwrap();
        assert_eq!(traces.len(), 1, "收尾应导出一次轨迹");
        assert_eq!(traces[0].run_id, outcome.run_id);
        assert_eq!(traces[0].conversation_id, 7);
        assert_eq!(traces[0].stop_reason, "completed");
        assert_eq!(traces[0].trace_id.len(), 32);
    }

    #[tokio::test]
    async fn context_meta_records_memory_identity_prompt_version_and_usage_delta() {
        // 有正文回复，避免空输出触发重试
        let model = Arc::new(RequestRecordingModel::default());
        let run_repo = Arc::new(RecordingRunRepo::default());
        let mut job = job(
            model,
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );
        job.run_repo = Some(run_repo.clone());
        job.memory = Some(Arc::new(StubMemory));
        job.prompt_version = Some(42);
        run(job).await.unwrap();

        let metas = run_repo.context_metas.lock().unwrap();
        assert_eq!(metas.len(), 1, "一次成功的模型调用落一条元数据");
        let meta = &metas[0];
        assert_eq!(
            meta["sectionOrder"],
            json!([
                "pinned",
                "summary",
                "recent",
                "retrieved",
                "memory",
                "working",
                "tool"
            ])
        );
        assert_eq!(meta["memoryIds"], json!([7]));
        assert_eq!(meta["memoryHash"], "fingerprint");
        assert_eq!(meta["promptVersion"], 42);
        // 桩模型固定返回 input=3；估算偏差按实际减估算写入
        assert_eq!(meta["actualInputTokens"], 3);
        let estimated = meta["estimatedTokens"].as_i64().unwrap();
        assert_eq!(meta["estimateDelta"], 3 - estimated);
    }

    #[tokio::test]
    async fn working_state_carries_last_error_and_honors_switch() {
        // 开启：目标、进度与最近错误注入到最后一条消息尾部
        let model = Arc::new(RequestRecordingModel::default());
        let mut run_job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );
        run_job.last_error = Some("上游超时\n请稍后重试".to_string());
        run(run_job).await.unwrap();

        let content = {
            let requests = model.requests.lock().unwrap();
            last_user_content(&requests[0])
        };
        assert!(content.contains("<working_state>"));
        assert!(content.contains("最近错误：上游超时 请稍后重试"));

        // 关闭：不注入工作记忆
        let model = Arc::new(RequestRecordingModel::default());
        let mut run_job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );
        run_job.working_state_enabled = false;
        run(run_job).await.unwrap();

        let content = {
            let requests = model.requests.lock().unwrap();
            last_user_content(&requests[0])
        };
        assert!(!content.contains("<working_state>"));
    }

    fn fast_retry(max_retries: u32) -> RetryPolicy {
        RetryPolicy {
            max_retries,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
        }
    }

    #[tokio::test]
    async fn retries_rate_limited_connect_then_streams_once() {
        let model = Arc::new(FlakyModel::new(
            vec![ModelError {
                kind: ModelErrorKind::RateLimited,
                message: "请求过于频繁".to_string(),
                retry_after: Some(Duration::from_millis(1)),
            }],
            vec![
                Ok(ChatEvent::ContentDelta("好的".to_string())),
                Ok(end("stop")),
            ],
        ));
        let sink = Arc::new(RecordingSink::default());
        let job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            sink.clone(),
            RunLimits::default(),
        );

        let outcome =
            call_model_with_policy(&job, ChatRequest::default(), Instant::now(), fast_retry(1))
                .await
                .unwrap();

        assert_eq!(outcome.completion.content, "好的");
        assert_eq!(model.call_count(), 2);
        assert_eq!(sink.contents.lock().unwrap().as_slice(), ["好的"]);
    }

    #[tokio::test]
    async fn does_not_retry_terminal_connect_error() {
        let model = Arc::new(FlakyModel::new(
            vec![ModelError::new(ModelErrorKind::Auth, "密钥无效")],
            Vec::new(),
        ));
        let job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );

        let error =
            call_model_with_policy(&job, ChatRequest::default(), Instant::now(), fast_retry(2))
                .await
                .unwrap_err();

        assert_eq!(error.kind, ModelErrorKind::Auth);
        assert!(!error.message.contains("已重试"));
        assert_eq!(model.call_count(), 1);
    }

    #[tokio::test]
    async fn reports_retry_count_when_connect_retries_exhausted() {
        let model = Arc::new(FlakyModel::new(
            vec![
                ModelError::new(ModelErrorKind::Upstream, "上游 502"),
                ModelError::new(ModelErrorKind::Upstream, "上游 502"),
            ],
            Vec::new(),
        ));
        let job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );

        let error =
            call_model_with_policy(&job, ChatRequest::default(), Instant::now(), fast_retry(1))
                .await
                .unwrap_err();

        assert_eq!(model.call_count(), 2);
        assert!(error.message.contains("已重试 1 次"));
    }

    #[tokio::test]
    async fn does_not_retry_after_streaming_has_started() {
        let model = Arc::new(StubModel::new(vec![
            Ok(ChatEvent::ContentDelta("部分".to_string())),
            Err(ModelError::new(ModelErrorKind::Upstream, "流中断")),
        ]));
        let job = job(
            model.clone(),
            Arc::new(StubRepo::default()),
            Arc::new(RecordingSink::default()),
            RunLimits::default(),
        );

        let error =
            call_model_with_policy(&job, ChatRequest::default(), Instant::now(), fast_retry(2))
                .await
                .unwrap_err();

        assert_eq!(error.kind, ModelErrorKind::Upstream);
        assert_eq!(model.call_count(), 1, "已下发增量后不得重放");
    }

    #[test]
    fn collects_and_dedupes_knowledge_citations() {
        let hit = |chunk: &str| {
            serde_json::json!({
                "spaceId": "1",
                "folderId": "2",
                "docId": "3",
                "chunkId": chunk,
                "title": "主板维修",
                "path": "售后手册 / 主板",
                "snippet": "先检查供电",
                "score": 5.0
            })
        };
        let results = vec![
            ToolResult {
                call: ToolCall {
                    id: "a".to_string(),
                    name: "kb.search".to_string(),
                    arguments: serde_json::json!({}),
                },
                output: serde_json::json!({
                    "hits": [hit("10"), hit("11")],
                    "noAnswer": false
                })
                .to_string(),
            },
            ToolResult {
                call: ToolCall {
                    id: "b".to_string(),
                    name: "kb.ask".to_string(),
                    arguments: serde_json::json!({}),
                },
                output: serde_json::json!({
                    "hits": [hit("11"), hit("12")],
                    "noAnswer": false
                })
                .to_string(),
            },
            ToolResult {
                call: ToolCall {
                    id: "c".to_string(),
                    name: "user.list".to_string(),
                    arguments: serde_json::json!({}),
                },
                output: "[]".to_string(),
            },
        ];
        let mut citations = Vec::new();
        collect_citations(&results, &mut citations);
        assert_eq!(citations.len(), 3, "按 chunkId 去重且忽略非知识库工具");
        assert_eq!(citations[0]["chunkId"], "10");
        assert_eq!(citations[2]["chunkId"], "12");
    }
}
