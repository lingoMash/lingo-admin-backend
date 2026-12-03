use std::path::Path;

use serde::Deserialize;

/// 全局上传上限的合法上限（MB）：同时作为上传请求体的硬上限。
pub const MAX_UPLOAD_MB: u64 = 1024;

/// 应用配置（从 TOML 文件加载，敏感项由环境变量覆盖）
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    /// HTTP 服务监听配置
    pub server: ServerConfig,
    /// 跨域配置：整段缺省时不放开任何跨源
    #[serde(default)]
    pub cors: CorsConfig,
    /// 日志配置
    pub log: LogConfig,
    /// 服务名与版本标识
    pub service: ServiceConfig,
    /// 缓存配置
    pub cache: CacheConfig,
    /// 数据库连接配置
    pub database: DatabaseConfig,
    /// 消息总线配置：整段缺省时视为未启用，兼容既有配置文件
    #[serde(default)]
    pub bus: BusConfig,
    /// 实时通信配置：整段缺省时默认关闭，兼容既有配置文件
    #[serde(default)]
    pub ws: WsConfig,
    /// 登录令牌配置
    pub auth: AuthConfig,
    /// 登录滑块验证配置
    pub captcha: CaptchaConfig,
    /// 加密通信配置：整段缺省时视为未启用，兼容既有配置文件
    #[serde(default)]
    pub crypto: CryptoConfig,
    /// 雪花 id 节点配置
    pub snowflake: SnowflakeConfig,
    /// 文件存储配置
    pub storage: StorageConfig,
    /// LLM 模型调用配置：整段缺省时视为未启用，兼容既有配置文件
    #[serde(default)]
    pub llm: LlmConfig,
    /// 知识库配额配置：整段缺省时使用默认上限
    #[serde(default)]
    pub kb: KbConfig,
}

/// 知识库配置。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct KbConfig {
    /// 配额上限；0 表示不限
    pub quota: KbQuotaConfig,
}

/// 知识库配额：按用户 / 空间维度限制资源增长。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct KbQuotaConfig {
    /// 单个用户可拥有的空间数
    pub max_spaces_per_user: i64,
    /// 单个空间可容纳的文档数
    pub max_documents_per_space: i64,
    /// 单个空间可容纳的切片数
    pub max_chunks_per_space: i64,
}

impl Default for KbQuotaConfig {
    fn default() -> Self {
        Self {
            max_spaces_per_user: 20,
            max_documents_per_space: 2000,
            max_chunks_per_space: 200_000,
        }
    }
}

impl KbQuotaConfig {
    /// 启动期校验：配额不得为负。
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.max_spaces_per_user < 0 {
            anyhow::bail!("空间配额不得为负：kb.quota.max_spaces_per_user");
        }
        if self.max_documents_per_space < 0 {
            anyhow::bail!("文档配额不得为负：kb.quota.max_documents_per_space");
        }
        if self.max_chunks_per_space < 0 {
            anyhow::bail!("切片配额不得为负：kb.quota.max_chunks_per_space");
        }
        Ok(())
    }
}

/// HTTP 服务监听配置。
#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    /// 监听主机地址
    pub host: String,
    /// 监听端口
    pub port: u16,
}

/// 跨域配置。
///
/// 默认留空表示只允许同源请求；前后端分域部署时在此列出管理端来源。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CorsConfig {
    /// 允许的跨源 Origin 列表（如 `https://admin.example.com`）；`*` 表示不限制，仅建议本地调试
    pub allowed_origins: Vec<String>,
}

impl CorsConfig {
    /// 启动期校验：来源须为空、`*` 或 http(s):// 开头的合法地址。
    pub fn validate(&self) -> anyhow::Result<()> {
        for origin in &self.allowed_origins {
            let origin = origin.trim();
            if origin.is_empty() {
                anyhow::bail!("跨域来源不能为空：cors.allowed_origins");
            }
            if origin != "*" && !origin.starts_with("http://") && !origin.starts_with("https://") {
                anyhow::bail!("跨域来源须为 http(s):// 开头或 *：cors.allowed_origins");
            }
        }
        Ok(())
    }

    /// 是否显式放开全部来源（仅调试使用）。
    pub fn allow_any(&self) -> bool {
        self.allowed_origins
            .iter()
            .any(|origin| origin.trim() == "*")
    }

    /// 去掉空白后的来源列表；`*` 由调用方单独处理。
    pub fn origins(&self) -> impl Iterator<Item = &str> {
        self.allowed_origins
            .iter()
            .map(|origin| origin.trim())
            .filter(|origin| !origin.is_empty() && *origin != "*")
    }
}

/// 日志配置：运行模式决定是否输出 SQL 与请求 / 响应明细。
#[derive(Debug, Clone, Deserialize)]
pub struct LogConfig {
    /// 运行模式：debug | prod
    pub mode: LogMode,
    /// 日志级别；留空或缺省时按模式取默认值（debug → debug，prod → info）
    #[serde(default)]
    pub level: Option<String>,
    /// 日志文件输出目录（相对路径以进程工作目录为基准）；留空时只输出到控制台
    #[serde(default)]
    pub path: Option<String>,
}

/// 日志运行模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogMode {
    /// 开发调试：输出 SQL、请求与响应明细
    Debug,
    /// 生产运行：只输出常规日志
    Prod,
}

impl LogMode {
    /// 是否开发调试模式。
    pub fn is_debug(self) -> bool {
        matches!(self, Self::Debug)
    }

    /// 未显式配置 `log.level` 时的默认级别。
    pub fn default_level(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Prod => "info",
        }
    }
}

/// 服务名与版本标识。
#[derive(Debug, Clone, Deserialize)]
pub struct ServiceConfig {
    /// 服务名
    pub name: String,
    /// 服务版本号
    pub version: String,
}

/// 缓存配置。
#[derive(Debug, Clone, Deserialize)]
pub struct CacheConfig {
    /// 缓存后端：memory | redis
    pub backend: String,
    /// redis 连接串（backend=redis 时使用；仅 redis-cache feature 编译时读取）
    #[cfg_attr(not(feature = "redis-cache"), allow(dead_code))]
    pub redis_url: String,
}

/// 数据库连接配置。
#[derive(Debug, Clone, Deserialize)]
pub struct DatabaseConfig {
    /// PostgreSQL 连接串（可由环境变量 DATABASE_URL 覆盖）
    pub url: String,
    /// 连接池最大连接数
    pub max_connections: u32,
}

/// 消息总线配置：只承载发布订阅通知，不参与事务与一致性（规范 11）。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BusConfig {
    /// 总线后端：none | nats
    pub backend: String,
    /// nats 连接串（backend=nats 时使用）
    pub nats_url: String,
    /// 建连超时（毫秒）
    pub connect_timeout_ms: u64,
    /// 连续重连失败多少次后放弃；0 表示不限
    pub max_reconnects: usize,
    /// 重连间隔基数（毫秒）：按失败次数指数退避，单次上限 30 秒
    pub reconnect_delay_ms: u64,
    /// 发布失败后的重试次数；0 表示不重试
    pub publish_retry_attempts: u32,
    /// 发布重试的退避基数（毫秒）：按重试次数指数递增
    pub publish_retry_backoff_ms: u64,
}

impl Default for BusConfig {
    fn default() -> Self {
        Self {
            backend: "none".to_string(),
            nats_url: "nats://127.0.0.1:4222".to_string(),
            connect_timeout_ms: 5_000,
            max_reconnects: 60,
            reconnect_delay_ms: 500,
            publish_retry_attempts: 3,
            publish_retry_backoff_ms: 200,
        }
    }
}

/// 登录令牌配置。
#[derive(Debug, Clone, Deserialize)]
pub struct AuthConfig {
    /// JWT 签名密钥（可由环境变量 JWT_SECRET 覆盖）
    pub jwt_secret: String,
    /// 访问令牌有效期（分钟）
    pub access_ttl_minutes: i64,
    /// 刷新令牌有效期（天）
    pub refresh_ttl_days: i64,
}

/// 前后端加密通信配置：SM2 非对称密钥仅保存私钥，公钥由前端构建时内置。
///
/// 私钥只接受环境变量 `SM2_PRIVATE_KEY` 注入，配置文件仅留空占位。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CryptoConfig {
    /// 是否启用加密通信；关闭时忽略加密请求头并按明文透传
    pub enabled: bool,
    /// SM2 私钥（64 位 hex）
    pub private_key: String,
}

impl Default for CryptoConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            private_key: String::new(),
        }
    }
}

impl CryptoConfig {
    /// 启动期校验：启用时私钥必须是合法的 32 字节 hex。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let key = self.private_key.trim();
        if key.is_empty() {
            anyhow::bail!("加密通信已启用但未配置 SM2 私钥：请设置环境变量 SM2_PRIVATE_KEY");
        }
        let bytes = hex::decode(key)
            .map_err(|_| anyhow::anyhow!("SM2 私钥必须是 hex 字符串：SM2_PRIVATE_KEY"))?;
        if bytes.len() != 32 {
            anyhow::bail!("SM2 私钥长度必须为 32 字节：SM2_PRIVATE_KEY");
        }
        Ok(())
    }
}

/// WebSocket 实时通信配置。
///
/// 认证采用一次性票据：登录态经 REST 换取短时（默认 30 秒）单次票据，
/// 经 `Sec-WebSocket-Protocol` 子协议传递，不落 URL 与访问日志。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WsConfig {
    /// 是否启用实时通信；关闭时不注册 `/ws` 与票据接口
    pub enabled: bool,
    /// 一次性连接票据有效期（秒）
    pub ticket_ttl_seconds: u64,
    /// 心跳间隔（秒）：服务端按此周期发送 WS Ping，客户端按 ready 下发值上行 `system.ping`
    pub heartbeat_interval_seconds: u64,
    /// 空闲超时（秒）：超过该时长未收到任何客户端帧即断开，必须大于心跳间隔
    pub idle_timeout_seconds: u64,
    /// 单条入站消息最大字节数
    pub max_message_bytes: usize,
    /// 单用户最大并发连接数
    pub max_connections_per_user: usize,
    /// 每连接出站缓冲消息数；慢消费者写满后丢弃新消息，不阻塞其它连接
    pub send_buffer: usize,
    /// 入站消息速率上限（条 / 秒），超限直接断开
    pub max_messages_per_second: u32,
    /// 允许的跨源 Origin 列表（如 `http://localhost:9980`）；同源请求无需配置
    pub allowed_origins: Vec<String>,
    /// 已建立连接的账号状态复核间隔（秒）：账号停用或令牌撤销后主动断开
    pub auth_recheck_seconds: u64,
}

impl Default for WsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ticket_ttl_seconds: 30,
            heartbeat_interval_seconds: 25,
            idle_timeout_seconds: 60,
            max_message_bytes: 64 * 1024,
            max_connections_per_user: 8,
            send_buffer: 64,
            max_messages_per_second: 20,
            allowed_origins: Vec::new(),
            auth_recheck_seconds: 300,
        }
    }
}

impl WsConfig {
    /// 启动期校验：心跳、超时与容量参数必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if self.ticket_ttl_seconds == 0 {
            anyhow::bail!("WebSocket 票据有效期必须大于 0：ws.ticket_ttl_seconds");
        }
        if self.heartbeat_interval_seconds == 0 {
            anyhow::bail!("WebSocket 心跳间隔必须大于 0：ws.heartbeat_interval_seconds");
        }
        if self.idle_timeout_seconds <= self.heartbeat_interval_seconds {
            anyhow::bail!("WebSocket 空闲超时必须大于心跳间隔：ws.idle_timeout_seconds");
        }
        if !(1024..=1024 * 1024).contains(&self.max_message_bytes) {
            anyhow::bail!("WebSocket 单条消息上限须在 1KB-1MB 之间：ws.max_message_bytes");
        }
        if self.max_connections_per_user == 0 {
            anyhow::bail!("WebSocket 单用户连接上限必须大于 0：ws.max_connections_per_user");
        }
        if self.send_buffer == 0 {
            anyhow::bail!("WebSocket 出站缓冲必须大于 0：ws.send_buffer");
        }
        if self.max_messages_per_second == 0 {
            anyhow::bail!("WebSocket 入站速率上限必须大于 0：ws.max_messages_per_second");
        }
        if self.auth_recheck_seconds == 0 {
            anyhow::bail!("WebSocket 认证复核间隔必须大于 0：ws.auth_recheck_seconds");
        }
        for origin in &self.allowed_origins {
            let origin = origin.trim();
            if origin != "*" && !origin.starts_with("http://") && !origin.starts_with("https://") {
                anyhow::bail!("WebSocket 允许来源须为 http(s):// 开头或 *：ws.allowed_origins");
            }
        }
        Ok(())
    }
}

/// 滑块验证触发方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptchaTrigger {
    /// 关闭：不注册验证码接口，登录行为与改造前一致
    Off,
    /// 风险触发：账号或 IP 在窗口内失败达到阈值后要求验证
    Risk,
    /// 始终验证
    Always,
}

impl CaptchaTrigger {
    /// 是否为关闭状态。
    pub fn is_off(self) -> bool {
        matches!(self, Self::Off)
    }
}

/// 登录滑块验证配置。
#[derive(Debug, Clone, Deserialize)]
pub struct CaptchaConfig {
    /// 触发方式：off | risk | always
    pub trigger: CaptchaTrigger,
    /// 账号维度失败阈值
    pub fail_threshold_user: i64,
    /// IP 维度失败阈值
    pub fail_threshold_ip: i64,
    /// 失败计数窗口（分钟）
    pub fail_window_minutes: u64,
    /// 挑战有效期（秒）
    pub challenge_ttl_seconds: u64,
    /// 票据有效期（秒）
    pub ticket_ttl_seconds: u64,
    /// 位置容差（逻辑像素）
    pub tolerance_px: u32,
    /// 单个挑战允许的校验次数
    pub max_attempts: i64,
    /// 挑战签发限流（次 / 分钟 / IP）
    pub issue_limit_per_minute: i64,
    /// 挑战校验限流（次 / 分钟 / IP）
    pub verify_limit_per_minute: i64,
    /// 背景图宽度（逻辑像素）
    pub width: u32,
    /// 背景图高度（逻辑像素）
    pub height: u32,
    /// 拼图块边长（逻辑像素）
    pub piece_size: u32,
    /// 背景图目录（PNG）；留空或目录不存在时回退程序化背景
    pub background_dir: String,
}

/// 文件存储配置。
#[derive(Debug, Clone, Deserialize)]
pub struct StorageConfig {
    /// 本地存储根目录（连接未填写 root_path 时使用）
    pub local_root: String,
    /// 单文件上传上限（MB）
    pub max_upload_mb: u64,
    /// 预签名临时链接有效期（秒）
    pub presign_ttl_seconds: i64,
    /// 本地存储预签名链接的外部基地址；留空时返回相对路径
    pub public_base_url: String,
}

/// 雪花 id 节点配置。
#[derive(Debug, Clone, Deserialize)]
pub struct SnowflakeConfig {
    /// 工作节点，多实例部署时必须互不相同（0-31）
    pub worker_id: u8,
    /// 数据中心（0-31）
    pub datacenter_id: u8,
}

/// LLM 模型调用配置。
///
/// 只描述「连哪个模型」与调用边界；API Key 本身只经环境变量注入，
/// 配置里仅保存变量名。整段缺省时视为未启用。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    /// 是否启用模型调用；启用需以 `llm-genai` feature 编译
    pub enabled: bool,
    /// genai 适配器标识：openai | anthropic | gemini | deepseek | moonshot | zai | ollama 等
    pub provider: String,
    /// 自定义端点；留空使用 provider 默认端点
    pub base_url: String,
    /// 默认模型名
    pub model: String,
    /// API Key 所在环境变量名（值不落配置文件）
    pub api_key_env: String,
    /// 系统提示；留空时不带系统提示
    pub system_prompt: String,
    /// 是否注入工作记忆（目标 / 进度 / 最近错误）
    pub working_state_enabled: bool,
    /// 采样温度；留空使用模型默认
    pub temperature: Option<f64>,
    /// 最大输出 token；留空使用模型默认
    pub max_tokens: Option<u32>,
    /// 是否要求提供方在流式响应中回传 token 用量
    ///
    /// 开启后 genai 会附带 `stream_options.include_usage`；部分 OpenAI 兼容实现
    /// （如硅基流动 Qwen3.5 系列）会因此显著延迟首包，可关闭以换取速度。
    pub capture_usage: bool,
    /// 单次模型调用总超时（秒）
    pub timeout_seconds: u64,
    /// 流式读取空闲超时（秒）：必须不大于总超时
    pub stream_read_timeout_seconds: u64,
    /// 单 run 最大 step 数；0 表示不限
    pub max_steps: u32,
    /// 单 run 最大工具调用次数；0 表示不限
    pub max_tool_calls: u32,
    /// 单 run 输入 + 输出 token 上限；0 表示不限
    pub max_total_tokens: i64,
    /// 是否向模型暴露高危工具（delete / reset_password / grant / data_scope）
    ///
    /// 默认关闭：高危工具不进入模型可见列表，即使模型拼出名字也不会执行。
    pub expose_high_risk: bool,
    /// 是否对所有会话启用工具渐进披露；岗位 Agent 会话始终启用
    pub progressive_tools: bool,
    /// 单个工具执行超时（秒）：必须小于模型调用总超时
    pub tool_timeout_seconds: u64,
    /// 单个工具结果回填的字节上限，超出按字符边界截断
    pub tool_result_max_bytes: usize,
    /// 单条工具结果回填的 token 上限
    pub tool_result_max_tokens: usize,
    /// 全部工具结果回填的 token 总上限
    pub tool_result_total_tokens: usize,
    /// 最多保留的完整工具轮次数
    pub tool_result_max_rounds: usize,
    /// 一轮工具调用的最大并发数
    pub tool_concurrency: usize,
    /// 单次上下文装配的 token 预算；超出后压缩旧消息，0 表示不限制
    pub context_token_budget: i64,
    /// 长期记忆：检索注入、显式工具与保留策略
    pub memory: LlmMemoryConfig,
    /// 知识库预检索：自动召回 Top-K 片段注入 retrieved 段
    pub rag: LlmRagConfig,
    /// 语义摘要：超出预算时用模型替代抽取式摘要
    pub summary: LlmSummaryConfig,
    /// 链路导出：run / step 观测数据外发
    pub export: LlmExportConfig,
    /// 文本嵌入：向量 / 混合记忆检索的前置
    pub embedding: LlmEmbeddingConfig,
    /// 队列 worker：并发上限、轮询节奏、恢复与重试
    pub worker: LlmWorkerConfig,
    /// 可观测性：内容采集、单价与队列指标节奏
    pub observability: LlmObservabilityConfig,
    /// 提示词评测门禁：切换默认提示词时校验最近一次评测报告
    pub eval: LlmEvalConfig,
    /// 用量配额：起跑前按自然日判定；0 表示不限
    pub quota: LlmQuotaConfig,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "openai".to_string(),
            base_url: String::new(),
            model: String::new(),
            api_key_env: "LLM_API_KEY".to_string(),
            system_prompt: String::new(),
            working_state_enabled: true,
            temperature: None,
            max_tokens: None,
            capture_usage: true,
            timeout_seconds: 60,
            stream_read_timeout_seconds: 30,
            max_steps: 24,
            max_tool_calls: 48,
            max_total_tokens: 200_000,
            expose_high_risk: false,
            progressive_tools: false,
            tool_timeout_seconds: 20,
            tool_result_max_bytes: 16 * 1024,
            tool_result_max_tokens: 4000,
            tool_result_total_tokens: 8000,
            tool_result_max_rounds: 4,
            tool_concurrency: 4,
            context_token_budget: 24_000,
            memory: LlmMemoryConfig::default(),
            rag: LlmRagConfig::default(),
            summary: LlmSummaryConfig::default(),
            export: LlmExportConfig::default(),
            embedding: LlmEmbeddingConfig::default(),
            worker: LlmWorkerConfig::default(),
            observability: LlmObservabilityConfig::default(),
            eval: LlmEvalConfig::default(),
            quota: LlmQuotaConfig::default(),
        }
    }
}

impl LlmConfig {
    /// 启动期校验：启用时提供方、模型与超时边界必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if self.provider.trim().is_empty() {
            anyhow::bail!("模型提供方未配置：llm.provider");
        }
        if self.model.trim().is_empty() {
            anyhow::bail!("默认模型未配置：llm.model");
        }
        if self.api_key_env.trim().is_empty() {
            anyhow::bail!("模型 API Key 环境变量名未配置：llm.api_key_env");
        }
        // 实时时间会破坏 system 前缀缓存：只允许出现在运行期上下文
        if self.system_prompt.contains("{{now}}") {
            anyhow::bail!("实时变量不得进入 system 提示，请移到运行期上下文：llm.system_prompt");
        }
        if self.timeout_seconds == 0 {
            anyhow::bail!("模型调用总超时必须大于 0：llm.timeout_seconds");
        }
        if self.stream_read_timeout_seconds == 0 {
            anyhow::bail!("流式读取超时必须大于 0：llm.stream_read_timeout_seconds");
        }
        if self.stream_read_timeout_seconds > self.timeout_seconds {
            anyhow::bail!("流式读取超时不得大于总超时：llm.stream_read_timeout_seconds");
        }
        if let Some(temperature) = self.temperature
            && !(0.0..=2.0).contains(&temperature)
        {
            anyhow::bail!("采样温度必须在 0-2 之间：llm.temperature");
        }
        if let Some(max_tokens) = self.max_tokens
            && max_tokens == 0
        {
            anyhow::bail!("最大输出 token 必须大于 0：llm.max_tokens");
        }
        if self.tool_timeout_seconds == 0 {
            anyhow::bail!("工具执行超时必须大于 0：llm.tool_timeout_seconds");
        }
        if self.tool_timeout_seconds >= self.timeout_seconds {
            anyhow::bail!("工具执行超时必须小于模型调用总超时：llm.tool_timeout_seconds");
        }
        if self.tool_result_max_bytes == 0 {
            anyhow::bail!("工具结果字节上限必须大于 0：llm.tool_result_max_bytes");
        }
        if self.tool_result_max_tokens == 0 {
            anyhow::bail!("工具结果 token 上限必须大于 0：llm.tool_result_max_tokens");
        }
        if self.tool_result_total_tokens == 0 {
            anyhow::bail!("工具结果总 token 上限必须大于 0：llm.tool_result_total_tokens");
        }
        if self.tool_result_max_rounds == 0 {
            anyhow::bail!("工具结果保留轮次数必须大于 0：llm.tool_result_max_rounds");
        }
        if self.tool_concurrency == 0 {
            anyhow::bail!("工具并发数必须大于 0：llm.tool_concurrency");
        }
        if self.context_token_budget < 0 {
            anyhow::bail!("上下文 token 预算不得为负：llm.context_token_budget");
        }
        self.memory.validate()?;
        self.rag.validate()?;
        self.summary.validate()?;
        self.export.validate()?;
        self.embedding.validate()?;
        if self.memory.enabled && self.memory.retrieval.uses_vector() && !self.embedding.enabled {
            anyhow::bail!(
                "记忆检索方式为 vector / hybrid 时必须启用文本嵌入：llm.embedding.enabled"
            );
        }
        // 知识库混合检索在无嵌入时自动降级为关键词；纯向量检索则必须启用嵌入
        if self.rag.retrieval == RetrievalMode::Vector && !self.embedding.enabled {
            anyhow::bail!("知识库检索方式为 vector 时必须启用文本嵌入：llm.embedding.enabled");
        }
        self.worker.validate()?;
        self.observability.validate()?;
        self.eval.validate()?;
        self.quota.validate()?;
        Ok(())
    }
}

/// 提示词评测门禁配置。
///
/// 只读取已归档报告，不在切换默认时同步跑模型；评测由管理端显式触发。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmEvalConfig {
    /// 门禁模式：off 不校验 / warn 仅告警 / block 拒绝切换
    pub mode: String,
    /// 允许切换的最低通过率（0-1）
    pub min_pass_rate: f64,
    /// 允许相对上一版通过率下降的幅度（0-1）
    pub max_regression: f64,
}

impl Default for LlmEvalConfig {
    fn default() -> Self {
        Self {
            mode: "warn".to_string(),
            min_pass_rate: 0.8,
            max_regression: 0.05,
        }
    }
}

impl LlmEvalConfig {
    /// 是否完全关闭门禁。
    pub fn is_off(&self) -> bool {
        self.mode.trim().eq_ignore_ascii_case("off")
    }

    /// 是否强制拦截。
    pub fn is_block(&self) -> bool {
        self.mode.trim().eq_ignore_ascii_case("block")
    }

    /// 启动期校验：模式与阈值必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        let mode = self.mode.trim().to_ascii_lowercase();
        if !matches!(mode.as_str(), "off" | "warn" | "block") {
            anyhow::bail!("评测门禁模式只能是 off / warn / block：llm.eval.mode");
        }
        if !(0.0..=1.0).contains(&self.min_pass_rate) {
            anyhow::bail!("评测门禁最低通过率必须在 0-1 之间：llm.eval.min_pass_rate");
        }
        if !(0.0..=1.0).contains(&self.max_regression) {
            anyhow::bail!("评测门禁允许回退幅度必须在 0-1 之间：llm.eval.max_regression");
        }
        Ok(())
    }
}

/// 用量配额：按自然日（Asia/Shanghai）在起跑前判定；0 表示不限。
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct LlmQuotaConfig {
    /// 单用户每日输入 + 输出 token 上限
    pub daily_tokens_per_user: i64,
    /// 单部门每日输入 + 输出 token 上限
    pub daily_tokens_per_dept: i64,
    /// 单用户每日成本上限（微元）
    pub daily_cost_micros_per_user: i64,
    /// 单部门每日成本上限（微元）
    pub daily_cost_micros_per_dept: i64,
}

impl LlmQuotaConfig {
    /// 是否配置了任一上限。
    pub fn enabled(&self) -> bool {
        self.daily_tokens_per_user > 0
            || self.daily_tokens_per_dept > 0
            || self.daily_cost_micros_per_user > 0
            || self.daily_cost_micros_per_dept > 0
    }

    /// 启动期校验：上限不得为负。
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.daily_tokens_per_user < 0 {
            anyhow::bail!("个人每日 token 配额不得为负：llm.quota.daily_tokens_per_user");
        }
        if self.daily_tokens_per_dept < 0 {
            anyhow::bail!("部门每日 token 配额不得为负：llm.quota.daily_tokens_per_dept");
        }
        if self.daily_cost_micros_per_user < 0 {
            anyhow::bail!("个人每日成本配额不得为负：llm.quota.daily_cost_micros_per_user");
        }
        if self.daily_cost_micros_per_dept < 0 {
            anyhow::bail!("部门每日成本配额不得为负：llm.quota.daily_cost_micros_per_dept");
        }
        Ok(())
    }
}

/// 可观测性配置：默认只记长度与指纹，成本由单价换算后落库。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmObservabilityConfig {
    /// 是否把 prompt / 回复正文写入日志；默认关闭，只记长度与指纹
    pub capture_content: bool,
    /// 输入单价：每百万 token 的微元数；0 表示不计成本
    pub price_input_micros: i64,
    /// 输出单价：每百万 token 的微元数；0 表示不计成本
    pub price_output_micros: i64,
    /// 队列指标日志间隔（秒）
    pub queue_metrics_interval_secs: u64,
    /// 记忆快照保留天数：超期清理 `context_meta.memorySnapshot`；0 表示永久保留
    pub memory_snapshot_retention_days: u32,
}

impl Default for LlmObservabilityConfig {
    fn default() -> Self {
        Self {
            capture_content: false,
            price_input_micros: 0,
            price_output_micros: 0,
            queue_metrics_interval_secs: 60,
            memory_snapshot_retention_days: 7,
        }
    }
}

impl LlmObservabilityConfig {
    /// 启动期校验：单价与指标节奏必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.price_input_micros < 0 {
            anyhow::bail!("输入单价不得为负：llm.observability.price_input_micros");
        }
        if self.price_output_micros < 0 {
            anyhow::bail!("输出单价不得为负：llm.observability.price_output_micros");
        }
        if self.queue_metrics_interval_secs == 0 {
            anyhow::bail!("队列指标间隔必须大于 0：llm.observability.queue_metrics_interval_secs");
        }
        Ok(())
    }
}

/// 知识库预检索配置：起跑前自动召回 Top-K 片段注入 `retrieved` 段。
///
/// 关闭时模型仍可调用 `kb.search` 工具；开启后额外做一次自动检索，
/// 权限与空间收窄复用工具授权口径，无命中或无权时静默跳过。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmRagConfig {
    /// 是否启用自动检索注入
    pub enabled: bool,
    /// 检索方式：keyword 只走关键词，vector 只走向量，hybrid 两路融合
    pub retrieval: RetrievalMode,
    /// 向量召回的最低余弦相似度；低于该值的语义命中视为无关
    pub min_similarity: f64,
    /// 单次召回的片段条数
    pub limit: i64,
    /// 注入块的 token 上限
    pub max_tokens: usize,
}

impl Default for LlmRagConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            retrieval: RetrievalMode::Hybrid,
            min_similarity: 0.5,
            limit: 5,
            max_tokens: 1200,
        }
    }
}

impl LlmRagConfig {
    /// 启动期校验：相似度阈值始终生效；启用注入时条数与预算必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !(0.0..=1.0).contains(&self.min_similarity) {
            anyhow::bail!("知识库向量相似度阈值必须在 0-1 之间：llm.rag.min_similarity");
        }
        if !self.enabled {
            return Ok(());
        }
        if !(1..=20).contains(&self.limit) {
            anyhow::bail!("知识库召回条数必须在 1-20 之间：llm.rag.limit");
        }
        if self.max_tokens == 0 {
            anyhow::bail!("知识库注入 token 上限必须大于 0：llm.rag.max_tokens");
        }
        Ok(())
    }
}

/// 链路导出方式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportMode {
    /// 不导出
    #[default]
    Off,
    /// OTLP/HTTP JSON（OpenTelemetry Collector 兼容）
    Otlp,
    /// Langfuse ingestion API
    Langfuse,
}

/// 链路导出配置：run / step 观测数据外发。
///
/// 导出是 best-effort：失败只告警，不影响 run 收尾；内容默认只发送元数据。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmExportConfig {
    /// 导出方式
    pub mode: ExportMode,
    /// OTLP traces 地址或 Langfuse host（含协议与端口）
    pub endpoint: String,
    /// 服务名，写入 OTel resource
    pub service_name: String,
    /// Langfuse public key 所在环境变量名
    pub public_key_env: String,
    /// Langfuse secret key 所在环境变量名
    pub secret_key_env: String,
    /// 单次导出超时（秒）
    pub timeout_seconds: u64,
}

impl Default for LlmExportConfig {
    fn default() -> Self {
        Self {
            mode: ExportMode::Off,
            endpoint: String::new(),
            service_name: "lingo-admin".to_string(),
            public_key_env: "LANGFUSE_PUBLIC_KEY".to_string(),
            secret_key_env: "LANGFUSE_SECRET_KEY".to_string(),
            timeout_seconds: 5,
        }
    }
}

impl LlmExportConfig {
    /// 启动期校验：导出开启时地址与超时必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.mode == ExportMode::Off {
            return Ok(());
        }
        if !(self.endpoint.starts_with("http://") || self.endpoint.starts_with("https://")) {
            anyhow::bail!("链路导出地址必须以 http:// 或 https:// 开头：llm.export.endpoint");
        }
        if self.timeout_seconds == 0 || self.timeout_seconds > 60 {
            anyhow::bail!("链路导出超时必须在 1-60 秒之间：llm.export.timeout_seconds");
        }
        if self.mode == ExportMode::Langfuse
            && (self.public_key_env.trim().is_empty() || self.secret_key_env.trim().is_empty())
        {
            anyhow::bail!("Langfuse 导出的密钥环境变量名不能为空：llm.export");
        }
        Ok(())
    }
}

/// 语义摘要配置：历史超出预算时用模型替代抽取式摘要。
///
/// 关闭时保持抽取式摘要；开启后仅当被折叠历史超过 `min_tokens` 才调用模型，
/// 结果按会话与折叠内容缓存，调用失败自动回退抽取式。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmSummaryConfig {
    /// 是否启用模型摘要
    pub enabled: bool,
    /// 摘要正文 token 上限
    pub max_tokens: usize,
    /// 触发模型摘要的最小历史 token
    pub min_tokens: i64,
}

impl Default for LlmSummaryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_tokens: 1000,
            min_tokens: 400,
        }
    }
}

impl LlmSummaryConfig {
    /// 启动期校验：启用时预算必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if self.max_tokens == 0 {
            anyhow::bail!("语义摘要 token 上限必须大于 0：llm.summary.max_tokens");
        }
        if self.min_tokens < 0 {
            anyhow::bail!("语义摘要触发阈值不能为负数：llm.summary.min_tokens");
        }
        Ok(())
    }
}

/// 记忆检索方式：关键词、向量与混合。
///
/// `vector` / `hybrid` 依赖 `[llm.embedding]`；未启用嵌入时启动期拒绝，
/// 检索运行期嵌入失败则自动降级为关键词。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RetrievalMode {
    /// 关键词 + 重要度 + 时间衰减
    #[default]
    Keyword,
    /// pgvector 语义召回
    Vector,
    /// 关键词与向量两路 RRF 融合
    Hybrid,
}

impl RetrievalMode {
    /// 是否需要文本嵌入（向量或混合检索）。
    pub fn uses_vector(self) -> bool {
        matches!(self, Self::Vector | Self::Hybrid)
    }
}

/// 长期记忆配置：默认启用关键词检索，向量召回作为可选演进。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmMemoryConfig {
    /// 是否启用：关闭时不注入、不暴露 `memory.save`、不执行保留策略
    pub enabled: bool,
    /// 检索方式：当前仅支持 keyword
    pub retrieval: RetrievalMode,
    /// 起跑时注入模型的记忆条数；0 表示不自动注入，由模型按需调用 `memory.search`
    pub start_inject: usize,
    /// 每次注入模型的最大记忆条数；也是 `memory.search` 的硬上限
    pub max_inject: usize,
    /// 单次注入的记忆 token 上限；与条数上限共同约束
    pub max_inject_tokens: usize,
    /// 相关性阈值：低于该得分的记忆不注入
    pub min_score: f64,
    /// 每个作用域参与打分的候选上限
    pub candidate_limit: i64,
    /// 每个作用域保留的最大记忆条数，超出按更新时间淘汰
    pub max_per_scope: i64,
    /// 默认保留天数；0 表示不过期
    pub default_ttl_days: u32,
}

impl Default for LlmMemoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            retrieval: RetrievalMode::Keyword,
            start_inject: 3,
            max_inject: 5,
            max_inject_tokens: 800,
            min_score: 0.2,
            candidate_limit: 50,
            max_per_scope: 500,
            default_ttl_days: 90,
        }
    }
}

impl LlmMemoryConfig {
    /// 启动期校验：启用时注入与保留边界必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if self.max_inject == 0 {
            anyhow::bail!("记忆注入条数必须大于 0：llm.memory.max_inject");
        }
        if self.max_inject > 8 {
            anyhow::bail!("记忆注入条数不得超过硬上限 8：llm.memory.max_inject");
        }
        if self.start_inject > self.max_inject {
            anyhow::bail!("起跑注入条数不得超过 max_inject：llm.memory.start_inject");
        }
        if self.max_inject_tokens == 0 {
            anyhow::bail!("记忆注入 token 上限必须大于 0：llm.memory.max_inject_tokens");
        }
        if !(0.0..=1.0).contains(&self.min_score) {
            anyhow::bail!("记忆相关性阈值必须在 0-1 之间：llm.memory.min_score");
        }
        if self.candidate_limit <= 0 {
            anyhow::bail!("记忆候选上限必须大于 0：llm.memory.candidate_limit");
        }
        if self.max_per_scope <= 0 {
            anyhow::bail!("记忆保留条数必须大于 0：llm.memory.max_per_scope");
        }
        if self.candidate_limit < i64::try_from(self.max_inject).unwrap_or(i64::MAX) {
            anyhow::bail!("记忆候选上限不得小于注入条数：llm.memory.candidate_limit");
        }
        Ok(())
    }
}

/// 知识库向量列固定维度：`kb_chunk.embedding vector(1024)`。
pub const KB_EMBEDDING_DIMENSION: u32 = 1024;

/// 文本嵌入配置：知识库向量写入与检索的前置。
///
/// 启用后由装配根构造 OpenAI 兼容嵌入客户端；写入与查询必须同一模型同一维度。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LlmEmbeddingConfig {
    /// 是否启用嵌入；未启用时知识库只做关键词检索
    pub enabled: bool,
    /// 提供方；留空复用 `[llm]` 的配置
    pub provider: String,
    /// 自定义端点；留空复用 `[llm]` 的配置
    pub base_url: String,
    /// API Key 所在环境变量名；留空复用 `[llm]` 的配置
    pub api_key_env: String,
    /// 嵌入模型名；写入与查询必须同一模型同一维度
    pub model: String,
    /// 向量维度：必须与初始化快照中 `vector(n)` 列定义一致
    pub dimension: u32,
}

impl LlmEmbeddingConfig {
    /// 启动期校验：启用时必须固定模型与向量维度。
    pub fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if self.model.trim().is_empty() {
            anyhow::bail!("启用文本嵌入时必须配置模型：llm.embedding.model");
        }
        if self.dimension != KB_EMBEDDING_DIMENSION {
            anyhow::bail!(
                "文本嵌入维度必须为 {KB_EMBEDDING_DIMENSION}（与 kb_chunk 向量列一致）：llm.embedding.dimension"
            );
        }
        Ok(())
    }
}

/// 队列 worker 配置：run 表即队列，沙箱内并发与重试节奏。
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmWorkerConfig {
    /// 同时执行的 run 上限
    pub concurrency: usize,
    /// 空闲轮询间隔（毫秒）
    pub poll_interval_ms: u64,
    /// 连续空轮询后的最大间隔（毫秒）
    pub max_poll_interval_ms: u64,
    /// 租约过期扫描间隔（秒）
    pub recover_interval_secs: u64,
    /// 租约时长（秒）：必须覆盖单次模型调用总超时
    pub lease_seconds: i64,
    /// 单 run 最大领取次数，超过即死信
    pub max_attempts: u32,
    /// 指数退避基数（秒）
    pub backoff_base_secs: u64,
    /// 指数退避上限（秒）
    pub backoff_max_secs: u64,
}

impl Default for LlmWorkerConfig {
    fn default() -> Self {
        Self {
            concurrency: 5,
            poll_interval_ms: 800,
            max_poll_interval_ms: 5_000,
            recover_interval_secs: 30,
            lease_seconds: 120,
            max_attempts: 3,
            backoff_base_secs: 5,
            backoff_max_secs: 60,
        }
    }
}

impl LlmWorkerConfig {
    /// 启动期校验：并发与重试边界必须可工作。
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.concurrency == 0 {
            anyhow::bail!("run 并发上限必须大于 0：llm.worker.concurrency");
        }
        if self.poll_interval_ms == 0 {
            anyhow::bail!("队列轮询间隔必须大于 0：llm.worker.poll_interval_ms");
        }
        if self.max_poll_interval_ms < self.poll_interval_ms {
            anyhow::bail!("队列最大轮询间隔不得小于基础间隔：llm.worker.max_poll_interval_ms");
        }
        if self.recover_interval_secs == 0 {
            anyhow::bail!("租约扫描间隔必须大于 0：llm.worker.recover_interval_secs");
        }
        if self.lease_seconds <= 0 {
            anyhow::bail!("租约时长必须大于 0：llm.worker.lease_seconds");
        }
        if self.max_attempts == 0 {
            anyhow::bail!("最大领取次数必须大于 0：llm.worker.max_attempts");
        }
        if self.backoff_base_secs == 0 {
            anyhow::bail!("退避基数必须大于 0：llm.worker.backoff_base_secs");
        }
        if self.backoff_max_secs < self.backoff_base_secs {
            anyhow::bail!("退避上限不得小于基数：llm.worker.backoff_max_secs");
        }
        Ok(())
    }
}

impl CaptchaConfig {
    /// 启动期校验：尺寸与阈值必须可生成、可判定。
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.fail_threshold_user <= 0 {
            anyhow::bail!("账号失败阈值必须大于 0：captcha.fail_threshold_user");
        }
        if self.fail_threshold_ip <= 0 {
            anyhow::bail!("IP 失败阈值必须大于 0：captcha.fail_threshold_ip");
        }
        if self.fail_window_minutes == 0 {
            anyhow::bail!("失败计数窗口必须大于 0：captcha.fail_window_minutes");
        }
        if self.challenge_ttl_seconds == 0 {
            anyhow::bail!("挑战有效期必须大于 0：captcha.challenge_ttl_seconds");
        }
        if self.ticket_ttl_seconds == 0 {
            anyhow::bail!("票据有效期必须大于 0：captcha.ticket_ttl_seconds");
        }
        if self.tolerance_px == 0 || self.tolerance_px > 20 {
            anyhow::bail!("位置容差必须在 1-20 之间：captcha.tolerance_px");
        }
        if self.max_attempts <= 0 {
            anyhow::bail!("挑战校验次数必须大于 0：captcha.max_attempts");
        }
        if self.issue_limit_per_minute <= 0 {
            anyhow::bail!("签发限流必须大于 0：captcha.issue_limit_per_minute");
        }
        if self.verify_limit_per_minute <= 0 {
            anyhow::bail!("校验限流必须大于 0：captcha.verify_limit_per_minute");
        }
        if self.width < 200 {
            anyhow::bail!("背景图宽度不能小于 200：captcha.width");
        }
        if self.height < 100 {
            anyhow::bail!("背景图高度不能小于 100：captcha.height");
        }
        if self.piece_size < 30 || self.piece_size > self.height / 2 {
            anyhow::bail!("拼图块边长必须在 30 到高度一半之间：captcha.piece_size");
        }
        if self.width <= self.piece_size * 2 + 20 {
            anyhow::bail!("背景图宽度不足以容纳拼图块与缺口：captcha.width");
        }
        Ok(())
    }
}

impl AppConfig {
    /// 从指定路径加载配置；路径缺省时回退到 `config/app.toml`。
    pub fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        let path = path.unwrap_or_else(|| Path::new("config/app.toml"));
        let content = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("读取配置文件 {} 失败: {e}", path.display()))?;
        let mut config: AppConfig = toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("解析配置文件 {} 失败: {e}", path.display()))?;
        config.apply_env();
        config.validate()?;
        Ok(config)
    }

    /// 敏感配置只从环境变量注入，不落配置文件。
    fn apply_env(&mut self) {
        if let Ok(url) = std::env::var("DATABASE_URL")
            && !url.is_empty()
        {
            self.database.url = url;
        }
        if let Ok(secret) = std::env::var("JWT_SECRET")
            && !secret.is_empty()
        {
            self.auth.jwt_secret = secret;
        }
        if let Ok(key) = std::env::var("SM2_PRIVATE_KEY")
            && !key.is_empty()
        {
            self.crypto.private_key = key;
        }
        if let Ok(url) = std::env::var("NATS_URL")
            && !url.is_empty()
        {
            self.bus.nats_url = url;
        }
    }

    fn validate(&self) -> anyhow::Result<()> {
        if self.database.url.is_empty() {
            anyhow::bail!("数据库连接串未配置：请设置环境变量 DATABASE_URL");
        }
        if self.auth.jwt_secret.is_empty() {
            anyhow::bail!("JWT 密钥未配置：请设置环境变量 JWT_SECRET");
        }
        if self.storage.local_root.trim().is_empty() {
            anyhow::bail!("本地存储根目录未配置：storage.local_root");
        }
        if self.storage.max_upload_mb == 0 {
            anyhow::bail!("上传大小上限必须大于 0：storage.max_upload_mb");
        }
        if self.storage.max_upload_mb > MAX_UPLOAD_MB {
            anyhow::bail!("上传大小上限不能超过 {MAX_UPLOAD_MB} MB：storage.max_upload_mb");
        }
        if self.storage.presign_ttl_seconds <= 0 {
            anyhow::bail!("预签名有效期必须大于 0：storage.presign_ttl_seconds");
        }
        if self.bus.backend == "nats" && self.bus.nats_url.trim().is_empty() {
            anyhow::bail!("NATS 连接串未配置：bus.nats_url 或环境变量 NATS_URL");
        }
        if self.bus.backend == "nats" && self.bus.connect_timeout_ms == 0 {
            anyhow::bail!("NATS 建连超时必须大于 0：bus.connect_timeout_ms");
        }
        if self.bus.publish_retry_attempts > 0 && self.bus.publish_retry_backoff_ms == 0 {
            anyhow::bail!("发布重试退避必须大于 0：bus.publish_retry_backoff_ms");
        }
        self.cors.validate()?;
        self.ws.validate()?;
        self.captcha.validate()?;
        self.crypto.validate()?;
        self.llm.validate()?;
        self.kb.quota.validate()?;
        Ok(())
    }

    /// 监听地址：`host:port`
    pub fn listen_addr(&self) -> String {
        format!("{}:{}", self.server.host, self.server.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn llm_config(extra: &str) -> LlmConfig {
        let content = format!(
            r#"
enabled = true
provider = "openai"
model = "test-model"
api_key_env = "LLM_API_KEY"
{extra}
"#
        );
        toml::from_str(&content).expect("配置解析失败")
    }

    #[test]
    fn requires_embedding_for_vector_or_hybrid_retrieval() {
        for mode in ["vector", "hybrid"] {
            let config = llm_config(&format!("[memory]\nretrieval = \"{mode}\""));
            let error = config.validate().unwrap_err().to_string();
            assert!(error.contains("llm.embedding.enabled"), "{error}");
        }
    }

    #[test]
    fn validates_export_endpoint_when_enabled() {
        let invalid = llm_config("[export]\nmode = \"otlp\"\nendpoint = \"collector:4318\"");
        let error = invalid.validate().unwrap_err().to_string();
        assert!(error.contains("llm.export.endpoint"), "{error}");

        let valid = llm_config(
            "[export]\nmode = \"otlp\"\nendpoint = \"http://collector:4318\"\ntimeout_seconds = 5",
        );
        valid.validate().unwrap();
    }

    #[test]
    fn accepts_vector_retrieval_with_embedding() {
        let config = llm_config(
            "[memory]\nretrieval = \"hybrid\"\n\
             [embedding]\nenabled = true\nmodel = \"BAAI/bge-m3\"\ndimension = 1024",
        );
        config.validate().unwrap();
    }

    #[test]
    fn accepts_keyword_retrieval() {
        let config = llm_config("[memory]\nretrieval = \"keyword\"");
        config.validate().unwrap();
    }

    #[test]
    fn requires_embedding_for_kb_vector_retrieval() {
        let config = llm_config("[rag]\nretrieval = \"vector\"");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.embedding.enabled"), "{error}");
    }

    #[test]
    fn accepts_kb_hybrid_without_embedding() {
        // 混合检索在无嵌入时降级为关键词，不阻止启动
        llm_config("[rag]\nretrieval = \"hybrid\"")
            .validate()
            .unwrap();
    }

    #[test]
    fn rejects_kb_min_similarity_out_of_range() {
        let config = llm_config("[rag]\nmin_similarity = 1.5");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.rag.min_similarity"), "{error}");
    }

    #[test]
    fn rejects_memory_inject_above_hard_cap() {
        let config = llm_config("[memory]\nmax_inject = 9");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.memory.max_inject"), "{error}");
    }

    #[test]
    fn memory_inject_defaults_to_soft_limit() {
        assert_eq!(LlmMemoryConfig::default().max_inject, 5);
        assert_eq!(LlmMemoryConfig::default().start_inject, 3);
    }

    #[test]
    fn rejects_start_inject_above_max_inject() {
        let config = llm_config("[memory]\nstart_inject = 6\nmax_inject = 5");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.memory.start_inject"), "{error}");
    }

    #[test]
    fn validates_prompt_eval_gate_mode_and_thresholds() {
        assert!(!LlmEvalConfig::default().is_off());
        let config = llm_config("[eval]\nmode = \"block\"");
        assert!(config.eval.is_block());

        let config = llm_config("[eval]\nmode = \"strict\"");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.eval.mode"), "{error}");

        let config = llm_config("[eval]\nmin_pass_rate = 1.5");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.eval.min_pass_rate"), "{error}");
    }

    #[test]
    fn rejects_realtime_variable_in_system_prompt() {
        let config = llm_config("system_prompt = \"现在是 {{now}}\"");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.system_prompt"), "{error}");
    }

    #[test]
    fn validates_enabled_embedding_model_and_dimension() {
        let config =
            llm_config("[embedding]\nenabled = true\nmodel = \"BAAI/bge-m3\"\ndimension = 1024");
        config.validate().unwrap();

        let config =
            llm_config("[embedding]\nenabled = true\nmodel = \"BAAI/bge-m3\"\ndimension = 768");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.embedding.dimension"), "{error}");

        let config = llm_config("[embedding]\nenabled = true\ndimension = 1024");
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("llm.embedding.model"), "{error}");
    }

    #[test]
    fn validates_cors_origins() {
        let allow_any: CorsConfig =
            toml::from_str("allowed_origins = [\"*\"]").expect("配置解析失败");
        allow_any.validate().unwrap();
        assert!(allow_any.allow_any());

        let valid: CorsConfig = toml::from_str("allowed_origins = [\"https://admin.example.com\"]")
            .expect("配置解析失败");
        valid.validate().unwrap();
        assert_eq!(
            valid.origins().collect::<Vec<_>>(),
            vec!["https://admin.example.com"]
        );

        let invalid: CorsConfig =
            toml::from_str("allowed_origins = [\"admin.example.com\"]").expect("配置解析失败");
        let error = invalid.validate().unwrap_err().to_string();
        assert!(error.contains("cors.allowed_origins"), "{error}");
    }
}
