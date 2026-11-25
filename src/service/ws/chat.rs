//! 聊天执行：会话选择、上下文装配、模型流式回填与标题总结。
//!
//! 边界说明：
//! - 会话与消息持久化在 `llm_conversation` / `llm_message`，上下文每次从库中读取；
//! - 首轮回复落库后，若标题仍为初始值，后台任务用模型总结标题并写回；
//! - 工具编排、run 状态机与记忆仍属 `docs/llm-module.md` 的后续阶段。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use futures_util::StreamExt;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::protocol::{
    AttachmentRefPayload, ConversationListPayload, ConversationSummaryPayload,
    ConversationTitlePayload, Envelope, HistoryAttachmentPayload, HistoryMessagePayload,
    HistoryPayload, StartedPayload, chat,
};
use super::session::Outbound;
use crate::domain::llm::{
    AttachmentInput, ChatEvent, ChatEventStream, ChatModel, ChatRequest, Conversation,
    ConversationRepository, DEFAULT_CONVERSATION_TITLE, MAX_ATTACHMENT_NAME_CHARS,
    MessageAttachment, ModelError, ModelErrorKind, Role,
};
use crate::service::access::{AccessService, CallerContext, ensure_tool};
use crate::service::llm_conversation::{ConversationService, summarize_title};
use crate::service::translate;
use crate::state::AppState;
use crate::utils::{id_json, time as utils_time};

/// 聊天能力对应的工具名：由角色授权，super 隐式拥有。
pub const CHAT_TOOL: &str = "llm.chat";

/// 每次调用模型携带的最近消息条数。
const CONTEXT_MESSAGE_LIMIT: i64 = 20;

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
    handle: JoinHandle<()>,
}

/// 一次回复所需的全部输入：随任务一起移入后台，避免持有会话状态。
struct ReplyJob {
    model: Arc<dyn ChatModel>,
    request: ChatRequest,
    request_id: String,
    conversation_id: i64,
    tx: mpsc::Sender<Outbound>,
    repo: Arc<dyn ConversationRepository>,
    timeout: Duration,
    /// 标题仍为初始值：回复落库后触发模型总结
    title_pending: bool,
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

    /// 发起一次回复：立即返回，增量由后台任务回填；同一连接同时只允许一条回复。
    pub async fn send(
        &mut self,
        request_id: String,
        conversation_id: Option<i64>,
        content: String,
        attachments: Vec<AttachmentRefPayload>,
    ) {
        self.reap_finished();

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
        if let Err(error) = service
            .append_with_attachments(conversation.id, Role::User, &content, &attachments)
            .await
        {
            tracing::warn!(error = %error, conversation_id = conversation.id, "消息写入失败");
            self.fail(&request_id, "chat_unavailable", "消息保存失败");
            return;
        }

        let started = Envelope::chat(
            chat::STARTED,
            json!(StartedPayload {
                conversation: summary_of_at(&conversation, utils_time::unix_millis(Utc::now())),
            }),
        )
        .with_request_id(&request_id);
        let _ = self.tx.try_send(Outbound::Envelope(started));

        let messages = match service
            .recent_context(conversation.id, CONTEXT_MESSAGE_LIMIT)
            .await
        {
            Ok(messages) => messages,
            Err(error) => {
                tracing::warn!(error = %error, conversation_id = conversation.id, "上下文读取失败");
                self.fail(&request_id, "chat_unavailable", "上下文读取失败");
                return;
            }
        };

        let system = {
            let prompt = self.state.config.llm.system_prompt.trim();
            (!prompt.is_empty()).then(|| prompt.to_string())
        };
        let request = ChatRequest {
            model: None,
            system,
            messages,
            temperature: None,
            max_tokens: None,
        };
        let timeout = Duration::from_secs(self.state.config.llm.timeout_seconds.max(1));
        let job = ReplyJob {
            model,
            request,
            request_id: request_id.clone(),
            conversation_id: conversation.id,
            tx: self.tx.clone(),
            repo: self.state.repos.conversations.clone(),
            timeout,
            title_pending: conversation.title == DEFAULT_CONVERSATION_TITLE,
        };
        let handle = tokio::spawn(async move {
            stream_reply(job).await;
        });
        self.active = Some(ActiveRun { request_id, handle });
    }

    /// 取消进行中的回复；携带 `request_id` 时只取消匹配的请求。
    pub fn cancel(&mut self, request_id: Option<String>) {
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

/// 调用模型并转发增量；落库成功后补发 `chat.done`，失败补发 `chat.error`。
async fn stream_reply(job: ReplyJob) {
    let ReplyJob {
        model,
        request,
        request_id,
        conversation_id,
        tx,
        repo,
        timeout,
        title_pending,
    } = job;
    let user_text = request
        .messages
        .iter()
        .rev()
        .find(|message| message.role == Role::User)
        .map(|message| message.content.clone())
        .unwrap_or_default();

    let reply = timeout_guard(timeout, async {
        let stream = model.stream(request).await?;
        forward(stream, &tx, &request_id, conversation_id).await
    })
    .await;

    match reply {
        Ok(content) => {
            let content = content.unwrap_or_default();
            // 先落库再回执：客户端看到 done 时，历史里一定查得到这条回复
            if !content.is_empty()
                && let Err(error) = repo
                    .append_message(conversation_id, Role::Assistant, &content)
                    .await
            {
                tracing::warn!(error = %error, conversation_id, "助手消息写入失败");
                let envelope = Envelope::chat_error("chat_unavailable", "回复保存失败")
                    .with_request_id(&request_id);
                let _ = tx.send(Outbound::Envelope(envelope)).await;
                return;
            }
            let done = Envelope::chat(
                chat::DONE,
                json!({ "conversationId": id_json::id_text(conversation_id) }),
            )
            .with_request_id(&request_id);
            let _ = tx.send(Outbound::Envelope(done)).await;

            if title_pending && !content.is_empty() {
                spawn_title_summary(
                    model,
                    repo,
                    conversation_id,
                    user_text,
                    content,
                    tx.clone(),
                    request_id.clone(),
                );
            }
        }
        Err(error) => {
            let code = error_code(&error);
            let envelope = Envelope::chat_error(code, &error.message).with_request_id(&request_id);
            let _ = tx.send(Outbound::Envelope(envelope)).await;
        }
    }
}

/// 标题总结放入独立任务：不阻塞下一条消息，失败保持初始标题。
///
/// 任务只做一次受超时约束的模型调用与一次条件更新，连接断开时写入仍然生效。
fn spawn_title_summary(
    model: Arc<dyn ChatModel>,
    repo: Arc<dyn ConversationRepository>,
    conversation_id: i64,
    user_text: String,
    assistant_text: String,
    tx: mpsc::Sender<Outbound>,
    request_id: String,
) {
    tokio::spawn(async move {
        let Some(title) = summarize_title(model.as_ref(), &user_text, &assistant_text).await else {
            return;
        };
        match repo
            .update_title_if_default(conversation_id, &title, DEFAULT_CONVERSATION_TITLE)
            .await
        {
            Ok(true) => {
                let payload = ConversationTitlePayload {
                    conversation_id: id_json::id_text(conversation_id),
                    title,
                };
                let envelope =
                    Envelope::chat(chat::TITLE, json!(payload)).with_request_id(request_id);
                let _ = tx.send(Outbound::Envelope(envelope)).await;
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(error = %error, conversation_id, "会话标题写入失败");
            }
        }
    });
}

/// 统一超时口径：首包与流式读取共用总超时。
async fn timeout_guard<F>(timeout: Duration, future: F) -> Result<Option<String>, ModelError>
where
    F: Future<Output = Result<Option<String>, ModelError>>,
{
    match tokio::time::timeout(timeout, future).await {
        Ok(result) => result,
        Err(_) => Err(ModelError::new(ModelErrorKind::Timeout, "模型回复超时")),
    }
}

/// 转发模型流：正文增量即时下发，返回完整回复内容。
async fn forward(
    mut stream: ChatEventStream,
    tx: &mpsc::Sender<Outbound>,
    request_id: &str,
    conversation_id: i64,
) -> Result<Option<String>, ModelError> {
    let mut content = String::new();
    let mut emitted = false;

    while let Some(event) = stream.next().await {
        match event? {
            ChatEvent::ContentDelta(text) => {
                if text.is_empty() {
                    continue;
                }
                content.push_str(&text);
                emitted = true;
                if send_delta(tx, request_id, conversation_id, &text)
                    .await
                    .is_err()
                {
                    return Err(ModelError::new(ModelErrorKind::Other, "连接已关闭"));
                }
            }
            ChatEvent::End {
                content: final_content,
                ..
            } => {
                // 提供方只在结束态给出完整内容时补发一次增量
                if !emitted && let Some(text) = final_content.filter(|text| !text.is_empty()) {
                    content = text;
                    let _ = send_delta(tx, request_id, conversation_id, &content).await;
                }
                break;
            }
            ChatEvent::ReasoningDelta(_) | ChatEvent::ToolCall(_) | ChatEvent::Heartbeat => {}
        }
    }

    Ok((!content.is_empty()).then_some(content))
}

async fn send_delta(
    tx: &mpsc::Sender<Outbound>,
    request_id: &str,
    conversation_id: i64,
    text: &str,
) -> Result<(), ()> {
    let envelope = Envelope::chat(
        chat::DELTA,
        json!({
            "conversationId": id_json::id_text(conversation_id),
            "content": text,
        }),
    )
    .with_request_id(request_id);
    tx.send(Outbound::Envelope(envelope)).await.map_err(|_| ())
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
    use std::sync::Mutex;

    use async_trait::async_trait;
    use chrono::Utc;
    use futures_util::stream;

    use super::*;
    use crate::domain::llm::{ConversationMessage, TokenUsage};

    /// 固定事件流的模型桩：用于验证增量转发与错误映射，不发起网络调用。
    struct StubModel {
        events: Vec<Result<ChatEvent, ModelError>>,
        pending: bool,
    }

    impl StubModel {
        fn events(events: Vec<Result<ChatEvent, ModelError>>) -> Self {
            Self {
                events,
                pending: false,
            }
        }

        fn pending() -> Self {
            Self {
                events: Vec::new(),
                pending: true,
            }
        }
    }

    #[async_trait]
    impl ChatModel for StubModel {
        async fn stream(&self, _request: ChatRequest) -> Result<ChatEventStream, ModelError> {
            if self.pending {
                return Ok(Box::pin(stream::pending()));
            }
            Ok(Box::pin(stream::iter(self.events.clone())))
        }

        fn provider(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub"
        }
    }

    /// 只记录助手消息的仓储桩：验证「先落库再回执」。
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

        async fn append_message_with_attachments(
            &self,
            _conversation_id: i64,
            role: Role,
            content: &str,
            _attachments: &[AttachmentInput],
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
            Ok(Vec::new())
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

    async fn drain(rx: &mut mpsc::Receiver<Outbound>) -> Vec<Envelope> {
        let mut envelopes = Vec::new();
        while let Some(outbound) = rx.recv().await {
            if let Outbound::Envelope(envelope) = outbound {
                envelopes.push(envelope);
            }
        }
        envelopes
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

    fn end_event(finish_reason: &str) -> ChatEvent {
        ChatEvent::End {
            usage: TokenUsage::default(),
            finish_reason: Some(finish_reason.to_string()),
            content: None,
            reasoning: None,
        }
    }

    fn job(
        model: Arc<dyn ChatModel>,
        repo: Arc<dyn ConversationRepository>,
        tx: mpsc::Sender<Outbound>,
        timeout: Duration,
    ) -> ReplyJob {
        ReplyJob {
            model,
            request: ChatRequest::default(),
            request_id: "req-1".to_string(),
            conversation_id: 7,
            tx,
            repo,
            timeout,
            title_pending: false,
        }
    }

    #[tokio::test]
    async fn streams_deltas_then_persists_and_done() {
        let model = Arc::new(StubModel::events(vec![
            Ok(ChatEvent::ContentDelta("你".to_string())),
            Ok(ChatEvent::ContentDelta("好".to_string())),
            Ok(end_event("stop")),
        ]));
        let repo = Arc::new(StubRepo::default());
        let (tx, mut rx) = mpsc::channel(8);

        stream_reply(job(model, repo.clone(), tx, Duration::from_secs(1))).await;

        let envelopes = drain(&mut rx).await;
        assert_eq!(envelopes.len(), 3);
        assert_eq!(envelopes[0].subtype, chat::DELTA);
        assert_eq!(envelopes[0].data["content"], "你");
        assert_eq!(envelopes[0].data["conversationId"], "7");
        assert_eq!(envelopes[0].request_id.as_deref(), Some("req-1"));
        assert_eq!(envelopes[1].data["content"], "好");
        assert_eq!(envelopes[2].subtype, chat::DONE);
        assert_eq!(envelopes[2].data["conversationId"], "7");

        let messages = repo.messages.lock().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, Role::Assistant);
        assert_eq!(messages[0].content, "你好");
    }

    #[tokio::test]
    async fn falls_back_to_end_content_when_no_deltas_arrive() {
        let model = Arc::new(StubModel::events(vec![Ok(ChatEvent::End {
            usage: TokenUsage::default(),
            finish_reason: Some("stop".to_string()),
            content: Some("完整回答".to_string()),
            reasoning: None,
        })]));
        let repo = Arc::new(StubRepo::default());
        let (tx, mut rx) = mpsc::channel(8);

        stream_reply(job(model, repo.clone(), tx, Duration::from_secs(1))).await;

        let envelopes = drain(&mut rx).await;
        assert_eq!(envelopes.len(), 2);
        assert_eq!(envelopes[0].subtype, chat::DELTA);
        assert_eq!(envelopes[0].data["content"], "完整回答");
        assert_eq!(envelopes[1].subtype, chat::DONE);
        assert_eq!(repo.messages.lock().unwrap()[0].content, "完整回答");
    }

    #[tokio::test]
    async fn maps_model_errors_without_persisting() {
        let model = Arc::new(StubModel::events(vec![Err(ModelError::new(
            ModelErrorKind::Auth,
            "API Key 不可用",
        ))]));
        let repo = Arc::new(StubRepo::default());
        let (tx, mut rx) = mpsc::channel(8);

        stream_reply(job(model, repo.clone(), tx, Duration::from_secs(1))).await;

        let envelopes = drain(&mut rx).await;
        assert_eq!(envelopes.len(), 1);
        assert_eq!(envelopes[0].subtype, chat::ERROR);
        assert_eq!(envelopes[0].data["code"], "llm_auth_error");
        assert!(repo.messages.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn aborts_reply_when_overall_timeout_elapses() {
        let model = Arc::new(StubModel::pending());
        let repo = Arc::new(StubRepo::default());
        let (tx, mut rx) = mpsc::channel(8);

        stream_reply(job(model, repo.clone(), tx, Duration::from_millis(10))).await;

        let envelopes = drain(&mut rx).await;
        assert_eq!(envelopes.len(), 1);
        assert_eq!(envelopes[0].data["code"], "llm_timeout");
        assert!(repo.messages.lock().unwrap().is_empty());
    }
}
