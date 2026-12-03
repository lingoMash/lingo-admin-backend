//! 聊天执行：会话选择、附件校验、用户消息落库与 run 编排。
//!
//! 边界说明：
//! - 会话与消息持久化在 `llm_conversation` / `llm_message`；
//! - 多轮循环由 `service::llm::runner` 驱动，本模块只做协议适配与事件翻译；
//! - 工具执行（L3.3）与 run 落库（L3.4）已接入；队列扫描与恢复退避随 L4。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::Utc;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::Hub;
use super::protocol::{
    AttachmentRefPayload, ConversationDeletedPayload, ConversationListPayload,
    ConversationSummaryPayload, ConversationTitlePayload, DeltaPayload, DonePayload, Envelope,
    HistoryAttachmentPayload, HistoryMessagePayload, HistoryPayload, StartedPayload, UsagePayload,
    chat, delta_kind,
};
use super::session::Outbound;
use crate::domain::llm::{
    AttachmentInput, Conversation, DEFAULT_CONVERSATION_TITLE, MAX_ATTACHMENT_NAME_CHARS,
    MessageAttachment, ModelError, ModelErrorKind, NewRun, Role,
};
use crate::service::access::{AccessService, CallerContext, ensure_tool};
use crate::service::llm::agent::resolve_agent_for_run;
use crate::service::llm::assembly::{RunAssembler, RunInput};
use crate::service::llm::chat as llm_chat;
use crate::service::llm::conversation::ConversationService;
use crate::service::llm::quota as llm_quota;
use crate::service::llm::runner::{RunEvent, RunSink, run};
use crate::service::prompt::PromptRuntime;
use crate::service::translate;
use crate::state::AppState;
use crate::utils::{id_json, time as utils_time};

/// 聊天能力对应的工具名：由角色授权，super 隐式拥有。
pub const CHAT_TOOL: &str = "llm.chat";

/// 打开会话时返回的历史消息上限。
const HISTORY_MESSAGE_LIMIT: i64 = 200;

/// 单条消息允许携带的附件上限。
const MAX_ATTACHMENTS: usize = 10;

/// 附件展示路径的最大字符数：路径只用于展示，超长截断。
const MAX_ATTACHMENT_PATH_CHARS: usize = 240;

/// 单连接聊天会话：持有进行中的回复任务。
pub struct ChatSession {
    state: AppState,
    user_id: i64,
    tx: mpsc::Sender<Outbound>,
    active: Option<ActiveRun>,
}

/// 进行中的回复任务：用于互斥与取消。
struct ActiveRun {
    request_id: String,
    run_id: i64,
    /// 本次回复所属会话：删除会话前据此判定是否正在使用
    conversation_id: i64,
    handle: JoinHandle<()>,
}

/// 运行事件出口：把 runner 事件翻译为协议信封，按用户维度投递。
struct WsSink {
    hub: Arc<Hub>,
    user_id: i64,
    request_id: String,
    conversation_id: i64,
}

impl WsSink {
    /// 构造增量信封。
    fn delta(&self, payload: DeltaPayload) -> Envelope {
        Envelope::chat(chat::DELTA, json!(payload)).with_request_id(&self.request_id)
    }

    /// 文本类增量（正文 / 推理 / 工具结果）。
    fn text(&self, kind: &'static str, text: String) -> Envelope {
        self.delta(DeltaPayload {
            conversation_id: id_json::id_text(self.conversation_id),
            kind,
            content: Some(text),
            name: None,
            tool_call_id: None,
            arguments: None,
        })
    }
}

impl RunSink for WsSink {
    fn emit(&self, event: RunEvent) {
        let envelope = match event {
            RunEvent::Content { text } => self.text(delta_kind::CONTENT, text),
            RunEvent::Reasoning { text } => self.text(delta_kind::REASONING, text),
            RunEvent::ToolCall { call } => self.delta(DeltaPayload {
                conversation_id: id_json::id_text(self.conversation_id),
                kind: delta_kind::TOOL_CALL,
                content: None,
                name: Some(call.name),
                tool_call_id: Some(call.id),
                arguments: Some(call.arguments),
            }),
            RunEvent::ToolResult { call, output } => self.delta(DeltaPayload {
                conversation_id: id_json::id_text(self.conversation_id),
                kind: delta_kind::TOOL_RESULT,
                content: Some(output),
                name: Some(call.name),
                tool_call_id: Some(call.id),
                arguments: None,
            }),
            RunEvent::Title { title } => Envelope::chat(
                chat::TITLE,
                json!(ConversationTitlePayload {
                    conversation_id: id_json::id_text(self.conversation_id),
                    title,
                }),
            )
            .with_request_id(&self.request_id),
            RunEvent::Finished(outcome) => Envelope::chat(
                chat::DONE,
                json!(DonePayload {
                    conversation_id: id_json::id_text(self.conversation_id),
                    run_id: id_json::id_text(outcome.run_id),
                    status: outcome.stop.as_str().to_string(),
                    finish_reason: outcome.finish_reason,
                    usage: UsagePayload {
                        input: outcome.usage.input,
                        output: outcome.usage.output,
                        total: outcome.usage.total,
                    },
                    citations: outcome.citations.clone(),
                }),
            )
            .with_request_id(&self.request_id),
            RunEvent::Error { error } => Envelope::chat_error(error_code(&error), &error.message)
                .with_request_id(&self.request_id),
        };
        // 投递失败只意味着连接已断开，run 本身继续收尾
        self.hub.deliver_to_user(self.user_id, envelope);
    }
}

impl ChatSession {
    /// 创建单连接聊天会话，初始无进行中的回复。
    pub fn new(state: AppState, user_id: i64, tx: mpsc::Sender<Outbound>) -> Self {
        Self {
            state,
            user_id,
            tx,
            active: None,
        }
    }

    /// 会话列表：只返回调用者名下的会话。
    pub async fn list(&self, request_id: String) {
        if let Err((code, message)) = self.authorize().await {
            self.fail(&request_id, code, message);
            return;
        }
        let service = ConversationService::new(self.state.repos.conversations.as_ref());
        match service.list(self.user_id).await {
            Ok(conversations) => {
                let payload = ConversationListPayload {
                    conversations: conversations.iter().map(summary_of).collect(),
                };
                let envelope =
                    Envelope::chat(chat::CONVERSATIONS, json!(payload)).with_request_id(request_id);
                let _ = self.tx.try_send(Outbound::Envelope(envelope));
            }
            Err(error) => {
                tracing::warn!(error = %error, user_id = self.user_id, "会话列表读取失败");
                self.fail(&request_id, "chat_unavailable", "会话列表读取失败");
            }
        }
    }

    /// 打开会话：校验归属后返回会话摘要与历史消息。
    pub async fn open(&self, request_id: String, conversation_id: i64) {
        let caller = match self.authorize().await {
            Ok(caller) => caller,
            Err((code, message)) => {
                self.fail(&request_id, code, message);
                return;
            }
        };
        let service = ConversationService::new(self.state.repos.conversations.as_ref());
        let conversation = match service.find(self.user_id, conversation_id).await {
            Ok(Some(conversation)) => conversation,
            Ok(None) => {
                self.fail(
                    &request_id,
                    "chat_conversation_not_found",
                    "会话不存在或无权访问",
                );
                return;
            }
            Err(error) => {
                tracing::warn!(error = %error, conversation_id, "会话读取失败");
                self.fail(&request_id, "chat_unavailable", "会话读取失败");
                return;
            }
        };
        match service
            .history(conversation_id, HISTORY_MESSAGE_LIMIT)
            .await
        {
            Ok(messages) => {
                let message_ids: Vec<i64> = messages.iter().map(|message| message.id).collect();
                // 附件读取失败不阻断历史回显：只是缺附件卡片
                let attachments = match self
                    .state
                    .repos
                    .conversations
                    .list_attachments_by_message_ids(&message_ids)
                    .await
                {
                    Ok(items) => items,
                    Err(error) => {
                        tracing::warn!(error = %error, conversation_id, "历史附件读取失败");
                        Vec::new()
                    }
                };
                let mut by_message: HashMap<i64, Vec<MessageAttachment>> = HashMap::new();
                for attachment in attachments {
                    by_message
                        .entry(attachment.message_id)
                        .or_default()
                        .push(attachment);
                }
                let payload = HistoryPayload {
                    conversation: summary_of(&conversation),
                    messages: messages
                        .into_iter()
                        .map(|message| HistoryMessagePayload {
                            id: id_json::id_text(message.id),
                            role: message.role.as_str().to_string(),
                            content: message.content,
                            created_at: utils_time::unix_millis(message.created_at),
                            attachments: by_message
                                .remove(&message.id)
                                .unwrap_or_default()
                                .iter()
                                .map(history_attachment)
                                .collect(),
                        })
                        .collect(),
                };
                let mut data = json!(payload);
                // WS 不经过 HTTP 中间件：下发前按调用者范围补齐 fileUrl
                translate::translate_value(&self.state, &caller.scope, &mut data).await;
                let envelope = Envelope::chat(chat::HISTORY, data).with_request_id(request_id);
                let _ = self.tx.try_send(Outbound::Envelope(envelope));
            }
            Err(error) => {
                tracing::warn!(error = %error, conversation_id, "会话历史读取失败");
                self.fail(&request_id, "chat_unavailable", "会话历史读取失败");
            }
        }
    }

    /// 删除会话：校验归属后级联清理消息、附件与运行记录；正在回复的会话拒绝删除。
    pub async fn delete(&mut self, request_id: String, conversation_id: i64) {
        self.reap_finished();

        if let Err((code, message)) = self.authorize().await {
            self.fail(&request_id, code, message);
            return;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|run| run.conversation_id == conversation_id)
        {
            self.fail(&request_id, "chat_busy", "该会话正在回复中，请先停止回复");
            return;
        }

        let service = ConversationService::new(self.state.repos.conversations.as_ref());
        match service.delete(self.user_id, conversation_id).await {
            Ok(true) => {
                let payload = ConversationDeletedPayload {
                    conversation_id: id_json::id_text(conversation_id),
                };
                let envelope =
                    Envelope::chat(chat::DELETED, json!(payload)).with_request_id(request_id);
                let _ = self.tx.try_send(Outbound::Envelope(envelope));
            }
            Ok(false) => {
                self.fail(
                    &request_id,
                    "chat_conversation_not_found",
                    "会话不存在或无权访问",
                );
            }
            Err(error) => {
                tracing::warn!(error = %error, conversation_id, "会话删除失败");
                self.fail(&request_id, "chat_unavailable", "会话删除失败");
            }
        }
    }

    /// 发起一次回复：立即返回，增量由后台任务回填；同一连接同时只允许一条回复。
    pub async fn send(
        &mut self,
        request_id: String,
        conversation_id: Option<i64>,
        content: String,
        attachments: Vec<AttachmentRefPayload>,
        agent_id: Option<i64>,
        locale: Option<String>,
    ) {
        self.reap_finished();

        // 只固化短语言标识：异常上行值既不写入运行记录，也不进入提示词
        let locale = locale
            .map(|value| value.trim().chars().take(16).collect::<String>())
            .filter(|value| !value.is_empty());

        if self.active.is_some() {
            self.fail(&request_id, "chat_busy", "上一条回复尚未结束");
            return;
        }

        let Some(model) = self.state.llm.clone() else {
            self.fail(&request_id, "llm_not_enabled", "模型调用未启用");
            return;
        };

        let caller = match self.authorize().await {
            Ok(caller) => caller,
            Err((code, message)) => {
                self.fail(&request_id, code, message);
                return;
            }
        };

        // 配额在落消息与建 run 之前判定：拒绝时不产生会话、消息或运行记录
        if let Err((code, message)) = self.check_quota(caller.dept_id).await {
            self.fail(&request_id, code, message);
            return;
        }

        // 附件先按调用者范围校验并补全展示快照；任一附件不可见即整条拒绝
        let attachments = match self.resolve_attachments(&caller, attachments).await {
            Ok(attachments) => attachments,
            Err((code, message)) => {
                self.fail(&request_id, code, message);
                return;
            }
        };

        let service = ConversationService::new(self.state.repos.conversations.as_ref());
        let conversation = match conversation_id {
            Some(id) => match service.find(self.user_id, id).await {
                Ok(Some(conversation)) => conversation,
                Ok(None) => {
                    self.fail(
                        &request_id,
                        "chat_conversation_not_found",
                        "会话不存在或无权访问",
                    );
                    return;
                }
                Err(error) => {
                    tracing::warn!(error = %error, conversation_id = id, "会话读取失败");
                    self.fail(&request_id, "chat_unavailable", "会话读取失败");
                    return;
                }
            },
            None => match service
                .create(self.user_id, DEFAULT_CONVERSATION_TITLE)
                .await
            {
                Ok(conversation) => conversation,
                Err(error) => {
                    tracing::warn!(error = %error, user_id = self.user_id, "会话创建失败");
                    self.fail(&request_id, "chat_unavailable", "会话创建失败");
                    return;
                }
            },
        };

        // 先落用户消息再下发 started：客户端拿到的会话 id 对应已持久化的记录
        let user_message = match service
            .append_with_attachments(conversation.id, Role::User, &content, &attachments)
            .await
        {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!(error = %error, conversation_id = conversation.id, "消息写入失败");
                self.fail(&request_id, "chat_unavailable", "消息保存失败");
                return;
            }
        };

        // run 直接以 running 落库再起跑：worker 不会把在线请求的首次执行当队列任务抢走
        let limits = llm_chat::run_limits(&self.state.config.llm);
        let worker_id = format!("ws-{}", self.user_id);
        let lease_seconds = self.state.config.llm.worker.lease_seconds;
        // Agent：消息指定 > 会话默认 > 全局 default；未配置 default 时走旧提示词路径
        let runtime = PromptRuntime::new(
            self.state.repos.prompts.as_ref(),
            self.state.repos.users.as_ref(),
            self.state.repos.depts.as_ref(),
            self.state.repos.posts.as_ref(),
            &self.state.config.llm.system_prompt,
        );
        let agent_context = match resolve_agent_for_run(
            self.state.repos.agents.as_ref(),
            &runtime,
            agent_id,
            conversation.agent_id,
            self.user_id,
        )
        .await
        {
            Ok(context) => context,
            Err(error) => {
                tracing::warn!(%error, user_id = self.user_id, ?agent_id, "Agent 解析失败");
                self.fail(&request_id, "agent_unavailable", &error.to_string());
                return;
            }
        };
        let (rendered, agent_snapshot) = match agent_context {
            Some(context) => {
                if conversation.agent_id.is_none()
                    && let Err(error) = self
                        .state
                        .repos
                        .conversations
                        .set_agent(conversation.id, Some(context.agent_id))
                        .await
                {
                    tracing::warn!(%error, conversation_id = conversation.id, "会话默认 Agent 写入失败");
                }
                let snapshot = context.snapshot.clone();
                (context.rendered, Some(snapshot))
            }
            None => {
                let rendered = match runtime.resolve_for_user(self.user_id).await {
                    Ok(rendered) => rendered,
                    Err(error) => {
                        tracing::warn!(error = %error, user_id = self.user_id, "提示词渲染失败，回退配置");
                        runtime.fallback()
                    }
                };
                (rendered, None)
            }
        };
        let run_record = match self
            .state
            .repos
            .runs
            .create_running(
                NewRun {
                    conversation_id: conversation.id,
                    user_id: self.user_id,
                    dept_id: caller.dept_id,
                    max_steps: limits.max_steps,
                    max_tool_calls: limits.max_tool_calls,
                    max_attempts: self.state.config.llm.worker.max_attempts,
                    deadline_at: None,
                    prompt_version_id: rendered.version_id,
                    agent_id: agent_snapshot.as_ref().map(|agent| agent.agent_id),
                    agent_version_id: agent_snapshot.as_ref().map(|agent| agent.agent_version_id),
                    // 固化界面语言：重试与恢复 run 时沿用同一回答语言
                    locale: locale.clone(),
                },
                &worker_id,
                lease_seconds,
            )
            .await
        {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(error = %error, conversation_id = conversation.id, "运行创建失败");
                self.fail(&request_id, "chat_unavailable", "运行创建失败");
                return;
            }
        };

        let started = Envelope::chat(
            chat::STARTED,
            json!(StartedPayload {
                conversation: summary_of_at(&conversation, utils_time::unix_millis(Utc::now())),
            }),
        )
        .with_request_id(&request_id);
        let _ = self.tx.try_send(Outbound::Envelope(started));

        let sink = Arc::new(WsSink {
            hub: self.state.ws.clone(),
            user_id: self.user_id,
            request_id: request_id.clone(),
            conversation_id: conversation.id,
        });
        // 装配交给 llm 模块：记忆、工具桥与配置映射只在这里定义一次
        let run_id = run_record.id;
        let conversation_id = conversation.id;
        let job = RunAssembler::from_state(&self.state, model).assemble(RunInput {
            record: run_record,
            conversation,
            user_text: content,
            source_message_id: Some(user_message.id),
            caller,
            sink,
            worker_id,
            lease_seconds,
            rendered_prompt: Some(rendered),
            agent: agent_snapshot,
            locale,
        });
        let semaphore = self.state.llm_semaphore.clone();
        let handle = tokio::spawn(async move {
            // 并发闸门与 worker 共用：超过上限时先在许可队列等待，不占用会话读循环
            let Ok(_permit) = semaphore.acquire_owned().await else {
                return;
            };
            // 错误已由 runner 通过 sink 投递，这里只留排障日志
            if let Err(error) = run(job).await {
                tracing::debug!(error = %error, "run 结束于错误");
            }
        });
        self.active = Some(ActiveRun {
            request_id,
            run_id,
            conversation_id,
            handle,
        });
    }

    /// 取消进行中的回复；携带 `request_id` 时只取消匹配的请求。
    pub async fn cancel(&mut self, request_id: Option<String>) {
        self.reap_finished();
        let matched = self
            .active
            .as_ref()
            .is_some_and(|run| request_id.as_deref().is_none_or(|id| id == run.request_id));
        if !matched {
            return;
        }
        let Some(run) = self.active.take() else {
            return;
        };
        // 先写持久取消标记：即使任务已结束，恢复扫描也能看到取消意图
        if let Err(error) = self.state.repos.runs.request_cancel(run.run_id).await {
            tracing::warn!(error = %error, run_id = run.run_id, "取消标记写入失败");
        }
        run.handle.abort();
        // 客户端点击取消时已本地标记；这里补一条协议闭环，避免多端状态不一致
        let error = Envelope::chat_error("cancelled", "已取消").with_request_id(run.request_id);
        let _ = self.tx.try_send(Outbound::Envelope(error));
    }

    /// 连接结束时中止在途回复，避免继续消耗模型调用。
    pub fn shutdown(&mut self) {
        if let Some(run) = self.active.take() {
            run.handle.abort();
        }
    }

    /// 身份与授权校验：`llm.chat` 默认拒绝，super 隐式拥有。
    async fn authorize(&self) -> Result<CallerContext, (&'static str, &'static str)> {
        let caller = AccessService::new(
            self.state.repos.users.as_ref(),
            self.state.repos.roles.as_ref(),
            self.state.repos.depts.as_ref(),
        )
        .resolve(self.user_id)
        .await
        .map_err(|_| ("chat_unavailable", "无法校验当前账号身份"))?;

        ensure_tool(&caller, self.state.repos.tools.as_ref(), CHAT_TOOL)
            .await
            .map_err(|_| ("llm_forbidden", "当前角色未获得对话授权"))?;
        Ok(caller)
    }

    /// 起跑前配额判定：未配置上限时跳过；读取失败不阻塞主流程。
    async fn check_quota(&self, dept_id: Option<i64>) -> Result<(), (&'static str, &'static str)> {
        let quota = &self.state.config.llm.quota;
        if !quota.enabled() {
            return Ok(());
        }
        match self
            .state
            .repos
            .runs
            .usage_totals(self.user_id, dept_id)
            .await
        {
            Ok(usage) => llm_quota::check(quota, usage)
                .map_err(|breach| ("llm_quota_exceeded", breach.message())),
            Err(error) => {
                // 闸门只读失败不阻塞对话：run 落库仍会走同一数据库并暴露真实错误
                tracing::warn!(error = %error, user_id = self.user_id, "用量配额查询失败，跳过闸门");
                Ok(())
            }
        }
    }

    /// 附件校验：去重、限额、范围可见性，并按文件记录补全展示快照。
    async fn resolve_attachments(
        &self,
        caller: &CallerContext,
        attachments: Vec<AttachmentRefPayload>,
    ) -> Result<Vec<AttachmentInput>, (&'static str, &'static str)> {
        if attachments.is_empty() {
            return Ok(Vec::new());
        }
        if attachments.len() > MAX_ATTACHMENTS {
            return Err(("chat_too_many_attachments", "单条消息最多携带 10 个附件"));
        }

        let mut seen = HashSet::new();
        let mut ordered = Vec::new();
        for attachment in attachments {
            if attachment.file_id <= 0 {
                return Err(("chat_invalid_attachment", "附件标识不合法"));
            }
            if !seen.insert(attachment.file_id) {
                continue;
            }
            ordered.push((
                attachment.file_id,
                sanitize_attachment_path(attachment.path),
            ));
        }
        if ordered.is_empty() {
            return Ok(Vec::new());
        }

        let ids: Vec<i64> = ordered.iter().map(|(file_id, _)| *file_id).collect();
        let records = self
            .state
            .repos
            .files
            .list_records_by_ids_scoped(&ids, &caller.scope)
            .await
            .map_err(|_| ("chat_unavailable", "附件读取失败"))?;
        let mut records: HashMap<i64, _> = records
            .into_iter()
            .map(|record| (record.id, record))
            .collect();

        let mut inputs = Vec::with_capacity(ordered.len());
        let max_file_bytes = self.state.storage_policy.max_upload_bytes as u64;
        let max_total_bytes = max_file_bytes.saturating_mul(MAX_ATTACHMENTS as u64);
        let mut total_bytes: u64 = 0;
        for (file_id, path) in ordered {
            let Some(record) = records.remove(&file_id) else {
                return Err(("chat_attachment_forbidden", "附件不存在或无权访问"));
            };
            let size = u64::try_from(record.size).unwrap_or(0);
            total_bytes = total_bytes.saturating_add(size);
            // 上传时已按存储设置校验单文件大小；这里兜底设置被调小后的历史文件
            if size > max_file_bytes || total_bytes > max_total_bytes {
                return Err(("chat_attachment_too_large", "附件超出大小限制"));
            }
            inputs.push(AttachmentInput {
                file_id,
                name: sanitize_attachment_name(&record.name),
                mime: record.mime,
                size: record.size,
                path,
            });
        }
        Ok(inputs)
    }

    fn reap_finished(&mut self) {
        if self
            .active
            .as_ref()
            .is_some_and(|run| run.handle.is_finished())
        {
            self.active = None;
        }
    }

    fn fail(&self, request_id: &str, code: &str, message: &str) {
        let error = Envelope::chat_error(code, message).with_request_id(request_id);
        let _ = self.tx.try_send(Outbound::Envelope(error));
    }
}

/// 附件展示快照转协议对象：`fileUrl` 由出口翻译按调用者范围补齐。
fn history_attachment(attachment: &MessageAttachment) -> HistoryAttachmentPayload {
    HistoryAttachmentPayload {
        file_id: id_json::id_text(attachment.file_id),
        name: attachment.name.clone(),
        mime: attachment.mime.clone(),
        size: attachment.size,
        path: attachment.path.clone(),
        batch_id: attachment.batch_id.map(id_json::id_text),
    }
}

/// 路径只用于展示：去控制字符、去首尾空白，并按字符截断。
fn sanitize_attachment_path(path: Option<String>) -> Option<String> {
    let cleaned: String = path?.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.chars().take(MAX_ATTACHMENT_PATH_CHARS).collect())
}

/// 展示名称：去控制字符与首尾空白，空名回退固定文案，并按字符截断。
fn sanitize_attachment_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "未命名附件".to_string()
    } else {
        trimmed.chars().take(MAX_ATTACHMENT_NAME_CHARS).collect()
    }
}

/// 会话摘要：id 字符串化，时间转毫秒时间戳。
fn summary_of(conversation: &Conversation) -> ConversationSummaryPayload {
    summary_of_at(
        conversation,
        utils_time::unix_millis(conversation.last_message_at),
    )
}

/// 指定最后消息时间的会话摘要；发送消息时用当前时间，避免会话在列表中短暂下沉。
fn summary_of_at(conversation: &Conversation, last_message_at: i64) -> ConversationSummaryPayload {
    ConversationSummaryPayload {
        id: id_json::id_text(conversation.id),
        title_pending: conversation.title == DEFAULT_CONVERSATION_TITLE,
        title: conversation.title.clone(),
        last_message_at,
    }
}

/// 模型错误分类映射为客户端错误码；前端以 code 走 i18n。
fn error_code(error: &ModelError) -> &'static str {
    match error.kind {
        ModelErrorKind::Auth => "llm_auth_error",
        ModelErrorKind::RateLimited => "llm_rate_limited",
        ModelErrorKind::ContextLength => "llm_context_length",
        ModelErrorKind::Timeout => "llm_timeout",
        ModelErrorKind::InvalidRequest | ModelErrorKind::NotImplemented => "llm_bad_request",
        ModelErrorKind::Upstream | ModelErrorKind::Other => "llm_upstream_error",
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::super::hub::ConnectionMeta;
    use super::*;
    use crate::domain::llm::{StopReason, TokenUsage, ToolCall};
    use crate::service::llm::runner::RunOutcome;

    fn meta(connection_id: &str) -> ConnectionMeta {
        ConnectionMeta {
            user_id: 1,
            connection_id: connection_id.to_string(),
            connected_at: 0,
            ip: None,
            user_agent: None,
        }
    }

    fn sink(hub: Arc<Hub>) -> WsSink {
        WsSink {
            hub,
            user_id: 1,
            request_id: "req-1".to_string(),
            conversation_id: 7,
        }
    }

    fn recv(rx: &mut mpsc::Receiver<Outbound>) -> Envelope {
        match rx.try_recv().expect("应收到信封") {
            Outbound::Envelope(envelope) => envelope,
            _ => panic!("只期望信封"),
        }
    }

    #[test]
    fn ws_sink_maps_text_and_tool_events() {
        let hub = Arc::new(Hub::new(2));
        let (tx, mut rx) = mpsc::channel(8);
        assert!(hub.register(meta("c1"), tx));
        let sink = sink(hub);

        sink.emit(RunEvent::Content {
            text: "你".to_string(),
        });
        sink.emit(RunEvent::Reasoning {
            text: "先想".to_string(),
        });
        sink.emit(RunEvent::ToolCall {
            call: ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: json!({ "page": 1 }),
            },
        });
        sink.emit(RunEvent::ToolResult {
            call: ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: json!({ "page": 1 }),
            },
            output: "[]".to_string(),
        });

        let content = recv(&mut rx);
        assert_eq!(content.subtype, chat::DELTA);
        assert_eq!(content.data["kind"], delta_kind::CONTENT);
        assert_eq!(content.data["content"], "你");
        assert_eq!(content.data["conversationId"], "7");
        assert_eq!(content.request_id.as_deref(), Some("req-1"));

        let reasoning = recv(&mut rx);
        assert_eq!(reasoning.data["kind"], delta_kind::REASONING);
        assert_eq!(reasoning.data["content"], "先想");

        let tool_call = recv(&mut rx);
        assert_eq!(tool_call.data["kind"], delta_kind::TOOL_CALL);
        assert_eq!(tool_call.data["name"], "user.list");
        assert_eq!(tool_call.data["toolCallId"], "call-1");
        assert_eq!(tool_call.data["arguments"]["page"], 1);

        let tool_result = recv(&mut rx);
        assert_eq!(tool_result.data["kind"], delta_kind::TOOL_RESULT);
        assert_eq!(tool_result.data["content"], "[]");
        assert_eq!(tool_result.data["toolCallId"], "call-1");
    }

    #[test]
    fn ws_sink_maps_finish_error_and_title() {
        let hub = Arc::new(Hub::new(2));
        let (tx, mut rx) = mpsc::channel(8);
        assert!(hub.register(meta("c1"), tx));
        let sink = sink(hub);

        sink.emit(RunEvent::Title {
            title: "用户查询".to_string(),
        });
        sink.emit(RunEvent::Finished(RunOutcome {
            run_id: 9,
            stop: StopReason::Completed,
            content: "好的".to_string(),
            usage: TokenUsage {
                input: 1,
                output: 2,
                total: 3,
            },
            finish_reason: Some("stop".to_string()),
            citations: Vec::new(),
        }));
        sink.emit(RunEvent::Error {
            error: ModelError::new(ModelErrorKind::Auth, "API Key 不可用"),
        });

        let title = recv(&mut rx);
        assert_eq!(title.subtype, chat::TITLE);
        assert_eq!(title.data["title"], "用户查询");

        let done = recv(&mut rx);
        assert_eq!(done.subtype, chat::DONE);
        assert_eq!(done.data["conversationId"], "7");
        assert_eq!(done.data["runId"], "9");
        assert_eq!(done.data["status"], "completed");
        assert_eq!(done.data["finishReason"], "stop");
        assert_eq!(done.data["usage"]["total"], 3);

        let error = recv(&mut rx);
        assert_eq!(error.subtype, chat::ERROR);
        assert_eq!(error.data["code"], "llm_auth_error");
    }

    #[test]
    fn sanitizes_attachment_display_path() {
        assert_eq!(sanitize_attachment_path(None), None);
        assert_eq!(sanitize_attachment_path(Some("   ".into())), None);
        assert_eq!(
            sanitize_attachment_path(Some("docs/报\n告.pdf".into())),
            Some("docs/报告.pdf".to_string())
        );
        let long = sanitize_attachment_path(Some("路".repeat(300))).unwrap();
        assert_eq!(long.chars().count(), MAX_ATTACHMENT_PATH_CHARS);

        assert_eq!(sanitize_attachment_name("  "), "未命名附件");
        assert_eq!(sanitize_attachment_name("a\nb.pdf"), "ab.pdf");
        assert_eq!(
            sanitize_attachment_name(&"名".repeat(300)).chars().count(),
            MAX_ATTACHMENT_NAME_CHARS
        );
    }
}
