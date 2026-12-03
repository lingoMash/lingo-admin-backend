//! 队列 worker：领取排队 / 重试的 run 并续跑（L4）。
//!
//! 职责边界：
//! - 在线请求由 WS 以「新建即起跑」直驱，执行前先取共享并发许可；
//! - 启动期接管所有遗留排队 run；此后周期扫描只领取重试（`attempt > 0`），避免抢跑在线请求；
//! - 每 30s 先把超限 run 置死信，再把租约过期的 run 按 attempt 指数退避放回队列；
//! - 没有在线客户端，事件只写日志；正文与终态以数据库为准，客户端可重新拉取。

use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::{Instant, sleep};

use crate::config::LlmWorkerConfig;
use crate::domain::llm::{AgentVersionStatus, ChatModel, Role, RunRecord};
use crate::service::access::{AccessService, CallerContext};
use crate::service::llm::assembly::{RunAssembler, RunInput};
use crate::service::llm::context;
use crate::service::llm::memory::MemoryService;
use crate::service::llm::runner::{self, RunEvent, RunJob, RunSink};
use crate::service::prompt::PromptRuntime;
use crate::state::AppState;

/// 恢复用事件出口：没有在线客户端，只记录关键节点。
struct LogSink {
    run_id: i64,
}

impl RunSink for LogSink {
    fn emit(&self, event: RunEvent) {
        match event {
            RunEvent::ToolCall { call } => {
                tracing::debug!(run_id = self.run_id, tool = %call.name, "恢复运行调用工具");
            }
            RunEvent::ToolResult { call, .. } => {
                tracing::debug!(run_id = self.run_id, tool = %call.name, "恢复运行工具返回");
            }
            RunEvent::Finished(outcome) => {
                tracing::info!(
                    run_id = self.run_id,
                    status = outcome.stop.as_str(),
                    "恢复运行已完成"
                );
            }
            RunEvent::Error { error } => {
                tracing::warn!(run_id = self.run_id, error = %error, "恢复运行失败");
            }
            RunEvent::Content { .. } | RunEvent::Reasoning { .. } | RunEvent::Title { .. } => {}
        }
    }
}

/// 启动队列 worker：未启用模型调用时直接跳过。
pub fn spawn_worker(state: AppState) {
    let Some(model) = state.llm.clone() else {
        return;
    };
    tokio::spawn(async move {
        Worker {
            state,
            model,
            owner: format!("worker-{}", std::process::id()),
        }
        .run_loop()
        .await;
    });
}

struct Worker {
    state: AppState,
    model: Arc<dyn ChatModel>,
    /// 租约持有者标识：多实例下区分执行者
    owner: String,
}

impl Worker {
    /// 主循环：恢复扫描 + 按空闲许可领取 + 空轮询退避。
    async fn run_loop(&self) {
        let config = self.state.config.llm.worker.clone();
        let base_poll = Duration::from_millis(config.poll_interval_ms);
        let max_poll = Duration::from_millis(config.max_poll_interval_ms);
        let recover_every = Duration::from_secs(config.recover_interval_secs);
        let metrics_every = Duration::from_secs(
            self.state
                .config
                .llm
                .observability
                .queue_metrics_interval_secs,
        );
        let mut tasks = JoinSet::new();
        let mut next_recover = Instant::now();
        let mut next_metrics = Instant::now() + metrics_every;
        let snapshot_retention = self
            .state
            .config
            .llm
            .observability
            .memory_snapshot_retention_days;
        let mut next_snapshot_purge = Instant::now();
        let mut idle = base_poll;
        // 启动期先清空遗留排队 run，之后只领取重试
        let mut startup = true;

        loop {
            while tasks.try_join_next().is_some() {}

            if Instant::now() >= next_recover {
                self.recover_sweep(&config).await;
                next_recover = Instant::now() + recover_every;
            }

            if snapshot_retention > 0 && Instant::now() >= next_snapshot_purge {
                self.purge_memory_snapshots(snapshot_retention).await;
                next_snapshot_purge = Instant::now() + Duration::from_secs(3600);
            }

            if Instant::now() >= next_metrics {
                self.log_queue_metrics().await;
                next_metrics = Instant::now() + metrics_every;
            }

            let free = self.state.llm_semaphore.available_permits();
            if free > 0 {
                let claimed = if startup {
                    self.state
                        .repos
                        .runs
                        .claim(&self.owner, free as i64, config.lease_seconds)
                        .await
                } else {
                    self.state
                        .repos
                        .runs
                        .claim_retries(&self.owner, free as i64, config.lease_seconds)
                        .await
                };

                match claimed {
                    Ok(records) => {
                        if startup && records.len() < free {
                            startup = false;
                        }
                        idle = if records.is_empty() {
                            (idle * 2).min(max_poll)
                        } else {
                            base_poll
                        };
                        for record in records {
                            let state = self.state.clone();
                            let model = self.model.clone();
                            let owner = self.owner.clone();
                            let lease_seconds = config.lease_seconds;
                            tasks.spawn(async move {
                                // 领取数量按可用许可计算，此处许可应立即可得
                                let Ok(permit) = state.llm_semaphore.clone().acquire_owned().await
                                else {
                                    return;
                                };
                                let _permit = permit;
                                run_claimed(state, model, owner, lease_seconds, record).await;
                            });
                        }
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "领取运行失败");
                        idle = (idle * 2).min(max_poll);
                    }
                }
            }

            sleep(idle).await;
        }
    }

    /// 记忆快照保留策略：清理超期的回放正文，保留 token / 记忆 id 等结构元数据。
    async fn purge_memory_snapshots(&self, retention_days: u32) {
        let before = chrono::Utc::now() - chrono::Duration::days(i64::from(retention_days));
        match self.state.repos.runs.purge_memory_snapshots(before).await {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, retention_days, "记忆快照已按保留策略清理"),
            Err(error) => tracing::warn!(error = %error, "记忆快照清理失败"),
        }
    }

    /// 队列指标：状态计数、重试 / 死信与领取延迟，供日志与监控采集。
    async fn log_queue_metrics(&self) {
        match self.state.repos.runs.queue_metrics().await {
            Ok(metrics) => tracing::info!(
                queued = metrics.queued,
                running = metrics.running,
                waiting_approval = metrics.waiting_approval,
                completed = metrics.completed,
                failed = metrics.failed,
                cancelled = metrics.cancelled,
                dead_letters = metrics.dead_letters,
                retries = metrics.retries,
                claim_latency_avg_ms = metrics.claim_latency_avg_ms,
                "LLM 队列指标"
            ),
            Err(error) => tracing::warn!(error = %error, "队列指标读取失败"),
        }
    }

    /// 恢复扫描：先死信超限 run，再把其余租约过期 run 按退避放回队列。
    async fn recover_sweep(&self, config: &LlmWorkerConfig) {
        match self.state.repos.runs.dead_letter_exhausted().await {
            Ok(0) => {}
            Ok(count) => tracing::warn!(count, "运行超过最大重试次数，进入死信"),
            Err(error) => tracing::warn!(error = %error, "死信扫描失败"),
        }
        match self
            .state
            .repos
            .runs
            .reschedule_expired(config.backoff_base_secs, config.backoff_max_secs)
            .await
        {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "租约过期的运行已按退避重新排队"),
            Err(error) => tracing::warn!(error = %error, "租约回收失败"),
        }
        // 记忆保留策略与队列恢复同频：到期记录不再参与召回；关闭时 maintain 直接返回 0
        let service = MemoryService::new(
            self.state.repos.memories.clone(),
            self.state.config.llm.memory.clone(),
            self.state.kb_embedder.clone(),
        );
        match service.maintain().await {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "过期记忆已标记"),
            Err(error) => tracing::warn!(error = %error, "记忆保留策略执行失败"),
        }
    }
}

/// 执行一条已领取的 run；构造失败直接置 failed，避免反复重试坏数据。
async fn run_claimed(
    state: AppState,
    model: Arc<dyn ChatModel>,
    owner: String,
    lease_seconds: i64,
    record: RunRecord,
) {
    let run_id = record.id;
    match build_job(&state, model, &owner, lease_seconds, record).await {
        Ok(job) => {
            if let Err(error) = runner::run(job).await {
                tracing::debug!(error = %error, run_id, "恢复的 run 结束于错误");
            }
        }
        Err(error) => {
            tracing::warn!(error = %error, run_id, "恢复 run 失败");
            if let Err(fail_error) = state.repos.runs.fail(run_id, "恢复运行失败").await {
                tracing::warn!(error = %fail_error, run_id, "标记运行失败状态失败，等待租约回收");
            }
        }
    }
}

/// 还原一次 run 所需的全部输入：调用者上下文、最后一条用户消息与事件出口。
///
/// 记忆与工具桥的接线由 `assembly` 统一完成，这里只负责恢复路径的差异。
async fn build_job(
    state: &AppState,
    model: Arc<dyn ChatModel>,
    owner: &str,
    lease_seconds: i64,
    record: RunRecord,
) -> anyhow::Result<RunJob> {
    let run_id = record.id;
    // 语言锚点在创建时固化；恢复 run 沿用同一界面语言
    let locale = record.locale.clone();
    let conversation = state
        .repos
        .conversations
        .find(record.user_id, record.conversation_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("会话不存在或无权访问"))?;
    let messages = state
        .repos
        .conversations
        .recent_messages(record.conversation_id, context::CONTEXT_MESSAGE_LIMIT)
        .await?;
    let user_message = messages
        .iter()
        .rev()
        .find(|message| message.role == Role::User);
    let user_text = user_message
        .map(|message| message.content.clone())
        .unwrap_or_default();
    let source_message_id = user_message.map(|message| message.id);

    let caller = resolve_caller(state, record.user_id).await?;

    // 提示词：Agent run 按固定版本重渲染；旧 run 按 prompt_version_id 回放
    let runtime = PromptRuntime::new(
        state.repos.prompts.as_ref(),
        state.repos.users.as_ref(),
        state.repos.depts.as_ref(),
        state.repos.posts.as_ref(),
        &state.config.llm.system_prompt,
    );
    let (agent, rendered) = match record.agent_version_id {
        Some(version_id) => {
            let version = state
                .repos
                .agents
                .find_version(version_id)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Agent 版本缺失：{version_id}"))?;
            if version.status != AgentVersionStatus::Published {
                anyhow::bail!("Agent 版本已归档或不可用：{version_id}");
            }
            let rendered = runtime
                .resolve_version(version.prompt_version_id, record.user_id)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Agent 提示词版本快照缺失"))?;
            (Some(version.snapshot()), rendered)
        }
        None => {
            let rendered = match record.prompt_version_id {
                Some(version_id) => match runtime.resolve_version(version_id, record.user_id).await
                {
                    Ok(Some(rendered)) => rendered,
                    Ok(None) => {
                        tracing::warn!(run_id, version_id, "提示词版本快照缺失，回退配置");
                        runtime.fallback()
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, run_id, version_id, "提示词版本渲染失败，回退配置");
                        runtime.fallback()
                    }
                },
                None => runtime.fallback(),
            };
            (None, rendered)
        }
    };

    // 长期记忆：恢复运行同样注入历史记忆，来源消息为最后一条用户消息
    Ok(RunAssembler::from_state(state, model).assemble(RunInput {
        record,
        conversation,
        user_text,
        source_message_id,
        caller,
        sink: Arc::new(LogSink { run_id }),
        worker_id: owner.to_string(),
        lease_seconds,
        rendered_prompt: Some(rendered),
        agent,
        locale,
    }))
}

/// 恢复调用者上下文：用户被删除或角色失效时运行不可继续。
async fn resolve_caller(state: &AppState, user_id: i64) -> anyhow::Result<CallerContext> {
    AccessService::new(
        state.repos.users.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.depts.as_ref(),
    )
    .resolve(user_id)
    .await
    .map_err(|_| anyhow::anyhow!("调用者身份校验失败"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::llm::{StopReason, TokenUsage};

    #[test]
    fn log_sink_accepts_every_run_event() {
        // 只验证事件映射不 panic；日志由 tracing 收集
        let sink = LogSink { run_id: 1 };
        sink.emit(RunEvent::ToolCall {
            call: crate::domain::llm::ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: serde_json::json!({}),
            },
        });
        sink.emit(RunEvent::Finished(
            crate::service::llm::runner::RunOutcome {
                run_id: 1,
                stop: StopReason::Completed,
                content: String::new(),
                usage: TokenUsage::default(),
                finish_reason: Some("stop".to_string()),
                citations: Vec::new(),
            },
        ));
        sink.emit(RunEvent::Error {
            error: crate::domain::llm::ModelError::new(
                crate::domain::llm::ModelErrorKind::Other,
                "测试",
            ),
        });
    }
}
