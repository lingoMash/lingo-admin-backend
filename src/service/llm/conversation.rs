//! 对话会话编排：会话读取、消息落库、上下文装配与标题总结。
//!
//! 位于 llm 模块接缝内：runner 的标题总结与 chat 的上下文装配都依赖这里；
//! 会话存储统一走 `ConversationRepository`，本模块不感知数据库方言。

use std::collections::HashMap;
use std::time::Duration;

use crate::domain::llm::{
    AttachmentInput, ChatMessage, ChatModel, ChatRequest, Conversation, ConversationMessage,
    ConversationRepository, MAX_ATTACHMENT_NAME_CHARS, MAX_TITLE_CHARS, Role, collect,
};

/// 标题总结的模型调用超时：失败保持初始标题，不阻塞会话使用。
const TITLE_TIMEOUT: Duration = Duration::from_secs(15);

/// 标题总结的系统提示。
const TITLE_SYSTEM_PROMPT: &str = "你是会话标题生成器。根据用户与助手的首轮对话，输出一个简洁标题：\
最多 20 个字符，只输出标题本身，不要引号、标点、前后缀或解释，使用对话的主要语言。";

/// 会话编排：所有读写都带调用者校验。
pub struct ConversationService<'a> {
    repo: &'a dyn ConversationRepository,
}

impl<'a> ConversationService<'a> {
    /// 绑定会话仓储。
    pub fn new(repo: &'a dyn ConversationRepository) -> Self {
        Self { repo }
    }

    /// 调用者名下的会话列表。
    pub async fn list(&self, user_id: i64) -> anyhow::Result<Vec<Conversation>> {
        self.repo.list_by_user(user_id).await
    }

    /// 按 id 读取会话，并校验归属。
    pub async fn find(&self, user_id: i64, id: i64) -> anyhow::Result<Option<Conversation>> {
        self.repo.find(user_id, id).await
    }

    /// 新建会话，标题取初始值。
    pub async fn create(&self, user_id: i64, title: &str) -> anyhow::Result<Conversation> {
        self.repo.create(user_id, title).await
    }

    /// 删除调用者名下的会话；消息、附件、运行记录与会话级记忆一并清理。
    pub async fn delete(&self, user_id: i64, id: i64) -> anyhow::Result<bool> {
        self.repo.delete(user_id, id).await
    }

    /// 追加消息并携带附件：消息与附件在同一事务内写入。
    pub async fn append_with_attachments(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
        attachments: &[AttachmentInput],
    ) -> anyhow::Result<ConversationMessage> {
        self.repo
            .append_message_with_attachments(conversation_id, role, content, attachments)
            .await
    }

    /// 最近 N 条消息转为模型上下文，按时间升序。
    ///
    /// 附件只以 `[附件: 名称]` 占位进入模型，路径与文件字节不进入上下文。
    pub async fn recent_context(
        &self,
        conversation_id: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<ChatMessage>> {
        let messages = self.repo.recent_messages(conversation_id, limit).await?;
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let message_ids: Vec<i64> = messages.iter().map(|message| message.id).collect();
        let attachments = match self
            .repo
            .list_attachments_by_message_ids(&message_ids)
            .await
        {
            Ok(items) => items,
            Err(error) => {
                tracing::warn!(error = %error, conversation_id, "上下文附件读取失败");
                Vec::new()
            }
        };
        let mut names_by_message: HashMap<i64, Vec<String>> = HashMap::new();
        for attachment in attachments {
            names_by_message
                .entry(attachment.message_id)
                .or_default()
                .push(attachment.name);
        }

        Ok(messages
            .into_iter()
            .map(|message| {
                let mut content = message.content;
                if message.role == Role::User
                    && let Some(names) = names_by_message.remove(&message.id)
                {
                    for name in names {
                        content.push_str("\n[附件: ");
                        content.push_str(&truncate_chars(&name, MAX_ATTACHMENT_NAME_CHARS));
                        content.push(']');
                    }
                }
                ChatMessage {
                    role: message.role,
                    content,
                }
            })
            .collect())
    }

    /// 会话历史消息，按时间升序。
    pub async fn history(
        &self,
        conversation_id: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<ConversationMessage>> {
        self.repo.recent_messages(conversation_id, limit).await
    }
}

/// 用首轮问答生成会话标题；超时、空结果或调用失败都返回 None。
pub async fn summarize_title(
    model: &dyn ChatModel,
    user_text: &str,
    assistant_text: &str,
) -> Option<String> {
    let prompt = format!(
        "用户：{}\n助手：{}",
        truncate_chars(user_text, 400),
        truncate_chars(assistant_text, 400)
    );
    let request = ChatRequest {
        model: None,
        system: Some(TITLE_SYSTEM_PROMPT.to_string()),
        messages: vec![ChatMessage {
            role: Role::User,
            content: prompt,
        }],
        temperature: Some(0.2),
        max_tokens: Some(64),
        tools: Vec::new(),
        rounds: Vec::new(),
    };

    let completion = match tokio::time::timeout(TITLE_TIMEOUT, async {
        let stream = model.stream(request).await?;
        collect(stream).await
    })
    .await
    {
        Ok(Ok(completion)) => completion,
        Ok(Err(error)) => {
            tracing::debug!(error = %error, "会话标题生成失败");
            return None;
        }
        Err(_) => {
            tracing::debug!("会话标题生成超时");
            return None;
        }
    };

    normalize_title(&completion.content)
}

/// 归一化模型输出：取首个非空行，去引号与常见前缀，截断到上限并去掉尾部标点。
pub fn normalize_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let line = line.trim_matches(|c: char| {
        matches!(c, '"' | '\'' | '“' | '”' | '‘' | '’' | '`' | '「' | '」')
    });
    let line = line
        .strip_prefix("标题：")
        .or_else(|| line.strip_prefix("标题:"))
        .unwrap_or(line)
        .trim();
    let title: String = line.chars().take(MAX_TITLE_CHARS).collect();
    let title = title
        .trim_end_matches(|c: char| {
            matches!(
                c,
                '。' | '，' | ',' | '.' | '；' | ';' | '！' | '!' | '？' | '?'
            )
        })
        .trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// 按字符截断，避免把多字节字符切断。
fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(max_chars).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_title_strips_quotes_prefix_and_punctuation() {
        assert_eq!(
            normalize_title("  “用户登录问题。”  ").as_deref(),
            Some("用户登录问题")
        );
        assert_eq!(
            normalize_title("标题：权限设计。").as_deref(),
            Some("权限设计")
        );
        assert_eq!(
            normalize_title("第一行标题\n第二行解释").as_deref(),
            Some("第一行标题")
        );
    }

    #[test]
    fn normalize_title_returns_none_for_blank_output() {
        assert_eq!(normalize_title("   \n\t"), None);
        assert_eq!(normalize_title("“”"), None);
    }

    #[test]
    fn normalize_title_truncates_to_limit() {
        let raw = "一".repeat(MAX_TITLE_CHARS + 10);
        let title = normalize_title(&raw).unwrap();
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS);
    }
}
