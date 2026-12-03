use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::domain::ScopeCondition;
use crate::domain::llm::{
    NewRun, QueueMetrics, RunCounters, RunQuery, RunRecord, RunRepository, RunStatus,
    RunStepDetail, RunSummary, RunSummaryPage, StepInput, StepKind, StopReason, StoredStep,
    UsageGroupBy, UsageItem, UsageQuery, UsageSummary, UsageTotals,
};

use super::PgStore;
use super::scope_sql::{push_llm_run_scope, push_llm_usage_scope};

/// 运行行的读取投影：所有查询共用同一组列，避免遗漏字段。
const RUN_COLUMNS: &str = "id, conversation_id, user_id, dept_id, status, step_count, \
     tool_call_count, input_tokens, output_tokens, cost_micros, trace_id, max_steps, \
     max_tool_calls, deadline_at, cancel_requested, last_error, attempt, prompt_version_id, \
     agent_id, agent_version_id, locale";

#[derive(Debug, FromRow)]
struct RunRow {
    id: i64,
    conversation_id: i64,
    user_id: i64,
    dept_id: Option<i64>,
    status: String,
    step_count: i32,
    tool_call_count: i32,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
    trace_id: Option<String>,
    max_steps: i32,
    max_tool_calls: i32,
    deadline_at: Option<DateTime<Utc>>,
    cancel_requested: bool,
    last_error: Option<String>,
    attempt: i32,
    prompt_version_id: Option<i64>,
    agent_id: Option<i64>,
    agent_version_id: Option<i64>,
    locale: Option<String>,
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
            dept_id: row.dept_id,
            status,
            step_count: u32::try_from(row.step_count).unwrap_or(0),
            tool_call_count: u32::try_from(row.tool_call_count).unwrap_or(0),
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
            trace_id: row.trace_id,
            max_steps: u32::try_from(row.max_steps).unwrap_or(0),
            max_tool_calls: u32::try_from(row.max_tool_calls).unwrap_or(0),
            deadline_at: row.deadline_at,
            cancel_requested: row.cancel_requested,
            last_error: row.last_error,
            attempt: u32::try_from(row.attempt).unwrap_or(0),
            prompt_version_id: row.prompt_version_id,
            agent_id: row.agent_id,
            agent_version_id: row.agent_version_id,
            locale: row.locale,
        })
    }
}

/// 追踪标识：由 run id 生成十六进制文本，跨实例唯一且可由 run 反查。
fn trace_id_for(run_id: i64) -> String {
    format!("{run_id:016x}")
}

#[derive(Debug, FromRow)]
struct QueueMetricRow {
    queued: i64,
    running: i64,
    waiting_approval: i64,
    completed: i64,
    failed: i64,
    cancelled: i64,
    dead_letters: i64,
    retries: i64,
    claim_latency_avg_ms: i64,
}

impl From<QueueMetricRow> for QueueMetrics {
    fn from(row: QueueMetricRow) -> Self {
        Self {
            queued: row.queued,
            running: row.running,
            waiting_approval: row.waiting_approval,
            completed: row.completed,
            failed: row.failed,
            cancelled: row.cancelled,
            dead_letters: row.dead_letters,
            retries: row.retries,
            claim_latency_avg_ms: row.claim_latency_avg_ms,
        }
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

/// 只读运行投影：比运行链路多带创建 / 开始 / 结束时间。
#[derive(Debug, FromRow)]
struct RunSummaryRow {
    id: i64,
    conversation_id: i64,
    user_id: i64,
    dept_id: Option<i64>,
    status: String,
    stop_reason: Option<String>,
    step_count: i32,
    tool_call_count: i32,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
    attempt: i32,
    trace_id: Option<String>,
    prompt_version_id: Option<i64>,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
}

impl TryFrom<RunSummaryRow> for RunSummary {
    type Error = anyhow::Error;

    fn try_from(row: RunSummaryRow) -> Result<Self, Self::Error> {
        let status = RunStatus::from_db(&row.status)
            .ok_or_else(|| anyhow::anyhow!("未知运行状态：{}", row.status))?;
        Ok(Self {
            id: row.id,
            conversation_id: row.conversation_id,
            user_id: row.user_id,
            dept_id: row.dept_id,
            status,
            stop_reason: row.stop_reason,
            step_count: u32::try_from(row.step_count).unwrap_or(0),
            tool_call_count: u32::try_from(row.tool_call_count).unwrap_or(0),
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
            attempt: u32::try_from(row.attempt).unwrap_or(0),
            trace_id: row.trace_id,
            prompt_version_id: row.prompt_version_id,
            created_at: row.created_at,
            started_at: row.started_at,
            finished_at: row.finished_at,
        })
    }
}

#[derive(Debug, FromRow)]
struct RunStepDetailRow {
    seq: i32,
    kind: String,
    status: String,
    model: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
    latency_ms: Option<i32>,
    first_token_ms: Option<i32>,
    error: Option<String>,
    created_at: DateTime<Utc>,
    request: Option<Value>,
    response: Option<Value>,
}

impl TryFrom<RunStepDetailRow> for RunStepDetail {
    type Error = anyhow::Error;

    fn try_from(row: RunStepDetailRow) -> Result<Self, Self::Error> {
        let kind = StepKind::from_db(&row.kind)
            .ok_or_else(|| anyhow::anyhow!("未知步骤类别：{}", row.kind))?;
        Ok(Self {
            seq: row.seq,
            kind,
            status: row.status,
            model: row.model,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
            latency_ms: row.latency_ms,
            first_token_ms: row.first_token_ms,
            error: row.error,
            created_at: row.created_at,
            request: row.request,
            response: row.response,
        })
    }
}

#[derive(Debug, FromRow)]
struct UsageItemRow {
    bucket: String,
    calls: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
}

impl From<UsageItemRow> for UsageItem {
    fn from(row: UsageItemRow) -> Self {
        Self {
            bucket: row.bucket,
            calls: row.calls,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
        }
    }
}

#[derive(Debug, FromRow)]
struct UsageTotalRow {
    calls: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
}

#[derive(Debug, FromRow)]
struct UsageTotalsRow {
    user_tokens: i64,
    user_cost_micros: i64,
    dept_tokens: i64,
    dept_cost_micros: i64,
}

impl From<UsageTotalsRow> for UsageTotals {
    fn from(row: UsageTotalsRow) -> Self {
        Self {
            user_tokens: row.user_tokens,
            user_cost_micros: row.user_cost_micros,
            dept_tokens: row.dept_tokens,
            dept_cost_micros: row.dept_cost_micros,
        }
    }
}

#[derive(Debug, FromRow)]
struct StepRow {
    seq: i32,
    kind: String,
    status: String,
    model: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
    latency_ms: Option<i32>,
    first_token_ms: Option<i32>,
    response: Option<Value>,
    error: Option<String>,
    created_at: DateTime<Utc>,
}

impl TryFrom<StepRow> for StoredStep {
    type Error = anyhow::Error;

    fn try_from(row: StepRow) -> Result<Self, Self::Error> {
        let kind = StepKind::from_db(&row.kind)
            .ok_or_else(|| anyhow::anyhow!("未知步骤类别：{}", row.kind))?;
        Ok(Self {
            seq: u32::try_from(row.seq).unwrap_or(0),
            kind,
            status: row.status,
            model: row.model,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
            latency_ms: row.latency_ms.map(i64::from),
            first_token_ms: row.first_token_ms.map(i64::from),
            response: row.response,
            error: row.error,
            created_at: row.created_at,
        })
    }
}

impl PgStore {
    /// 领取排队 run：`FOR UPDATE SKIP LOCKED` 保证同一条 run 只被一个执行者拿到。
    ///
    /// `retries_only` 为真时只命中 `attempt > 0`：周期 worker 不碰在线请求刚建好、
    /// 尚未自行起跑的首次执行，避免与直驱执行抢跑。
    async fn claim_inner(
        &self,
        owner: &str,
        limit: i64,
        lease_seconds: i64,
        retries_only: bool,
    ) -> anyhow::Result<Vec<RunRecord>> {
        let attempt_filter = if retries_only { "AND attempt > 0" } else { "" };
        let rows = sqlx::query_as::<_, RunRow>(&format!(
            "WITH claimed AS (
                 SELECT id FROM llm_run
                 WHERE status = 'queued' AND run_after <= now() {attempt_filter}
                 ORDER BY run_after, id
                 FOR UPDATE SKIP LOCKED
                 LIMIT $2
             )
             UPDATE llm_run r
             SET status = 'running',
                 lease_owner = $1,
                 lease_until = now() + ($3::bigint * interval '1 second'),
                 attempt = attempt + 1,
                 started_at = COALESCE(started_at, now()),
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
}

#[async_trait]
impl RunRepository for PgStore {
    async fn create(&self, input: NewRun) -> anyhow::Result<RunRecord> {
        let id = self.ids.next_id()?;
        let trace_id = trace_id_for(id);
        let row = sqlx::query_as::<_, RunRow>(&format!(
            "INSERT INTO llm_run
                 (id, conversation_id, user_id, dept_id, trace_id, max_steps, max_tool_calls,
                  max_attempts, deadline_at, prompt_version_id, agent_id, agent_version_id,
                  locale)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             RETURNING {RUN_COLUMNS}"
        ))
        .bind(id)
        .bind(input.conversation_id)
        .bind(input.user_id)
        .bind(input.dept_id)
        .bind(trace_id)
        .bind(i32::try_from(input.max_steps).unwrap_or(i32::MAX))
        .bind(i32::try_from(input.max_tool_calls).unwrap_or(i32::MAX))
        .bind(i32::try_from(input.max_attempts).unwrap_or(i32::MAX))
        .bind(input.deadline_at)
        .bind(input.prompt_version_id)
        .bind(input.agent_id)
        .bind(input.agent_version_id)
        .bind(input.locale)
        .fetch_one(&self.pool)
        .await?;
        row.try_into()
    }

    async fn create_running(
        &self,
        input: NewRun,
        owner: &str,
        lease_seconds: i64,
    ) -> anyhow::Result<RunRecord> {
        let id = self.ids.next_id()?;
        let trace_id = trace_id_for(id);
        let row = sqlx::query_as::<_, RunRow>(&format!(
            "INSERT INTO llm_run
                 (id, conversation_id, user_id, status, dept_id, trace_id, max_steps,
                  max_tool_calls, max_attempts, deadline_at, lease_owner, lease_until,
                  attempt, started_at, prompt_version_id, agent_id, agent_version_id, locale)
             VALUES ($1, $2, $3, 'running', $4, $5, $6, $7, $8, $9, $10,
                     now() + ($11::bigint * interval '1 second'), 1, now(), $12, $13, $14, $15)
             RETURNING {RUN_COLUMNS}"
        ))
        .bind(id)
        .bind(input.conversation_id)
        .bind(input.user_id)
        .bind(input.dept_id)
        .bind(trace_id)
        .bind(i32::try_from(input.max_steps).unwrap_or(i32::MAX))
        .bind(i32::try_from(input.max_tool_calls).unwrap_or(i32::MAX))
        .bind(i32::try_from(input.max_attempts).unwrap_or(i32::MAX))
        .bind(input.deadline_at)
        .bind(owner)
        .bind(lease_seconds)
        .bind(input.prompt_version_id)
        .bind(input.agent_id)
        .bind(input.agent_version_id)
        .bind(input.locale)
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
        self.claim_inner(owner, limit, lease_seconds, false).await
    }

    async fn claim_retries(
        &self,
        owner: &str,
        limit: i64,
        lease_seconds: i64,
    ) -> anyhow::Result<Vec<RunRecord>> {
        self.claim_inner(owner, limit, lease_seconds, true).await
    }

    async fn reschedule_expired(
        &self,
        backoff_base_secs: u64,
        backoff_max_secs: u64,
    ) -> anyhow::Result<u64> {
        // attempt 越大退避越久：base * 2^(attempt-1)，封顶 max；死信已先行剔除
        let result = sqlx::query(
            "UPDATE llm_run
             SET status = 'queued',
                 lease_owner = NULL,
                 lease_until = NULL,
                 run_after = now() + (
                     LEAST($1::float8 * power(2, GREATEST(attempt - 1, 0)), $2::float8)
                     * interval '1 second'
                 ),
                 last_error = '租约过期，重新排队',
                 version = version + 1,
                 updated_at = now()
             WHERE status = 'running'
               AND lease_until IS NOT NULL
               AND lease_until < now()
               AND attempt < max_attempts",
        )
        .bind(backoff_base_secs as f64)
        .bind(backoff_max_secs as f64)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    async fn dead_letter_exhausted(&self) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "UPDATE llm_run
             SET status = 'failed',
                 last_error = '超过最大重试次数，进入死信',
                 lease_owner = NULL,
                 lease_until = NULL,
                 finished_at = now(),
                 version = version + 1,
                 updated_at = now()
             WHERE status = 'running'
               AND lease_until IS NOT NULL
               AND lease_until < now()
               AND attempt >= max_attempts",
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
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
                 started_at = COALESCE(started_at, now()),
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
                 finished_at = now(),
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
                 finished_at = now(),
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
                 cost_micros = cost_micros + $5,
                 version = version + 1,
                 updated_at = now()
             WHERE id = $1 AND status = 'running'
             RETURNING step_count, tool_call_count, input_tokens, output_tokens",
        )
        .bind(run_id)
        .bind(tool_increment)
        .bind(step.input_tokens)
        .bind(step.output_tokens)
        .bind(step.cost_micros)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("运行不在执行状态：{run_id}"))?;

        sqlx::query(
            "INSERT INTO llm_run_step
                 (id, run_id, seq, kind, status, request, response, error, model,
                  input_tokens, output_tokens, cost_micros, latency_ms, first_token_ms,
                  context_meta)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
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
        .bind(step.cost_micros)
        .bind(
            step.latency_ms
                .map(|ms| i32::try_from(ms).unwrap_or(i32::MAX)),
        )
        .bind(
            step.first_token_ms
                .map(|ms| i32::try_from(ms).unwrap_or(i32::MAX)),
        )
        .bind(step.context_meta.as_ref())
        .execute(&mut *tx)
        .await?;

        // 用量按天聚合：只统计成功的模型调用，失败调用不计次与成本
        if step.kind == StepKind::ModelCall
            && step.error.is_none()
            && let Some(model) = step.model.as_deref()
        {
            sqlx::query(
                "INSERT INTO llm_usage_daily
                     (user_id, dept_id, day, model, calls, input_tokens, output_tokens, cost_micros)
                 SELECT user_id, COALESCE(dept_id, 0),
                        (now() AT TIME ZONE 'Asia/Shanghai')::date,
                        $2, 1, $3, $4, $5
                 FROM llm_run
                 WHERE id = $1
                 ON CONFLICT (user_id, day, model) DO UPDATE
                 SET calls = llm_usage_daily.calls + 1,
                     input_tokens = llm_usage_daily.input_tokens + EXCLUDED.input_tokens,
                     output_tokens = llm_usage_daily.output_tokens + EXCLUDED.output_tokens,
                     cost_micros = llm_usage_daily.cost_micros + EXCLUDED.cost_micros,
                     dept_id = EXCLUDED.dept_id,
                     updated_at = now()",
            )
            .bind(run_id)
            .bind(model)
            .bind(step.input_tokens)
            .bind(step.output_tokens)
            .bind(step.cost_micros)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(counters.into())
    }

    async fn steps(&self, run_id: i64) -> anyhow::Result<Vec<StoredStep>> {
        let rows = sqlx::query_as::<_, StepRow>(
            "SELECT seq, kind, status, model, input_tokens, output_tokens, cost_micros,
                    latency_ms, first_token_ms, response, error, created_at
             FROM llm_run_step
             WHERE run_id = $1
             ORDER BY seq",
        )
        .bind(run_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn purge_memory_snapshots(&self, before: DateTime<Utc>) -> anyhow::Result<u64> {
        // 只清快照正文与哈希，保留段落 token / 记忆 id 等结构元数据
        let result = sqlx::query(
            "UPDATE llm_run_step
             SET context_meta = (context_meta - 'memorySnapshot' - 'memorySnapshotHash')
                 || jsonb_build_object('memorySnapshotPurged', true)
             WHERE kind = 'model_call'
               AND created_at < $1
               AND context_meta ? 'memorySnapshot'",
        )
        .bind(before)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    async fn queue_metrics(&self) -> anyhow::Result<QueueMetrics> {
        let row = sqlx::query_as::<_, QueueMetricRow>(
            "SELECT
                 COUNT(*) FILTER (WHERE status = 'queued') AS queued,
                 COUNT(*) FILTER (WHERE status = 'running') AS running,
                 COUNT(*) FILTER (WHERE status = 'waiting_approval') AS waiting_approval,
                 COUNT(*) FILTER (WHERE status = 'completed') AS completed,
                 COUNT(*) FILTER (WHERE status = 'failed') AS failed,
                 COUNT(*) FILTER (WHERE status = 'cancelled') AS cancelled,
                 COUNT(*) FILTER (WHERE status = 'failed' AND attempt >= max_attempts)
                     AS dead_letters,
                 COALESCE(SUM(GREATEST(attempt - 1, 0)), 0) AS retries,
                 COALESCE(
                     AVG(EXTRACT(EPOCH FROM (started_at - created_at)) * 1000)
                         FILTER (WHERE started_at IS NOT NULL),
                     0
                 )::bigint AS claim_latency_avg_ms
             FROM llm_run",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn page_scoped(
        &self,
        scope: &ScopeCondition,
        query: &RunQuery,
    ) -> anyhow::Result<RunSummaryPage> {
        let resolved = self.resolve_scope(scope).await?;
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);

        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM llm_run r WHERE ");
        push_llm_run_scope(&mut count_qb, &resolved);
        push_run_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
            "SELECT {RUN_SUMMARY_COLUMNS} FROM llm_run r WHERE "
        ));
        push_llm_run_scope(&mut list_qb, &resolved);
        push_run_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY r.created_at DESC, r.id DESC LIMIT ")
            .push_bind(page_size)
            .push(" OFFSET ")
            .push_bind((page - 1) * page_size);
        let rows = list_qb
            .build_query_as::<RunSummaryRow>()
            .fetch_all(&self.pool)
            .await?;

        Ok(RunSummaryPage {
            total,
            list: rows
                .into_iter()
                .map(RunSummary::try_from)
                .collect::<anyhow::Result<_>>()?,
        })
    }

    async fn find_scoped(
        &self,
        scope: &ScopeCondition,
        run_id: i64,
    ) -> anyhow::Result<Option<RunSummary>> {
        let resolved = self.resolve_scope(scope).await?;
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
            "SELECT {RUN_SUMMARY_COLUMNS} FROM llm_run r WHERE r.id = "
        ));
        qb.push_bind(run_id).push(" AND ");
        push_llm_run_scope(&mut qb, &resolved);
        let row = qb
            .build_query_as::<RunSummaryRow>()
            .fetch_optional(&self.pool)
            .await?;
        row.map(TryInto::try_into).transpose()
    }

    async fn step_details(&self, run_id: i64) -> anyhow::Result<Vec<RunStepDetail>> {
        let rows = sqlx::query_as::<_, RunStepDetailRow>(
            "SELECT seq, kind, status, model, input_tokens, output_tokens, cost_micros,
                    latency_ms, first_token_ms, error, created_at, request, response
             FROM llm_run_step
             WHERE run_id = $1
             ORDER BY seq",
        )
        .bind(run_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(RunStepDetail::try_from)
            .collect::<anyhow::Result<_>>()
    }

    async fn usage_totals(
        &self,
        user_id: i64,
        dept_id: Option<i64>,
    ) -> anyhow::Result<UsageTotals> {
        // 自然日口径与用量写入保持一致：Asia/Shanghai 当天
        let row = sqlx::query_as::<_, UsageTotalsRow>(
            "SELECT
                 COALESCE(SUM(input_tokens + output_tokens)
                     FILTER (WHERE user_id = $1), 0)::bigint AS user_tokens,
                 COALESCE(SUM(cost_micros)
                     FILTER (WHERE user_id = $1), 0)::bigint AS user_cost_micros,
                 COALESCE(SUM(input_tokens + output_tokens)
                     FILTER (WHERE $2::bigint IS NOT NULL AND dept_id = $2), 0)::bigint
                     AS dept_tokens,
                 COALESCE(SUM(cost_micros)
                     FILTER (WHERE $2::bigint IS NOT NULL AND dept_id = $2), 0)::bigint
                     AS dept_cost_micros
             FROM llm_usage_daily
             WHERE day = (now() AT TIME ZONE 'Asia/Shanghai')::date",
        )
        .bind(user_id)
        .bind(dept_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn usage_scoped(
        &self,
        scope: &ScopeCondition,
        query: &UsageQuery,
    ) -> anyhow::Result<UsageSummary> {
        let resolved = self.resolve_scope(scope).await?;
        let bucket_expr = match query.group_by {
            UsageGroupBy::Day => "g.day::text",
            UsageGroupBy::Model => "g.model",
        };

        let mut total_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "SELECT COALESCE(SUM(g.calls), 0)::bigint AS calls,
                    COALESCE(SUM(g.input_tokens), 0)::bigint AS input_tokens,
                    COALESCE(SUM(g.output_tokens), 0)::bigint AS output_tokens,
                    COALESCE(SUM(g.cost_micros), 0)::bigint AS cost_micros
             FROM llm_usage_daily g WHERE g.day >= ",
        );
        total_qb
            .push_bind(query.from)
            .push(" AND g.day <= ")
            .push_bind(query.to)
            .push(" AND ");
        push_llm_usage_scope(&mut total_qb, &resolved);
        let total: UsageTotalRow = total_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut item_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new("SELECT ");
        item_qb
            .push(bucket_expr)
            .push(
                " AS bucket,
                    COALESCE(SUM(g.calls), 0)::bigint AS calls,
                    COALESCE(SUM(g.input_tokens), 0)::bigint AS input_tokens,
                    COALESCE(SUM(g.output_tokens), 0)::bigint AS output_tokens,
                    COALESCE(SUM(g.cost_micros), 0)::bigint AS cost_micros
                 FROM llm_usage_daily g WHERE g.day >= ",
            )
            .push_bind(query.from)
            .push(" AND g.day <= ")
            .push_bind(query.to)
            .push(" AND ");
        push_llm_usage_scope(&mut item_qb, &resolved);
        item_qb
            .push(" GROUP BY ")
            .push(bucket_expr)
            .push(" ORDER BY bucket");
        let items = item_qb
            .build_query_as::<UsageItemRow>()
            .fetch_all(&self.pool)
            .await?;

        Ok(UsageSummary {
            calls: total.calls,
            input_tokens: total.input_tokens,
            output_tokens: total.output_tokens,
            cost_micros: total.cost_micros,
            items: items.into_iter().map(Into::into).collect(),
        })
    }
}

/// 运行摘要列：列表与详情共用，避免两处字段漂移。
const RUN_SUMMARY_COLUMNS: &str = "r.id, r.conversation_id, r.user_id, r.dept_id, r.status, \
     r.stop_reason, r.step_count, r.tool_call_count, r.input_tokens, r.output_tokens, \
     r.cost_micros, r.attempt, r.trace_id, r.prompt_version_id, r.created_at, r.started_at, \
     r.finished_at";

/// 追加运行列表的可选过滤条件。
fn push_run_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &RunQuery) {
    if let Some(status) = query.status {
        qb.push(" AND r.status = ").push_bind(status.as_str());
    }
    if let Some(conversation_id) = query.conversation_id {
        qb.push(" AND r.conversation_id = ")
            .push_bind(conversation_id);
    }
}

#[cfg(test)]
mod pg_tests {
    use serde_json::json;

    use super::*;
    use crate::domain::ScopeCondition;
    use crate::domain::llm::{
        Completion, DEFAULT_CONVERSATION_TITLE, StopReason, TokenUsage, ToolCall, ToolResult,
        UsageGroupBy, UsageQuery, rebuild_from_steps,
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
                dept_id: Some(7),
                max_steps: 24,
                max_tool_calls: 48,
                max_attempts: 3,
                deadline_at: None,
                prompt_version_id: None,
                agent_id: None,
                agent_version_id: None,
                locale: None,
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
        assert_eq!(created.dept_id, Some(7));
        assert!(
            created.trace_id.as_deref().is_some_and(|id| !id.is_empty()),
            "创建时应生成追踪标识"
        );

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
            .append_step(
                run_id,
                &StepInput::model_call(&completion, "stub", 25).with_cost(120, Some(9)),
            )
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

        // 成本与首包耗时落在 step，run 级成本同步累加
        let step_cost: (i64, Option<i32>) = sqlx::query_as(
            "SELECT cost_micros, first_token_ms FROM llm_run_step
             WHERE run_id = $1 AND seq = 1",
        )
        .bind(run_id)
        .fetch_one(&store.pool)
        .await
        .unwrap();
        assert_eq!(step_cost, (120, Some(9)));

        // 成功的模型调用按「用户 × 自然日 × 模型」累加
        let usage: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT calls, input_tokens, output_tokens, cost_micros
             FROM llm_usage_daily
             WHERE user_id = $1 AND model = 'stub'",
        )
        .bind(created.user_id)
        .fetch_one(&store.pool)
        .await
        .unwrap();
        assert_eq!(usage, (1, 11, 7, 120));

        // 续租只对当前持有者生效
        assert!(!store.renew_lease(run_id, "other", 60).await.unwrap());
        assert!(store.renew_lease(run_id, &owner, 60).await.unwrap());

        assert!(store.finish(run_id, StopReason::Completed).await.unwrap());
        let finished = store.load(run_id).await.unwrap().unwrap();
        assert_eq!(finished.status, RunStatus::Completed);
        assert_eq!(finished.step_count, 2);
        assert_eq!(finished.cost_micros, 120);
        assert!(
            !store.finish(run_id, StopReason::Completed).await.unwrap(),
            "终态不允许重复收尾"
        );

        // 队列指标是全局只读投影，至少能看到本次完成的运行
        let metrics = store.queue_metrics().await.unwrap();
        assert!(metrics.completed >= 1);
        assert!(metrics.claim_latency_avg_ms >= 0);
    }

    #[tokio::test]
    async fn expired_lease_is_rescheduled_with_backoff_then_claimed() {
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

        store.reschedule_expired(5, 60).await.unwrap();
        let rescheduled = store.load(run_id).await.unwrap().unwrap();
        assert_eq!(rescheduled.status, RunStatus::Queued);
        assert_eq!(rescheduled.attempt, 1, "回收不增加领取次数");

        // 退避未到期时重试领取不命中
        let second = format!("second-{run_id}");
        let early = store.claim_retries(&second, 10_000, 60).await.unwrap();
        assert!(!early.iter().any(|record| record.id == run_id));

        // 模拟退避到期后由新持有者领取
        sqlx::query("UPDATE llm_run SET run_after = now() - interval '1 second' WHERE id = $1")
            .bind(run_id)
            .execute(&store.pool)
            .await
            .unwrap();
        let reclaimed = store.claim_retries(&second, 10_000, 60).await.unwrap();
        let record = reclaimed
            .iter()
            .find(|record| record.id == run_id)
            .expect("退避到期的重试运行应被领取");
        assert_eq!(record.attempt, 2);
        assert_eq!(record.status, RunStatus::Running);
    }

    #[tokio::test]
    async fn exhausted_run_is_dead_lettered() {
        let _guard = CLAIM_LOCK.lock().await;
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let run_id = seed_run(&store, &ids).await;

        // 领取次数达到上限且租约过期
        sqlx::query(
            "UPDATE llm_run
             SET status = 'running', attempt = max_attempts,
                 lease_owner = 'dead', lease_until = now() - interval '1 second'
             WHERE id = $1",
        )
        .bind(run_id)
        .execute(&store.pool)
        .await
        .unwrap();

        store.dead_letter_exhausted().await.unwrap();
        let dead = store.load(run_id).await.unwrap().unwrap();
        assert_eq!(dead.status, RunStatus::Failed);

        // 死信不再被回收或领取
        store.reschedule_expired(5, 60).await.unwrap();
        let claimed = store.claim_retries("retry", 10_000, 60).await.unwrap();
        assert!(!claimed.iter().any(|record| record.id == run_id));
    }

    #[tokio::test]
    async fn backoff_grows_exponentially_with_cap() {
        let _guard = CLAIM_LOCK.lock().await;
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let run_id = seed_run(&store, &ids).await;

        // attempt = 10 时 base * 2^9 远超上限，应封顶到 60s（上限放宽避免先判死信）
        sqlx::query(
            "UPDATE llm_run
             SET status = 'running', attempt = 10, max_attempts = 20,
                 lease_owner = 'slow', lease_until = now() - interval '1 second'
             WHERE id = $1",
        )
        .bind(run_id)
        .execute(&store.pool)
        .await
        .unwrap();

        store.reschedule_expired(5, 60).await.unwrap();
        let (run_after,): (DateTime<Utc>,) =
            sqlx::query_as("SELECT run_after FROM llm_run WHERE id = $1")
                .bind(run_id)
                .fetch_one(&store.pool)
                .await
                .unwrap();
        let delay = (run_after - Utc::now()).num_seconds();
        assert!(
            (55..=60).contains(&delay),
            "退避应封顶在 60s 附近，实际 {delay}s"
        );
    }

    #[tokio::test]
    async fn fresh_and_direct_runs_are_not_claimed_as_retries() {
        let _guard = CLAIM_LOCK.lock().await;
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let user = ids.next_id().unwrap();
        let conversation = crate::domain::llm::ConversationRepository::create(
            &store,
            user,
            DEFAULT_CONVERSATION_TITLE,
        )
        .await
        .unwrap();
        let input = |conversation_id: i64| NewRun {
            conversation_id,
            user_id: user,
            dept_id: None,
            max_steps: 24,
            max_tool_calls: 48,
            max_attempts: 3,
            deadline_at: None,
            prompt_version_id: None,
            agent_id: None,
            agent_version_id: None,
            locale: None,
        };

        // 在线直驱：新建即 running，周期 worker 不应看到
        let direct = store
            .create_running(input(conversation.id), "ws-test", 60)
            .await
            .unwrap();
        assert_eq!(direct.status, RunStatus::Running);
        assert_eq!(direct.attempt, 1);

        // 遗留排队：attempt = 0，只在启动期全量领取时命中
        let queued = store.create(input(conversation.id)).await.unwrap();
        assert_eq!(queued.status, RunStatus::Queued);

        let retries = store.claim_retries("retry", 10_000, 60).await.unwrap();
        assert!(!retries.iter().any(|record| record.id == direct.id));
        assert!(!retries.iter().any(|record| record.id == queued.id));

        let all = store.claim("startup", 10_000, 60).await.unwrap();
        assert!(all.iter().any(|record| record.id == queued.id));
        assert!(!all.iter().any(|record| record.id == direct.id));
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

    #[tokio::test]
    async fn purges_memory_snapshots_but_keeps_structure() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let user = ids.next_id().unwrap();
        let conversation = crate::domain::llm::ConversationRepository::create(
            &store,
            user,
            DEFAULT_CONVERSATION_TITLE,
        )
        .await
        .unwrap();
        let run_id = store
            .create_running(
                NewRun {
                    conversation_id: conversation.id,
                    user_id: user,
                    dept_id: None,
                    max_steps: 24,
                    max_tool_calls: 48,
                    max_attempts: 3,
                    deadline_at: None,
                    prompt_version_id: None,
                    agent_id: None,
                    agent_version_id: None,
                    locale: None,
                },
                "snapshot-test",
                60,
            )
            .await
            .unwrap()
            .id;

        let completion = Completion {
            content: "已记录".to_string(),
            ..Completion::default()
        };
        store
            .append_step(
                run_id,
                &StepInput::model_call(&completion, "stub", 1).with_context_meta(json!({
                    "memoryIds": [1, 2],
                    "memoryHash": "fingerprint",
                    "memorySnapshot": "<memory_context>偏好中文</memory_context>",
                    "memorySnapshotHash": "snapshot-fingerprint",
                    "memoryPresent": true
                })),
            )
            .await
            .unwrap();

        let purged = store
            .purge_memory_snapshots(Utc::now() + chrono::Duration::seconds(1))
            .await
            .unwrap();
        assert!(purged >= 1);

        let meta: Option<Value> = sqlx::query_scalar(
            "SELECT context_meta FROM llm_run_step
             WHERE run_id = $1 AND kind = 'model_call'
             ORDER BY seq DESC LIMIT 1",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let meta = meta.unwrap();
        assert!(meta.get("memorySnapshot").is_none(), "快照正文应被清理");
        assert!(
            meta.get("memorySnapshotHash").is_none(),
            "快照哈希应一并清理"
        );
        assert_eq!(meta["memorySnapshotPurged"], true);
        assert_eq!(meta["memoryIds"], json!([1, 2]), "结构元数据保留");
        assert_eq!(meta["memoryHash"], "fingerprint");
    }

    #[tokio::test]
    async fn prompt_version_id_roundtrips_through_create_and_load() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());
        let user = ids.next_id().unwrap();
        let conversation = crate::domain::llm::ConversationRepository::create(
            &store,
            user,
            DEFAULT_CONVERSATION_TITLE,
        )
        .await
        .unwrap();

        let created = store
            .create(NewRun {
                conversation_id: conversation.id,
                user_id: user,
                dept_id: None,
                max_steps: 24,
                max_tool_calls: 48,
                max_attempts: 3,
                deadline_at: None,
                prompt_version_id: Some(42),
                agent_id: Some(7),
                agent_version_id: Some(8),
                locale: Some("en-US".to_string()),
            })
            .await
            .unwrap();
        assert_eq!(created.prompt_version_id, Some(42));
        assert_eq!(created.agent_id, Some(7));
        assert_eq!(created.agent_version_id, Some(8));
        assert_eq!(created.locale.as_deref(), Some("en-US"));
        let loaded = store.load(created.id).await.unwrap().unwrap();
        assert_eq!(loaded.prompt_version_id, Some(42), "版本锚点需往返一致");
        assert_eq!(loaded.agent_id, Some(7));
        assert_eq!(
            loaded.locale.as_deref(),
            Some("en-US"),
            "界面语言需往返一致"
        );
        assert_eq!(loaded.agent_version_id, Some(8), "Agent 版本锚点需往返一致");
    }

    #[tokio::test]
    async fn run_queries_are_scope_filtered_and_usage_aggregates() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());

        let owner = ids.next_id().unwrap();
        let peer = ids.next_id().unwrap();
        let owner_conversation = crate::domain::llm::ConversationRepository::create(
            &store,
            owner,
            DEFAULT_CONVERSATION_TITLE,
        )
        .await
        .unwrap();
        let peer_conversation = crate::domain::llm::ConversationRepository::create(
            &store,
            peer,
            DEFAULT_CONVERSATION_TITLE,
        )
        .await
        .unwrap();

        let new_run = |conversation_id: i64, user_id: i64, dept_id: i64| NewRun {
            conversation_id,
            user_id,
            dept_id: Some(dept_id),
            max_steps: 24,
            max_tool_calls: 48,
            max_attempts: 3,
            deadline_at: None,
            prompt_version_id: None,
            agent_id: None,
            agent_version_id: None,
            locale: None,
        };
        let owner_run = store
            .create_running(new_run(owner_conversation.id, owner, 10), "query-test", 60)
            .await
            .unwrap()
            .id;
        let peer_run = store
            .create(new_run(peer_conversation.id, peer, 20))
            .await
            .unwrap()
            .id;

        // 成功模型调用：既产生步骤明细，也写入按天用量
        let completion = Completion {
            content: "回答".to_string(),
            usage: TokenUsage {
                input: 11,
                output: 7,
                total: 18,
            },
            ..Completion::default()
        };
        store
            .append_step(
                owner_run,
                &StepInput::model_call(&completion, "stub", 10).with_cost(50, Some(3)),
            )
            .await
            .unwrap();

        let steps = store.step_details(owner_run).await.unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].model.as_deref(), Some("stub"));
        assert_eq!(steps[0].status, "succeeded");

        // 本人范围：只能读到自己
        let self_scope = ScopeCondition::SelfOnly { user_id: owner };
        let page = store
            .page_scoped(&self_scope, &RunQuery::default())
            .await
            .unwrap();
        assert!(page.list.iter().all(|run| run.id == owner_run));
        assert!(
            store
                .find_scoped(&self_scope, peer_run)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .find_scoped(&self_scope, owner_run)
                .await
                .unwrap()
                .is_some()
        );

        // 部门范围：命中本部门，不命中他部门
        let dept_scope = ScopeCondition::Depts {
            include_descendants: false,
            ids: vec![10],
        };
        let page = store
            .page_scoped(&dept_scope, &RunQuery::default())
            .await
            .unwrap();
        assert!(page.list.iter().any(|run| run.id == owner_run));
        assert!(!page.list.iter().any(|run| run.id == peer_run));

        // 用量按模型聚合：本人只有一次 stub 调用
        let today = Utc::now().date_naive();
        let usage = store
            .usage_scoped(
                &self_scope,
                &UsageQuery {
                    from: today - chrono::Duration::days(1),
                    to: today + chrono::Duration::days(1),
                    group_by: UsageGroupBy::Model,
                },
            )
            .await
            .unwrap();
        assert_eq!(usage.calls, 1);
        assert_eq!(usage.input_tokens, 11);
        assert_eq!(usage.output_tokens, 7);
        assert_eq!(usage.cost_micros, 50);
        assert!(
            usage
                .items
                .iter()
                .any(|item| item.bucket == "stub" && item.calls == 1)
        );

        // 他人的用量不可见
        let peer_usage = store
            .usage_scoped(
                &ScopeCondition::SelfOnly { user_id: peer },
                &UsageQuery {
                    from: today - chrono::Duration::days(1),
                    to: today + chrono::Duration::days(1),
                    group_by: UsageGroupBy::Day,
                },
            )
            .await
            .unwrap();
        assert_eq!(peer_usage.calls, 0);
        assert!(peer_usage.items.is_empty());
    }

    #[tokio::test]
    async fn usage_totals_sum_user_and_dept_for_today() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let store = PgStore::new(pool.clone(), test_db::snowflake());
        let seed = Utc::now().timestamp_micros();
        let user = seed;
        let dept = seed + 1;
        let peer = seed + 2;
        for (user_id, input, output, cost) in [(user, 10, 5, 100), (peer, 20, 8, 200)] {
            sqlx::query(
                "INSERT INTO llm_usage_daily
                     (user_id, dept_id, day, model, calls, input_tokens, output_tokens, cost_micros)
                 VALUES ($1, $2, (now() AT TIME ZONE 'Asia/Shanghai')::date, $3, 1, $4, $5, $6)",
            )
            .bind(user_id)
            .bind(dept)
            .bind("quota-test-model")
            .bind(input)
            .bind(output)
            .bind(cost)
            .execute(&pool)
            .await
            .unwrap();
        }

        let totals = store.usage_totals(user, Some(dept)).await.unwrap();
        assert_eq!(totals.user_tokens, 15);
        assert_eq!(totals.user_cost_micros, 100);
        assert_eq!(totals.dept_tokens, 15 + 28);
        assert_eq!(totals.dept_cost_micros, 300);

        // 无部门时部门维度为 0
        let no_dept = store.usage_totals(user, None).await.unwrap();
        assert_eq!(no_dept.dept_tokens, 0);
        assert_eq!(no_dept.dept_cost_micros, 0);

        sqlx::query(
            "DELETE FROM llm_usage_daily
             WHERE model = 'quota-test-model' AND (user_id = $1 OR user_id = $2)",
        )
        .bind(user)
        .bind(peer)
        .execute(&pool)
        .await
        .unwrap();
    }
}
