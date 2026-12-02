use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool, types::Json};

use crate::domain::llm::{
    Agent, AgentDraft, AgentRepository, AgentStatus, AgentVersion, AgentVersionDraft,
    AgentVersionStatus,
};

use super::PgStore;

/// Agent 表结构：存量库增量补齐；空库由初始化脚本建表。
const AGENT_SCHEMA: &str = r#"
-- LLM Agent 版本化（L4）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_init.sql 初始化建表。
-- 约定：bigint 主键由应用层雪花 id 生成；提示词只引用 sys_prompt_history.id，不复制正文。

CREATE TABLE IF NOT EXISTS public.llm_agent (
    id bigint NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    description character varying(512),
    status smallint DEFAULT 0 NOT NULL,
    current_version_id bigint,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_agent PRIMARY KEY (id),
    CONSTRAINT uq_llm_agent_code UNIQUE (code),
    CONSTRAINT ck_llm_agent_status CHECK (status IN (0, 1, 2))
);

COMMENT ON TABLE public.llm_agent IS 'LLM Agent：稳定身份与当前发布版本指针';
COMMENT ON COLUMN public.llm_agent.id IS 'Agent 主键（雪花 id）';
COMMENT ON COLUMN public.llm_agent.code IS '稳定编码，创建后不可修改';
COMMENT ON COLUMN public.llm_agent.name IS '展示名称';
COMMENT ON COLUMN public.llm_agent.description IS '描述';
COMMENT ON COLUMN public.llm_agent.status IS '状态：0=草稿，1=已发布，2=已停用';
COMMENT ON COLUMN public.llm_agent.current_version_id IS '当前发布版本 id；只指向已发布版本';
COMMENT ON COLUMN public.llm_agent.created_by IS '创建人';
COMMENT ON COLUMN public.llm_agent.created_at IS '创建时间';
COMMENT ON COLUMN public.llm_agent.updated_by IS '更新人';
COMMENT ON COLUMN public.llm_agent.updated_at IS '更新时间';

CREATE TABLE IF NOT EXISTS public.llm_agent_version (
    id bigint NOT NULL,
    agent_id bigint NOT NULL REFERENCES public.llm_agent(id),
    version_no integer NOT NULL,
    prompt_version_id bigint NOT NULL REFERENCES public.sys_prompt_history(id),
    tool_whitelist jsonb,
    kb_space_ids bigint[],
    model_config jsonb DEFAULT '{}'::jsonb NOT NULL,
    status smallint DEFAULT 0 NOT NULL,
    published_by bigint,
    published_at timestamp with time zone,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_agent_version PRIMARY KEY (id),
    CONSTRAINT uq_llm_agent_version_no UNIQUE (agent_id, version_no),
    CONSTRAINT ck_llm_agent_version_status CHECK (status IN (0, 1, 2))
);

COMMENT ON TABLE public.llm_agent_version IS 'Agent 版本：提示词引用、工具白名单、知识空间与模型参数';
COMMENT ON COLUMN public.llm_agent_version.id IS '版本主键（雪花 id）';
COMMENT ON COLUMN public.llm_agent_version.agent_id IS '所属 Agent';
COMMENT ON COLUMN public.llm_agent_version.version_no IS 'Agent 内版本号，从 1 递增';
COMMENT ON COLUMN public.llm_agent_version.prompt_version_id IS 'sys_prompt_history.id；不复制提示词正文';
COMMENT ON COLUMN public.llm_agent_version.tool_whitelist IS '工具白名单：null=不限制，[]=无工具';
COMMENT ON COLUMN public.llm_agent_version.kb_space_ids IS '知识空间范围：null/空=不额外收窄';
COMMENT ON COLUMN public.llm_agent_version.model_config IS '模型参数：model/temperature/maxTokens';
COMMENT ON COLUMN public.llm_agent_version.status IS '状态：0=草稿，1=已发布，2=归档';
COMMENT ON COLUMN public.llm_agent_version.published_by IS '发布人';
COMMENT ON COLUMN public.llm_agent_version.published_at IS '发布时间';
COMMENT ON COLUMN public.llm_agent_version.created_by IS '创建人';
COMMENT ON COLUMN public.llm_agent_version.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_llm_agent_version_agent
    ON public.llm_agent_version (agent_id, version_no DESC);

-- run 固定 Agent 与版本；旧 run 两列为空，仍按原 prompt_version_id 回放
ALTER TABLE public.llm_run ADD COLUMN IF NOT EXISTS agent_id bigint;
ALTER TABLE public.llm_run ADD COLUMN IF NOT EXISTS agent_version_id bigint;
ALTER TABLE public.llm_conversation ADD COLUMN IF NOT EXISTS agent_id bigint;
"#;

/// 建表咨询锁：并行测试会同时触发迁移，串行化 DDL。
const AGENT_SCHEMA_LOCK: i64 = 20261202;

/// Agent 表结构：只建表与索引，不写业务数据。
pub(crate) async fn ensure_schema(pool: &PgPool) -> anyhow::Result<()> {
    let ready: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.llm_agent') IS NOT NULL
            AND to_regclass('public.llm_agent_version') IS NOT NULL
            AND EXISTS (SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public' AND table_name = 'llm_run'
                          AND column_name = 'agent_version_id')",
    )
    .fetch_one(pool)
    .await?;
    if ready {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(AGENT_SCHEMA_LOCK)
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(AGENT_SCHEMA).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

const AGENT_COLUMNS: &str = "id, code, name, description, status, current_version_id,
     created_by, created_at, updated_by, updated_at";

const VERSION_COLUMNS: &str = "id, agent_id, version_no, prompt_version_id, tool_whitelist,
     kb_space_ids, model_config, status, published_by, published_at, created_by, created_at";

const VERSION_COLUMNS_ALIASED: &str = "v.id, v.agent_id, v.version_no, v.prompt_version_id,
     v.tool_whitelist, v.kb_space_ids, v.model_config, v.status, v.published_by, v.published_at,
     v.created_by, v.created_at";

#[derive(Debug, FromRow)]
struct AgentRow {
    id: i64,
    code: String,
    name: String,
    description: Option<String>,
    status: i16,
    current_version_id: Option<i64>,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<AgentRow> for Agent {
    fn from(row: AgentRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            description: row.description,
            status: AgentStatus::from_i16(row.status).unwrap_or(AgentStatus::Draft),
            current_version_id: row.current_version_id,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct VersionRow {
    id: i64,
    agent_id: i64,
    version_no: i32,
    prompt_version_id: i64,
    tool_whitelist: Option<Json<Vec<String>>>,
    kb_space_ids: Option<Vec<i64>>,
    model_config: Json<serde_json::Value>,
    status: i16,
    published_by: Option<i64>,
    published_at: Option<DateTime<Utc>>,
    created_by: i64,
    created_at: DateTime<Utc>,
}

impl From<VersionRow> for AgentVersion {
    fn from(row: VersionRow) -> Self {
        Self {
            id: row.id,
            agent_id: row.agent_id,
            version_no: row.version_no,
            prompt_version_id: row.prompt_version_id,
            tool_whitelist: row.tool_whitelist.map(|value| value.0),
            kb_space_ids: row.kb_space_ids,
            model_config: row.model_config.0,
            status: AgentVersionStatus::from_i16(row.status).unwrap_or(AgentVersionStatus::Draft),
            published_by: row.published_by,
            published_at: row.published_at,
            created_by: row.created_by,
            created_at: row.created_at,
        }
    }
}

#[async_trait]
impl AgentRepository for PgStore {
    async fn list_agents(&self) -> anyhow::Result<Vec<Agent>> {
        let rows = sqlx::query_as::<_, AgentRow>(&format!(
            "SELECT {AGENT_COLUMNS} FROM llm_agent ORDER BY updated_at DESC, id DESC"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_agent(&self, id: i64) -> anyhow::Result<Option<Agent>> {
        let row = sqlx::query_as::<_, AgentRow>(&format!(
            "SELECT {AGENT_COLUMNS} FROM llm_agent WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_agent_by_code(&self, code: &str) -> anyhow::Result<Option<Agent>> {
        let row = sqlx::query_as::<_, AgentRow>(&format!(
            "SELECT {AGENT_COLUMNS} FROM llm_agent WHERE code = $1"
        ))
        .bind(code)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn create_agent(&self, draft: &AgentDraft, operator: i64) -> anyhow::Result<Agent> {
        let row = sqlx::query_as::<_, AgentRow>(&format!(
            "INSERT INTO llm_agent
                (id, code, name, description, status, created_by, updated_by)
             VALUES ($1, $2, $3, $4, 0, $5, $5)
             RETURNING {AGENT_COLUMNS}"
        ))
        .bind(self.ids.next_id()?)
        .bind(&draft.code)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(operator)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn list_versions(&self, agent_id: i64) -> anyhow::Result<Vec<AgentVersion>> {
        let rows = sqlx::query_as::<_, VersionRow>(&format!(
            "SELECT {VERSION_COLUMNS} FROM llm_agent_version
             WHERE agent_id = $1 ORDER BY version_no DESC, id DESC"
        ))
        .bind(agent_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_version(&self, version_id: i64) -> anyhow::Result<Option<AgentVersion>> {
        let row = sqlx::query_as::<_, VersionRow>(&format!(
            "SELECT {VERSION_COLUMNS} FROM llm_agent_version WHERE id = $1"
        ))
        .bind(version_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_current_version(&self, agent_id: i64) -> anyhow::Result<Option<AgentVersion>> {
        let row = sqlx::query_as::<_, VersionRow>(&format!(
            "SELECT {VERSION_COLUMNS_ALIASED}
             FROM llm_agent a
             JOIN llm_agent_version v ON v.id = a.current_version_id
             WHERE a.id = $1 AND v.status IN (1, 2)"
        ))
        .bind(agent_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn create_version(
        &self,
        agent_id: i64,
        draft: &AgentVersionDraft,
        operator: i64,
    ) -> anyhow::Result<Option<AgentVersion>> {
        let mut tx = self.pool.begin().await?;
        let status: Option<(i16,)> =
            sqlx::query_as("SELECT status FROM llm_agent WHERE id = $1 FOR UPDATE")
                .bind(agent_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((status,)) = status else {
            tx.rollback().await?;
            return Ok(None);
        };
        if status == AgentStatus::Disabled.as_i16() {
            tx.rollback().await?;
            return Ok(None);
        }
        let (version_no,): (i32,) = sqlx::query_as(
            "SELECT COALESCE(MAX(version_no), 0) + 1 FROM llm_agent_version WHERE agent_id = $1",
        )
        .bind(agent_id)
        .fetch_one(&mut *tx)
        .await?;
        let row = sqlx::query_as::<_, VersionRow>(&format!(
            "INSERT INTO llm_agent_version
                (id, agent_id, version_no, prompt_version_id, tool_whitelist, kb_space_ids,
                 model_config, status, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 0, $8)
             RETURNING {VERSION_COLUMNS}"
        ))
        .bind(self.ids.next_id()?)
        .bind(agent_id)
        .bind(version_no)
        .bind(draft.prompt_version_id)
        .bind(draft.tool_whitelist.as_ref().map(Json))
        .bind(draft.kb_space_ids.clone())
        .bind(Json(&draft.model_config))
        .bind(operator)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn publish_version(
        &self,
        agent_id: i64,
        version_id: i64,
        operator: i64,
    ) -> anyhow::Result<Option<Agent>> {
        let mut tx = self.pool.begin().await?;
        let status: Option<(i16,)> =
            sqlx::query_as("SELECT status FROM llm_agent WHERE id = $1 FOR UPDATE")
                .bind(agent_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((status,)) = status else {
            tx.rollback().await?;
            return Ok(None);
        };
        if status == AgentStatus::Disabled.as_i16() {
            tx.rollback().await?;
            return Ok(None);
        }
        let published: Option<(i64,)> = sqlx::query_as(
            "UPDATE llm_agent_version
             SET status = 1, published_by = $3, published_at = now()
             WHERE id = $1 AND agent_id = $2 AND status = 0
             RETURNING id",
        )
        .bind(version_id)
        .bind(agent_id)
        .bind(operator)
        .fetch_optional(&mut *tx)
        .await?;
        if published.is_none() {
            tx.rollback().await?;
            return Ok(None);
        }
        let row = sqlx::query_as::<_, AgentRow>(&format!(
            "UPDATE llm_agent
             SET status = 1, current_version_id = $2, updated_by = $3, updated_at = now()
             WHERE id = $1
             RETURNING {AGENT_COLUMNS}"
        ))
        .bind(agent_id)
        .bind(version_id)
        .bind(operator)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn rollback(
        &self,
        agent_id: i64,
        target_version_id: i64,
        operator: i64,
    ) -> anyhow::Result<Option<Agent>> {
        let mut tx = self.pool.begin().await?;
        let status: Option<(i16,)> =
            sqlx::query_as("SELECT status FROM llm_agent WHERE id = $1 FOR UPDATE")
                .bind(agent_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((status,)) = status else {
            tx.rollback().await?;
            return Ok(None);
        };
        if status == AgentStatus::Disabled.as_i16() {
            tx.rollback().await?;
            return Ok(None);
        }
        let target = sqlx::query_as::<_, VersionRow>(&format!(
            "SELECT {VERSION_COLUMNS} FROM llm_agent_version
             WHERE id = $1 AND agent_id = $2 AND status IN (1, 2)"
        ))
        .bind(target_version_id)
        .bind(agent_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(target) = target else {
            tx.rollback().await?;
            return Ok(None);
        };
        let (version_no,): (i32,) = sqlx::query_as(
            "SELECT COALESCE(MAX(version_no), 0) + 1 FROM llm_agent_version WHERE agent_id = $1",
        )
        .bind(agent_id)
        .fetch_one(&mut *tx)
        .await?;
        let new_version = sqlx::query_as::<_, VersionRow>(&format!(
            "INSERT INTO llm_agent_version
                (id, agent_id, version_no, prompt_version_id, tool_whitelist, kb_space_ids,
                 model_config, status, published_by, published_at, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 1, $8, now(), $8)
             RETURNING {VERSION_COLUMNS}"
        ))
        .bind(self.ids.next_id()?)
        .bind(agent_id)
        .bind(version_no)
        .bind(target.prompt_version_id)
        .bind(
            target
                .tool_whitelist
                .as_ref()
                .map(|value| Json(value.0.clone())),
        )
        .bind(target.kb_space_ids)
        .bind(Json(&target.model_config.0))
        .bind(operator)
        .fetch_one(&mut *tx)
        .await?;
        let row = sqlx::query_as::<_, AgentRow>(&format!(
            "UPDATE llm_agent
             SET status = 1, current_version_id = $2, updated_by = $3, updated_at = now()
             WHERE id = $1
             RETURNING {AGENT_COLUMNS}"
        ))
        .bind(agent_id)
        .bind(new_version.id)
        .bind(operator)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn disable(&self, agent_id: i64, operator: i64) -> anyhow::Result<Option<Agent>> {
        let row = sqlx::query_as::<_, AgentRow>(&format!(
            "UPDATE llm_agent
             SET status = 2, updated_by = $2, updated_at = now()
             WHERE id = $1
             RETURNING {AGENT_COLUMNS}"
        ))
        .bind(agent_id)
        .bind(operator)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }
}

#[cfg(test)]
mod pg_tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::{PromptDraft, PromptRepository};
    use crate::infra::db::test_db;
    use crate::utils::id::Snowflake;

    async fn seed_prompt(store: &PgStore, ids: &Snowflake) -> i64 {
        let prompt = PromptRepository::create(
            store,
            &PromptDraft {
                code: Some(format!("agent_prompt_{}", ids.next_id().unwrap())),
                name: "Agent 测试提示词".to_string(),
                description: None,
                system_content: "你是 Agent 测试助手".to_string(),
                user_content: String::new(),
                custom_variables: BTreeMap::new(),
                post_id: None,
                tool_whitelist: None,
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

    fn draft(prompt_version_id: i64) -> AgentVersionDraft {
        AgentVersionDraft {
            prompt_version_id,
            tool_whitelist: Some(vec!["kb.search".to_string()]),
            kb_space_ids: Some(vec![1, 2]),
            model_config: serde_json::json!({"temperature": 0.2, "maxTokens": 600}),
        }
    }

    async fn cleanup(pool: &sqlx::PgPool, agent_id: i64) {
        sqlx::query("DELETE FROM llm_agent_version WHERE agent_id = $1")
            .bind(agent_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM llm_agent WHERE id = $1")
            .bind(agent_id)
            .execute(pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn publishes_once_and_disables_new_versions() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let prompt_version_id = seed_prompt(&store, &ids).await;

        let agent = store
            .create_agent(
                &AgentDraft {
                    code: format!("pg-agent-{}", ids.next_id().unwrap()),
                    name: "测试 Agent".to_string(),
                    description: None,
                },
                1,
            )
            .await
            .unwrap();
        let version = store
            .create_version(agent.id, &draft(prompt_version_id), 1)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(version.version_no, 1);
        assert_eq!(version.status, AgentVersionStatus::Draft);
        assert_eq!(
            version.tool_whitelist.as_deref(),
            Some(["kb.search".to_string()].as_slice())
        );
        assert_eq!(version.kb_space_ids.as_deref(), Some([1_i64, 2].as_slice()));

        let published = store
            .publish_version(agent.id, version.id, 1)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(published.status, AgentStatus::Published);
        assert_eq!(published.current_version_id, Some(version.id));

        let current = store.find_current_version(agent.id).await.unwrap().unwrap();
        assert_eq!(current.id, version.id);

        // 已发布版本不可再次发布
        assert!(
            store
                .publish_version(agent.id, version.id, 1)
                .await
                .unwrap()
                .is_none()
        );

        let disabled = store.disable(agent.id, 1).await.unwrap().unwrap();
        assert_eq!(disabled.status, AgentStatus::Disabled);
        assert!(
            store
                .create_version(agent.id, &draft(prompt_version_id), 1)
                .await
                .unwrap()
                .is_none(),
            "停用后不能创建新版本"
        );
        assert!(
            store
                .publish_version(agent.id, version.id, 1)
                .await
                .unwrap()
                .is_none(),
            "停用后不能发布"
        );

        cleanup(&pool, agent.id).await;
    }

    #[tokio::test]
    async fn concurrent_publish_only_one_wins() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let prompt_version_id = seed_prompt(&store, &ids).await;
        let agent = store
            .create_agent(
                &AgentDraft {
                    code: format!("pg-agent-race-{}", ids.next_id().unwrap()),
                    name: "并发测试 Agent".to_string(),
                    description: None,
                },
                1,
            )
            .await
            .unwrap();
        let version = store
            .create_version(agent.id, &draft(prompt_version_id), 1)
            .await
            .unwrap()
            .unwrap();

        let (first, second) = tokio::join!(
            store.publish_version(agent.id, version.id, 1),
            store.publish_version(agent.id, version.id, 1),
        );
        let winners =
            usize::from(first.unwrap().is_some()) + usize::from(second.unwrap().is_some());
        assert_eq!(winners, 1, "同一版本并发发布只能有一个成功");

        cleanup(&pool, agent.id).await;
    }

    #[tokio::test]
    async fn rollback_copies_target_to_new_version() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let prompt_version_id = seed_prompt(&store, &ids).await;
        let agent = store
            .create_agent(
                &AgentDraft {
                    code: format!("pg-agent-rb-{}", ids.next_id().unwrap()),
                    name: "回滚测试 Agent".to_string(),
                    description: None,
                },
                1,
            )
            .await
            .unwrap();
        let first = store
            .create_version(agent.id, &draft(prompt_version_id), 1)
            .await
            .unwrap()
            .unwrap();
        store
            .publish_version(agent.id, first.id, 1)
            .await
            .unwrap()
            .unwrap();
        let second = store
            .create_version(agent.id, &draft(prompt_version_id), 1)
            .await
            .unwrap()
            .unwrap();
        store
            .publish_version(agent.id, second.id, 1)
            .await
            .unwrap()
            .unwrap();

        let rolled = AgentRepository::rollback(&store, agent.id, first.id, 1)
            .await
            .unwrap()
            .unwrap();
        let current = store.find_current_version(agent.id).await.unwrap().unwrap();
        assert_eq!(rolled.current_version_id, Some(current.id));
        assert_eq!(current.version_no, 3);
        assert_ne!(current.id, first.id, "回滚必须生成新版本");
        assert_eq!(current.prompt_version_id, first.prompt_version_id);
        assert_eq!(current.status, AgentVersionStatus::Published);
        assert!(
            AgentRepository::find_version(&store, first.id)
                .await
                .unwrap()
                .is_some(),
            "旧版本保持不可变且可查"
        );

        cleanup(&pool, agent.id).await;
    }
}
