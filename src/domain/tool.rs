use async_trait::async_trait;

/// 工具领域模型（对齐大模型 function calling 描述）
// schema / route / version 等字段随工具管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Tool {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub output_schema: Option<serde_json::Value>,
    /// llm | api | both
    pub exposure: String,
    pub route: Option<String>,
    pub source: String,
    pub version: String,
    pub status: String,
    /// 仅超级管理员可用，不进入角色授权池
    pub super_only: bool,
}

#[async_trait]
pub trait ToolRepository: Send + Sync {
    async fn list_registered(&self) -> anyhow::Result<Vec<Tool>>;

    async fn find_tool(&self, id: i64) -> anyhow::Result<Option<Tool>>;

    /// 用户经角色授权可调用的工具（仅 registered）
    async fn list_for_user(&self, user_id: i64) -> anyhow::Result<Vec<Tool>>;
}
