use std::sync::Arc;

use crate::bus::Bus;
use crate::cache::Cache;
use crate::config::AppConfig;
use crate::crypto::Crypto;
use crate::domain::HealthRepository;
use crate::domain::llm::{
    AgentRepository, ChatModel, ConversationRepository, MemoryRepository, ModelCatalog,
    ModelRepository, RunRepository,
};
use crate::domain::{
    ConfigRepository, DeptRepository, DictRepository, FileReferenceGuard, FileRepository,
    FinanceRepository, KbEmbedder, KnowledgeRepository, LogRepository, MenuRepository,
    MessageRepository, PostRepository, PromptRepository, RoleRepository, StorageRepository,
    ToolRepository, UserRepository,
};
use crate::service::audit::AuditService;
use crate::service::captcha::CaptchaBackgrounds;
use crate::service::file::StoragePolicy;
use crate::service::ws::Hub;

/// 各模块按需取用的仓库集合。
///
/// 装配根为每个接口注入同一 PgStore 的引用；业务模块只依赖自己需要的接口，
/// 不再持有聚合所有仓库的 Store（规范 01 / 02）。
pub struct Repositories {
    /// 用户仓储
    pub users: Arc<dyn UserRepository>,
    /// 角色仓储
    pub roles: Arc<dyn RoleRepository>,
    /// 菜单仓储
    pub menus: Arc<dyn MenuRepository>,
    /// 工具仓储
    pub tools: Arc<dyn ToolRepository>,
    /// 字典仓储
    pub dicts: Arc<dyn DictRepository>,
    /// 部门仓储
    pub depts: Arc<dyn DeptRepository>,
    /// 岗位仓储（公共配置，不参与数据范围）
    pub posts: Arc<dyn PostRepository>,
    /// 日志仓储（读取限定在范围条件内）
    pub logs: Arc<dyn LogRepository>,
    /// 文件仓储（读取限定在范围条件内）
    pub files: Arc<dyn FileRepository>,
    /// 文件引用保护（删除前由业务模块判定是否仍被引用）
    pub file_refs: Arc<dyn FileReferenceGuard>,
    /// 站内信仓储（按接收人隔离，不参与角色授权与数据范围）
    pub messages: Arc<dyn MessageRepository>,
    /// 存储连接仓储（全局配置，不参与数据范围）
    pub storages: Arc<dyn StorageRepository>,
    /// 配置参数仓储（全局参数，读取走缓存，不参与数据范围）
    pub configs: Arc<dyn ConfigRepository>,
    /// 财务仓储（凭证与预算按数据范围收窄）
    pub finance: Arc<dyn FinanceRepository>,
    /// 对话会话与消息仓储（读取限定当前用户）
    pub conversations: Arc<dyn ConversationRepository>,
    /// 运行与步骤仓储（run 表即队列）
    pub runs: Arc<dyn RunRepository>,
    /// 长期记忆仓储（检索注入与保留策略）
    pub memories: Arc<dyn MemoryRepository>,
    /// 提示词仓储（主表、版本历史与评测报告）
    pub prompts: Arc<dyn PromptRepository>,
    /// 知识库仓储（空间、目录、文档与空间授权）
    pub knowledge: Arc<dyn KnowledgeRepository>,
    /// Agent 仓储（身份、不可变版本与当前指针）
    pub agents: Arc<dyn AgentRepository>,
    /// 模型元数据仓储（启动期加载模型清单）
    pub llm_models: Arc<dyn ModelRepository>,
    /// 依赖健康探针（/api/health 的数据库连通性检查）
    pub health: Arc<dyn HealthRepository>,
}

/// 全局共享状态：配置、缓存、消息总线、审计写入与按模块拆分的仓库。
#[derive(Clone)]
pub struct AppState {
    /// 应用配置
    pub config: Arc<AppConfig>,
    /// 缓存入口
    pub cache: Arc<Cache>,
    /// 消息总线入口（未启用时为降级空实现）
    pub bus: Arc<Bus>,
    /// 仓库集合
    pub repos: Arc<Repositories>,
    /// 审计写入：只写不读，不暴露系统通道
    pub audit: Arc<AuditService>,
    /// 文件存储策略（上传上限、预签名有效期、本地根目录）
    pub storage_policy: Arc<StoragePolicy>,
    /// 登录验证码背景图池（启动时加载，空池回退程序化背景）
    pub captcha_backgrounds: Arc<CaptchaBackgrounds>,
    /// WebSocket 连接注册表（单实例内存，跨实例推送由消息总线承担）
    pub ws: Arc<Hub>,
    /// 模型调用入口；未启用或未编译 llm-genai 时为 None
    pub llm: Option<Arc<dyn ChatModel>>,
    /// 启动期加载的模型清单；未启用模型调用时为 None
    pub llm_catalog: Option<Arc<ModelCatalog>>,
    /// 知识库文本嵌入入口；未启用时为 None，检索降级为关键词
    pub kb_embedder: Option<Arc<dyn KbEmbedder>>,
    /// 加密通信上下文；未启用时为 None
    pub crypto: Option<Arc<Crypto>>,
    /// run 并发闸门：在线请求与 worker 共用，超出的 run 排队等待
    pub llm_semaphore: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    /// 由装配根构造全局共享状态。
    // 装配根集中注入全部依赖，拆结构体不增加可读性。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: AppConfig,
        cache: Arc<Cache>,
        bus: Arc<Bus>,
        repos: Arc<Repositories>,
        audit: Arc<AuditService>,
        storage_policy: Arc<StoragePolicy>,
        captcha_backgrounds: Arc<CaptchaBackgrounds>,
        ws: Arc<Hub>,
        llm: Option<Arc<dyn ChatModel>>,
        llm_catalog: Option<Arc<ModelCatalog>>,
        kb_embedder: Option<Arc<dyn KbEmbedder>>,
        crypto: Option<Arc<Crypto>>,
    ) -> Self {
        let llm_semaphore = Arc::new(tokio::sync::Semaphore::new(
            config.llm.worker.concurrency.max(1),
        ));
        Self {
            config: Arc::new(config),
            cache,
            bus,
            repos,
            audit,
            storage_policy,
            captcha_backgrounds,
            ws,
            llm,
            llm_catalog,
            kb_embedder,
            crypto,
            llm_semaphore,
        }
    }
}
