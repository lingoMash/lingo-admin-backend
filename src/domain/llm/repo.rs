//! 会话仓储端口：读写始终由调用方带入 `user_id`，避免越权访问他人会话。

use async_trait::async_trait;

use super::conversation::{Conversation, ConversationMessage, MessageAttachment};
use super::model::Role;
use super::query::{ConversationPage, MessagePage};

/// 附件写入参数：名称、类型与大小取自文件记录快照。
#[derive(Debug, Clone)]
pub struct AttachmentInput {
    /// 关联的文件 id
    pub file_id: i64,
    /// 文件名快照
    pub name: String,
    /// 内容类型快照
    pub mime: Option<String>,
    /// 字节数快照
    pub size: i64,
    /// 文件夹内相对路径，仅用于展示
    pub path: Option<String>,
}

/// 会话与消息仓储：读取始终限定调用者，避免越权访问他人会话。
#[async_trait]
pub trait ConversationRepository: Send + Sync {
    /// 调用者名下的会话，按最后消息时间倒序。
    async fn list_by_user(&self, user_id: i64) -> anyhow::Result<Vec<Conversation>>;

    /// 调用者名下的会话分页；默认实现返回空页，供只实现写入路径的测试替身使用。
    async fn page_by_user(
        &self,
        _user_id: i64,
        _page: i64,
        _page_size: i64,
    ) -> anyhow::Result<ConversationPage> {
        Ok(ConversationPage {
            total: 0,
            list: Vec::new(),
        })
    }

    /// 会话消息分页；调用方必须先校验会话归属。默认实现返回空页。
    async fn page_messages(
        &self,
        _conversation_id: i64,
        _page: i64,
        _page_size: i64,
    ) -> anyhow::Result<MessagePage> {
        Ok(MessagePage {
            total: 0,
            list: Vec::new(),
        })
    }

    /// 按 id 读取会话，并校验归属。
    async fn find(&self, user_id: i64, id: i64) -> anyhow::Result<Option<Conversation>>;

    /// 新建会话，标题取初始值。
    async fn create(&self, user_id: i64, title: &str) -> anyhow::Result<Conversation>;

    /// 记录会话默认 Agent；默认实现不处理。
    async fn set_agent(
        &self,
        _conversation_id: i64,
        _agent_id: Option<i64>,
    ) -> anyhow::Result<bool> {
        Ok(false)
    }

    /// 删除调用者名下的会话；消息、附件、运行记录与会话级记忆一并清理。
    async fn delete(&self, user_id: i64, id: i64) -> anyhow::Result<bool>;

    /// 追加消息并推进会话的最后消息时间；seq 在会话行上原子自增。
    ///
    /// 默认实现转发到带附件的写入方法，保持无附件调用方的签名不变。
    async fn append_message(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
    ) -> anyhow::Result<ConversationMessage> {
        self.append_message_with_attachments(conversation_id, role, content, &[])
            .await
    }

    /// 同一事务内写入消息与附件：任一步失败整体回滚，不允许出现「消息落了、附件没落」。
    async fn append_message_with_attachments(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
        attachments: &[AttachmentInput],
    ) -> anyhow::Result<ConversationMessage>;

    /// 按消息 id 批量读取附件，避免历史回显时 N+1 查询。
    async fn list_attachments_by_message_ids(
        &self,
        _message_ids: &[i64],
    ) -> anyhow::Result<Vec<MessageAttachment>> {
        Ok(Vec::new())
    }

    /// 最近 N 条消息，按 seq 升序返回。
    async fn recent_messages(
        &self,
        conversation_id: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<ConversationMessage>>;

    /// 仅当标题仍为初始值时覆盖；返回是否命中。
    async fn update_title_if_default(
        &self,
        conversation_id: i64,
        title: &str,
        default_title: &str,
    ) -> anyhow::Result<bool>;
}
