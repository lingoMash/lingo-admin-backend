use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 站内信：按接收人隔离，不参与角色授权与数据范围。
#[derive(Debug, Clone)]
pub struct UserMessage {
    /// 主键
    pub id: i64,
    /// 接收人 id；仓库层按接收人过滤，测试用于校验归属隔离
    #[allow(dead_code)] // 归属外键：当前仅测试断言读取，管理端展示接收人时移除豁免
    pub user_id: i64,
    /// 发送人 id；系统触发时为空
    pub sender_id: Option<i64>,
    /// 发送人展示名（昵称优先，回落账号名）；发送人已删除或系统触发时为空
    pub sender_name: Option<String>,
    /// 分组：0 通知 / 1 消息 / 2 待办
    pub category: i16,
    /// 级别：info / success / warning / error
    pub level: String,
    /// 标题
    pub title: String,
    /// 正文
    pub content: String,
    /// 已读时间；空表示未读
    pub read_at: Option<DateTime<Utc>>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
}

/// 站内信批量写入项。
#[derive(Debug, Clone)]
pub struct MessageCreateInput {
    /// 接收人 id
    pub user_id: i64,
    /// 发送人 id；系统触发时为空
    pub sender_id: Option<i64>,
    /// 分组：0 通知 / 1 消息 / 2 待办
    pub category: i16,
    /// 级别：info / success / warning / error
    pub level: String,
    /// 标题
    pub title: String,
    /// 正文
    pub content: String,
}

/// 我的消息分页查询条件；接收人固定为当前登录用户。
#[derive(Debug, Clone)]
pub struct MessageQuery {
    /// 页码，从 1 开始
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 按分组过滤；空表示全部
    pub category: Option<i16>,
    /// 仅返回未读
    pub unread_only: bool,
}

impl Default for MessageQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 10,
            category: None,
            unread_only: false,
        }
    }
}

/// 我的消息分页结果。
#[derive(Debug, Clone)]
pub struct MessagePage {
    /// 总条数
    pub total: i64,
    /// 当前页数据
    pub list: Vec<UserMessage>,
}

/// 未读数：总数与三个分组分别统计。
#[derive(Debug, Clone, Copy, Default)]
pub struct MessageUnread {
    /// 未读总数
    pub total: i64,
    /// 通知未读数
    pub notices: i64,
    /// 消息未读数
    pub messages: i64,
    /// 待办未读数
    pub todos: i64,
}

/// 站内信仓储：读取与已读操作强制按接收人过滤。
#[async_trait]
pub trait MessageRepository: Send + Sync {
    /// 批量写入站内信，返回写入条数。
    async fn create_many(&self, inputs: &[MessageCreateInput]) -> anyhow::Result<usize>;

    /// 按查询条件返回指定用户的消息分页。
    async fn page(&self, user_id: i64, query: &MessageQuery) -> anyhow::Result<MessagePage>;

    /// 指定用户的未读数统计。
    async fn unread(&self, user_id: i64) -> anyhow::Result<MessageUnread>;

    /// 标记指定用户的单条消息已读，返回是否命中未读记录。
    async fn mark_read(&self, user_id: i64, id: i64) -> anyhow::Result<bool>;

    /// 标记指定用户全部消息已读，返回更新条数。
    async fn mark_all_read(&self, user_id: i64) -> anyhow::Result<u64>;
}
