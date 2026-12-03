//! LLM 只读查询契约：会话 / 消息 / run / 用量的查询条件与读模型。
//!
//! 与写入模型分离，避免为展示字段改动运行链路使用的结构。

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;

use super::conversation::Conversation;
use super::model::Role;
use super::run::{RunStatus, StepKind};

/// 会话分页结果。
#[derive(Debug, Clone)]
pub struct ConversationPage {
    /// 总条数
    pub total: i64,
    /// 当前页会话
    pub list: Vec<Conversation>,
}

/// 会话消息读模型：比运行链路多带 `seq`，用于倒序分页与回放定位。
#[derive(Debug, Clone)]
pub struct MessageRecord {
    /// 消息 id
    pub id: i64,
    /// 会话内序号
    pub seq: i64,
    /// 消息角色
    pub role: Role,
    /// 消息正文
    pub content: String,
    /// 创建时间
    pub created_at: DateTime<Utc>,
}

/// 会话消息分页结果。
#[derive(Debug, Clone)]
pub struct MessagePage {
    /// 总条数
    pub total: i64,
    /// 当前页消息（按 seq 倒序，第 1 页为最新）
    pub list: Vec<MessageRecord>,
}

/// 运行分页查询条件。
#[derive(Debug, Clone)]
pub struct RunQuery {
    /// 页码，从 1 开始
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 按状态过滤
    pub status: Option<RunStatus>,
    /// 按会话过滤
    pub conversation_id: Option<i64>,
}

impl Default for RunQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 20,
            status: None,
            conversation_id: None,
        }
    }
}

/// 运行摘要：列表与详情共用。
#[derive(Debug, Clone)]
pub struct RunSummary {
    /// 运行 id
    pub id: i64,
    /// 所属会话 id
    pub conversation_id: i64,
    /// 发起用户 id
    pub user_id: i64,
    /// 发起用户所属部门 id
    pub dept_id: Option<i64>,
    /// 当前状态
    pub status: RunStatus,
    /// 停止原因
    pub stop_reason: Option<String>,
    /// 已完成 step 数
    pub step_count: u32,
    /// 工具调用次数
    pub tool_call_count: u32,
    /// 累计输入 token
    pub input_tokens: i64,
    /// 累计输出 token
    pub output_tokens: i64,
    /// 累计成本（微元）
    pub cost_micros: i64,
    /// 已领取次数
    pub attempt: u32,
    /// 追踪标识
    pub trace_id: Option<String>,
    /// 本轮固定使用的提示词版本锚点；灰度归因依据
    pub prompt_version_id: Option<i64>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 开始执行时间
    pub started_at: Option<DateTime<Utc>>,
    /// 结束时间
    pub finished_at: Option<DateTime<Utc>>,
}

/// 运行分页结果。
#[derive(Debug, Clone)]
pub struct RunSummaryPage {
    /// 总条数
    pub total: i64,
    /// 当前页运行
    pub list: Vec<RunSummary>,
}

/// 运行步骤明细：用于排障与回放。
#[derive(Debug, Clone)]
pub struct RunStepDetail {
    /// 运行内序号
    pub seq: i32,
    /// 步骤类别
    pub kind: StepKind,
    /// 步骤状态：succeeded / failed
    pub status: String,
    /// 模型标识
    pub model: Option<String>,
    /// 本次输入 token
    pub input_tokens: i64,
    /// 本次输出 token
    pub output_tokens: i64,
    /// 本次成本（微元）
    pub cost_micros: i64,
    /// 本次耗时（毫秒）
    pub latency_ms: Option<i32>,
    /// 流式首包耗时（毫秒）
    pub first_token_ms: Option<i32>,
    /// 失败原因
    pub error: Option<String>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 请求快照
    pub request: Option<Value>,
    /// 响应快照
    pub response: Option<Value>,
}

/// 用量聚合维度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageGroupBy {
    /// 按自然日
    Day,
    /// 按模型
    Model,
}

/// 用量聚合项：`bucket` 为日期或模型名。
#[derive(Debug, Clone)]
pub struct UsageItem {
    /// 聚合维度取值
    pub bucket: String,
    /// 调用次数
    pub calls: i64,
    /// 输入 token
    pub input_tokens: i64,
    /// 输出 token
    pub output_tokens: i64,
    /// 成本（微元）
    pub cost_micros: i64,
}

/// 用量汇总：合计与分组项。
#[derive(Debug, Clone, Default)]
pub struct UsageSummary {
    /// 总调用次数
    pub calls: i64,
    /// 总输入 token
    pub input_tokens: i64,
    /// 总输出 token
    pub output_tokens: i64,
    /// 总成本（微元）
    pub cost_micros: i64,
    /// 分组明细
    pub items: Vec<UsageItem>,
}

/// 当日用量合计：用户与部门两个维度，供起跑前配额判定。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageTotals {
    /// 当前用户的输入 + 输出 token
    pub user_tokens: i64,
    /// 当前用户的成本（微元）
    pub user_cost_micros: i64,
    /// 当前用户所属部门的输入 + 输出 token
    pub dept_tokens: i64,
    /// 当前用户所属部门的成本（微元）
    pub dept_cost_micros: i64,
}

/// 用量查询条件。
#[derive(Debug, Clone)]
pub struct UsageQuery {
    /// 起始自然日（含）
    pub from: NaiveDate,
    /// 结束自然日（含）
    pub to: NaiveDate,
    /// 聚合维度
    pub group_by: UsageGroupBy,
}
