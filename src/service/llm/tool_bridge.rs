//! 工具桥：暴露面过滤、调用归一化、并发/串行执行、超时与结果截断。
//!
//! 只负责编排；授权、`input_schema` 二次校验、数据范围注入与审计全部由
//! [`crate::service::tool_gateway::ToolGateway`] 完成，编排层不绕过网关直调 service。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures_util::stream::{self, StreamExt};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::OwnedMutexGuard;

use crate::cache::Cache;
use crate::domain::llm::{
    MemoryKind, MemoryScopeKind, MemorySource, RiskPolicy, ToolCall, ToolDef, ToolResult, ToolRisk,
    classify_risk, exposed_tools,
};
use crate::domain::{
    ConfigRepository, DeptRepository, DictRepository, FileReferenceGuard, FileRepository,
    LogRepository, MenuRepository, PostRepository, RoleRepository, StorageRepository, Tool,
    ToolRepository, UserRepository,
};
use crate::error::AppError;
use crate::service::access::CallerContext;
use crate::service::audit::AuditService;
use crate::service::file::StoragePolicy;
use crate::service::llm::memory::{MEMORY_SAVE_TOOL, MemoryInput, MemoryWriter, save_tool_def};
use crate::service::llm::policy::ToolLimits;
use crate::service::tool_gateway::ToolGateway;
use crate::state::AppState;

/// 一次工具调用的执行入口：生产实现走网关，测试可替换为内存桩。
#[async_trait]
pub trait ToolInvoker: Send + Sync {
    /// 调用一个工具；授权与参数校验由实现方保证。
    async fn invoke(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError>;
}

/// 网关执行器：每次调用构造 `ToolGateway`，复用其授权、校验、数据范围与审计。
pub struct GatewayInvoker {
    tools: Arc<dyn ToolRepository>,
    users: Arc<dyn UserRepository>,
    roles: Arc<dyn RoleRepository>,
    menus: Arc<dyn MenuRepository>,
    depts: Arc<dyn DeptRepository>,
    posts: Arc<dyn PostRepository>,
    dicts: Arc<dyn DictRepository>,
    logs: Arc<dyn LogRepository>,
    files: Arc<dyn FileRepository>,
    file_refs: Arc<dyn FileReferenceGuard>,
    storages: Arc<dyn StorageRepository>,
    configs: Arc<dyn ConfigRepository>,
    cache: Arc<Cache>,
    storage_policy: Arc<StoragePolicy>,
    audit: Arc<AuditService>,
}

impl GatewayInvoker {
    /// 从装配根取用同一批仓储与基础设施。
    pub fn from_state(state: &AppState) -> Self {
        Self {
            tools: state.repos.tools.clone(),
            users: state.repos.users.clone(),
            roles: state.repos.roles.clone(),
            menus: state.repos.menus.clone(),
            depts: state.repos.depts.clone(),
            posts: state.repos.posts.clone(),
            dicts: state.repos.dicts.clone(),
            logs: state.repos.logs.clone(),
            files: state.repos.files.clone(),
            file_refs: state.repos.file_refs.clone(),
            storages: state.repos.storages.clone(),
            configs: state.repos.configs.clone(),
            cache: state.cache.clone(),
            storage_policy: state.storage_policy.clone(),
            audit: state.audit.clone(),
        }
    }
}

#[async_trait]
impl ToolInvoker for GatewayInvoker {
    async fn invoke(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        let gateway = ToolGateway {
            tools: self.tools.as_ref(),
            users: self.users.as_ref(),
            roles: self.roles.as_ref(),
            menus: self.menus.as_ref(),
            depts: self.depts.as_ref(),
            posts: self.posts.as_ref(),
            dicts: self.dicts.as_ref(),
            logs: self.logs.as_ref(),
            files: self.files.as_ref(),
            file_refs: self.file_refs.as_ref(),
            storages: self.storages.as_ref(),
            configs: self.configs.as_ref(),
            cache: self.cache.as_ref(),
            storage_policy: self.storage_policy.as_ref(),
            audit: self.audit.as_ref(),
        };
        gateway.invoke(caller, name, params).await
    }
}

/// 工具桥的执行端口：runner 只依赖该接口，测试可替换为轻量桩。
#[async_trait]
pub trait ToolPort: Send + Sync {
    /// 模型可见的工具定义。
    async fn exposed(&self) -> anyhow::Result<Vec<ToolDef>>;
    /// 执行一批工具调用，结果与输入同序。
    async fn execute(&self, calls: &[ToolCall]) -> Vec<ToolResult>;
}

/// 单 run 的工具桥：绑定调用者、风险策略与执行边界。
pub struct ToolBridge {
    tools: Arc<dyn ToolRepository>,
    invoker: Arc<dyn ToolInvoker>,
    caller: CallerContext,
    risk: RiskPolicy,
    limits: ToolLimits,
    /// 内置记忆写入端口；未开启记忆时为空，模型看不到 `memory.save`
    memory: Option<Arc<dyn MemoryWriter>>,
    /// 写工具按工具名串行；只在当前 run 内生效
    write_locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl ToolBridge {
    /// 绑定依赖与调用者。
    pub fn new(
        tools: Arc<dyn ToolRepository>,
        invoker: Arc<dyn ToolInvoker>,
        caller: CallerContext,
        risk: RiskPolicy,
        limits: ToolLimits,
    ) -> Self {
        Self {
            tools,
            invoker,
            caller,
            risk,
            limits,
            memory: None,
            write_locks: Mutex::new(HashMap::new()),
        }
    }

    /// 挂载内置记忆工具：仅在记忆启用时由装配层调用。
    pub fn with_memory(mut self, memory: Arc<dyn MemoryWriter>) -> Self {
        self.memory = Some(memory);
        self
    }

    /// 在给定工具集合上应用暴露面与风险策略，并追加内置记忆工具。
    pub fn exposed_of(&self, tools: &[Tool]) -> Vec<ToolDef> {
        let mut defs = exposed_tools(tools, self.caller.is_super, &self.risk);
        if self.memory.is_some() {
            defs.push(save_tool_def());
        }
        defs
    }

    /// 单次调用：归一化 → 暴露判定 → 写串行 → 超时 → 截断。
    async fn execute_one(&self, allowed: &HashSet<String>, raw: ToolCall) -> ToolResult {
        let name = raw.name.trim().to_string();
        if name.is_empty() {
            return failure(raw, "参数错：工具名缺失");
        }
        if !allowed.contains(&name) {
            // 越权与高危工具都不进入网关：模型看不到，也不允许执行
            return failure(raw, "工具不可用：未向模型暴露");
        }
        let arguments = match normalize_arguments(&raw.arguments) {
            Ok(arguments) => arguments,
            Err(message) => return failure(raw, message),
        };
        let call = ToolCall {
            name: name.clone(),
            arguments: arguments.clone(),
            ..raw
        };

        // 内置记忆工具不经业务网关：直接写记忆仓储，仍按写工具串行与超时
        if name == MEMORY_SAVE_TOOL {
            return self.execute_memory(call, &arguments).await;
        }

        // 同一 run 内写工具按工具名串行，读工具完全并发
        let _guard = self.write_guard(&name).await;

        let invoked = tokio::time::timeout(
            self.limits.timeout,
            self.invoker.invoke(&self.caller, &name, &arguments),
        )
        .await;

        match invoked {
            Err(_) => failure(call, "超时：工具执行超时"),
            Ok(Ok(value)) => {
                let output = truncate_output(render_value(value), self.limits.max_result_bytes);
                ToolResult { call, output }
            }
            Ok(Err(error)) => {
                let message = format!("{}：{}", error_label(&error), error_message(&error));
                failure(call, message)
            }
        }
    }

    /// 内置记忆工具：解析参数后直接写入，参数错误直接回填给模型。
    async fn execute_memory(&self, call: ToolCall, arguments: &Value) -> ToolResult {
        let Some(memory) = self.memory.clone() else {
            return failure(call, "工具不可用：未向模型暴露");
        };
        let content = arguments
            .get("content")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if content.is_empty() {
            return failure(call, "参数错：content 不能为空");
        }
        let kind = match arguments.get("kind").and_then(Value::as_str) {
            Some("preference") => MemoryKind::Preference,
            _ => MemoryKind::Fact,
        };
        let scope = match arguments.get("scope").and_then(Value::as_str) {
            Some("conversation") => MemoryScopeKind::Conversation,
            _ => MemoryScopeKind::User,
        };
        let importance = arguments
            .get("importance")
            .and_then(Value::as_u64)
            .map(|value| value.clamp(1, 5) as u8)
            .unwrap_or(3);
        // explicit 只能由服务端按用户消息识别；模型只可声明推断
        let source = match arguments.get("source").and_then(Value::as_str) {
            Some("inferred") => MemorySource::Inferred,
            _ => MemorySource::Tool,
        };
        let input = MemoryInput {
            content: content.to_string(),
            kind,
            scope,
            importance,
            source,
        };

        let _guard = self.write_guard(MEMORY_SAVE_TOOL).await;
        match tokio::time::timeout(self.limits.timeout, memory.save(input)).await {
            Err(_) => failure(call, "超时：工具执行超时"),
            Ok(Ok(record)) => ToolResult {
                call,
                output: render_value(json!({
                    "saved": true,
                    "memoryId": record.id.to_string(),
                })),
            },
            Ok(Err(error)) => failure(call, format!("下游错：{error}")),
        }
    }

    /// 非只读工具获取按名字串行的独占锁；只读返回 None。
    async fn write_guard(&self, name: &str) -> Option<OwnedMutexGuard<()>> {
        if classify_risk(name) == ToolRisk::ReadOnly {
            return None;
        }
        let lock = {
            // 锁中毒说明上次持锁线程 panic；写锁表只是名字到互斥量的映射，取回内层数据即可继续
            let mut locks = self
                .write_locks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            locks
                .entry(name.to_string())
                .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                .clone()
        };
        Some(lock.lock_owned().await)
    }
}

#[async_trait]
impl ToolPort for ToolBridge {
    /// 模型可见的工具定义：授权集合 ∩ 暴露面 ∩ 风险策略，再追加内置工具。
    async fn exposed(&self) -> anyhow::Result<Vec<ToolDef>> {
        let tools = if self.caller.is_super {
            self.tools.list_registered().await?
        } else {
            self.tools.list_for_user(self.caller.user_id).await?
        };
        Ok(self.exposed_of(&tools))
    }

    /// 执行一批工具调用，返回与输入同序的结果。
    async fn execute(&self, calls: &[ToolCall]) -> Vec<ToolResult> {
        if calls.is_empty() {
            return Vec::new();
        }
        let allowed: HashSet<String> = match self.exposed().await {
            Ok(tools) => tools.into_iter().map(|tool| tool.name).collect(),
            Err(error) => {
                tracing::warn!(error = %error, "工具暴露集合读取失败");
                return calls
                    .iter()
                    .cloned()
                    .map(|call| ToolResult {
                        call,
                        output: "工具不可用：暴露集合读取失败".to_string(),
                    })
                    .collect();
            }
        };

        let concurrency = self.limits.concurrency.max(1);
        let allowed = Arc::new(allowed);
        let mut results: Vec<(usize, ToolResult)> = stream::iter(calls.iter().cloned().enumerate())
            .map(|(index, call)| {
                let allowed = allowed.clone();
                async move {
                    let result = self.execute_one(&allowed, call).await;
                    (index, result)
                }
            })
            .buffer_unordered(concurrency)
            .collect()
            .await;
        results.sort_by_key(|(index, _)| *index);
        results.into_iter().map(|(_, result)| result).collect()
    }
}

/// 参数归一化：`null` / 空串视为无参对象；字符串尝试解析 JSON；必须是对象。
fn normalize_arguments(value: &Value) -> Result<Value, String> {
    match value {
        Value::Null => Ok(Value::Object(Map::new())),
        Value::Object(_) => Ok(value.clone()),
        Value::String(text) if text.trim().is_empty() => Ok(Value::Object(Map::new())),
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(parsed @ Value::Object(_)) => Ok(parsed),
            Ok(_) => Err("参数错：工具参数必须是对象".to_string()),
            Err(_) => Err("参数错：工具参数不是合法 JSON".to_string()),
        },
        _ => Err("参数错：工具参数必须是对象".to_string()),
    }
}

/// 结果转文本：字符串原样保留，其余序列化为 JSON。
fn render_value(value: Value) -> String {
    match value {
        Value::String(text) => text,
        other => serde_json::to_string(&other).unwrap_or_else(|_| other.to_string()),
    }
}

/// 按字节上限保留首尾、省略中间，并标注原始长度。
///
/// 先做字节级安全截断，后续上下文层还会按 token 做 head + tail 剪枝；
/// 这里保留尾部，避免长结果的关键结论在入库前就被丢掉。
fn truncate_output(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let original = text.len();
    let head_bytes = (max_bytes * 2 / 3).max(1);
    let tail_bytes = max_bytes.saturating_sub(head_bytes);
    let head_end = floor_char_boundary(&text, head_bytes);
    let tail_start = ceil_char_boundary(&text, original.saturating_sub(tail_bytes));
    let omitted = tail_start.saturating_sub(head_end);
    format!(
        "{}\n（结果过大，已省略中间 {omitted} 字节；原始 {original} 字节）\n{}",
        &text[..head_end],
        &text[tail_start..]
    )
}

/// 向下取最近的可切分字符边界。
fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// 向上取最近的可切分字符边界。
fn ceil_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

/// 错误分类标签：回填给模型，便于其决定重试或改换路径。
fn error_label(error: &AppError) -> &'static str {
    match error {
        AppError::BadRequest(_) => "参数错",
        AppError::Unauthorized(_) | AppError::Forbidden(_) => "权限错",
        AppError::NotFound(_)
        | AppError::Conflict(_)
        | AppError::Cache(_)
        | AppError::Internal(_) => "下游错",
    }
}

/// 错误正文：保留可展示信息，不把内部堆栈带进模型上下文。
fn error_message(error: &AppError) -> String {
    match error {
        AppError::BadRequest(message)
        | AppError::Unauthorized(message)
        | AppError::Forbidden(message)
        | AppError::NotFound(message)
        | AppError::Conflict(message) => message.clone(),
        AppError::Cache(_) => "缓存不可用".to_string(),
        AppError::Internal(error) => format!("{error}"),
    }
}

/// 构造失败结果，保留原调用以便按 `call.id` 关联。
fn failure(call: ToolCall, message: impl Into<String>) -> ToolResult {
    ToolResult {
        call,
        output: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::domain::llm::MemoryRecord;
    use crate::domain::scope::ScopeCondition;
    use crate::domain::{ToolModulePage, ToolPageQuery};

    fn tool(name: &str, exposure: &str, super_only: bool) -> Tool {
        Tool {
            id: 1,
            name: name.to_string(),
            module: name.split('.').next().unwrap_or(name).to_string(),
            description: format!("{name} 描述"),
            input_schema: json!({ "type": "object" }),
            output_schema: None,
            exposure: exposure.to_string(),
            route: None,
            source: "macro".to_string(),
            version: "0.1.0".to_string(),
            status: "registered".to_string(),
            super_only,
        }
    }

    fn caller(is_super: bool) -> CallerContext {
        CallerContext {
            user_id: 7,
            dept_id: Some(1),
            is_super,
            scope: ScopeCondition::SelfOnly { user_id: 7 },
            dept_subtree: Some(vec![1]),
            scope_rank: 1,
        }
    }

    /// 工具仓储桩：固定返回授权工具集合。
    struct StubTools {
        authorized: Vec<Tool>,
        registered: Vec<Tool>,
    }

    #[async_trait]
    impl ToolRepository for StubTools {
        async fn list_registered(&self) -> anyhow::Result<Vec<Tool>> {
            Ok(self.registered.clone())
        }

        async fn page_grouped(&self, _query: &ToolPageQuery) -> anyhow::Result<ToolModulePage> {
            Ok(ToolModulePage::default())
        }

        async fn find_tool(&self, _id: i64) -> anyhow::Result<Option<Tool>> {
            Ok(None)
        }

        async fn find_by_name(&self, name: &str) -> anyhow::Result<Option<Tool>> {
            Ok(self
                .registered
                .iter()
                .find(|tool| tool.name == name)
                .cloned())
        }

        async fn list_for_user(&self, _user_id: i64) -> anyhow::Result<Vec<Tool>> {
            Ok(self.authorized.clone())
        }

        async fn update_status(&self, _id: i64, _status: &str) -> anyhow::Result<bool> {
            Ok(false)
        }

        async fn delete(&self, _id: i64) -> anyhow::Result<bool> {
            Ok(false)
        }
    }

    /// 调用桩：记录调用名、返回预设值，并跟踪并发峰值。
    #[derive(Default)]
    struct StubInvoker {
        calls: Mutex<Vec<String>>,
        active: AtomicUsize,
        peak: AtomicUsize,
        delay: Duration,
        output: Option<Value>,
        error: Option<AppError>,
    }

    impl StubInvoker {
        fn with_delay(delay: Duration) -> Self {
            Self {
                delay,
                ..Self::default()
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        fn peak(&self) -> usize {
            self.peak.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl ToolInvoker for StubInvoker {
        async fn invoke(
            &self,
            _caller: &CallerContext,
            name: &str,
            _params: &Value,
        ) -> Result<Value, AppError> {
            self.calls.lock().unwrap().push(name.to_string());
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(active, Ordering::SeqCst);
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            self.active.fetch_sub(1, Ordering::SeqCst);
            if let Some(error) = &self.error {
                return Err(clone_error(error));
            }
            Ok(self.output.clone().unwrap_or_else(|| json!({ "ok": true })))
        }
    }

    fn clone_error(error: &AppError) -> AppError {
        match error {
            AppError::BadRequest(message) => AppError::BadRequest(message.clone()),
            AppError::Forbidden(message) => AppError::Forbidden(message.clone()),
            AppError::Internal(error) => AppError::Internal(anyhow::anyhow!("{error}")),
            _ => AppError::BadRequest("桩错误".to_string()),
        }
    }

    fn bridge(
        authorized: Vec<Tool>,
        registered: Vec<Tool>,
        invoker: Arc<dyn ToolInvoker>,
        is_super: bool,
        limits: ToolLimits,
    ) -> ToolBridge {
        ToolBridge::new(
            Arc::new(StubTools {
                authorized,
                registered,
            }),
            invoker,
            caller(is_super),
            RiskPolicy::default(),
            limits,
        )
    }

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: format!("id-{name}"),
            name: name.to_string(),
            arguments,
        }
    }

    #[tokio::test]
    async fn exposed_hides_unauthorized_and_high_risk() {
        let tools = vec![
            tool("user.list", "both", false),
            tool("user.delete", "both", false),
        ];
        let invoker = Arc::new(StubInvoker::default());
        let bridge = bridge(tools.clone(), tools, invoker, false, ToolLimits::default());

        let exposed = bridge.exposed().await.unwrap();
        let names: Vec<&str> = exposed.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(names, vec!["user.list"], "高危工具默认不可见");
    }

    #[tokio::test]
    async fn unauthorized_call_never_reaches_invoker() {
        let invoker = Arc::new(StubInvoker::default());
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker.clone(),
            false,
            ToolLimits::default(),
        );

        let results = bridge.execute(&[call("user.delete", json!({}))]).await;
        assert_eq!(results.len(), 1);
        assert!(results[0].output.contains("工具不可用"));
        assert!(invoker.calls().is_empty(), "越权工具不得进入网关");
    }

    #[tokio::test]
    async fn normalizes_null_and_json_string_arguments() {
        let invoker = Arc::new(StubInvoker::default());
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker,
            false,
            ToolLimits::default(),
        );

        let results = bridge
            .execute(&[
                call("user.list", Value::Null),
                call("user.list", json!("{\"page\":2}")),
                call("user.list", json!("not-json")),
            ])
            .await;

        assert_eq!(results[0].call.arguments, json!({}));
        assert_eq!(results[1].call.arguments, json!({ "page": 2 }));
        assert!(
            results[2].output.contains("参数错"),
            "非法 JSON 直接回填错误"
        );
    }

    #[tokio::test]
    async fn truncates_oversized_output() {
        let invoker = Arc::new(StubInvoker {
            output: Some(json!("中".repeat(100))),
            ..StubInvoker::default()
        });
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker,
            false,
            ToolLimits {
                max_result_bytes: 30,
                ..ToolLimits::default()
            },
        );

        let results = bridge.execute(&[call("user.list", json!({}))]).await;
        assert!(results[0].output.contains("已省略中间"));
        assert!(results[0].output.starts_with('中'), "必须保留头部");
        assert!(results[0].output.ends_with('中'), "必须保留尾部");
        assert!(results[0].output.len() < 300, "必须真正截断");
    }

    #[tokio::test]
    async fn respects_concurrency_limit() {
        let invoker = Arc::new(StubInvoker::with_delay(Duration::from_millis(30)));
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker.clone(),
            false,
            ToolLimits {
                concurrency: 2,
                ..ToolLimits::default()
            },
        );
        let calls: Vec<ToolCall> = (0..6).map(|_| call("user.list", json!({}))).collect();

        let results = bridge.execute(&calls).await;
        assert_eq!(results.len(), 6);
        assert!(invoker.peak() <= 2, "并发峰值不得超过配置上限");
    }

    #[tokio::test]
    async fn serializes_write_tools_by_name() {
        let invoker = Arc::new(StubInvoker::with_delay(Duration::from_millis(20)));
        let bridge = bridge(
            vec![tool("user.create", "both", false)],
            Vec::new(),
            invoker.clone(),
            false,
            ToolLimits {
                concurrency: 4,
                ..ToolLimits::default()
            },
        );
        let calls: Vec<ToolCall> = (0..4).map(|_| call("user.create", json!({}))).collect();

        bridge.execute(&calls).await;
        assert_eq!(invoker.peak(), 1, "同名写工具必须串行");
    }

    #[tokio::test]
    async fn times_out_and_reports_error() {
        let invoker = Arc::new(StubInvoker::with_delay(Duration::from_millis(200)));
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker,
            false,
            ToolLimits {
                timeout: Duration::from_millis(20),
                ..ToolLimits::default()
            },
        );

        let results = bridge.execute(&[call("user.list", json!({}))]).await;
        assert!(results[0].output.contains("超时"));
    }

    #[tokio::test]
    async fn classifies_gateway_errors() {
        let invoker = Arc::new(StubInvoker {
            error: Some(AppError::Forbidden("无权执行该操作".to_string())),
            ..StubInvoker::default()
        });
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker,
            false,
            ToolLimits::default(),
        );

        let results = bridge.execute(&[call("user.list", json!({}))]).await;
        assert!(results[0].output.starts_with("权限错"));
    }

    #[tokio::test]
    async fn super_sees_registered_tools() {
        let tools = vec![tool("system.reset", "both", true)];
        let invoker = Arc::new(StubInvoker::default());
        let bridge = bridge(Vec::new(), tools, invoker, true, ToolLimits::default());

        let exposed = bridge.exposed().await.unwrap();
        assert_eq!(exposed.len(), 1);
        assert_eq!(exposed[0].name, "system.reset");
    }

    /// 记忆写入桩：记录入参并回填固定 id。
    #[derive(Default)]
    struct StubMemory {
        saved: Mutex<Vec<SavedMemory>>,
    }

    type SavedMemory = (String, MemoryKind, MemoryScopeKind, u8, MemorySource);

    #[async_trait]
    impl MemoryWriter for StubMemory {
        async fn save(&self, input: MemoryInput) -> anyhow::Result<MemoryRecord> {
            self.saved.lock().unwrap().push((
                input.content.clone(),
                input.kind,
                input.scope,
                input.importance,
                input.source,
            ));
            let now = chrono::Utc::now();
            Ok(MemoryRecord {
                id: 9,
                scope_kind: input.scope,
                scope_id: 7,
                kind: input.kind,
                content: input.content,
                source_message_id: None,
                source: input.source,
                confidence: input.source.default_confidence(),
                dedupe_key: None,
                superseded_by: None,
                importance: input.importance,
                status: crate::domain::llm::MemoryStatus::Active,
                expires_at: None,
                created_at: now,
                updated_at: now,
            })
        }
    }

    #[tokio::test]
    async fn memory_tool_is_exposed_and_bypasses_gateway() {
        let invoker = Arc::new(StubInvoker::default());
        let memory = Arc::new(StubMemory::default());
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker.clone(),
            false,
            ToolLimits::default(),
        )
        .with_memory(memory.clone());

        let names: Vec<String> = bridge
            .exposed()
            .await
            .unwrap()
            .into_iter()
            .map(|def| def.name)
            .collect();
        assert!(names.contains(&MEMORY_SAVE_TOOL.to_string()));

        let results = bridge
            .execute(&[call(
                MEMORY_SAVE_TOOL,
                json!({ "content": "用户偏好中文", "kind": "preference", "importance": 9 }),
            )])
            .await;
        assert!(results[0].output.contains("\"saved\":true"));
        assert!(invoker.calls().is_empty(), "内置工具不得进入网关");
        let saved = memory.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].0, "用户偏好中文");
        assert_eq!(saved[0].1, MemoryKind::Preference);
        assert_eq!(saved[0].2, MemoryScopeKind::User, "缺省写入用户级");
        assert_eq!(saved[0].3, 5, "重要度收敛到 1-5");
        assert_eq!(saved[0].4, MemorySource::Tool, "缺省来源为工具");
    }

    #[tokio::test]
    async fn memory_tool_accepts_conversation_scope() {
        let invoker = Arc::new(StubInvoker::default());
        let memory = Arc::new(StubMemory::default());
        let bridge = bridge(
            Vec::new(),
            Vec::new(),
            invoker,
            false,
            ToolLimits::default(),
        )
        .with_memory(memory.clone());

        let results = bridge
            .execute(&[call(
                MEMORY_SAVE_TOOL,
                json!({ "content": "本会话约定只输出表格", "scope": "conversation" }),
            )])
            .await;
        assert!(results[0].output.contains("\"saved\":true"));
        let saved = memory.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].2, MemoryScopeKind::Conversation);
        assert_eq!(saved[0].3, 3, "重要度缺省为 3");
    }

    #[tokio::test]
    async fn memory_tool_marks_inferred_and_never_accepts_explicit() {
        let invoker = Arc::new(StubInvoker::default());
        let memory = Arc::new(StubMemory::default());
        let bridge = bridge(
            Vec::new(),
            Vec::new(),
            invoker,
            false,
            ToolLimits::default(),
        )
        .with_memory(memory.clone());

        let results = bridge
            .execute(&[
                call(
                    MEMORY_SAVE_TOOL,
                    json!({ "content": "用户可能偏好简洁回答", "source": "inferred" }),
                ),
                call(
                    MEMORY_SAVE_TOOL,
                    json!({ "content": "用户偏好中文", "source": "explicit" }),
                ),
            ])
            .await;
        assert_eq!(results.len(), 2);
        let saved = memory.saved.lock().unwrap();
        assert_eq!(saved[0].4, MemorySource::Inferred);
        assert_eq!(
            saved[1].4,
            MemorySource::Tool,
            "explicit 只能由服务端按用户消息识别，模型传入时降级"
        );
    }

    #[tokio::test]
    async fn memory_tool_is_hidden_without_writer() {
        let invoker = Arc::new(StubInvoker::default());
        let bridge = bridge(
            vec![tool("user.list", "both", false)],
            Vec::new(),
            invoker.clone(),
            false,
            ToolLimits::default(),
        );

        let names: Vec<String> = bridge
            .exposed()
            .await
            .unwrap()
            .into_iter()
            .map(|def| def.name)
            .collect();
        assert!(!names.contains(&MEMORY_SAVE_TOOL.to_string()));

        let results = bridge
            .execute(&[call(MEMORY_SAVE_TOOL, json!({ "content": "任意" }))])
            .await;
        assert!(results[0].output.contains("工具不可用"));
        assert!(invoker.calls().is_empty());
    }

    #[tokio::test]
    async fn memory_tool_rejects_blank_content() {
        let invoker = Arc::new(StubInvoker::default());
        let memory = Arc::new(StubMemory::default());
        let bridge = bridge(
            Vec::new(),
            Vec::new(),
            invoker,
            false,
            ToolLimits::default(),
        )
        .with_memory(memory.clone());

        let results = bridge
            .execute(&[call(MEMORY_SAVE_TOOL, json!({ "content": "   " }))])
            .await;
        assert!(results[0].output.contains("content 不能为空"));
        assert!(memory.saved.lock().unwrap().is_empty());
    }
}
