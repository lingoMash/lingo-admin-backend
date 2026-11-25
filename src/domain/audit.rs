use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::scope::ScopeCondition;

/// 登录日志写入项：部门与操作人取写入时快照，后续调岗不回写。
#[derive(Debug, Clone)]
pub struct LoginLogEntry {
    /// 关联用户 id；用户名不存在时为空
    pub user_id: Option<i64>,
    /// 写入时的用户名快照
    pub user_name: String,
    /// 写入时的部门快照
    pub dept_id: Option<i64>,
    /// 客户端 IP
    pub ip: Option<String>,
    /// 客户端 User-Agent
    pub user_agent: Option<String>,
    /// 1 成功 / 0 失败
    pub status: i16,
    /// 失败原因或成功说明
    pub message: Option<String>,
}

/// 操作日志写入项：部门与操作人取写入时快照。
#[derive(Debug, Clone)]
pub struct OperLogEntry {
    /// 操作人 id
    pub user_id: Option<i64>,
    /// 操作人写入时的部门快照
    pub dept_id: Option<i64>,
    /// 模块：system / logs / tool 等
    pub module: String,
    /// 动作：HTTP 方法或工具名
    pub action: String,
    /// HTTP 方法
    pub method: Option<String>,
    /// 请求路径或工具入口
    pub path: Option<String>,
    /// 入参快照（密码类字段已脱敏）
    pub params: Option<serde_json::Value>,
    /// 结果摘要
    pub result: Option<String>,
    /// 耗时毫秒
    pub cost_ms: i64,
}

/// 登录日志行。
#[derive(Debug, Clone)]
pub struct LoginLog {
    /// 主键
    pub id: i64,
    /// 关联用户 id
    pub user_id: Option<i64>,
    /// 用户名快照
    pub user_name: String,
    /// 部门快照
    pub dept_id: Option<i64>,
    /// 客户端 IP
    pub ip: Option<String>,
    /// 客户端 User-Agent
    pub user_agent: Option<String>,
    /// 1 成功 / 0 失败
    pub status: i16,
    /// 失败原因或成功说明
    pub message: Option<String>,
    /// 登录时间
    pub login_time: DateTime<Utc>,
}

/// 操作日志行。
#[derive(Debug, Clone)]
pub struct OperLog {
    /// 主键
    pub id: i64,
    /// 操作人 id
    pub user_id: Option<i64>,
    /// 部门快照
    pub dept_id: Option<i64>,
    /// 模块
    pub module: String,
    /// 动作
    pub action: String,
    /// HTTP 方法
    pub method: Option<String>,
    /// 请求路径或工具入口
    pub path: Option<String>,
    /// 入参快照
    pub params: Option<serde_json::Value>,
    /// 结果摘要
    pub result: Option<String>,
    /// 耗时毫秒
    pub cost_ms: Option<i64>,
    /// 操作时间
    pub oper_time: DateTime<Utc>,
}

/// 登录日志分页查询条件；部门与操作人过滤由范围条件叠加。
#[derive(Debug, Clone)]
pub struct LoginLogQuery {
    /// 页码，从 1 开始
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 按写入时的用户名快照模糊匹配
    pub user_name: Option<String>,
    /// 1 成功 / 0 失败
    pub status: Option<i16>,
}

impl Default for LoginLogQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 10,
            user_name: None,
            status: None,
        }
    }
}

/// 操作日志分页查询条件；部门与操作人过滤由范围条件叠加。
#[derive(Debug, Clone)]
pub struct OperLogQuery {
    /// 页码，从 1 开始
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 按操作人快照 id 精确匹配
    pub operator_id: Option<i64>,
    /// 模块名精确匹配
    pub module: Option<String>,
    /// 动作精确匹配
    pub action: Option<String>,
}

impl Default for OperLogQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 10,
            operator_id: None,
            module: None,
            action: None,
        }
    }
}

/// 登录日志分页结果。
#[derive(Debug, Clone)]
pub struct LoginLogPage {
    /// 总条数
    pub total: i64,
    /// 当前页数据
    pub list: Vec<LoginLog>,
}

/// 操作日志分页结果。
#[derive(Debug, Clone)]
pub struct OperLogPage {
    /// 总条数
    pub total: i64,
    /// 当前页数据
    pub list: Vec<OperLog>,
}

/// 日志读取仓储：查询限定在调用者范围条件内，写操作走系统通道。
#[async_trait]
pub trait LogRepository: Send + Sync {
    /// 按查询条件返回登录日志分页，附加范围条件过滤。
    async fn login_logs(
        &self,
        query: &LoginLogQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<LoginLogPage>;

    /// 按查询条件返回操作日志分页，附加范围条件过滤。
    async fn oper_logs(
        &self,
        query: &OperLogQuery,
        scope: &ScopeCondition,
    ) -> anyhow::Result<OperLogPage>;
}
