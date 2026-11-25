//! 启动期运行恢复：接管排队中或租约过期的 run 并续跑（L3.4）。
//!
//! 现状边界：
//! - 只在启动时扫描一次，周期扫描 / 指数退避 / 死信随 L4 接入；
//! - 没有在线客户端，事件只写日志；正文与终态以数据库为准，客户端可重新拉取。

use std::sync::Arc;
use std::time::Duration;

use crate::domain::llm::{ChatModel, DEFAULT_CONVERSATION_TITLE, Role, RunRecord};
use crate::service::access::{AccessService, CallerContext};
use crate::service::llm::chat;
use crate::service::llm::policy;
use crate::service::llm::runner::{self, LEASE_SECONDS, RunEvent, RunJob, RunSink};
use crate::service::llm::tool_bridge::{GatewayInvoker, ToolBridge, ToolPort};
use crate::state::AppState;

/// 单次恢复扫描领取的上限：避免启动瞬间打满连接池。
const RECOVERY_BATCH: i64 = 8;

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

/// 启动期恢复入口：未启用模型调用时直接跳过。
pub fn spawn_recovery(state: AppState) {
    if state.llm.is_none() {
        return;
    }
    tokio::spawn(async move {
        match recover(&state).await {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "已接管未完成的 run"),
            Err(error) => tracing::warn!(error = %error, "启动期 run 恢复扫描失败"),
        }
    });
}

/// 扫描一次并逐个起跑；单个 run 的失败不影响其他 run。
async fn recover(state: &AppState) -> anyhow::Result<usize> {
    let Some(model) = state.llm.clone() else {
        return Ok(0);
    };
    let owner = format!("recover-{}", std::process::id());
    let records = state
        .repos
        .runs
        .claim(&owner, RECOVERY_BATCH, LEASE_SECONDS)
        .await?;

    let mut started = 0;
    for record in records {
        let run_id = record.id;
        match build_job(state, model.clone(), &owner, record).await {
            Ok(job) => {
                tokio::spawn(async move {
                    if let Err(error) = runner::run(job).await {
                        tracing::debug!(error = %error, "恢复的 run 结束于错误");
                    }
                });
                started += 1;
            }
            Err(error) => {
                tracing::warn!(error = %error, run_id, "恢复 run 失败");
                let _ = state.repos.runs.fail(run_id, "恢复运行失败").await;
            }
        }
    }
    Ok(started)
}

/// 还原一次 run 所需的全部输入：调用者上下文、最后一条用户消息与工具桥。
async fn build_job(
    state: &AppState,
    model: Arc<dyn ChatModel>,
    owner: &str,
    record: RunRecord,
) -> anyhow::Result<RunJob> {
    let conversation = state
        .repos
        .conversations
        .find(record.user_id, record.conversation_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("会话不存在或无权访问"))?;
    let messages = state
        .repos
        .conversations
        .recent_messages(record.conversation_id, chat::CONTEXT_MESSAGE_LIMIT)
        .await?;
    let user_text = messages
        .iter()
        .rev()
        .find(|message| message.role == Role::User)
        .map(|message| message.content.clone())
        .unwrap_or_default();

    let caller = resolve_caller(state, record.user_id).await?;
    let bridge: Arc<dyn ToolPort> = Arc::new(ToolBridge::new(
        state.repos.tools.clone(),
        Arc::new(GatewayInvoker::from_state(state)),
        caller.clone(),
        policy::risk_policy(&state.config.llm),
        policy::tool_limits(&state.config.llm),
    ));

    Ok(RunJob {
        run_id: record.id,
        user_id: record.user_id,
        conversation_id: record.conversation_id,
        user_text,
        title_pending: conversation.title == DEFAULT_CONVERSATION_TITLE,
        model,
        repo: state.repos.conversations.clone(),
        run_repo: Some(state.repos.runs.clone()),
        worker_id: owner.to_string(),
        sink: Arc::new(LogSink { run_id: record.id }),
        bridge: Some(bridge),
        caller,
        limits: record.apply_limits(chat::run_limits(&state.config.llm)),
        timeout: Duration::from_secs(state.config.llm.timeout_seconds.max(1)),
        system_prompt: state.config.llm.system_prompt.clone(),
        temperature: state.config.llm.temperature,
        max_tokens: state.config.llm.max_tokens,
    })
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
