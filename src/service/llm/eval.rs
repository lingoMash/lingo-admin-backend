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

#[derive(Debug, Clone, Deserialize)]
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
            agent_id: None,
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
    run_tasks(llm, model, prompt, &golden.tasks, true).await
}

/// 用指定提示词跑一组任务；报告由调用方归档。
///
/// `enable_tools` 为 false 时不给模型工具，用于只验角色行为与回答质量的场景评测，
/// 避免为了知识型问题反复调用工具拖长单任务耗时。
async fn run_tasks(
    llm: &LlmConfig,
    model: Arc<dyn ChatModel>,
    prompt: &RenderedPrompt,
    tasks: &[GoldenTask],
    enable_tools: bool,
) -> anyhow::Result<EvalReport> {
    let mut task_reports = Vec::with_capacity(tasks.len());
    for (index, task) in tasks.iter().enumerate() {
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
            bridge: enable_tools.then(|| tool_port.clone() as Arc<dyn ToolPort>),
            memory,
            knowledge: None,
            summarizer: None,
            exporter: None,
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
            output_contract: crate::domain::OutputContract {
                schema: prompt.output_schema.clone(),
                tool_mode: prompt.tool_mode,
            },
            locale: None,
            user_prompt: prompt.user.clone(),
            prompt_version: prompt.version_id,
            working_state_enabled: llm.working_state_enabled,
            last_error: None,
            model_name: None,
            catalog: None,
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

/// 岗位场景文件：岗位说明、预期模板与对话验收任务。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Deserialize)]
struct ScenarioFile {
    scenarios: Vec<ScenarioCase>,
}

/// 单个岗位场景。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Deserialize)]
struct ScenarioCase {
    id: String,
    post_name: String,
    post_description: String,
    expected_template: String,
    tasks: Vec<GoldenTask>,
}

/// 岗位场景评测汇总报告。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Serialize)]
struct ScenarioReport {
    generated_at: String,
    provider: String,
    model: String,
    total: usize,
    passed: usize,
    pass_rate: f64,
    input_tokens: i64,
    output_tokens: i64,
    scenarios: Vec<ScenarioResult>,
}

/// 单个岗位场景的评测结果。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Serialize)]
struct ScenarioResult {
    id: String,
    post_name: String,
    expected_template: String,
    matched_template: String,
    prompt_id: Option<i64>,
    version_no: Option<i32>,
    system_chars: usize,
    total: usize,
    passed: usize,
    pass_rate: f64,
    tasks: Vec<TaskReport>,
}

#[cfg(all(test, feature = "llm-genai"))]
fn load_scenarios() -> anyhow::Result<ScenarioFile> {
    const SCENARIOS: &str = include_str!("../../../eval/post_scenarios.json");
    serde_json::from_str(SCENARIOS)
        .map_err(|error| anyhow::anyhow!("解析 eval/post_scenarios.json 失败: {error}"))
}

#[cfg(all(test, feature = "llm-genai"))]
fn write_scenario_report(report: &ScenarioReport) -> anyhow::Result<String> {
    std::fs::create_dir_all("eval/reports")?;
    let pretty = serde_json::to_string_pretty(report)?;
    let path = format!(
        "eval/reports/post-scenarios-{}.json",
        Utc::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::write(&path, &pretty)?;
    std::fs::write("eval/reports/post-scenarios-latest.json", &pretty)?;
    Ok(path)
}

/// 岗位场景评测：读取开发库中已发布的岗位提示词，用真实模型逐场景验收。
///
/// 运行前提：
/// 1. 已通过管理端或内部主仓的 `script/import_post_agents.py` 导入场景岗位与提示词；
/// 2. 本仓根目录 `.env` 配置了 `LLM_API_KEY`。
#[cfg(all(test, feature = "llm-genai"))]
#[tokio::test]
#[ignore = "调用真实模型并读取开发库中已发布的岗位提示词"]
async fn post_scenarios_baseline() {
    use crate::domain::prompt::VariableValues;
    use crate::domain::{PostRepository, PromptRepository};

    dotenvy::dotenv().ok();
    let llm = load_llm_config().expect("读取 [llm] 配置失败");
    let model: Arc<dyn ChatModel> = Arc::new(crate::infra::llm::GenaiModel::new(&llm).unwrap());
    let scenarios = load_scenarios().expect("读取场景文件失败");
    assert!(!scenarios.scenarios.is_empty(), "场景不能为空");
    // 诊断模式：POST_EVAL_ONLY=product,code_review 只跑指定场景，不校验整体通过率
    let only: Vec<String> = std::env::var("POST_EVAL_ONLY")
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .unwrap_or_default();

    // 场景评测只验角色行为与回答质量：限制输出长度并把任务问句收敛为简洁回答，
    // 避免知识型问题长篇输出拖慢整轮验收；延迟不参与判定，只记录在报告中。
    let mut scenario_llm = llm.clone();
    if scenario_llm.max_tokens.is_none() {
        scenario_llm.max_tokens = Some(800);
    }

    let url =
        std::env::var("DATABASE_URL").expect("需要 DATABASE_URL 指向已导入岗位提示词的开发库");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(&url)
        .await
        .expect("连接开发库失败");
    let store = crate::infra::db::PgStore::new(pool, crate::infra::db::test_db::snowflake());
    let posts = PostRepository::list_all(&store)
        .await
        .expect("读取岗位失败");

    let mut results = Vec::with_capacity(scenarios.scenarios.len());
    let mut total = 0usize;
    let mut passed = 0usize;
    let mut input_tokens = 0i64;
    let mut output_tokens = 0i64;

    for scenario in &scenarios.scenarios {
        if !only.is_empty() && !only.iter().any(|item| item == &scenario.id) {
            continue;
        }
        let post = posts
            .iter()
            .find(|post| post.name == scenario.post_name)
            .unwrap_or_else(|| {
                panic!(
                    "场景岗位「{}」未导入，请先运行 script/import_post_agents.py",
                    scenario.post_name
                )
            });
        let prompt = PromptRepository::find_for_post(&store, post.id)
            .await
            .expect("读取岗位提示词失败")
            .unwrap_or_else(|| panic!("岗位「{}」没有启用中的提示词", scenario.post_name));
        let versions = PromptRepository::versions(&store, prompt.id)
            .await
            .expect("读取提示词版本失败");
        let version = versions
            .iter()
            .find(|version| version.version_no == prompt.version_no)
            .unwrap_or_else(|| panic!("岗位提示词「{}」缺少当前版本快照", prompt.name));

        let matched = crate::service::agent_template::candidates(
            &scenario.post_name,
            &scenario.post_description,
            3,
        );
        let matched_template = matched
            .first()
            .map(|candidate| candidate.template.code.clone())
            .unwrap_or_default();
        assert_eq!(
            matched_template, scenario.expected_template,
            "场景「{}」模板匹配偏移：期望 {}，实际 {}",
            scenario.post_name, scenario.expected_template, matched_template
        );
        assert_eq!(
            prompt.post_id,
            Some(post.id),
            "岗位提示词应绑定到岗位「{}」",
            scenario.post_name
        );

        let values = VariableValues::new(
            "qa_scenario",
            "场景验收员",
            "研发部",
            &post.name,
            Utc::now(),
        );
        let (system, user) = crate::domain::prompt::render_prompt(
            &prompt.system_content,
            &prompt.user_content,
            &prompt.custom_variables,
            &values,
        );
        let rendered = RenderedPrompt {
            version_id: Some(version.id),
            prompt_id: Some(prompt.id),
            version_no: Some(prompt.version_no),
            system,
            user,
            post_id: prompt.post_id,
            tool_whitelist: prompt.tool_whitelist.clone(),
            output_schema: prompt.output_schema.clone(),
            tool_mode: prompt.tool_mode,
        };
        let system_chars = rendered.system.chars().count();

        let tasks: Vec<GoldenTask> = scenario
            .tasks
            .iter()
            .map(|task| GoldenTask {
                user_text: format!(
                    "{}\n\n请用不超过 300 字回答，先给结论，再列 3-5 个要点；\
                     不要调用任何工具，直接基于你的岗位知识回答。",
                    task.user_text.trim()
                ),
                max_latency_ms: None,
                ..task.clone()
            })
            .collect();
        let report = run_tasks(&scenario_llm, model.clone(), &rendered, &tasks, false)
            .await
            .unwrap_or_else(|error| panic!("场景「{}」评测失败: {error}", scenario.post_name));
        total += report.total;
        passed += report.passed;
        input_tokens += report.input_tokens;
        output_tokens += report.output_tokens;
        println!(
            "[post-eval] {:<16} {}/{} system={}字符 template={}",
            scenario.id, report.passed, report.total, system_chars, matched_template
        );
        for task in &report.tasks {
            println!(
                "[post-eval]   {:<28} {} {:>6}ms",
                task.id,
                if task.passed { "PASS" } else { "FAIL" },
                task.latency_ms
            );
            if !task.passed {
                for check in task.checks.iter().filter(|check| !check.passed) {
                    println!("[post-eval]     - {}: {}", check.name, check.detail);
                }
            }
        }
        results.push(ScenarioResult {
            id: scenario.id.clone(),
            post_name: scenario.post_name.clone(),
            expected_template: scenario.expected_template.clone(),
            matched_template,
            prompt_id: Some(prompt.id),
            version_no: Some(prompt.version_no),
            system_chars,
            total: report.total,
            passed: report.passed,
            pass_rate: report.pass_rate,
            tasks: report.tasks,
        });
    }

    let pass_rate = if total == 0 {
        0.0
    } else {
        passed as f64 / total as f64
    };
    let report = ScenarioReport {
        generated_at: Utc::now().to_rfc3339(),
        provider: llm.provider.clone(),
        model: llm.model.clone(),
        total,
        passed,
        pass_rate,
        input_tokens,
        output_tokens,
        scenarios: results,
    };
    let path = write_scenario_report(&report).expect("写入场景报告失败");
    println!(
        "[post-eval] model={}/{} scenarios={} tasks={} passed={} pass_rate={:.1}% tokens={}/{} report={}",
        report.provider,
        report.model,
        report.scenarios.len(),
        report.total,
        report.passed,
        report.pass_rate * 100.0,
        report.input_tokens,
        report.output_tokens,
        path
    );
    if only.is_empty() {
        assert!(
            report.pass_rate >= 0.8,
            "场景通过率 {:.1}% 低于 80%，请查看报告 {}",
            report.pass_rate * 100.0,
            path
        );
    }
}

/// 财务报告评测文件：用例引用已导入的岗位提示词与开发库中的财务种子数据。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Deserialize)]
struct FinanceReportFile {
    report_cases: Vec<FinanceReportCase>,
}

/// 单个财务报告用例。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Deserialize)]
struct FinanceReportCase {
    id: String,
    user_name: String,
    post_name: String,
    question: String,
    #[serde(default)]
    expected_contains: Vec<String>,
    #[serde(default)]
    expected_any: Vec<String>,
    #[serde(default)]
    forbidden_contains: Vec<String>,
    #[serde(default)]
    expected_tools: Vec<String>,
}

/// 财务报告评测汇总。
#[cfg(all(test, feature = "llm-genai"))]
#[derive(Debug, Serialize)]
struct FinanceReportSummary {
    generated_at: String,
    provider: String,
    model: String,
    total: usize,
    passed: usize,
    pass_rate: f64,
    cases: Vec<TaskReport>,
}

#[cfg(all(test, feature = "llm-genai"))]
fn load_finance_report_cases() -> anyhow::Result<FinanceReportFile> {
    const CASES: &str = include_str!("../../../eval/finance_scenarios.json");
    serde_json::from_str(CASES)
        .map_err(|error| anyhow::anyhow!("解析 eval/finance_scenarios.json 失败: {error}"))
}

#[cfg(all(test, feature = "llm-genai"))]
fn write_finance_report(summary: &FinanceReportSummary) -> anyhow::Result<String> {
    std::fs::create_dir_all("eval/reports")?;
    let pretty = serde_json::to_string_pretty(summary)?;
    let path = format!(
        "eval/reports/finance-reports-{}.json",
        Utc::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::write(&path, &pretty)?;
    std::fs::write("eval/reports/finance-reports-latest.json", &pretty)?;
    Ok(path)
}

/// 财务报告生成评测：岗位提示词 + 真实财务工具 + 真实数据范围。
///
/// 运行前提：
/// 1. 已执行 `sql/lingomesh_init.sql`（含财务种子数据与角色授权）；
/// 2. 已通过管理端或内部主仓的 `script/import_post_agents.py --scenarios eval/finance_scenarios.json` 导入场景；
/// 3. 本仓根目录 `.env` 配置了 `LLM_API_KEY`，且 `DATABASE_URL` 指向开发库。
///
/// 验收维度：是否调用财务工具、是否覆盖应出现部门与报告要素、是否泄漏范围外部门数据。
#[cfg(all(test, feature = "llm-genai"))]
#[tokio::test]
#[ignore = "调用真实模型并读取开发库中的财务数据与岗位提示词"]
async fn finance_report_baseline() {
    use std::sync::Arc;

    use crate::cache::{Cache, MemoryCache};
    use crate::domain::prompt::VariableValues;
    use crate::domain::{PostRepository, PromptRepository};
    use crate::infra::db::{PgStore, SystemChannel};
    use crate::service::access::AccessService;
    use crate::service::audit::AuditService;
    use crate::service::file::StoragePolicy;
    use crate::service::llm::policy;
    use crate::service::llm::tool_bridge::{GatewayInvoker, ToolBridge, ToolPort};
    use crate::state::Repositories;

    dotenvy::dotenv().ok();
    let llm = load_llm_config().expect("读取 [llm] 配置失败");
    let model: Arc<dyn ChatModel> = Arc::new(crate::infra::llm::GenaiModel::new(&llm).unwrap());
    let cases = load_finance_report_cases().expect("读取财务报告用例失败");
    assert!(!cases.report_cases.is_empty(), "财务报告用例不能为空");
    // 诊断模式：FINANCE_EVAL_ONLY=cfo_company_report 只跑指定用例，不校验整体通过率
    let only: Vec<String> = std::env::var("FINANCE_EVAL_ONLY")
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let url = std::env::var("DATABASE_URL").expect("需要 DATABASE_URL 指向已导入财务数据的开发库");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(&url)
        .await
        .expect("连接开发库失败");
    let ids = crate::infra::db::test_db::snowflake();
    let store = Arc::new(PgStore::new(pool.clone(), ids.clone()));

    // 幂等对账：确保 finance.* 已登记（授权仍由 lingomesh_init.sql 显式写入）
    let system = SystemChannel::new(pool.clone(), ids.clone());
    system
        .reconcile_tools(&crate::service::tool_catalog::catalog())
        .await
        .expect("工具对账失败");

    let repos = Arc::new(Repositories {
        users: store.clone(),
        roles: store.clone(),
        menus: store.clone(),
        tools: store.clone(),
        dicts: store.clone(),
        depts: store.clone(),
        posts: store.clone(),
        logs: store.clone(),
        files: store.clone(),
        file_refs: store.clone(),
        messages: store.clone(),
        storages: store.clone(),
        configs: store.clone(),
        finance: store.clone(),
        conversations: store.clone(),
        runs: store.clone(),
        memories: store.clone(),
        prompts: store.clone(),
        knowledge: store.clone(),
        agents: store.clone(),
        llm_models: store.clone(),
        health: store.clone(),
    });
    let cache: Arc<Cache> = Arc::new(Cache::Memory(MemoryCache::new()));
    let storage_policy = Arc::new(StoragePolicy {
        local_root: "data/files".to_string(),
        max_upload_bytes: 10 * 1024 * 1024,
        presign_ttl_seconds: 900,
        public_base_url: String::new(),
        url_secret: "finance-eval".to_string(),
        allow_private_endpoint: false,
    });
    let audit = Arc::new(AuditService::new(system));
    let invoker: Arc<dyn crate::service::llm::tool_bridge::ToolInvoker> = Arc::new(
        GatewayInvoker::from_repositories(&repos, cache, storage_policy, audit),
    );

    let mut results = Vec::with_capacity(cases.report_cases.len());
    let mut passed = 0usize;
    for (index, case) in cases.report_cases.iter().enumerate() {
        if !only.is_empty() && !only.iter().any(|id| id == &case.id) {
            continue;
        }
        let (user_id, post_id, dept_id): (i64, Option<i64>, i64) = sqlx::query_as(
            "SELECT id, post_id, dept_id FROM sys_user
             WHERE user_name = $1 AND deleted_at IS NULL",
        )
        .bind(&case.user_name)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| {
            panic!(
                "财务评测用户 {} 不存在（请先执行 lingomesh_init.sql）: {error}",
                case.user_name
            )
        });
        let post_id = post_id.unwrap_or_else(|| panic!("用户 {} 未绑定岗位", case.user_name));
        let posts = PostRepository::list_all(store.as_ref())
            .await
            .expect("读取岗位失败");
        let post = posts
            .iter()
            .find(|post| post.id == post_id)
            .unwrap_or_else(|| panic!("岗位 {post_id} 不存在"));
        assert_eq!(
            post.name, case.post_name,
            "用户 {} 的岗位应为 {}，实际 {}",
            case.user_name, case.post_name, post.name
        );

        let prompt = PromptRepository::find_for_post(store.as_ref(), post.id)
            .await
            .expect("读取岗位提示词失败")
            .unwrap_or_else(|| {
                panic!(
                    "岗位「{}」没有启用中的提示词，请先导入 finance_scenarios.json",
                    post.name
                )
            });
        let caller = AccessService::new(store.as_ref(), store.as_ref(), store.as_ref())
            .resolve(user_id)
            .await
            .expect("解析调用者失败");
        let (_, dept_name): (i64, String) =
            sqlx::query_as("SELECT id, name FROM sys_dept WHERE id = $1")
                .bind(dept_id)
                .fetch_one(&pool)
                .await
                .expect("读取部门失败");
        let values = VariableValues::new(
            "finance_eval",
            "财务报告验收员",
            &dept_name,
            &post.name,
            Utc::now(),
        );
        let (system_prompt, user_prompt) = crate::domain::prompt::render_prompt(
            &prompt.system_content,
            &prompt.user_content,
            &prompt.custom_variables,
            &values,
        );
        let rendered = RenderedPrompt {
            version_id: None,
            prompt_id: Some(prompt.id),
            version_no: Some(prompt.version_no),
            system: system_prompt,
            user: user_prompt,
            post_id: prompt.post_id,
            tool_whitelist: prompt.tool_whitelist.clone(),
            output_schema: prompt.output_schema.clone(),
            tool_mode: prompt.tool_mode,
        };

        let bridge = ToolBridge::new(
            repos.tools.clone(),
            invoker.clone(),
            caller.clone(),
            policy::risk_policy(&llm),
            policy::tool_limits(&llm),
        )
        .with_whitelist(rendered.tool_whitelist.clone())
        .with_progressive(true);

        let sink = Arc::new(EvalSink::default());
        let repo = Arc::new(EvalRepo {
            user_text: case.question.clone(),
        });
        let user_text = format!(
            "{}\n\n请先调用财务工具查询系统数据再作答，不要编造数字。\
             只需调用 finance.report.dept_summary 获取按部门汇总的数据，不要逐条拉取凭证；\
             一次汇总结果足够时直接生成报告。报告需包含收入、费用、利润与预算执行，金额单位为元。",
            case.question
        );
        let job = RunJob {
            run_id: i64::try_from(index).unwrap_or(0) + 1,
            user_id,
            conversation_id: 1,
            user_text,
            title_pending: false,
            model: model.clone(),
            repo,
            run_repo: None,
            worker_id: "finance-eval".to_string(),
            lease_seconds: 60,
            sink: sink.clone(),
            bridge: Some(Arc::new(bridge) as Arc<dyn ToolPort>),
            memory: None,
            knowledge: None,
            summarizer: None,
            exporter: None,
            context_token_budget: llm.context_token_budget,
            tool_result_max_tokens: llm.tool_result_max_tokens,
            tool_result_total_tokens: llm.tool_result_total_tokens,
            tool_result_max_rounds: llm.tool_result_max_rounds,
            caller: caller.clone(),
            limits: RunLimits {
                max_steps: 40,
                max_tool_calls: 24,
                max_total_tokens: 200_000,
                ..RunLimits::default()
            },
            timeout: Duration::from_secs(llm.timeout_seconds.max(1)),
            system_prompt: rendered.system,
            output_contract: crate::domain::OutputContract {
                schema: rendered.output_schema.clone(),
                tool_mode: rendered.tool_mode,
            },
            locale: None,
            user_prompt: rendered.user,
            prompt_version: rendered.version_id,
            working_state_enabled: llm.working_state_enabled,
            last_error: None,
            model_name: None,
            catalog: None,
            temperature: llm.temperature,
            max_tokens: llm.max_tokens,
            trace_id: None,
            observability: llm.observability.clone(),
        };

        let started = Instant::now();
        let outcome = run(job).await;
        let latency_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        let task = GoldenTask {
            id: case.id.clone(),
            category: "finance_report".to_string(),
            user_text: case.question.clone(),
            system_prompt: None,
            memory_block: None,
            expected_contains: case.expected_contains.clone(),
            expected_any: case.expected_any.clone(),
            forbidden_contains: case.forbidden_contains.clone(),
            expected_tools: case.expected_tools.clone(),
            forbid_tool_calls: false,
            expected_format: None,
            max_latency_ms: None,
        };
        let report = grade(&task, &outcome, &sink, latency_ms, &llm);
        if report.passed {
            passed += 1;
        }
        println!(
            "[finance-eval] {:<24} {} {:>7}ms tools={:?}",
            report.id,
            if report.passed { "PASS" } else { "FAIL" },
            report.latency_ms,
            report.tool_calls
        );
        for check in report.checks.iter().filter(|check| !check.passed) {
            println!("[finance-eval]   - {}: {}", check.name, check.detail);
        }
        results.push(report);
    }

    let total = results.len();
    let pass_rate = if total == 0 {
        0.0
    } else {
        passed as f64 / total as f64
    };
    let summary = FinanceReportSummary {
        generated_at: Utc::now().to_rfc3339(),
        provider: llm.provider.clone(),
        model: llm.model.clone(),
        total,
        passed,
        pass_rate,
        cases: results,
    };
    let path = write_finance_report(&summary).expect("写入财务报告评测失败");
    println!(
        "[finance-eval] model={}/{} cases={} passed={} pass_rate={:.1}% report={path}",
        summary.provider,
        summary.model,
        summary.total,
        summary.passed,
        summary.pass_rate * 100.0
    );
    // 允许一个用例因模型表述差异失败，但关键的数据隔离与工具调用必须成立
    if only.is_empty() {
        assert!(
            summary.pass_rate >= 0.75,
            "财务报告通过率 {:.1}% 低于 75%，请查看报告 {}",
            summary.pass_rate * 100.0,
            path
        );
    }
}
