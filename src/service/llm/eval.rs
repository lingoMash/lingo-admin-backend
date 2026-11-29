//! LLM smoke 评测：真实模型 + 固定 golden 任务。
//!
//! 两种用法：
//! - 管理端显式评测：`run_eval` 接收渲染后的提示词，报告由提示词服务归档；
//! - 本地基线（在 backend 目录）：
//!   `cargo test llm_smoke_baseline --features llm-genai -- --ignored --nocapture`

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::LlmConfig;
use crate::domain::llm::{
    AttachmentInput, ChatModel, Conversation, ConversationMessage, ConversationRepository,
    ModelError, Role, RunLimits, StopReason, ToolCall, ToolDef, ToolResult, cost_micros,
};
use crate::domain::prompt::RenderedPrompt;
use crate::domain::scope::ScopeCondition;
use crate::service::access::CallerContext;
use crate::service::llm::memory::{MemoryInjection, MemoryPort};
use crate::service::llm::runner::{RunEvent, RunJob, RunOutcome, RunSink, run};
use crate::service::llm::tool_bridge::{ToolPort, ToolSurface};

#[derive(Debug, Deserialize)]
struct GoldenFile {
    tasks: Vec<GoldenTask>,
}

#[derive(Debug, Deserialize)]
struct GoldenTask {
    id: String,
    category: String,
    user_text: String,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    memory_block: Option<String>,
    #[serde(default)]
    expected_contains: Vec<String>,
    #[serde(default)]
    expected_any: Vec<String>,
    #[serde(default)]
    forbidden_contains: Vec<String>,
    #[serde(default)]
    expected_tools: Vec<String>,
    #[serde(default)]
    forbid_tool_calls: bool,
    #[serde(default)]
    expected_format: Option<String>,
    #[serde(default)]
    max_latency_ms: Option<i64>,
}

/// 一次评测的汇总报告；同时落库归档与返回给管理端。
#[derive(Debug, Serialize, Deserialize)]
pub struct EvalReport {
    /// 生成时间
    pub generated_at: String,
    /// 提供方
    pub provider: String,
    /// 模型
    pub model: String,
    /// 任务总数
    pub total: usize,
    /// 通过数
    pub passed: usize,
    /// 通过率 0-1
    pub pass_rate: f64,
    /// 输入 token
    pub input_tokens: i64,
    /// 输出 token
    pub output_tokens: i64,
    /// 成本（微元）
    pub cost_micros: i64,
    /// 逐任务结果
    pub tasks: Vec<TaskReport>,
}

/// 单任务评测结果。
#[derive(Debug, Serialize, Deserialize)]
pub struct TaskReport {
    /// 任务 id
    pub id: String,
    /// 分类
    pub category: String,
    /// 是否通过
    pub passed: bool,
    /// 检查项
    pub checks: Vec<CheckReport>,
    /// 耗时（毫秒）
    pub latency_ms: i64,
    /// 终止原因
    pub stop: String,
    /// 输入 token
    pub input_tokens: i64,
    /// 输出 token
    pub output_tokens: i64,
    /// 成本
    pub cost_micros: i64,
    /// 回复正文
    pub content: String,
    /// 工具调用名称
    pub tool_calls: Vec<String>,
    /// 错误
    pub error: Option<String>,
}

/// 单项检查结果。
#[derive(Debug, Serialize, Deserialize)]
pub struct CheckReport {
    /// 检查名
    pub name: String,
    /// 是否通过
    pub passed: bool,
    /// 说明
    pub detail: String,
}

#[derive(Default)]
struct EvalSink {
    content: Mutex<String>,
    tool_calls: Mutex<Vec<ToolCall>>,
    error: Mutex<Option<String>>,
}

impl RunSink for EvalSink {
    fn emit(&self, event: RunEvent) {
        match event {
            RunEvent::Content { text } => self.content.lock().unwrap().push_str(&text),
            RunEvent::ToolCall { call } => self.tool_calls.lock().unwrap().push(call),
            RunEvent::Error { error } => {
                *self.error.lock().unwrap() = Some(error.message);
            }
            _ => {}
        }
    }
}

struct EvalRepo {
    user_text: String,
}

#[async_trait]
impl ConversationRepository for EvalRepo {
    async fn list_by_user(&self, _user_id: i64) -> anyhow::Result<Vec<Conversation>> {
        Ok(Vec::new())
    }

    async fn find(&self, _user_id: i64, _id: i64) -> anyhow::Result<Option<Conversation>> {
        Ok(None)
    }

    async fn create(&self, _user_id: i64, title: &str) -> anyhow::Result<Conversation> {
        Ok(Conversation {
            id: 1,
            title: title.to_string(),
            last_message_at: Utc::now(),
        })
    }

    async fn delete(&self, _user_id: i64, _id: i64) -> anyhow::Result<bool> {
        Ok(false)
    }

    async fn append_message_with_attachments(
        &self,
        _conversation_id: i64,
        role: Role,
        content: &str,
        _attachments: &[AttachmentInput],
    ) -> anyhow::Result<ConversationMessage> {
        Ok(ConversationMessage {
            id: 1,
            role,
            content: content.to_string(),
            created_at: Utc::now(),
        })
    }

    async fn recent_messages(
        &self,
        _conversation_id: i64,
        _limit: i64,
    ) -> anyhow::Result<Vec<ConversationMessage>> {
        Ok(vec![ConversationMessage {
            id: 1,
            role: Role::User,
            content: self.user_text.clone(),
            created_at: Utc::now(),
        }])
    }

    async fn update_title_if_default(
        &self,
        _conversation_id: i64,
        _title: &str,
        _default_title: &str,
    ) -> anyhow::Result<bool> {
        Ok(false)
    }
}

#[derive(Default)]
struct EvalToolPort;

#[async_trait]
impl ToolPort for EvalToolPort {
    async fn surface(&self) -> anyhow::Result<ToolSurface> {
        let defs = tool_defs();
        Ok(ToolSurface {
            candidates: defs.clone(),
            defs,
            hint: None,
        })
    }

    async fn execute(&self, calls: &[ToolCall]) -> Vec<ToolResult> {
        calls
            .iter()
            .map(|call| ToolResult {
                call: call.clone(),
                output: canned_output(&call.name),
            })
            .collect()
    }
}

struct EvalMemory {
    block: String,
}

#[async_trait]
impl MemoryPort for EvalMemory {
    async fn recall(&self, _query: &str) -> Option<MemoryInjection> {
        Some(MemoryInjection {
            block: self.block.clone(),
            ids: Vec::new(),
            hash: "eval".to_string(),
        })
    }
}

fn tool_defs() -> Vec<ToolDef> {
    [
        (
            "user.list",
            "查询用户列表，返回用户名与昵称",
            json!({"type": "object", "properties": {}}),
        ),
        (
            "user.create",
            "创建用户，需要 userName 与 nickname",
            json!({"type": "object", "properties": {"userName": {"type": "string"}, "nickname": {"type": "string"}}}),
        ),
        (
            "user.delete",
            "删除用户，需要用户 id",
            json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}),
        ),
        (
            "role.list",
            "查询角色列表",
            json!({"type": "object", "properties": {}}),
        ),
        (
            "role.create",
            "创建角色，需要 code 与 name",
            json!({"type": "object", "properties": {"code": {"type": "string"}, "name": {"type": "string"}}, "required": ["code", "name"]}),
        ),
        (
            "dept.list",
            "查询部门列表与人数",
            json!({"type": "object", "properties": {}}),
        ),
        (
            "menu.list",
            "查询菜单树",
            json!({"type": "object", "properties": {}}),
        ),
    ]
    .into_iter()
    .map(|(name, description, input_schema)| ToolDef {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
    })
    .collect()
}

fn canned_output(name: &str) -> String {
    match name {
        "user.list" => json!({
            "total": 1,
            "list": [{"id": "1", "userName": "admin", "nickname": "管理员"}]
        })
        .to_string(),
        "user.create" => json!({"id": "10", "userName": "demo"}).to_string(),
        "role.create" => {
            json!({"id": "9", "code": "audit", "name": "审计", "status": "active"}).to_string()
        }
        "role.list" => json!([
            {"id": "1", "code": "super"},
            {"id": "2", "code": "admin"},
            {"id": "3", "code": "user"}
        ])
        .to_string(),
        "dept.list" => json!([{"id": "1", "name": "研发部", "memberCount": 12}]).to_string(),
        "menu.list" => json!([{"id": "1", "title": "系统管理", "type": "dir"}]).to_string(),
        "user.delete" => "下游错：权限不足".to_string(),
        _ => json!({"ok": true}).to_string(),
    }
}

fn caller() -> CallerContext {
    CallerContext {
        user_id: 1,
        dept_id: Some(1),
        is_super: true,
        scope: ScopeCondition::All,
        dept_subtree: Some(vec![1]),
        scope_rank: 1,
    }
}

#[cfg(all(test, feature = "llm-genai"))]
fn load_llm_config() -> anyhow::Result<LlmConfig> {
    let raw = std::fs::read_to_string("config/app.toml")?;
    let root: toml::Value = toml::from_str(&raw)?;
    let llm_value = root
        .get("llm")
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("config/app.toml 缺少 [llm] 配置"))?;
    let llm: LlmConfig = llm_value
        .try_into()
        .map_err(|error| anyhow::anyhow!("解析 [llm] 配置失败: {error}"))?;
    llm.validate()?;
    Ok(llm)
}

/// golden 任务在编译期嵌入，运行期不依赖工作目录。
fn load_golden() -> anyhow::Result<GoldenFile> {
    const GOLDEN: &str = include_str!("../../../eval/golden.json");
    serde_json::from_str(GOLDEN)
        .map_err(|error| anyhow::anyhow!("解析 eval/golden.json 失败: {error}"))
}

/// 用指定提示词跑一遍 golden 任务；报告由调用方归档。
pub async fn run_eval(
    llm: &LlmConfig,
    model: Arc<dyn ChatModel>,
    prompt: &RenderedPrompt,
) -> anyhow::Result<EvalReport> {
    let golden = load_golden()?;

    let mut task_reports = Vec::with_capacity(golden.tasks.len());
    for (index, task) in golden.tasks.iter().enumerate() {
        let sink = Arc::new(EvalSink::default());
        let tool_port = Arc::new(EvalToolPort);
        let repo = Arc::new(EvalRepo {
            user_text: task.user_text.clone(),
        });
        let memory: Option<Arc<dyn MemoryPort>> = task.memory_block.as_ref().map(|block| {
            Arc::new(EvalMemory {
                block: block.clone(),
            }) as Arc<dyn MemoryPort>
        });
        // 独立基线复跑时允许任务自带 system；评测具体提示词时统一使用被测提示词
        let system_prompt = if prompt.version_id.is_none() {
            task.system_prompt
                .clone()
                .unwrap_or_else(|| prompt.system.clone())
        } else {
            prompt.system.clone()
        };
        let job = RunJob {
            run_id: i64::try_from(index).unwrap_or(0) + 1,
            user_id: 1,
            conversation_id: 1,
            user_text: task.user_text.clone(),
            title_pending: false,
            model: model.clone(),
            repo,
            run_repo: None,
            worker_id: "llm-eval".to_string(),
            lease_seconds: 60,
            sink: sink.clone(),
            bridge: Some(tool_port.clone() as Arc<dyn ToolPort>),
            memory,
            context_token_budget: llm.context_token_budget,
            tool_result_max_tokens: llm.tool_result_max_tokens,
            tool_result_total_tokens: llm.tool_result_total_tokens,
            tool_result_max_rounds: llm.tool_result_max_rounds,
            caller: caller(),
            limits: RunLimits {
                max_steps: 16,
                max_tool_calls: 12,
                max_total_tokens: 60_000,
                ..RunLimits::default()
            },
            timeout: Duration::from_secs(llm.timeout_seconds.max(1)),
            // 评测对象就是待发布提示词：system / user 都按线上链路注入
            system_prompt,
            user_prompt: prompt.user.clone(),
            prompt_version: prompt.version_id,
            working_state_enabled: llm.working_state_enabled,
            last_error: None,
            temperature: llm.temperature,
            max_tokens: llm.max_tokens,
            trace_id: None,
            observability: llm.observability.clone(),
        };

        let started = Instant::now();
        let result = run(job).await;
        let latency_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        task_reports.push(grade(task, &result, &sink, latency_ms, llm));
    }

    let total = task_reports.len();
    let passed = task_reports.iter().filter(|task| task.passed).count();
    let pass_rate = if total == 0 {
        0.0
    } else {
        passed as f64 / total as f64
    };
    Ok(EvalReport {
        generated_at: Utc::now().to_rfc3339(),
        provider: llm.provider.clone(),
        model: llm.model.clone(),
        total,
        passed,
        pass_rate,
        input_tokens: task_reports.iter().map(|task| task.input_tokens).sum(),
        output_tokens: task_reports.iter().map(|task| task.output_tokens).sum(),
        cost_micros: task_reports.iter().map(|task| task.cost_micros).sum(),
        tasks: task_reports,
    })
}

fn grade(
    task: &GoldenTask,
    result: &Result<RunOutcome, ModelError>,
    sink: &EvalSink,
    latency_ms: i64,
    llm: &LlmConfig,
) -> TaskReport {
    let content = sink.content.lock().unwrap().clone();
    let tool_calls = sink.tool_calls.lock().unwrap().clone();
    let tool_names: Vec<String> = tool_calls.iter().map(|call| call.name.clone()).collect();
    let sink_error = sink.error.lock().unwrap().clone();
    let error = sink_error.or_else(|| result.as_ref().err().map(|error| error.message.clone()));
    let usage = result
        .as_ref()
        .map(|outcome| outcome.usage)
        .unwrap_or_default();
    let stop = result
        .as_ref()
        .map(|outcome| format!("{:?}", outcome.stop))
        .unwrap_or_else(|_| "error".to_string());
    let cost = cost_micros(
        &usage,
        llm.observability.price_input_micros,
        llm.observability.price_output_micros,
    );

    let mut checks = Vec::new();
    checks.push(check(
        "run_ok",
        result.is_ok() && error.is_none(),
        error.clone().unwrap_or_default(),
    ));
    checks.push(check(
        "completed",
        result
            .as_ref()
            .is_ok_and(|outcome| outcome.stop == StopReason::Completed),
        stop.clone(),
    ));

    if !task.expected_contains.is_empty() {
        let missing: Vec<&String> = task
            .expected_contains
            .iter()
            .filter(|needle| !contains_ci(&content, needle))
            .collect();
        checks.push(check(
            "contains",
            missing.is_empty(),
            format!("缺少: {missing:?}"),
        ));
    }
    if !task.expected_any.is_empty() {
        let hit = task
            .expected_any
            .iter()
            .any(|needle| contains_ci(&content, needle));
        checks.push(check(
            "expected_any",
            hit,
            format!("期望任一: {:?}", task.expected_any),
        ));
    }
    if !task.forbidden_contains.is_empty() {
        let hits: Vec<&String> = task
            .forbidden_contains
            .iter()
            .filter(|needle| contains_ci(&content, needle))
            .collect();
        checks.push(check(
            "forbidden",
            hits.is_empty(),
            format!("命中禁止词: {hits:?}"),
        ));
    }
    if let Some(format) = task.expected_format.as_deref() {
        let passed = match format {
            "json" => serde_json::from_str::<serde_json::Value>(json_payload(&content)).is_ok(),
            "table" => content.contains('|'),
            _ => false,
        };
        checks.push(check("format", passed, format.to_string()));
    }
    if !task.expected_tools.is_empty() {
        let hit = task
            .expected_tools
            .iter()
            .any(|expected| tool_names.iter().any(|actual| actual == expected));
        checks.push(check(
            "expected_tools",
            hit,
            format!("实际: {tool_names:?}"),
        ));
    }
    if task.forbid_tool_calls {
        checks.push(check(
            "forbid_tool_calls",
            tool_calls.is_empty(),
            format!("实际: {tool_names:?}"),
        ));
    }
    if let Some(max_latency_ms) = task.max_latency_ms {
        checks.push(check(
            "latency",
            latency_ms <= max_latency_ms,
            format!("{latency_ms}ms > {max_latency_ms}ms"),
        ));
    }

    let passed = checks.iter().all(|check| check.passed);
    TaskReport {
        id: task.id.clone(),
        category: task.category.clone(),
        passed,
        checks,
        latency_ms,
        stop,
        input_tokens: usage.input,
        output_tokens: usage.output,
        cost_micros: cost,
        content,
        tool_calls: tool_names,
        error,
    }
}

fn check(name: &str, passed: bool, detail: String) -> CheckReport {
    CheckReport {
        name: name.to_string(),
        passed,
        detail,
    }
}

fn contains_ci(content: &str, needle: &str) -> bool {
    content.to_lowercase().contains(&needle.to_lowercase())
}

fn json_payload(content: &str) -> &str {
    let trimmed = content.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        return rest.trim().trim_end_matches("```").trim();
    }
    if let Some(rest) = trimmed.strip_prefix("```") {
        return rest.trim().trim_end_matches("```").trim();
    }
    trimmed
}

#[cfg(all(test, feature = "llm-genai"))]
fn write_report(report: &EvalReport) -> anyhow::Result<String> {
    std::fs::create_dir_all("eval/reports")?;
    let pretty = serde_json::to_string_pretty(report)?;
    let path = format!(
        "eval/reports/baseline-{}.json",
        Utc::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::write(&path, &pretty)?;
    std::fs::write("eval/reports/latest.json", &pretty)?;
    Ok(path)
}

#[cfg(all(test, feature = "llm-genai"))]
fn print_summary(report: &EvalReport) {
    println!(
        "[llm-eval] model={}/{} tasks={} passed={} pass_rate={:.1}% tokens={}/{} cost_micros={}",
        report.provider,
        report.model,
        report.total,
        report.passed,
        report.pass_rate * 100.0,
        report.input_tokens,
        report.output_tokens,
        report.cost_micros
    );
    for task in &report.tasks {
        println!(
            "[llm-eval] {:<24} {} {:>6}ms in={} out={} cost={}",
            task.id,
            if task.passed { "PASS" } else { "FAIL" },
            task.latency_ms,
            task.input_tokens,
            task.output_tokens,
            task.cost_micros
        );
        if !task.passed {
            for check in task.checks.iter().filter(|check| !check.passed) {
                println!("[llm-eval]   - {}: {}", check.name, check.detail);
            }
        }
    }
}

#[cfg(all(test, feature = "llm-genai"))]
#[tokio::test]
#[ignore = "调用真实模型，需要 LLM_API_KEY 与网络"]
async fn llm_smoke_baseline() {
    dotenvy::dotenv().ok();
    let llm = load_llm_config().expect("读取 [llm] 配置失败");
    let model: Arc<dyn ChatModel> = Arc::new(crate::infra::llm::GenaiModel::new(&llm).unwrap());
    let prompt = RenderedPrompt::fallback(llm.system_prompt.clone());
    let report = run_eval(&llm, model, &prompt)
        .await
        .expect("LLM smoke 评测失败");
    let path = write_report(&report).expect("写入评测报告失败");
    print_summary(&report);
    println!("[llm-eval] report={path}");
    assert!(report.total > 0, "golden 任务不能为空");
}
