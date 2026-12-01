//! Agent 版本化领域：稳定身份、不可变版本与 run 快照。
//!
//! 边界：
//! - 版本只引用 `sys_prompt_history.id`，不复制提示词正文；
//! - 已发布版本不可修改；回滚通过复制生成新版本号；
//! - `tool_whitelist` / `kb_space_ids` 只做收窄，永远不是授权来源。

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

/// 全局默认 Agent 编码。
pub const DEFAULT_AGENT_CODE: &str = "default";
/// 知识库 Agent 编码。
pub const LLM_WIKI_AGENT_CODE: &str = "llm-wiki";

/// Agent 状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    /// 草稿：尚无发布版本
    Draft = 0,
    /// 已发布：可被新 run 选择
    Published = 1,
    /// 已停用：阻止新 run，在途 run 继续
    Disabled = 2,
}

impl AgentStatus {
    /// 落库值。
    pub fn as_i16(self) -> i16 {
        self as i16
    }

    /// 解析落库值。
    pub fn from_i16(value: i16) -> Option<Self> {
        match value {
            0 => Some(Self::Draft),
            1 => Some(Self::Published),
            2 => Some(Self::Disabled),
            _ => None,
        }
    }

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "草稿",
            Self::Published => "已发布",
            Self::Disabled => "已停用",
        }
    }
}

/// Agent 版本状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentVersionStatus {
    /// 草稿：可发布
    Draft = 0,
    /// 已发布：不可修改
    Published = 1,
    /// 归档：只供历史 run 回放
    Archived = 2,
}

impl AgentVersionStatus {
    /// 落库值。
    pub fn as_i16(self) -> i16 {
        self as i16
    }

    /// 解析落库值。
    pub fn from_i16(value: i16) -> Option<Self> {
        match value {
            0 => Some(Self::Draft),
            1 => Some(Self::Published),
            2 => Some(Self::Archived),
            _ => None,
        }
    }
}

/// Agent 稳定身份。
#[derive(Debug, Clone)]
pub struct Agent {
    /// 主键
    pub id: i64,
    /// 稳定编码
    pub code: String,
    /// 展示名称
    pub name: String,
    /// 描述
    pub description: Option<String>,
    /// 状态
    pub status: AgentStatus,
    /// 当前发布版本
    pub current_version_id: Option<i64>,
    /// 创建人
    pub created_by: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新人
    pub updated_by: Option<i64>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// Agent 版本：发布后不可变。
#[derive(Debug, Clone)]
pub struct AgentVersion {
    /// 主键
    pub id: i64,
    /// 所属 Agent
    pub agent_id: i64,
    /// Agent 内版本号
    pub version_no: i32,
    /// 提示词历史 id（sys_prompt_history.id）
    pub prompt_version_id: i64,
    /// 工具白名单：None 不限制，Some([]) 无工具
    pub tool_whitelist: Option<Vec<String>>,
    /// 知识空间范围：None/空不额外收窄
    pub kb_space_ids: Option<Vec<i64>>,
    /// 模型参数
    pub model_config: Value,
    /// 版本状态
    pub status: AgentVersionStatus,
    /// 发布人
    pub published_by: Option<i64>,
    /// 发布时间
    pub published_at: Option<DateTime<Utc>>,
    /// 创建人
    pub created_by: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
}

impl AgentVersion {
    /// 转为 run 固定快照。
    pub fn snapshot(&self) -> AgentVersionSnapshot {
        AgentVersionSnapshot {
            agent_id: self.agent_id,
            agent_version_id: self.id,
            prompt_version_id: self.prompt_version_id,
            tool_whitelist: self.tool_whitelist.clone(),
            kb_space_ids: self.kb_space_ids.clone(),
            model_config: self.model_config.clone(),
        }
    }
}

/// run 固定的 Agent 版本快照：恢复时按 id 重读，不使用当前指针。
#[derive(Debug, Clone)]
pub struct AgentVersionSnapshot {
    /// Agent id
    pub agent_id: i64,
    /// 固定版本 id
    pub agent_version_id: i64,
    /// 提示词历史 id
    pub prompt_version_id: i64,
    /// 工具白名单
    pub tool_whitelist: Option<Vec<String>>,
    /// 知识空间范围
    pub kb_space_ids: Option<Vec<i64>>,
    /// 模型参数
    pub model_config: Value,
}

impl AgentVersionSnapshot {
    /// 模型名覆盖；未配置返回 None。
    pub fn model_name(&self) -> Option<&str> {
        self.model_config
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    /// 温度覆盖；范围外忽略。
    pub fn temperature(&self) -> Option<f64> {
        self.model_config
            .get("temperature")
            .and_then(Value::as_f64)
            .filter(|value| (0.0..=2.0).contains(value))
    }

    /// 输出 token 上限覆盖。
    pub fn max_tokens(&self) -> Option<u32> {
        self.model_config
            .get("maxTokens")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
    }

    /// 有效知识空间范围：空数组按不额外收窄处理。
    pub fn kb_space_limit(&self) -> Option<&[i64]> {
        self.kb_space_ids.as_deref().filter(|ids| !ids.is_empty())
    }
}

/// Agent 创建参数。
#[derive(Debug, Clone)]
pub struct AgentDraft {
    /// 稳定编码
    pub code: String,
    /// 展示名称
    pub name: String,
    /// 描述
    pub description: Option<String>,
}

/// Agent 版本草稿参数。
#[derive(Debug, Clone)]
pub struct AgentVersionDraft {
    /// 提示词历史 id
    pub prompt_version_id: i64,
    /// 工具白名单
    pub tool_whitelist: Option<Vec<String>>,
    /// 知识空间范围
    pub kb_space_ids: Option<Vec<i64>>,
    /// 模型参数
    pub model_config: Value,
}

/// Agent 仓储：身份、不可变版本与当前指针。
#[async_trait]
pub trait AgentRepository: Send + Sync {
    /// 全部 Agent（按更新时间倒序）。
    async fn list_agents(&self) -> anyhow::Result<Vec<Agent>>;

    /// 按 id 查询。
    async fn find_agent(&self, id: i64) -> anyhow::Result<Option<Agent>>;

    /// 按编码查询。
    async fn find_agent_by_code(&self, code: &str) -> anyhow::Result<Option<Agent>>;

    /// 创建 Agent（草稿，无版本）。
    async fn create_agent(&self, draft: &AgentDraft, operator: i64) -> anyhow::Result<Agent>;

    /// 版本列表（版本号倒序）。
    async fn list_versions(&self, agent_id: i64) -> anyhow::Result<Vec<AgentVersion>>;

    /// 按版本 id 查询。
    async fn find_version(&self, version_id: i64) -> anyhow::Result<Option<AgentVersion>>;

    /// 当前发布版本。
    async fn find_current_version(&self, agent_id: i64) -> anyhow::Result<Option<AgentVersion>>;

    /// 创建草稿版本；版本号在 Agent 行锁内递增。Agent 不存在或已停用时返回 None。
    async fn create_version(
        &self,
        agent_id: i64,
        draft: &AgentVersionDraft,
        operator: i64,
    ) -> anyhow::Result<Option<AgentVersion>>;

    /// 发布版本：锁 Agent 行，版本不可变，更新当前指针。
    async fn publish_version(
        &self,
        agent_id: i64,
        version_id: i64,
        operator: i64,
    ) -> anyhow::Result<Option<Agent>>;

    /// 回滚：复制目标版本为新版本号并发布。
    async fn rollback(
        &self,
        agent_id: i64,
        target_version_id: i64,
        operator: i64,
    ) -> anyhow::Result<Option<Agent>>;

    /// 停用 Agent：阻止新 run，在途 run 继续。
    async fn disable(&self, agent_id: i64, operator: i64) -> anyhow::Result<Option<Agent>>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn snapshot(config: Value) -> AgentVersionSnapshot {
        AgentVersionSnapshot {
            agent_id: 1,
            agent_version_id: 2,
            prompt_version_id: 3,
            tool_whitelist: None,
            kb_space_ids: None,
            model_config: config,
        }
    }

    #[test]
    fn parses_status_values() {
        for status in [
            AgentStatus::Draft,
            AgentStatus::Published,
            AgentStatus::Disabled,
        ] {
            assert_eq!(AgentStatus::from_i16(status.as_i16()), Some(status));
        }
        assert_eq!(AgentStatus::from_i16(9), None);
        for status in [
            AgentVersionStatus::Draft,
            AgentVersionStatus::Published,
            AgentVersionStatus::Archived,
        ] {
            assert_eq!(AgentVersionStatus::from_i16(status.as_i16()), Some(status));
        }
    }

    #[test]
    fn model_config_reads_safe_overrides() {
        let value = snapshot(json!({
            "model": " Qwen ",
            "temperature": 0.3,
            "maxTokens": 600
        }));
        assert_eq!(value.model_name(), Some("Qwen"));
        assert_eq!(value.temperature(), Some(0.3));
        assert_eq!(value.max_tokens(), Some(600));

        let invalid = snapshot(json!({
            "model": "  ",
            "temperature": 9.0,
            "maxTokens": 0
        }));
        assert_eq!(invalid.model_name(), None);
        assert_eq!(invalid.temperature(), None);
        assert_eq!(invalid.max_tokens(), None);
    }

    #[test]
    fn empty_space_ids_do_not_narrow() {
        let mut value = snapshot(Value::Null);
        value.kb_space_ids = Some(Vec::new());
        assert_eq!(value.kb_space_limit(), None);
        value.kb_space_ids = Some(vec![1, 2]);
        assert_eq!(value.kb_space_limit(), Some([1, 2].as_slice()));
    }
}
