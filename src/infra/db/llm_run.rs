use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::FromRow;

use crate::domain::llm::{
    NewRun, RunCounters, RunRecord, RunRepository, RunStatus, StepInput, StepKind, StopReason,
    StoredStep,
};

use super::PgStore;

/// 运行行的读取投影：所有查询共用同一组列，避免遗漏字段。
const RUN_COLUMNS: &str = "id, conversation_id, user_id, status, step_count, tool_call_count, \
     input_tokens, output_tokens, max_steps, max_tool_calls, deadline_at, cancel_requested, \
     attempt";

#[derive(Debug, FromRow)]
struct RunRow {
    id: i64,
    conversation_id: i64,
    user_id: i64,
    status: String,
    step_count: i32,
    tool_call_count: i32,
    input_tokens: i64,
    output_tokens: i64,
    max_steps: i32,
    max_tool_calls: i32,
    deadline_at: Option<DateTime<Utc>>,
    cancel_requested: bool,
    attempt: i32,
}

impl TryFrom<RunRow> for RunRecord {
    type Error = anyhow::Error;

    fn try_from(row: RunRow) -> Result<Self, Self::Error> {
        let status = RunStatus::from_db(&row.status)
            .ok_or_else(|| anyhow::anyhow!("未知运行状态：{}", row.status))?;
        Ok(Self {
            id: row.id,
            conversation_id: row.conversation_id,
            user_id: row.user_id,
            status,
            step_count: u32::try_from(row.step_count).unwrap_or(0),
            tool_call_count: u32::try_from(row.tool_call_count).unwrap_or(0),
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            max_steps: u32::try_from(row.max_steps).unwrap_or(0),
            max_tool_calls: u32::try_from(row.max_tool_calls).unwrap_or(0),
            deadline_at: row.deadline_at,
            cancel_requested: row.cancel_requested,
            attempt: u32::try_from(row.attempt).unwrap_or(0),
        })
    }
}

#[derive(Debug, FromRow)]
struct CounterRow {
    step_count: i32,
    tool_call_count: i32,
    input_tokens: i64,
    output_tokens: i64,
}

impl From<CounterRow> for RunCounters {
    fn from(row: CounterRow) -> Self {
        Self {
            step_count: u32::try_from(row.step_count).unwrap_or(0),
            tool_call_count: u32::try_from(row.tool_call_count).unwrap_or(0),
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
        }
    }
}

#[derive(Debug, FromRow)]
struct StepRow {
    seq: i32,
    kind: String,
    response: Option<Value>,
    error: Option<String>,
}

impl TryFrom<StepRow> for StoredStep {
    type Error = anyhow::Error;

    fn try_from(row: StepRow) -> Result<Self, Self::Error> {
        let kind = StepKind::from_db(&row.kind)
            .ok_or_else(|| anyhow::anyhow!("未知步骤类别：{}", row.kind))?;
        Ok(Self {
            seq: u32::try_from(row.seq).unwrap_or(0),
            kind,
            response: row.response,
            error: row.error,
        })
    }
}

#[async_trait]
impl RunRepository for PgStore {
    async fn create(&self, input: NewRun) -> anyhow::Result<RunRecord> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, RunRow>(&format!(
            "INSERT INTO llm_run (id, conversation_id, user_id, max_steps, max_tool_calls, deadline_at)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING {RUN_COLUMNS}"
        ))
        .bind(id)
        .bind(input.conversation_id)
        .bind(input.user_id)
        .bind(i32::try_from(input.max_steps).unwrap_or(i32::MAX))
        .bind(i32::try_from(input.max_tool_calls).unwrap_or(i32::MAX))
        .bind(input.deadline_at)
        .fetch_one(&self.pool)
        .await?;
        row.try_into()
    }

    async fn load(&self, run_id: i64) -> anyhow::Result<Option<RunRecord>> {
        let row = sqlx::query_as::<_, RunRow>(&format!(
            "SELECT {RUN_COLUMNS} FROM llm_run WHERE id = $1"
        ))
        .bind(run_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(TryInto::try_into).transpose()
    }

    async fn claim(
        &self,
        owner: &str,
        limit: i64,
        lease_seconds: i64,
    ) -> anyhow::Result<Vec<RunRecord>> {
        // 排队中或租约已过期（进程被强杀后由新实例接管）
        let rows = sqlx::query_as::<_, RunRow>(&format!(
            "WITH claimed AS (
                 SELECT id FROM llm_run
                 WHERE (status = 'queued' AND run_after <= now())
                    OR (status = 'running' AND lease_until IS NOT NULL AND lease_until < now())
                 ORDER BY run_after, id
                 FOR UPDATE SKIP LOCKED
                 LIMIT $2
             )
             UPDATE llm_run r
             SET status = 'running',
                 lease_owner = $1,
                 lease_until = now() + ($3::bigint * interval '1 second'),
                 attempt = attempt + 1,
                 version = version + 1,
                 updated_at = now()
             FROM claimed c
             WHERE r.id = c.id
             RETURNING {}",
            RUN_COLUMNS
                .split(", ")
                .map(|column| format!("r.{column}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .bind(owner)
        .bind(limit.max(1))
        .bind(lease_seconds)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn start(
        &self,
        run_id: i64,
        owner: &str,
        lease_seconds: i64,
    ) -> anyhow::Result<Option<RunRecord>> {
        // 同一持有者接管已领取的运行不再重复计次
        let row = sqlx::query_as::<_, RunRow>(&format!(
            "UPDATE llm_run
             SET status = 'running',
                 lease_owner = $2,
                 lease_until = now() + ($3::bigint * interval '1 second'),
                 attempt = attempt + CASE WHEN status = 'queued' THEN 1 ELSE 0 END,
                 version = version + 1,
                 updated_at = now()
             WHERE id = $1 AND (status = 'queued' OR (status = 'running' AND lease_owner = $2))
             RETURNING {RUN_COLUMNS}"
        ))
        .bind(run_id)
        .bind(owner)
        .bind(lease_seconds)
        .fetch_optional(&self.pool)
        .await?;
        row.map(TryInto::try_into).transpose()
    }

    async fn renew_lease(
        &self,
        run_id: i64,
        owner: &str,
        lease_seconds: i64,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE llm_run
             SET lease_until = now() + ($3::bigint * interval '1 second'),
                 version = version + 1,
                 updated_at = now()
             WHERE id = $1 AND lease_owner = $2 AND status = 'running'",
        )
        .bind(run_id)
        .bind(owner)
        .bind(lease_seconds)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn request_cancel(&self, run_id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE llm_run
             SET cancel_requested = TRUE, version = version + 1, updated_at = now()
             WHERE id = $1 AND status IN ('queued', 'running')",
        )
        .bind(run_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn finish(&self, run_id: i64, stop: StopReason) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE llm_run
             SET status = $2,
                 stop_reason = $3,
                 lease_owner = NULL,
                 lease_until = NULL,
                 version = version + 1,
                 updated_at = now()
             WHERE id = $1 AND status IN ('queued', 'running')",
        )
        .bind(run_id)
        .bind(stop.status().as_str())
        .bind(stop.as_str())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn fail(&self, run_id: i64, message: &str) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE llm_run
             SET status = 'failed',
                 last_error = $2,
                 lease_owner = NULL,
                 lease_until = NULL,
                 version = version + 1,
                 updated_at = now()
             WHERE id = $1 AND status IN ('queued', 'running')",
        )
        .bind(run_id)
        .bind(message)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn append_step(&self, run_id: i64, step: &StepInput) -> anyhow::Result<RunCounters> {
        let id = self.ids.next_id()?;
        let tool_increment = i32::from(step.kind == StepKind::ToolExecute);
        let mut tx = self.pool.begin().await?;
        // 计数与步骤同事务：重启后 run 行计数即最后完成 step 的累计值
        let counters = sqlx::query_as::<_, CounterRow>(
            "UPDATE llm_run
             SET step_count = step_count + 1,
                 tool_call_count = tool_call_count + $2,
                 input_tokens = input_tokens + $3,
                 output_tokens = output_tokens + $4,
                 version = version + 1,
                 updated_at = now()
             WHERE id = $1 AND status = 'running'
             RETURNING step_count, tool_call_count, input_tokens, output_tokens",
        )
        .bind(run_id)
        .bind(tool_increment)
        .bind(step.input_tokens)
        .bind(step.output_tokens)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("运行不在执行状态：{run_id}"))?;

        sqlx::query(
            "INSERT INTO llm_run_step
                 (id, run_id, seq, kind, status, request, response, error, model,
                  input_tokens, output_tokens, latency_ms)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id)
        .bind(run_id)
        .bind(counters.step_count)
        .bind(step.kind.as_str())
        .bind(if step.error.is_some() {
            "failed"
        } else {
            "succeeded"
        })
        .bind(step.request.as_ref())
        .bind(step.response.as_ref())
        .bind(step.error.as_deref())
        .bind(step.model.as_deref())
        .bind(step.input_tokens)
        .bind(step.output_tokens)
        .bind(
            step.latency_ms
                .map(|ms| i32::try_from(ms).unwrap_or(i32::MAX)),
        )
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(counters.into())
    }

    async fn steps(&self, run_id: i64) -> anyhow::Result<Vec<StoredStep>> {
        let rows = sqlx::query_as::<_, StepRow>(
            "SELECT seq, kind, response, error
             FROM llm_run_step
             WHERE run_id = $1
             ORDER BY seq",
        )
        .bind(run_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }
}

#[cfg(test)]
mod pg_tests {
    use serde_json::json;

    use super::*;
    use crate::domain::llm::{
        Completion, DEFAULT_CONVERSATION_TITLE, StopReason, TokenUsage, ToolCall, ToolResult,
        rebuild_from_steps,
    };
    use crate::infra::db::test_db;

    /// claim 是全局扫描，同库并行测试会互相抢跑；用互斥把领取类用例串行化。
    static CLAIM_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    async fn seed_run(store: &PgStore, ids: &std::sync::Arc<crate::utils::id::Snowflake>) -> i64 {
        let user = ids.next_id().unwrap();
        let conversation = crate::domain::llm::ConversationRepository::create(
            store,
            user,
            DEFAULT_CONVERSATION_TITLE,
        )
        .await
        .unwrap();
        store
            .create(NewRun {
                conversation_id: conversation.id,
                user_id: user,
                max_steps: 24,
                max_tool_calls: 48,
                deadline_at: None,
            })
            .await
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn run_lifecycle_records_steps_and_finishes() {
        let _guard = CLAIM_LOCK.lock().await;
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let run_id = seed_run(&store, &ids).await;

        let created = store.load(run_id).await.unwrap().unwrap();
        assert_eq!(created.status, RunStatus::Queued);
        assert_eq!(created.step_count, 0);

        // 领取后由同一持有者起跑不应重复计次
        let owner = format!("owner-{run_id}");
        let claimed = store.claim(&owner, 10_000, 60).await.unwrap();
        assert!(claimed.iter().any(|record| record.id == run_id));
        let started = store.start(run_id, &owner, 60).await.unwrap().unwrap();
        assert_eq!(started.status, RunStatus::Running);
        assert_eq!(started.attempt, 1);

        let completion = Completion {
            content: "先查用户".to_string(),
            tool_calls: vec![ToolCall {
                id: "call-1".to_string(),
                name: "user.list".to_string(),
                arguments: json!({ "page": 1 }),
            }],
            usage: TokenUsage {
                input: 11,
                output: 7,
                total: 18,
            },
            finish_reason: Some("tool_calls".to_string()),
            ..Completion::default()
        };
        let counters = store
            .append_step(run_id, &StepInput::model_call(&completion, "stub", 25))
            .await
            .unwrap();
        assert_eq!(counters.step_count, 1);
        assert_eq!(counters.tool_call_count, 0);
        assert_eq!(counters.input_tokens, 11);

        let tool_result = ToolResult {
            call: completion.tool_calls[0].clone(),
            output: "{\"total\":0}".to_string(),
        };
        let counters = store
            .append_step(run_id, &StepInput::tool_execute(&tool_result))
            .await
            .unwrap();
        assert_eq!(counters.step_count, 2);
        assert_eq!(counters.tool_call_count, 1);

        let steps = store.steps(run_id).await.unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].seq, 1);
        assert_eq!(steps[0].kind, StepKind::ModelCall);
        assert_eq!(steps[1].kind, StepKind::ToolExecute);

        let recovered = rebuild_from_steps(&steps);
        assert_eq!(recovered.tool_results.len(), 1);
        assert_eq!(recovered.rounds.len(), 1);
        assert_eq!(recovered.completion.unwrap().tool_calls.len(), 1);

        // 续租只对当前持有者生效
        assert!(!store.renew_lease(run_id, "other", 60).await.unwrap());
        assert!(store.renew_lease(run_id, &owner, 60).await.unwrap());

        assert!(store.finish(run_id, StopReason::Completed).await.unwrap());
        let finished = store.load(run_id).await.unwrap().unwrap();
        assert_eq!(finished.status, RunStatus::Completed);
        assert_eq!(finished.step_count, 2);
        assert!(
            !store.finish(run_id, StopReason::Completed).await.unwrap(),
            "终态不允许重复收尾"
        );
    }

    #[tokio::test]
    async fn expired_lease_is_claimed_by_new_owner() {
        let _guard = CLAIM_LOCK.lock().await;
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let run_id = seed_run(&store, &ids).await;

        let first = format!("first-{run_id}");
        let claimed = store.claim(&first, 10_000, 60).await.unwrap();
        assert!(claimed.iter().any(|record| record.id == run_id));

        // 模拟进程被强杀：租约到期且未续租
        sqlx::query("UPDATE llm_run SET lease_until = now() - interval '1 second' WHERE id = $1")
            .bind(run_id)
            .execute(&store.pool)
            .await
            .unwrap();

        let second = format!("second-{run_id}");
        let reclaimed = store.claim(&second, 10_000, 60).await.unwrap();
        let record = reclaimed
            .iter()
            .find(|record| record.id == run_id)
            .expect("租约过期的运行应被新持有者领取");
        assert_eq!(record.attempt, 2);
        assert_eq!(record.status, RunStatus::Running);
    }

    #[tokio::test]
    async fn cancel_flag_is_persisted() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let run_id = seed_run(&store, &ids).await;

        assert!(store.request_cancel(run_id).await.unwrap());
        assert!(store.load(run_id).await.unwrap().unwrap().cancel_requested);
    }
}
