//! Agent 管理：创建、草稿版本、发布、回滚与停用。
//!
//! 边界：
//! - 编辑与发布权限分离：`agent.edit` 只改草稿，`agent.publish` 才改当前指针；
//! - 已发布版本不可修改；回滚复制旧版本生成新版本号；
//! - Agent 配置只做收窄，不是授权来源。

use serde_json::{Value, json};

use crate::domain::audit::OperLogEntry;
use crate::domain::llm::{
    Agent, AgentDraft, AgentRepository, AgentStatus, AgentVersion, AgentVersionDraft,
    AgentVersionSnapshot, AgentVersionStatus, DEFAULT_AGENT_CODE,
};
use crate::domain::prompt::RenderedPrompt;
use crate::domain::{PromptRepository, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::service::prompt::PromptRuntime;
use crate::service::tool_gateway::AuditSink;

/// Agent 编码长度上限。
const CODE_MAX_CHARS: usize = 64;
/// Agent 名称长度上限。
const NAME_MAX_CHARS: usize = 128;
/// 描述长度上限。
const DESCRIPTION_MAX_CHARS: usize = 512;
/// 工具白名单条目上限。
const WHITELIST_MAX: usize = 64;
/// 单个白名单条目长度上限。
const WHITELIST_ENTRY_MAX_CHARS: usize = 64;

/// Agent 管理服务。
pub struct AgentService<'a> {
    agents: &'a dyn AgentRepository,
    prompts: &'a dyn PromptRepository,
    tools: &'a dyn ToolRepository,
    audit: Option<&'a dyn AuditSink>,
}

impl<'a> AgentService<'a> {
    /// 绑定 Agent、提示词、工具仓储与可选审计出口。
    pub fn new(
        agents: &'a dyn AgentRepository,
        prompts: &'a dyn PromptRepository,
        tools: &'a dyn ToolRepository,
        audit: Option<&'a dyn AuditSink>,
    ) -> Self {
        Self {
            agents,
            prompts,
            tools,
            audit,
        }
    }

    /// Agent 列表。
    pub async fn list(&self, caller: &CallerContext) -> Result<Vec<Agent>, AppError> {
        ensure_tool(caller, self.tools, "agent.read").await?;
        Ok(self.agents.list_agents().await?)
    }

    /// Agent 详情。
    pub async fn get(&self, caller: &CallerContext, id: i64) -> Result<Agent, AppError> {
        ensure_tool(caller, self.tools, "agent.read").await?;
        self.agents
            .find_agent(id)
            .await?
            .ok_or_else(|| AppError::not_found("agent.not_found", "Agent 不存在"))
    }

    /// 创建 Agent 身份（草稿，无版本）。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &AgentDraft,
    ) -> Result<Agent, AppError> {
        ensure_tool(caller, self.tools, "agent.edit").await?;
        let draft = normalize_draft(draft)?;
        if self.agents.find_agent_by_code(&draft.code).await?.is_some() {
            return Err(AppError::conflict("agent.code_exists", "Agent 编码已存在"));
        }
        Ok(self.agents.create_agent(&draft, caller.user_id).await?)
    }

    /// 版本列表。
    pub async fn versions(
        &self,
        caller: &CallerContext,
        agent_id: i64,
    ) -> Result<Vec<AgentVersion>, AppError> {
        ensure_tool(caller, self.tools, "agent.read").await?;
        if self.agents.find_agent(agent_id).await?.is_none() {
            return Err(AppError::not_found("agent.not_found", "Agent 不存在"));
        }
        Ok(self.agents.list_versions(agent_id).await?)
    }

    /// 创建草稿版本。
    pub async fn create_version(
        &self,
        caller: &CallerContext,
        agent_id: i64,
        draft: &AgentVersionDraft,
    ) -> Result<AgentVersion, AppError> {
        ensure_tool(caller, self.tools, "agent.edit").await?;
        if self.agents.find_agent(agent_id).await?.is_none() {
            return Err(AppError::not_found("agent.not_found", "Agent 不存在"));
        }
        let draft = self.normalize_version(draft).await?;
        self.agents
            .create_version(agent_id, &draft, caller.user_id)
            .await?
            .ok_or_else(|| {
                AppError::conflict("agent.disabled_new_version", "Agent 已停用，不能创建新版本")
            })
    }

    /// 发布版本：版本不可变，更新 Agent 当前指针。
    pub async fn publish(
        &self,
        caller: &CallerContext,
        agent_id: i64,
        version_id: i64,
    ) -> Result<Agent, AppError> {
        ensure_tool(caller, self.tools, "agent.publish").await?;
        let version = self
            .agents
            .find_version(version_id)
            .await?
            .filter(|version| version.agent_id == agent_id)
            .ok_or_else(|| AppError::not_found("agent.version_not_found", "Agent 版本不存在"))?;
        if version.status != AgentVersionStatus::Draft {
            return Err(AppError::conflict(
                "agent.draft_only_publish",
                "只有草稿版本可以发布",
            ));
        }
        self.ensure_prompt_usable(version.prompt_version_id).await?;
        let agent = self
            .agents
            .publish_version(agent_id, version_id, caller.user_id)
            .await?
            .ok_or_else(|| {
                AppError::conflict(
                    "agent.disabled_version_change",
                    "Agent 已停用或版本状态已变化",
                )
            })?;
        self.audit(
            caller,
            "agent.publish",
            agent_id,
            json!({ "versionId": version_id.to_string() }),
        )
        .await;
        Ok(agent)
    }

    /// 回滚：复制目标版本为新版本号并发布。
    pub async fn rollback(
        &self,
        caller: &CallerContext,
        agent_id: i64,
        target_version_id: i64,
    ) -> Result<Agent, AppError> {
        ensure_tool(caller, self.tools, "agent.publish").await?;
        let target = self
            .agents
            .find_version(target_version_id)
            .await?
            .filter(|version| version.agent_id == agent_id)
            .ok_or_else(|| AppError::not_found("agent.target_version_missing", "目标版本不存在"))?;
        if target.status == AgentVersionStatus::Draft {
            return Err(AppError::conflict(
                "agent.draft_rollback_target",
                "草稿版本不能作为回滚目标",
            ));
        }
        self.ensure_prompt_usable(target.prompt_version_id).await?;
        let agent = self
            .agents
            .rollback(agent_id, target_version_id, caller.user_id)
            .await?
            .ok_or_else(|| {
                AppError::conflict("agent.target_unavailable", "Agent 已停用或目标版本不可用")
            })?;
        self.audit(
            caller,
            "agent.rollback",
            agent_id,
            json!({ "targetVersionId": target_version_id.to_string() }),
        )
        .await;
        Ok(agent)
    }

    /// 停用 Agent：阻止新 run，在途 run 继续。
    pub async fn disable(&self, caller: &CallerContext, agent_id: i64) -> Result<Agent, AppError> {
        ensure_tool(caller, self.tools, "agent.disable").await?;
        let agent = self
            .agents
            .disable(agent_id, caller.user_id)
            .await?
            .ok_or_else(|| AppError::not_found("agent.not_found", "Agent 不存在"))?;
        self.audit(caller, "agent.disable", agent_id, json!({}))
            .await;
        Ok(agent)
    }

    /// 校验提示词版本存在且启用。
    async fn ensure_prompt_usable(&self, prompt_version_id: i64) -> Result<(), AppError> {
        let version = self
            .prompts
            .find_version(prompt_version_id)
            .await?
            .ok_or_else(|| AppError::bad_request("prompt.version_not_found", "提示词版本不存在"))?;
        if version.snapshot.status != 1 {
            return Err(AppError::bad_request(
                "prompt.version_disabled",
                "提示词版本已停用",
            ));
        }
        Ok(())
    }

    /// 归一化并校验版本参数。
    async fn normalize_version(
        &self,
        draft: &AgentVersionDraft,
    ) -> Result<AgentVersionDraft, AppError> {
        self.ensure_prompt_usable(draft.prompt_version_id).await?;
        let tool_whitelist = normalize_tool_whitelist(draft.tool_whitelist.as_deref())?;
        if let Some(entries) = tool_whitelist.as_deref()
            && !entries.is_empty()
        {
            let registered = self.tools.list_registered().await?;
            for entry in entries {
                let exists = match entry.strip_suffix(".*") {
                    Some(group) => {
                        let prefix = format!("{group}.");
                        registered.iter().any(|tool| tool.name.starts_with(&prefix))
                    }
                    None => registered.iter().any(|tool| tool.name == *entry),
                };
                if !exists {
                    return Err(AppError::bad_request(
                        "common.invalid_param",
                        format!("工具白名单条目 {entry} 不存在"),
                    ));
                }
            }
        }
        let kb_space_ids = normalize_space_ids(draft.kb_space_ids.as_deref())?;
        let model_config = normalize_model_config(&draft.model_config)?;
        Ok(AgentVersionDraft {
            prompt_version_id: draft.prompt_version_id,
            tool_whitelist,
            kb_space_ids,
            model_config,
        })
    }

    /// 写审计；失败只记录告警，不改变业务结果。
    async fn audit(&self, caller: &CallerContext, action: &str, agent_id: i64, params: Value) {
        let Some(audit) = self.audit else {
            return;
        };
        let entry = OperLogEntry {
            user_id: Some(caller.user_id),
            dept_id: caller.dept_id,
            module: "agent".to_string(),
            action: action.to_string(),
            method: Some("POST".to_string()),
            path: Some(format!("/api/v1/llm/agents/{agent_id}")),
            params: Some(params),
            result: Some("200".to_string()),
            cost_ms: 0,
        };
        if let Err(error) = audit.record(entry).await {
            tracing::warn!(%error, agent_id, "Agent 审计写入失败");
        }
    }
}

/// 归一化 Agent 草稿：编码 / 名称 / 描述。
fn normalize_draft(draft: &AgentDraft) -> Result<AgentDraft, AppError> {
    let code = draft.code.trim().to_lowercase();
    if code.is_empty() {
        return Err(AppError::bad_request(
            "agent.code_required",
            "Agent 编码不能为空",
        ));
    }
    if code.chars().count() > CODE_MAX_CHARS {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("Agent 编码长度不能超过 {CODE_MAX_CHARS} 个字符"),
        ));
    }
    if !valid_agent_code(&code) {
        return Err(AppError::bad_request(
            "agent.code_invalid",
            "Agent 编码只能包含小写字母、数字、短横线与下划线，且以小写字母开头",
        ));
    }
    let name = draft.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request(
            "agent.name_required",
            "Agent 名称不能为空",
        ));
    }
    if name.chars().count() > NAME_MAX_CHARS {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("Agent 名称长度不能超过 {NAME_MAX_CHARS} 个字符"),
        ));
    }
    let description = draft
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if let Some(description) = description.as_deref()
        && description.chars().count() > DESCRIPTION_MAX_CHARS
    {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("Agent 描述长度不能超过 {DESCRIPTION_MAX_CHARS} 个字符"),
        ));
    }
    Ok(AgentDraft {
        code,
        name: name.to_string(),
        description,
    })
}

/// Agent 编码规则。
fn valid_agent_code(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

/// 白名单归一化：去空白、去重、限量，条目仅为工具名或 `group.*`。
fn normalize_tool_whitelist(entries: Option<&[String]>) -> Result<Option<Vec<String>>, AppError> {
    let Some(entries) = entries else {
        return Ok(None);
    };
    if entries.len() > WHITELIST_MAX {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("工具白名单最多 {WHITELIST_MAX} 项"),
        ));
    }
    let mut normalized = Vec::with_capacity(entries.len());
    for raw in entries {
        let entry = raw.trim();
        if entry.is_empty() {
            return Err(AppError::bad_request(
                "tool.whitelist_empty",
                "工具白名单条目不能为空",
            ));
        }
        if entry.chars().count() > WHITELIST_ENTRY_MAX_CHARS {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("工具白名单条目 {entry} 长度不能超过 {WHITELIST_ENTRY_MAX_CHARS} 个字符"),
            ));
        }
        let valid = match entry.strip_suffix(".*") {
            Some(group) => valid_tool_identifier(group),
            None => {
                let segments: Vec<&str> = entry.split('.').collect();
                segments.len() >= 2
                    && segments
                        .iter()
                        .all(|segment| valid_tool_identifier(segment))
            }
        };
        if !valid {
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("工具白名单条目 {entry} 不合法：只能是工具名或 group.*"),
            ));
        }
        if !normalized.iter().any(|existing| existing == entry) {
            normalized.push(entry.to_string());
        }
    }
    Ok(Some(normalized))
}

/// 工具标识段。
fn valid_tool_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

/// 知识空间范围：去重、正整数；空数组视为不额外收窄。
fn normalize_space_ids(ids: Option<&[i64]>) -> Result<Option<Vec<i64>>, AppError> {
    let Some(ids) = ids else {
        return Ok(None);
    };
    let mut normalized = Vec::with_capacity(ids.len());
    for id in ids {
        if *id <= 0 {
            return Err(AppError::bad_request(
                "knowledge.space_id_invalid",
                "知识空间 id 不合法",
            ));
        }
        if !normalized.contains(id) {
            normalized.push(*id);
        }
    }
    Ok((!normalized.is_empty()).then_some(normalized))
}

/// 模型参数：只接受 JSON 对象。
fn normalize_model_config(value: &Value) -> Result<Value, AppError> {
    if value.is_null() {
        return Ok(json!({}));
    }
    if !value.is_object() {
        return Err(AppError::bad_request(
            "llm.params_invalid",
            "模型参数必须是 JSON 对象",
        ));
    }
    Ok(value.clone())
}

/// 判断 Agent 是否可用于新 run。
pub fn agent_can_run(agent: &Agent) -> bool {
    agent.status == AgentStatus::Published && agent.current_version_id.is_some()
}

/// run 解析出的 Agent 上下文：固定版本、快照与已渲染提示词。
pub struct AgentRunContext {
    /// Agent id
    pub agent_id: i64,
    /// run 快照
    pub snapshot: AgentVersionSnapshot,
    /// 按版本提示词渲染的结果
    pub rendered: RenderedPrompt,
}

/// 为新 run 解析 Agent：消息指定 > 会话默认 > 全局 default。
///
/// 显式选择不存在或已停用的 Agent 时返回错误，不静默回退；
/// 没有 default Agent 时返回 None，走旧提示词路径（兼容旧部署）。
pub async fn resolve_agent_for_run(
    agents: &dyn AgentRepository,
    runtime: &PromptRuntime<'_>,
    requested_agent_id: Option<i64>,
    conversation_agent_id: Option<i64>,
    user_id: i64,
) -> anyhow::Result<Option<AgentRunContext>> {
    let explicit = requested_agent_id.or(conversation_agent_id);
    let agent = match explicit {
        Some(id) => Some(
            agents
                .find_agent(id)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Agent 不存在"))?,
        ),
        None => match agents.find_agent_by_code(DEFAULT_AGENT_CODE).await? {
            Some(agent) => Some(agent),
            None => return Ok(None),
        },
    };
    let Some(agent) = agent else {
        return Ok(None);
    };
    if !agent_can_run(&agent) {
        anyhow::bail!("Agent 已停用或尚未发布");
    }
    let version = agents
        .find_current_version(agent.id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Agent 缺少当前发布版本"))?;
    if version.status != AgentVersionStatus::Published {
        anyhow::bail!("Agent 当前版本不可用");
    }
    let rendered = runtime
        .resolve_version(version.prompt_version_id, user_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Agent 提示词版本快照缺失"))?;
    Ok(Some(AgentRunContext {
        agent_id: agent.id,
        snapshot: version.snapshot(),
        rendered,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_agent_code_and_draft() {
        assert!(valid_agent_code("llm-wiki"));
        assert!(valid_agent_code("default_2"));
        assert!(!valid_agent_code("Default"));
        assert!(!valid_agent_code("-bad"));
        assert!(!valid_agent_code(""));

        let draft = normalize_draft(&AgentDraft {
            code: "  LLM-Wiki ".to_string(),
            name: " 知识库 ".to_string(),
            description: Some("  描述 ".to_string()),
        })
        .unwrap();
        assert_eq!(draft.code, "llm-wiki");
        assert_eq!(draft.name, "知识库");
        assert_eq!(draft.description.as_deref(), Some("描述"));
    }

    #[test]
    fn normalizes_whitelist_and_spaces() {
        let entries = vec![
            " kb.search ".to_string(),
            "kb.search".to_string(),
            "memory.*".to_string(),
        ];
        let normalized = normalize_tool_whitelist(Some(&entries)).unwrap().unwrap();
        assert_eq!(normalized, vec!["kb.search", "memory.*"]);

        assert!(
            normalize_tool_whitelist(Some(&["bad entry".to_string()]))
                .unwrap_err()
                .message()
                .contains("不合法")
        );

        assert_eq!(
            normalize_space_ids(Some(&[2, 2, 3])).unwrap(),
            Some(vec![2, 3])
        );
        assert_eq!(normalize_space_ids(Some(&[])).unwrap(), None);
        assert!(normalize_space_ids(Some(&[0])).is_err());
    }

    #[test]
    fn model_config_must_be_object() {
        assert_eq!(normalize_model_config(&Value::Null).unwrap(), json!({}));
        assert!(normalize_model_config(&json!({ "temperature": 0.2 })).is_ok());
        assert!(normalize_model_config(&json!([1])).is_err());
    }
}

#[cfg(test)]
mod pg_tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::llm::{AgentRepository, AgentVersionDraft};
    use crate::domain::{PromptDraft, PromptRepository, ScopeCondition};
    use crate::infra::db::{PgStore, test_db};

    const EDIT_TOOLS: &[&str] = &["agent.read", "agent.edit"];

    async fn seed_prompt(store: &PgStore) -> i64 {
        let ids = test_db::snowflake();
        let prompt = PromptRepository::create(
            store,
            &PromptDraft {
                code: Some(format!("agent_svc_{}", ids.next_id().unwrap())),
                name: "Agent 服务测试提示词".to_string(),
                description: None,
                system_content: "你是 Agent 服务测试助手".to_string(),
                user_content: String::new(),
                custom_variables: BTreeMap::new(),
                post_id: None,
                tool_whitelist: None,
                output_schema: None,
                tool_mode: crate::domain::ToolMode::Auto,
                status: 1,
            },
            Some(1),
        )
        .await
        .unwrap();
        PromptRepository::versions(store, prompt.id)
            .await
            .unwrap()
            .remove(0)
            .id
    }

    #[tokio::test]
    async fn publish_requires_publish_tool_and_version_is_reused() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        for name in ["agent.read", "agent.edit", "agent.publish", "agent.disable"] {
            sqlx::query(
                "INSERT INTO sys_tool (id, name, description, status)
                 VALUES ($1, $2, $3, 'registered')
                 ON CONFLICT (name) DO UPDATE SET status = 'registered'",
            )
            .bind(ids.next_id().unwrap())
            .bind(name)
            .bind(format!("测试工具 {name}"))
            .execute(&pool)
            .await
            .unwrap();
        }
        let editor_id = test_db::user_with_tools(&pool, &ids, EDIT_TOOLS).await;
        let dept_id: i64 = sqlx::query_scalar("SELECT dept_id FROM sys_user WHERE id = $1")
            .bind(editor_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let editor = CallerContext {
            user_id: editor_id,
            dept_id: Some(dept_id),
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: editor_id },
            dept_subtree: Some(vec![dept_id]),
            scope_rank: 1,
        };
        let super_caller = CallerContext {
            user_id: editor_id,
            dept_id: Some(dept_id),
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let prompt_version_id = seed_prompt(&store).await;
        let service = AgentService::new(&store, &store, &store, None);

        let agent = service
            .create(
                &editor,
                &AgentDraft {
                    code: format!("pg-svc-{}", ids.next_id().unwrap()),
                    name: "服务测试 Agent".to_string(),
                    description: None,
                },
            )
            .await
            .unwrap();
        let version = service
            .create_version(
                &editor,
                agent.id,
                &AgentVersionDraft {
                    prompt_version_id,
                    tool_whitelist: Some(vec!["kb.search".to_string()]),
                    kb_space_ids: Some(vec![5]),
                    model_config: json!({"temperature": 0.1}),
                },
            )
            .await
            .unwrap();
        assert_eq!(version.version_no, 1);

        let error = service
            .publish(&editor, agent.id, version.id)
            .await
            .unwrap_err();
        assert!(
            error.message().contains("无权"),
            "只有 agent.publish 能发布: {}",
            error.message()
        );

        let published = service
            .publish(&super_caller, agent.id, version.id)
            .await
            .unwrap();
        assert_eq!(published.current_version_id, Some(version.id));

        let runtime = PromptRuntime::new(&store, &store, &store, &store, "配置兜底");
        let resolved = resolve_agent_for_run(&store, &runtime, Some(agent.id), None, editor_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resolved.agent_id, agent.id);
        assert_eq!(resolved.snapshot.agent_version_id, version.id);
        assert_eq!(resolved.snapshot.prompt_version_id, prompt_version_id);
        assert_eq!(
            resolved.snapshot.tool_whitelist,
            Some(vec!["kb.search".to_string()])
        );
        assert_eq!(resolved.rendered.version_id, Some(prompt_version_id));

        // 停用后解析失败，在途 run 仍按固定版本继续（本测试只验证新解析）
        service.disable(&super_caller, agent.id).await.unwrap();
        assert!(
            resolve_agent_for_run(&store, &runtime, Some(agent.id), None, editor_id)
                .await
                .is_err(),
            "停用 Agent 不能用于新 run"
        );

        sqlx::query("DELETE FROM llm_agent_version WHERE agent_id = $1")
            .bind(agent.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM llm_agent WHERE id = $1")
            .bind(agent.id)
            .execute(&pool)
            .await
            .unwrap();
    }
}
