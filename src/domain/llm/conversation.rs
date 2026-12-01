//! 会话与消息领域模型：只描述展示与落库需要的字段，不含仓储访问。

use chrono::{DateTime, Utc};

/// 会话初始标题：模型总结成功前保持该值。
pub const DEFAULT_CONVERSATION_TITLE: &str = "新对话";

/// 生成的标题字符上限。
pub const MAX_TITLE_CHARS: usize = 24;

/// 附件展示名称的最大字符数：超出截断，避免长文件名撑破界面与上下文。
pub const MAX_ATTACHMENT_NAME_CHARS: usize = 120;

/// 对话会话：归属单个用户，标题可被模型总结覆盖。
#[derive(Debug, Clone)]
pub struct Conversation {
    /// 会话 id
    pub id: i64,
    /// 会话默认 Agent；为空表示使用全局默认
    pub agent_id: Option<i64>,
    /// 会话标题
    pub title: String,
    /// 最后一条消息的时间
    pub last_message_at: DateTime<Utc>,
}

/// 会话消息：按 seq 升序排列。
#[derive(Debug, Clone)]
pub struct ConversationMessage {
    /// 消息 id
    pub id: i64,
    /// 消息角色
    pub role: super::model::Role,
    /// 消息正文
    pub content: String,
    /// 消息创建时间
    pub created_at: DateTime<Utc>,
}

/// 消息附件：只记录文件 id 与展示快照，字节保存在对象存储。
// 行结构按表列完整映射；id、sort、created_at 暂未进入当前展示链路，保留以对齐持久化字段
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MessageAttachment {
    /// 附件 id
    pub id: i64,
    /// 所属消息 id
    pub message_id: i64,
    /// 关联的文件 id
    pub file_id: i64,
    /// 展示快照中的文件名
    pub name: String,
    /// 展示快照中的内容类型
    pub mime: Option<String>,
    /// 展示快照中的字节数
    pub size: i64,
    /// 文件夹内相对路径，仅用于展示，不参与任何路径语义
    pub path: Option<String>,
    /// 客户端上传顺序
    pub sort: i32,
    /// 同一次批量 / 文件夹上传分组
    pub batch_id: Option<i64>,
    /// 附件创建时间
    pub created_at: DateTime<Utc>,
}
