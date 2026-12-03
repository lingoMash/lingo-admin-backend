//! 链路导出：把 run / step 观测数据外发到 OTLP 或 Langfuse。
//!
//! 边界：
//! - 导出是 best-effort：网络失败只告警，不影响 run 收尾与落库；
//! - 只发送元数据（模型、token、耗时、状态），不发送提示词与正文；
//! - 不引入 OTel SDK：OTLP/HTTP 使用 JSON 载荷，减小依赖面。

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::config::{ExportMode, LlmExportConfig};

/// 单次导出的 run 轨迹。
#[derive(Debug, Clone)]
pub struct RunTrace {
    /// 运行 id
    pub run_id: i64,
    /// 会话 id
    pub conversation_id: i64,
    /// 调用者 id
    pub user_id: i64,
    /// W3C trace id：32 位十六进制
    pub trace_id: String,
    /// 主模型标识
    pub model: String,
    /// 收尾状态：succeeded / failed
    pub status: String,
    /// 停止原因
    pub stop_reason: String,
    /// 起跑时间
    pub started_at: DateTime<Utc>,
    /// 收尾时间
    pub finished_at: DateTime<Utc>,
    /// 累计输入 token
    pub input_tokens: i64,
    /// 累计输出 token
    pub output_tokens: i64,
    /// 累计成本（微元）
    pub cost_micros: i64,
    /// 步骤轨迹
    pub steps: Vec<StepTrace>,
}

/// 单个步骤的观测数据。
#[derive(Debug, Clone)]
pub struct StepTrace {
    /// 运行内序号
    pub seq: u32,
    /// 步骤类别：model_call / tool_execute
    pub kind: String,
    /// 执行状态
    pub status: String,
    /// 实际模型标识
    pub model: Option<String>,
    /// 输入 token
    pub input_tokens: i64,
    /// 输出 token
    pub output_tokens: i64,
    /// 成本（微元）
    pub cost_micros: i64,
    /// 耗时
    pub latency_ms: Option<i64>,
    /// 首包耗时
    pub first_token_ms: Option<i64>,
    /// 失败原因
    pub error: Option<String>,
    /// 步骤开始时间
    pub started_at: DateTime<Utc>,
}

/// 链路导出端口。
#[async_trait]
pub trait TraceExporter: Send + Sync {
    /// 导出一次 run；返回错误由调用方记录，不向用户暴露。
    async fn export(&self, trace: &RunTrace) -> anyhow::Result<()>;
}

/// 按配置构建导出器；关闭或缺少凭据时返回 None。
pub fn build_exporter(config: &LlmExportConfig) -> Option<Arc<dyn TraceExporter>> {
    match config.mode {
        ExportMode::Off => None,
        ExportMode::Otlp => Some(Arc::new(OtlpExporter {
            url: otlp_url(&config.endpoint),
            service: config.service_name.clone(),
            timeout: Duration::from_secs(config.timeout_seconds),
        })),
        ExportMode::Langfuse => {
            let public_key = std::env::var(&config.public_key_env).ok();
            let secret_key = std::env::var(&config.secret_key_env).ok();
            match (public_key, secret_key) {
                (Some(public_key), Some(secret_key))
                    if !public_key.is_empty() && !secret_key.is_empty() =>
                {
                    Some(Arc::new(LangfuseExporter {
                        url: langfuse_url(&config.endpoint),
                        public_key,
                        secret_key,
                        timeout: Duration::from_secs(config.timeout_seconds),
                    }))
                }
                _ => {
                    tracing::warn!(
                        public_key_env = %config.public_key_env,
                        secret_key_env = %config.secret_key_env,
                        "Langfuse 凭据缺失，链路导出已关闭"
                    );
                    None
                }
            }
        }
    }
}

/// 共享 HTTP 客户端：连接池跨导出复用。
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(reqwest::Client::new)
}

/// OTLP traces 地址：允许直接给到 `/v1/traces`。
fn otlp_url(endpoint: &str) -> String {
    let trimmed = endpoint.trim_end_matches('/');
    if trimmed.ends_with("/v1/traces") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1/traces")
    }
}

/// Langfuse ingestion 地址。
fn langfuse_url(endpoint: &str) -> String {
    format!("{}/api/public/ingestion", endpoint.trim_end_matches('/'))
}

/// OTLP/HTTP JSON 导出。
struct OtlpExporter {
    url: String,
    service: String,
    timeout: Duration,
}

#[async_trait]
impl TraceExporter for OtlpExporter {
    async fn export(&self, trace: &RunTrace) -> anyhow::Result<()> {
        let response = client()
            .post(&self.url)
            .timeout(self.timeout)
            .json(&otlp_payload(trace, &self.service))
            .send()
            .await?;
        ensure_success(response, "OTLP").await
    }
}

/// Langfuse ingestion 导出。
struct LangfuseExporter {
    url: String,
    public_key: String,
    secret_key: String,
    timeout: Duration,
}

#[async_trait]
impl TraceExporter for LangfuseExporter {
    async fn export(&self, trace: &RunTrace) -> anyhow::Result<()> {
        let response = client()
            .post(&self.url)
            .timeout(self.timeout)
            .basic_auth(&self.public_key, Some(&self.secret_key))
            .json(&langfuse_payload(trace))
            .send()
            .await?;
        ensure_success(response, "Langfuse").await
    }
}

/// 非 2xx 视为失败，并截取响应正文便于排查。
async fn ensure_success(response: reqwest::Response, target: &str) -> anyhow::Result<()> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let body = response.text().await.unwrap_or_default();
    anyhow::bail!(
        "{target} 导出失败：{status} {}",
        body.chars().take(200).collect::<String>()
    )
}

/// 构建 OTLP/HTTP JSON 载荷：run 为主 span，每个 step 为子 span。
fn otlp_payload(trace: &RunTrace, service: &str) -> Value {
    let run_span_id = run_span_id();
    let mut spans = vec![otlp_span(
        "llm.run",
        &trace.trace_id,
        run_span_id,
        None,
        trace.started_at,
        trace.finished_at,
        vector_attributes(trace),
        trace.status == "failed",
        None,
    )];
    for step in &trace.steps {
        let end = step
            .latency_ms
            .map(|ms| step.started_at + chrono::Duration::milliseconds(ms))
            .unwrap_or(step.started_at);
        spans.push(otlp_span(
            &format!("llm.step.{}", step.kind),
            &trace.trace_id,
            &step_span_id(step.seq),
            Some(run_span_id),
            step.started_at,
            end,
            step_attributes(step),
            step.status == "failed",
            step.error.as_deref(),
        ));
    }
    json!({
        "resourceSpans": [{
            "resource": {
                "attributes": [
                    string_key_value("service.name", service),
                    string_key_value("telemetry.sdk.name", "lingo-admin"),
                    string_key_value("telemetry.sdk.language", "rust"),
                ]
            },
            "scopeSpans": [{
                "scope": {"name": "lingo-admin.llm", "version": "1"},
                "spans": spans,
            }]
        }]
    })
}

/// 单个 OTLP span。
#[allow(clippy::too_many_arguments)]
fn otlp_span(
    name: &str,
    trace_id: &str,
    span_id: &str,
    parent_span_id: Option<&str>,
    started_at: DateTime<Utc>,
    finished_at: DateTime<Utc>,
    attributes: Vec<Value>,
    failed: bool,
    message: Option<&str>,
) -> Value {
    let status = if failed {
        json!({"code": 2, "message": message.unwrap_or("failed")})
    } else {
        json!({"code": 1})
    };
    let mut span = json!({
        "traceId": trace_id,
        "spanId": span_id,
        "name": name,
        "kind": 1,
        "startTimeUnixNano": nanos(started_at),
        "endTimeUnixNano": nanos(finished_at.max(started_at)),
        "attributes": attributes,
        "status": status,
    });
    if let Some(parent) = parent_span_id {
        span["parentSpanId"] = json!(parent);
    }
    span
}

fn vector_attributes(trace: &RunTrace) -> Vec<Value> {
    vec![
        int_key_value("run.conversation_id", trace.conversation_id),
        int_key_value("run.user_id", trace.user_id),
        string_key_value("run.model", &trace.model),
        string_key_value("run.stop_reason", &trace.stop_reason),
        int_key_value("run.input_tokens", trace.input_tokens),
        int_key_value("run.output_tokens", trace.output_tokens),
        int_key_value("run.cost_micros", trace.cost_micros),
    ]
}

fn step_attributes(step: &StepTrace) -> Vec<Value> {
    let mut attributes = vec![
        int_key_value("step.seq", i64::from(step.seq)),
        string_key_value("step.kind", &step.kind),
        string_key_value("step.status", &step.status),
        int_key_value("step.input_tokens", step.input_tokens),
        int_key_value("step.output_tokens", step.output_tokens),
        int_key_value("step.cost_micros", step.cost_micros),
    ];
    if let Some(model) = step.model.as_deref() {
        attributes.push(string_key_value("step.model", model));
    }
    if let Some(latency) = step.latency_ms {
        attributes.push(int_key_value("step.latency_ms", latency));
    }
    if let Some(first_token) = step.first_token_ms {
        attributes.push(int_key_value("step.first_token_ms", first_token));
    }
    if let Some(error) = step.error.as_deref() {
        attributes.push(string_key_value("step.error", error));
    }
    attributes
}

fn string_key_value(key: &str, value: &str) -> Value {
    json!({"key": key, "value": {"stringValue": value}})
}

fn int_key_value(key: &str, value: i64) -> Value {
    json!({"key": key, "value": {"intValue": value.to_string()}})
}

fn nanos(time: DateTime<Utc>) -> String {
    time.timestamp_nanos_opt().unwrap_or_default().to_string()
}

/// run 主 span 固定为 1，避开全零。
fn run_span_id() -> &'static str {
    "0000000000000001"
}

/// step span 从 2 开始，保证与主 span 不冲突。
fn step_span_id(seq: u32) -> String {
    format!("{:016x}", u64::from(seq) + 2)
}

/// 构建 Langfuse ingestion 载荷。
fn langfuse_payload(trace: &RunTrace) -> Value {
    let mut batch = vec![json!({
        "id": format!("run-{}", trace.run_id),
        "type": "trace-create",
        "timestamp": rfc3339(trace.started_at),
        "body": {
            "id": trace.trace_id,
            "name": "llm.run",
            "userId": trace.user_id.to_string(),
            "sessionId": trace.conversation_id.to_string(),
            "metadata": {
                "runId": trace.run_id.to_string(),
                "model": trace.model,
                "stopReason": trace.stop_reason,
                "status": trace.status,
                "inputTokens": trace.input_tokens,
                "outputTokens": trace.output_tokens,
                "costMicros": trace.cost_micros,
            },
        },
    })];
    for step in &trace.steps {
        let end = step
            .latency_ms
            .map(|ms| step.started_at + chrono::Duration::milliseconds(ms))
            .unwrap_or(step.started_at);
        let generation = step.kind == "model_call";
        let metadata = json!({
            "runId": trace.run_id.to_string(),
            "seq": step.seq,
            "kind": step.kind,
            "status": step.status,
            "inputTokens": step.input_tokens,
            "outputTokens": step.output_tokens,
            "costMicros": step.cost_micros,
            "latencyMs": step.latency_ms,
            "firstTokenMs": step.first_token_ms,
            "error": step.error,
        });
        let mut body = json!({
            "id": format!("span-{}-{}", trace.run_id, step.seq),
            "traceId": trace.trace_id,
            "name": format!("llm.step.{}", step.kind),
            "startTime": rfc3339(step.started_at),
            "endTime": rfc3339(end),
            "metadata": metadata,
        });
        if generation {
            body["model"] = json!(step.model.clone().unwrap_or_else(|| trace.model.clone()));
            body["usage"] = json!({
                "input": step.input_tokens,
                "output": step.output_tokens,
                "total": step.input_tokens + step.output_tokens,
            });
        }
        if step.status == "failed" {
            body["level"] = json!("ERROR");
            body["statusMessage"] = json!(step.error.clone().unwrap_or_default());
        }
        batch.push(json!({
            "id": format!("event-{}-{}", trace.run_id, step.seq),
            "type": if generation { "generation-create" } else { "span-create" },
            "timestamp": rfc3339(step.started_at),
            "body": body,
        }));
    }
    json!({ "batch": batch })
}

fn rfc3339(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn trace() -> RunTrace {
        let started_at = Utc.with_ymd_and_hms(2026, 12, 3, 10, 0, 0).unwrap();
        RunTrace {
            run_id: 42,
            conversation_id: 7,
            user_id: 9,
            trace_id: format!("{:032x}", 42u64),
            model: "deepseek-chat".to_string(),
            status: "succeeded".to_string(),
            stop_reason: "completed".to_string(),
            started_at,
            finished_at: started_at + chrono::Duration::seconds(3),
            input_tokens: 120,
            output_tokens: 30,
            cost_micros: 900,
            steps: vec![
                StepTrace {
                    seq: 1,
                    kind: "model_call".to_string(),
                    status: "succeeded".to_string(),
                    model: Some("deepseek-chat".to_string()),
                    input_tokens: 100,
                    output_tokens: 20,
                    cost_micros: 700,
                    latency_ms: Some(1200),
                    first_token_ms: Some(300),
                    error: None,
                    started_at,
                },
                StepTrace {
                    seq: 2,
                    kind: "tool_execute".to_string(),
                    status: "failed".to_string(),
                    model: None,
                    input_tokens: 0,
                    output_tokens: 0,
                    cost_micros: 0,
                    latency_ms: Some(50),
                    first_token_ms: None,
                    error: Some("超时".to_string()),
                    started_at: started_at + chrono::Duration::seconds(1),
                },
            ],
        }
    }

    #[test]
    fn builds_otlp_payload_with_child_spans() {
        let payload = otlp_payload(&trace(), "lingo-admin");
        let spans = &payload["resourceSpans"][0]["scopeSpans"][0]["spans"];
        assert_eq!(spans.as_array().unwrap().len(), 3, "run + 两个 step");
        assert_eq!(spans[0]["name"], "llm.run");
        assert_eq!(spans[0]["traceId"].as_str().unwrap().len(), 32);
        assert_eq!(spans[1]["parentSpanId"], "0000000000000001");
        assert_eq!(spans[1]["status"]["code"], 1);
        assert_eq!(spans[2]["status"]["code"], 2, "失败 step 标记为 ERROR");
        assert_eq!(spans[2]["status"]["message"], "超时");
    }

    #[test]
    fn builds_langfuse_batch_with_generation_and_span() {
        let payload = langfuse_payload(&trace());
        let batch = payload["batch"].as_array().unwrap();
        assert_eq!(batch.len(), 3, "trace + 两个 step");
        assert_eq!(batch[0]["type"], "trace-create");
        assert_eq!(batch[1]["type"], "generation-create");
        assert_eq!(batch[1]["body"]["usage"]["total"], 120);
        assert_eq!(batch[2]["type"], "span-create");
        assert_eq!(batch[2]["body"]["level"], "ERROR");
    }

    #[test]
    fn joins_endpoint_paths_without_duplication() {
        assert_eq!(
            otlp_url("http://collector:4318"),
            "http://collector:4318/v1/traces"
        );
        assert_eq!(
            otlp_url("http://collector:4318/v1/traces"),
            "http://collector:4318/v1/traces"
        );
        assert_eq!(
            langfuse_url("https://cloud.langfuse.com/"),
            "https://cloud.langfuse.com/api/public/ingestion"
        );
    }
}
