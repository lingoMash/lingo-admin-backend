use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, types::Json};

use crate::domain::{
    NewPromptEvalReport, Prompt, PromptAction, PromptDraft, PromptEvalReport, PromptQuery,
    PromptRepository, PromptSnapshot, PromptVersion, ToolMode,
};

use super::PgStore;

#[derive(Debug, FromRow)]
struct PromptRow {
    id: i64,
    code: String,
    name: String,
    description: Option<String>,
    system_content: String,
    user_content: String,
    custom_variables: Json<BTreeMap<String, String>>,
    post_id: Option<i64>,
    tool_whitelist: Option<Json<Vec<String>>>,
    output_schema: Option<Json<serde_json::Value>>,
    tool_mode: String,
    release_version_no: Option<i32>,
    release_baseline_version_no: Option<i32>,
    release_percent: i16,
    status: i16,
    is_default: bool,
    version_no: i32,
    created_by: Option<i64>,
    updated_by: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<PromptRow> for Prompt {
    fn from(row: PromptRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            description: row.description,
            system_content: row.system_content,
            user_content: row.user_content,
            custom_variables: row.custom_variables.0,
            post_id: row.post_id,
            tool_whitelist: row.tool_whitelist.map(|value| value.0),
            output_schema: row.output_schema.map(|value| value.0),
            // 历史脏数据或未知取值按 auto 处理，不阻断读取
            tool_mode: ToolMode::parse(&row.tool_mode).unwrap_or_default(),
            release_version_no: row.release_version_no,
            release_baseline_version_no: row.release_baseline_version_no,
            release_percent: row.release_percent,
            status: row.status,
            is_default: row.is_default,
            version_no: row.version_no,
            created_by: row.created_by,
            updated_by: row.updated_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct VersionRow {
    id: i64,
    prompt_id: i64,
    version_no: i32,
    action: String,
    snapshot: Json<PromptSnapshot>,
    operator_user_id: Option<i64>,
    remark: Option<String>,
    created_at: DateTime<Utc>,
}

impl From<VersionRow> for PromptVersion {
    fn from(row: VersionRow) -> Self {
        Self {
            id: row.id,
            prompt_id: row.prompt_id,
            version_no: row.version_no,
            action: PromptAction::parse(&row.action),
            snapshot: row.snapshot.0,
            operator_user_id: row.operator_user_id,
            remark: row.remark,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct EvalRow {
    id: i64,
    prompt_id: i64,
    prompt_version_id: i64,
    version_no: i32,
    status: String,
    total: i32,
    passed: i32,
    pass_rate: f32,
    baseline_pass_rate: Option<f32>,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
    provider: Option<String>,
    model: Option<String>,
    report: Json<serde_json::Value>,
    created_by: Option<i64>,
    created_at: DateTime<Utc>,
}

impl From<EvalRow> for PromptEvalReport {
    fn from(row: EvalRow) -> Self {
        Self {
            id: row.id,
            prompt_id: row.prompt_id,
            prompt_version_id: row.prompt_version_id,
            version_no: row.version_no,
            status: row.status,
            total: row.total,
            passed: row.passed,
            pass_rate: f64::from(row.pass_rate),
            baseline_pass_rate: row.baseline_pass_rate.map(f64::from),
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
            provider: row.provider,
            model: row.model,
            report: row.report.0,
            created_by: row.created_by,
            created_at: row.created_at,
        }
    }
}

macro_rules! prompt_columns {
    () => {
        "id, code, name, description, system_content, user_content, custom_variables, post_id,
         tool_whitelist, output_schema, tool_mode, release_version_no,
         release_baseline_version_no, release_percent, status, is_default, version_no, created_by,
         updated_by, created_at, updated_at"
    };
}

macro_rules! eval_columns {
    () => {
        "id, prompt_id, prompt_version_id, version_no, status, total, passed, pass_rate,
         baseline_pass_rate, input_tokens, output_tokens, cost_micros, provider, model,
         report, created_by, created_at"
    };
}

/// 写入一条版本快照：主表写与历史写必须处于同一事务。
// 版本快照字段与表列一一对应，拆结构体只会增加一次无意义搬运。
#[allow(clippy::too_many_arguments)]
async fn insert_version(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: i64,
    prompt_id: i64,
    version_no: i32,
    action: PromptAction,
    snapshot: &PromptSnapshot,
    operator: Option<i64>,
    remark: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO sys_prompt_history
            (id, prompt_id, version_no, action, snapshot, operator_user_id, remark)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(prompt_id)
    .bind(version_no)
    .bind(action.as_str())
    .bind(Json(snapshot))
    .bind(operator)
    .bind(remark)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[async_trait]
impl PromptRepository for PgStore {
    async fn list(&self, query: &PromptQuery) -> anyhow::Result<Vec<Prompt>> {
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let rows = sqlx::query_as::<_, PromptRow>(concat!(
            "SELECT ",
            prompt_columns!(),
            " FROM sys_prompt
             WHERE ($1::text IS NULL
                    OR code ILIKE '%' || $1 || '%'
                    OR name ILIKE '%' || $1 || '%'
                    OR description ILIKE '%' || $1 || '%')
               AND ($2::smallint IS NULL OR status = $2)
             ORDER BY updated_at DESC, id DESC"
        ))
        .bind(keyword)
        .bind(query.status)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find(&self, id: i64) -> anyhow::Result<Option<Prompt>> {
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "SELECT ",
            prompt_columns!(),
            " FROM sys_prompt WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_by_code(&self, code: &str) -> anyhow::Result<Option<Prompt>> {
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "SELECT ",
            prompt_columns!(),
            " FROM sys_prompt WHERE code = $1"
        ))
        .bind(code)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_default(&self) -> anyhow::Result<Option<Prompt>> {
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "SELECT ",
            prompt_columns!(),
            " FROM sys_prompt
             WHERE is_default AND status = 1 AND post_id IS NULL
             ORDER BY updated_at DESC LIMIT 1"
        ))
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_for_post(&self, post_id: i64) -> anyhow::Result<Option<Prompt>> {
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "SELECT ",
            prompt_columns!(),
            " FROM sys_prompt
             WHERE post_id = $1 AND status = 1
             ORDER BY updated_at DESC LIMIT 1"
        ))
        .bind(post_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn create(&self, draft: &PromptDraft, operator: Option<i64>) -> anyhow::Result<Prompt> {
        let mut tx = self.pool.begin().await?;
        let id = self.ids.next_id()?;
        let code = draft
            .code
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("新增提示词缺少编码"))?;
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "INSERT INTO sys_prompt
                (id, code, name, description, system_content, user_content, custom_variables,
                 post_id, tool_whitelist, output_schema, tool_mode, status, is_default, version_no,
                 created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, false, 1, $13, $13)
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(code)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(&draft.system_content)
        .bind(&draft.user_content)
        .bind(Json(&draft.custom_variables))
        .bind(draft.post_id)
        .bind(draft.tool_whitelist.as_ref().map(Json))
        .bind(draft.output_schema.as_ref().map(Json))
        .bind(draft.tool_mode.as_str())
        .bind(draft.status)
        .bind(operator)
        .fetch_one(&mut *tx)
        .await?;
        let prompt: Prompt = row.into();
        insert_version(
            &mut tx,
            self.ids.next_id()?,
            prompt.id,
            prompt.version_no,
            PromptAction::Create,
            &PromptSnapshot::from_prompt(&prompt),
            operator,
            None,
        )
        .await?;
        tx.commit().await?;
        Ok(prompt)
    }

    async fn update(
        &self,
        id: i64,
        draft: &PromptDraft,
        expected_version: i32,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>> {
        let mut tx = self.pool.begin().await?;
        // 版本号在一条 UPDATE 内原子递增；compare 失败即乐观锁冲突
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "UPDATE sys_prompt SET
                name = $2, description = $3, system_content = $4, user_content = $5,
                custom_variables = $6, post_id = $7, tool_whitelist = $8, status = $9,
                output_schema = $10, tool_mode = $11,
                is_default = CASE WHEN $9 = 1 AND $7 IS NULL THEN is_default ELSE false END,
                release_version_no = CASE WHEN $9 = 1 AND status = 1
                    THEN release_version_no ELSE NULL END,
                release_baseline_version_no = CASE WHEN $9 = 1 AND status = 1
                    THEN release_baseline_version_no ELSE NULL END,
                release_percent = CASE WHEN $9 = 1 AND status = 1
                    THEN release_percent ELSE 0 END,
                version_no = version_no + 1, updated_by = $12, updated_at = now()
             WHERE id = $1 AND version_no = $13
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(&draft.system_content)
        .bind(&draft.user_content)
        .bind(Json(&draft.custom_variables))
        .bind(draft.post_id)
        .bind(draft.tool_whitelist.as_ref().map(Json))
        .bind(draft.status)
        .bind(draft.output_schema.as_ref().map(Json))
        .bind(draft.tool_mode.as_str())
        .bind(operator)
        .bind(expected_version)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(None);
        };
        let prompt: Prompt = row.into();
        insert_version(
            &mut tx,
            self.ids.next_id()?,
            prompt.id,
            prompt.version_no,
            PromptAction::Update,
            &PromptSnapshot::from_prompt(&prompt),
            operator,
            None,
        )
        .await?;
        tx.commit().await?;
        Ok(Some(prompt))
    }

    async fn delete(&self, id: i64, operator: Option<i64>) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "SELECT ",
            prompt_columns!(),
            " FROM sys_prompt WHERE id = $1 FOR UPDATE"
        ))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(false);
        };
        let prompt: Prompt = row.into();
        sqlx::query("DELETE FROM sys_prompt WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // 删除也占用一个新版本号，避免与既有版本冲突；历史永不删除
        let mut snapshot = PromptSnapshot::from_prompt(&prompt);
        snapshot.version_no = prompt.version_no.saturating_add(1);
        insert_version(
            &mut tx,
            self.ids.next_id()?,
            prompt.id,
            snapshot.version_no,
            PromptAction::Delete,
            &snapshot,
            operator,
            Some("删除提示词"),
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn set_default(&self, id: i64, operator: Option<i64>) -> anyhow::Result<Option<Prompt>> {
        let mut tx = self.pool.begin().await?;
        // 先清空其它默认再置位：唯一部分索引在语句末校验，同事务内安全
        sqlx::query("UPDATE sys_prompt SET is_default = false, updated_at = now() WHERE is_default AND id <> $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "UPDATE sys_prompt SET is_default = true, updated_by = $2, updated_at = now()
             WHERE id = $1 AND status = 1 AND post_id IS NULL
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(operator)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(None);
        };
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn set_status(
        &self,
        id: i64,
        status: i16,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>> {
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "UPDATE sys_prompt SET
                status = $2,
                is_default = CASE WHEN $2 = 1 AND post_id IS NULL THEN is_default ELSE false END,
                release_version_no = CASE WHEN $2 = 1 THEN release_version_no ELSE NULL END,
                release_baseline_version_no = CASE WHEN $2 = 1
                    THEN release_baseline_version_no ELSE NULL END,
                release_percent = CASE WHEN $2 = 1 THEN release_percent ELSE 0 END,
                updated_by = $3, updated_at = now()
             WHERE id = $1
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(status)
        .bind(operator)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn set_release(
        &self,
        id: i64,
        target_version_no: i32,
        baseline_version_no: i32,
        percent: i16,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>> {
        // 灰度只改控制面状态：不递增版本号、不写历史
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "UPDATE sys_prompt SET
                release_version_no = $2,
                release_baseline_version_no = $3,
                release_percent = $4,
                updated_by = $5, updated_at = now()
             WHERE id = $1 AND status = 1
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(target_version_no)
        .bind(baseline_version_no)
        .bind(percent)
        .bind(operator)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn clear_release(
        &self,
        id: i64,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>> {
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "UPDATE sys_prompt SET
                release_version_no = NULL,
                release_baseline_version_no = NULL,
                release_percent = 0,
                updated_by = $2, updated_at = now()
             WHERE id = $1
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(operator)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn versions(&self, prompt_id: i64) -> anyhow::Result<Vec<PromptVersion>> {
        let rows = sqlx::query_as::<_, VersionRow>(
            "SELECT id, prompt_id, version_no, action, snapshot, operator_user_id, remark, created_at
             FROM sys_prompt_history
             WHERE prompt_id = $1
             ORDER BY version_no DESC, id DESC",
        )
        .bind(prompt_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_version(&self, version_id: i64) -> anyhow::Result<Option<PromptVersion>> {
        let row = sqlx::query_as::<_, VersionRow>(
            "SELECT id, prompt_id, version_no, action, snapshot, operator_user_id, remark, created_at
             FROM sys_prompt_history WHERE id = $1",
        )
        .bind(version_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn rollback(
        &self,
        id: i64,
        target_version_no: i32,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<Prompt>> {
        let mut tx = self.pool.begin().await?;
        let target = sqlx::query_as::<_, VersionRow>(
            "SELECT id, prompt_id, version_no, action, snapshot, operator_user_id, remark, created_at
             FROM sys_prompt_history WHERE prompt_id = $1 AND version_no = $2",
        )
        .bind(id)
        .bind(target_version_no)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(target) = target else {
            tx.rollback().await?;
            return Ok(None);
        };
        // 回滚到删除快照没有意义：主表已不存在
        let snapshot = target.snapshot.0;
        let row = sqlx::query_as::<_, PromptRow>(concat!(
            "UPDATE sys_prompt SET
                name = $2, description = $3, system_content = $4, user_content = $5,
                custom_variables = $6, post_id = $7, tool_whitelist = $8, status = $9,
                output_schema = $10, tool_mode = $11,
                is_default = CASE WHEN $9 = 1 AND $7 IS NULL THEN is_default ELSE false END,
                release_version_no = NULL, release_baseline_version_no = NULL,
                release_percent = 0,
                version_no = version_no + 1, updated_by = $12, updated_at = now()
             WHERE id = $1
             RETURNING ",
            prompt_columns!()
        ))
        .bind(id)
        .bind(&snapshot.name)
        .bind(&snapshot.description)
        .bind(&snapshot.system_content)
        .bind(&snapshot.user_content)
        .bind(Json(&snapshot.custom_variables))
        .bind(snapshot.post_id)
        .bind(snapshot.tool_whitelist.as_ref().map(Json))
        .bind(snapshot.status)
        .bind(snapshot.output_schema.as_ref().map(Json))
        .bind(snapshot.tool_mode.as_str())
        .bind(operator)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(None);
        };
        let prompt: Prompt = row.into();
        insert_version(
            &mut tx,
            self.ids.next_id()?,
            prompt.id,
            prompt.version_no,
            PromptAction::Rollback,
            &PromptSnapshot::from_prompt(&prompt),
            operator,
            Some(&format!("回滚至 v{target_version_no}")),
        )
        .await?;
        tx.commit().await?;
        Ok(Some(prompt))
    }

    async fn insert_eval(&self, report: &NewPromptEvalReport) -> anyhow::Result<PromptEvalReport> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, EvalRow>(concat!(
            "INSERT INTO sys_prompt_eval
                (id, prompt_id, prompt_version_id, version_no, status, total, passed, pass_rate,
                 baseline_pass_rate, input_tokens, output_tokens, cost_micros, provider, model,
                 report, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
             RETURNING ",
            eval_columns!()
        ))
        .bind(id)
        .bind(report.prompt_id)
        .bind(report.prompt_version_id)
        .bind(report.version_no)
        .bind(&report.status)
        .bind(report.total)
        .bind(report.passed)
        .bind(report.pass_rate as f32)
        .bind(report.baseline_pass_rate.map(|value| value as f32))
        .bind(report.input_tokens)
        .bind(report.output_tokens)
        .bind(report.cost_micros)
        .bind(&report.provider)
        .bind(&report.model)
        .bind(Json(&report.report))
        .bind(report.created_by)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn latest_eval(&self, prompt_id: i64) -> anyhow::Result<Option<PromptEvalReport>> {
        let row = sqlx::query_as::<_, EvalRow>(concat!(
            "SELECT ",
            eval_columns!(),
            " FROM sys_prompt_eval WHERE prompt_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1"
        ))
        .bind(prompt_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn latest_eval_for_version(
        &self,
        prompt_id: i64,
        version_no: i32,
    ) -> anyhow::Result<Option<PromptEvalReport>> {
        let row = sqlx::query_as::<_, EvalRow>(concat!(
            "SELECT ",
            eval_columns!(),
            " FROM sys_prompt_eval
             WHERE prompt_id = $1 AND version_no = $2
             ORDER BY created_at DESC, id DESC LIMIT 1"
        ))
        .bind(prompt_id)
        .bind(version_no)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn eval_history(&self, prompt_id: i64) -> anyhow::Result<Vec<PromptEvalReport>> {
        let rows = sqlx::query_as::<_, EvalRow>(concat!(
            "SELECT ",
            eval_columns!(),
            " FROM sys_prompt_eval WHERE prompt_id = $1 ORDER BY created_at DESC, id DESC LIMIT 50"
        ))
        .bind(prompt_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    fn draft(code: &str) -> PromptDraft {
        PromptDraft {
            code: Some(code.to_string()),
            name: "集成测试提示词".to_string(),
            description: Some("测试".to_string()),
            system_content: "你是 {{user_name}}".to_string(),
            user_content: "{{custom.product_name}}".to_string(),
            custom_variables: BTreeMap::from([(
                "product_name".to_string(),
                "LingoMesh".to_string(),
            )]),
            post_id: None,
            tool_whitelist: None,
            output_schema: None,
            tool_mode: ToolMode::Auto,
            status: 1,
        }
    }

    #[tokio::test]
    async fn release_state_survives_update_and_ends_on_rollback_or_disable() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let code = format!("pg_release_{}", ids.next_id().unwrap());

        let created = store.create(&draft(&code), Some(1)).await.unwrap();
        let mut changed = draft(&code);
        changed.system_content = "你是 v2 助手".to_string();
        let updated = store
            .update(created.id, &changed, 1, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(updated.active_release().is_none());

        let releasing = store
            .set_release(created.id, 2, 1, 30, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(releasing.active_release(), Some((2, 1, 30)));
        assert_eq!(releasing.version_no, 2, "灰度不改变内容版本号");

        // 灰度期间的正常编辑保留实验配置
        let mut edited = draft(&code);
        edited.system_content = "你是 v3 助手".to_string();
        let edited = store
            .update(created.id, &edited, 2, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(edited.version_no, 3);
        assert_eq!(edited.active_release(), Some((2, 1, 30)));

        // 回滚会写入新版本并结束灰度
        let rolled = store
            .rollback(created.id, 1, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rolled.version_no, 4);
        assert!(rolled.active_release().is_none(), "回滚后灰度必须结束");

        // 重新开启后可显式停止
        let releasing = store
            .set_release(created.id, 3, 1, 10, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(releasing.active_release(), Some((3, 1, 10)));
        let cleared = store
            .clear_release(created.id, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(cleared.active_release().is_none());

        // 停用同样清空灰度，避免重新启用时恢复旧实验
        store
            .set_release(created.id, 3, 1, 10, Some(1))
            .await
            .unwrap();
        let disabled = store
            .set_status(created.id, 0, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(disabled.active_release().is_none());
        assert_eq!(disabled.release_percent, 0);

        // 通过编辑表单停用（status=0）必须与启停接口一致，同步结束灰度
        let enabled = store
            .set_status(created.id, 1, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(enabled.active_release().is_none(), "重新启用不得恢复旧灰度");
        store
            .set_release(created.id, 2, 1, 20, Some(1))
            .await
            .unwrap()
            .unwrap();
        let mut disabled_edit = draft(&code);
        disabled_edit.status = 0;
        let disabled_edit = store
            .update(created.id, &disabled_edit, 4, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(disabled_edit.status, 0);
        assert!(
            disabled_edit.active_release().is_none(),
            "编辑停用后灰度必须结束"
        );
        assert_eq!(disabled_edit.release_percent, 0);
        let reenabled = store
            .set_status(created.id, 1, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(
            reenabled.active_release().is_none(),
            "重新启用不得恢复已结束的灰度"
        );

        store.delete(created.id, Some(1)).await.unwrap();
    }

    #[tokio::test]
    async fn create_update_rollback_and_delete_keep_history() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let code = format!("pg_prompt_{}", ids.next_id().unwrap());

        let created = store.create(&draft(&code), Some(1)).await.unwrap();
        assert_eq!(created.version_no, 1);
        let versions = store.versions(created.id).await.unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].action, PromptAction::Create);

        let mut changed = draft(&code);
        changed.system_content = "你是 {{user_name}}，请简洁回答".to_string();
        changed.output_schema = Some(serde_json::json!({
            "type": "object",
            "required": ["answer"]
        }));
        changed.tool_mode = ToolMode::None;
        let updated = store
            .update(created.id, &changed, 1, Some(1))
            .await
            .unwrap()
            .expect("版本匹配应更新成功");
        assert_eq!(updated.version_no, 2);
        assert_eq!(updated.tool_mode, ToolMode::None);
        assert_eq!(updated.output_schema.as_ref().unwrap()["type"], "object");
        let latest = store.versions(created.id).await.unwrap().remove(0);
        assert_eq!(
            latest.snapshot.tool_mode,
            ToolMode::None,
            "版本快照需保留输出契约"
        );

        // 旧版本号提交冲突
        assert!(
            store
                .update(created.id, &changed, 1, Some(1))
                .await
                .unwrap()
                .is_none()
        );

        let rolled = store
            .rollback(created.id, 1, Some(1))
            .await
            .unwrap()
            .expect("回滚目标存在");
        assert_eq!(rolled.version_no, 3);
        assert_eq!(rolled.system_content, "你是 {{user_name}}");
        let versions = store.versions(created.id).await.unwrap();
        assert_eq!(versions[0].action, PromptAction::Rollback);
        assert_eq!(versions[0].remark.as_deref(), Some("回滚至 v1"));

        assert!(store.delete(created.id, Some(1)).await.unwrap());
        assert!(store.find(created.id).await.unwrap().is_none());
        let versions = store.versions(created.id).await.unwrap();
        assert_eq!(versions[0].action, PromptAction::Delete);
        assert_eq!(versions[0].version_no, 4);
        assert!(
            store.find_version(versions[0].id).await.unwrap().is_some(),
            "删除后历史与版本锚点仍可解析"
        );
    }

    #[tokio::test]
    async fn default_switch_clears_others_and_disable_cancels_default() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let _guard = test_db::DEFAULT_PROMPT_LOCK.lock().await;

        // 清理可能存在的默认项，避免部分唯一索引冲突
        sqlx::query("UPDATE sys_prompt SET is_default = false")
            .execute(&pool)
            .await
            .unwrap();

        let first = store
            .create(&draft(&format!("pg_a_{}", ids.next_id().unwrap())), Some(1))
            .await
            .unwrap();
        let second = store
            .create(&draft(&format!("pg_b_{}", ids.next_id().unwrap())), Some(1))
            .await
            .unwrap();

        let default = store.set_default(first.id, Some(1)).await.unwrap().unwrap();
        assert!(default.is_default);
        let default = store
            .set_default(second.id, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(default.is_default);
        assert!(
            !store.find(first.id).await.unwrap().unwrap().is_default,
            "设新默认时旧默认应清空"
        );

        let disabled = store
            .set_status(second.id, 0, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(disabled.status, 0);
        assert!(!disabled.is_default, "停用默认项应同步取消默认");
        assert!(store.find_default().await.unwrap().is_none());

        store.delete(first.id, Some(1)).await.unwrap();
        store.delete(second.id, Some(1)).await.unwrap();
    }

    #[tokio::test]
    async fn post_bound_prompt_is_unique_and_resolves() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let post_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, 0, 1)",
        )
        .bind(post_id)
        .bind(format!("集成测试岗位{post_id}"))
        .bind("负责账号、角色与日志管理")
        .execute(&pool)
        .await
        .unwrap();

        let mut first = draft(&format!("pg_post_a_{post_id}"));
        first.post_id = Some(post_id);
        first.status = 1;
        first.tool_whitelist = Some(vec!["user.*".to_string()]);
        let created = store.create(&first, Some(1)).await.unwrap();
        assert_eq!(created.post_id, Some(post_id));
        assert_eq!(created.tool_whitelist, Some(vec!["user.*".to_string()]));

        let found = store.find_for_post(post_id).await.unwrap().unwrap();
        assert_eq!(found.id, created.id);
        let version = store.versions(created.id).await.unwrap().remove(0);
        assert_eq!(version.snapshot.post_id, Some(post_id));
        assert_eq!(
            version.snapshot.tool_whitelist,
            Some(vec!["user.*".to_string()])
        );

        // 同一岗位第二条启用项由唯一部分索引拒绝
        let mut second = draft(&format!("pg_post_b_{post_id}"));
        second.post_id = Some(post_id);
        second.status = 1;
        assert!(store.create(&second, Some(1)).await.is_err());

        store.delete(created.id, Some(1)).await.unwrap();
        sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(post_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn binding_post_clears_default_and_status_cannot_restore_it() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let _guard = test_db::DEFAULT_PROMPT_LOCK.lock().await;
        sqlx::query("UPDATE sys_prompt SET is_default = false")
            .execute(&pool)
            .await
            .unwrap();

        let post_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_post (id, name, description, sort, status)
             VALUES ($1, $2, $3, 0, 1)",
        )
        .bind(post_id)
        .bind(format!("默认清理岗位{post_id}"))
        .bind("测试岗位说明")
        .execute(&pool)
        .await
        .unwrap();

        let code = format!("pg_default_clear_{post_id}");
        let created = store.create(&draft(&code), Some(1)).await.unwrap();
        let default = store
            .set_default(created.id, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(default.is_default);

        // 仓储层防御：直接更新为岗位绑定时必须清空默认
        let mut bound = draft(&code);
        bound.post_id = Some(post_id);
        bound.status = 1;
        let updated = store
            .update(created.id, &bound, default.version_no, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.post_id, Some(post_id));
        assert!(!updated.is_default, "岗位绑定后必须清空默认");

        // 模拟历史脏数据：岗位提示词被错误标成默认，启用时也必须清空
        sqlx::query("UPDATE sys_prompt SET is_default = true WHERE id = $1")
            .bind(created.id)
            .execute(&pool)
            .await
            .unwrap();
        let enabled = store
            .set_status(created.id, 1, Some(1))
            .await
            .unwrap()
            .unwrap();
        assert!(!enabled.is_default, "岗位提示词启用时不得保留默认标记");

        store.delete(created.id, Some(1)).await.unwrap();
        sqlx::query("DELETE FROM sys_post WHERE id = $1")
            .bind(post_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn eval_report_roundtrip() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let prompt = store
            .create(
                &draft(&format!("pg_eval_{}", ids.next_id().unwrap())),
                Some(1),
            )
            .await
            .unwrap();
        let version = store.versions(prompt.id).await.unwrap().remove(0);

        let report = store
            .insert_eval(&NewPromptEvalReport {
                prompt_id: prompt.id,
                prompt_version_id: version.id,
                version_no: version.version_no,
                status: "passed".to_string(),
                total: 14,
                passed: 13,
                pass_rate: 13.0 / 14.0,
                baseline_pass_rate: Some(0.9),
                input_tokens: 100,
                output_tokens: 20,
                cost_micros: 30,
                provider: Some("openai".to_string()),
                model: Some("test".to_string()),
                report: serde_json::json!({"tasks": []}),
                created_by: Some(1),
            })
            .await
            .unwrap();
        assert_eq!(report.total, 14);

        let latest = store.latest_eval(prompt.id).await.unwrap().unwrap();
        assert_eq!(latest.id, report.id);
        assert!((latest.pass_rate - 13.0 / 14.0).abs() < 1e-5);
        let by_version = store
            .latest_eval_for_version(prompt.id, version.version_no)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(by_version.id, report.id);

        store.delete(prompt.id, Some(1)).await.unwrap();
    }
}
