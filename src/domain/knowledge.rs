//! 知识库领域：空间、目录、文档与四档空间授权契约。
//!
//! 边界：
//! - 授权以角色为唯一来源，空间等级只做累加上限，不引入 deny 与用户级例外；
//! - 基线只给读 / 问，写 / 管理必须显式授予或由 owner 承担；
//! - 可见性过滤由仓储层通过 `push_kb_scope` 下推到 SQL，业务层不做内存裁剪。

use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 空间类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbSpaceType {
    /// 个人空间：仅 owner 可见
    Personal = 1,
    /// 部门空间：本部门及下级基线可读 / 可问
    Department = 2,
    /// 公司空间：有工具的全员基线可读 / 可问
    Company = 3,
}

impl KbSpaceType {
    /// 落库值。
    pub fn as_i16(self) -> i16 {
        self as i16
    }

    /// 解析落库值；非法值返回 None。
    pub fn from_i16(value: i16) -> Option<Self> {
        match value {
            1 => Some(Self::Personal),
            2 => Some(Self::Department),
            3 => Some(Self::Company),
            _ => None,
        }
    }

    /// API 字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Department => "department",
            Self::Company => "company",
        }
    }

    /// 解析 API 字符串。
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "personal" => Some(Self::Personal),
            "department" => Some(Self::Department),
            "company" => Some(Self::Company),
            _ => None,
        }
    }

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Personal => "个人",
            Self::Department => "部门",
            Self::Company => "公司",
        }
    }
}

/// 空间授权等级：累计四档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KbGrantLevel {
    /// 读：查看空间、目录与文档正文
    Read = 1,
    /// 问：读 + 对话检索与引用
    Ask = 2,
    /// 写：问 + 新建 / 更新文档、上传入库
    Write = 3,
    /// 管理：写 + 删除、目录、概要、空间设置与授权
    Manage = 4,
}

impl KbGrantLevel {
    /// 落库值。
    pub fn as_i16(self) -> i16 {
        self as i16
    }

    /// 解析落库值；0 或非法值返回 None。
    pub fn from_i16(value: i16) -> Option<Self> {
        match value {
            1 => Some(Self::Read),
            2 => Some(Self::Ask),
            3 => Some(Self::Write),
            4 => Some(Self::Manage),
            _ => None,
        }
    }

    /// API / 审计字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Ask => "ask",
            Self::Write => "write",
            Self::Manage => "manage",
        }
    }

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Read => "读",
            Self::Ask => "问",
            Self::Write => "写",
            Self::Manage => "管理",
        }
    }

    /// 授予该等级时目标角色必须具备的工具集合（累计）。
    ///
    /// 授权只做加法：高等级隐含低等级能力，因此工具要求也累计。
    pub fn required_tools(self) -> &'static [&'static str] {
        match self {
            Self::Read => &["kb.read"],
            Self::Ask => &["kb.read", "kb.ask"],
            Self::Write => &[
                "kb.read",
                "kb.ask",
                "kb.doc.create",
                "kb.doc.update",
                "kb.ingest",
            ],
            Self::Manage => &[
                "kb.read",
                "kb.ask",
                "kb.doc.create",
                "kb.doc.update",
                "kb.ingest",
                "kb.doc.delete",
                "kb.folder.manage",
                "kb.summary.edit",
                "kb.space.manage",
                "kb.grant.manage",
            ],
        }
    }
}

/// 一次知识库访问的调用者身份：用于 SQL 可见性下推。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KbAccess {
    /// 调用者用户 id
    pub user_id: i64,
    /// 调用者部门子树（含本部门），顺位为祖先 → 自身 → 下级
    pub dept_ids: Vec<i64>,
    /// 调用者有效角色 id（仅启用角色）
    pub role_ids: Vec<i64>,
    /// 是否超级管理员：拥有全部空间的全部等级
    pub is_super: bool,
}

/// 知识空间。
#[derive(Debug, Clone)]
pub struct KbSpace {
    /// 主键
    pub id: i64,
    /// 空间名称
    pub name: String,
    /// 空间描述
    pub description: Option<String>,
    /// 空间类型
    pub space_type: KbSpaceType,
    /// owner，拥有全部等级
    pub owner_id: i64,
    /// 部门空间归属部门
    pub dept_id: Option<i64>,
    /// 1 启用 / 2 归档
    pub status: i16,
    /// 调用者在该空间的有效等级（列表 / 详情按调用者计算）
    pub grant_level: KbGrantLevel,
    /// 创建人
    pub created_by: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新人
    pub updated_by: Option<i64>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 空间创建参数。
#[derive(Debug, Clone)]
pub struct KbSpaceDraft {
    /// 空间名称
    pub name: String,
    /// 空间描述
    pub description: Option<String>,
    /// 空间类型
    pub space_type: KbSpaceType,
    /// 部门空间归属部门；个人与公司空间忽略
    pub dept_id: Option<i64>,
}

/// 空间列表筛选。
#[derive(Debug, Clone, Default)]
pub struct KbSpaceQuery {
    /// 名称模糊匹配
    pub keyword: Option<String>,
    /// 空间类型
    pub space_type: Option<KbSpaceType>,
    /// 1 启用 / 2 归档
    pub status: Option<i16>,
}

/// 目录。
#[derive(Debug, Clone)]
pub struct KbFolder {
    /// 主键
    pub id: i64,
    /// 所属空间
    pub space_id: i64,
    /// 父目录；根目录为空
    pub parent_id: Option<i64>,
    /// 目录名称
    pub name: String,
    /// 祖先路径，形如 `/1/2/`
    pub ancestors: String,
    /// 目录概要
    pub summary: Option<String>,
    /// 概要状态：0 无 / 1 编译中 / 2 已编译 / 3 失败
    pub summary_status: i16,
    /// 概要版本号
    pub summary_version: i32,
    /// 概要来源：0 无 / 1 AI 编译 / 2 人工编辑
    pub summary_source: i16,
    /// 编译所用提示词版本；人工编辑为空
    pub summary_prompt_version: Option<String>,
    /// 最近一次编译 / 人工编辑时间
    pub summary_compiled_at: Option<DateTime<Utc>>,
    /// 目录内文档数缓存
    pub doc_count: i32,
    /// 同级排序
    pub sort: i32,
    /// 创建人
    pub created_by: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新人
    pub updated_by: Option<i64>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 目录创建参数。
#[derive(Debug, Clone)]
pub struct KbFolderDraft {
    /// 父目录；根目录为空
    pub parent_id: Option<i64>,
    /// 目录名称
    pub name: String,
    /// 同级排序
    pub sort: i32,
}

/// 目录编辑参数：整体替换父目录与名称。
#[derive(Debug, Clone)]
pub struct KbFolderUpdate {
    /// 父目录；根目录为空
    pub parent_id: Option<i64>,
    /// 目录名称
    pub name: String,
    /// 同级排序
    pub sort: i32,
}

/// 文档。
#[derive(Debug, Clone)]
pub struct KbDocument {
    /// 主键
    pub id: i64,
    /// 所属空间
    pub space_id: i64,
    /// 所属目录
    pub folder_id: i64,
    /// 标题
    pub title: String,
    /// 文档类型
    pub doc_type: String,
    /// 引用文件；外部来源可为空
    pub file_id: Option<i64>,
    /// 来源类型
    pub source_type: String,
    /// 外部来源 id
    pub external_id: Option<String>,
    /// 外部来源地址
    pub source_url: Option<String>,
    /// 内容哈希
    pub content_hash: Option<String>,
    /// 状态：0 草稿 / 1 解析中 / 2 已索引 / 3 失败 / 4 归档
    pub status: i16,
    /// 切片数缓存
    pub chunk_count: i32,
    /// 最近失败原因
    pub error_msg: Option<String>,
    /// 创建人
    pub created_by: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新人
    pub updated_by: Option<i64>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

impl KbDocument {
    /// 状态 API 字符串。
    pub fn status_str(&self) -> &'static str {
        match self.status {
            1 => "parsing",
            2 => "indexed",
            3 => "failed",
            4 => "archived",
            _ => "draft",
        }
    }
}

/// 文档创建参数。
#[derive(Debug, Clone)]
pub struct KbDocumentDraft {
    /// 所属目录
    pub folder_id: i64,
    /// 标题
    pub title: String,
    /// 文档类型
    pub doc_type: String,
    /// 引用文件
    pub file_id: Option<i64>,
    /// 来源类型
    pub source_type: String,
    /// 内容哈希；摄取时由 sys_file 写入，用于同空间去重
    pub content_hash: Option<String>,
}

/// 文档编辑参数：标题与目录整体替换。
#[derive(Debug, Clone)]
pub struct KbDocumentUpdate {
    /// 所属目录
    pub folder_id: i64,
    /// 标题
    pub title: String,
}

/// 文档分页筛选。
#[derive(Debug, Clone)]
pub struct KbDocumentQuery {
    /// 标题模糊匹配
    pub keyword: Option<String>,
    /// 状态筛选
    pub status: Option<i16>,
    /// 目录筛选
    pub folder_id: Option<i64>,
    /// 页号，从 1 开始
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
}

impl Default for KbDocumentQuery {
    fn default() -> Self {
        Self {
            keyword: None,
            status: None,
            folder_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

/// 文档分页结果。
#[derive(Debug, Clone, Default)]
pub struct KbDocumentPage {
    /// 总数
    pub total: i64,
    /// 当前页
    pub list: Vec<KbDocument>,
}

/// 空间授权记录：角色 × 空间 × 等级。
#[derive(Debug, Clone)]
pub struct KbSpaceGrant {
    /// 主键
    pub id: i64,
    /// 空间 id
    pub space_id: i64,
    /// 角色 id
    pub role_id: i64,
    /// 角色编码
    pub role_code: String,
    /// 角色名称
    pub role_name: String,
    /// 授权等级
    pub grant_level: KbGrantLevel,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 摄取任务类型：上传后解析切片。
pub const KB_JOB_INGEST: &str = "ingest";
/// 摄取任务类型：重建既有文档切片。
pub const KB_JOB_REINDEX: &str = "reindex";
/// 摄取任务类型：编译目录概要。
pub const KB_JOB_COMPILE: &str = "compile";

/// 知识库异步任务。
#[derive(Debug, Clone)]
pub struct KbIngestJob {
    /// 主键
    pub id: i64,
    /// 关联文档；编译任务为空
    pub doc_id: Option<i64>,
    /// 关联目录；编译任务使用
    pub folder_id: Option<i64>,
    /// ingest / reindex / compile
    pub job_type: String,
    /// 当前阶段
    pub stage: Option<String>,
    /// 0 排队 / 1 运行 / 2 成功 / 3 失败 / 4 死信
    pub status: i16,
    /// 已尝试次数
    pub attempt: i32,
    /// 最大尝试次数
    pub max_attempts: i32,
    /// 下次可执行时间
    pub next_run_at: DateTime<Utc>,
    /// 租约到期时间
    pub lease_until: Option<DateTime<Utc>>,
    /// 最近一次错误
    pub last_error: Option<String>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 待写入切片。
#[derive(Debug, Clone, PartialEq)]
pub struct KbChunkDraft {
    /// 文档内序号，从 1 开始
    pub seq: i32,
    /// 切片正文
    pub content: String,
    /// 估算 token 数
    pub token_count: i32,
    /// 文本嵌入；未启用嵌入时为空
    pub embedding: Option<Vec<f32>>,
    /// 嵌入模型标识；写入与查询必须同一模型
    pub embedding_model: Option<String>,
    /// 嵌入维度
    pub embedding_dimension: Option<i32>,
}

/// 编译用的文档摘要条目。
#[derive(Debug, Clone)]
pub struct KbDocumentSnippet {
    /// 文档标题
    pub title: String,
    /// 首个切片片段
    pub snippet: Option<String>,
}

/// 目录概要保存参数。
#[derive(Debug, Clone)]
pub struct KbSummarySave {
    /// 概要正文；编译失败或仅置状态时为空
    pub summary: Option<String>,
    /// 概要状态
    pub status: i16,
    /// 来源：0 无 / 1 AI / 2 人工
    pub source: i16,
    /// 编译提示词版本
    pub prompt_version: Option<String>,
    /// 编译 / 编辑时间
    pub compiled_at: Option<DateTime<Utc>>,
    /// 是否递增版本号
    pub bump_version: bool,
    /// 人工编辑的乐观锁版本号；编译任务为空
    pub expected_version: Option<i32>,
}

/// 检索请求：词项由服务层切分，仓储层只负责 SQL 过滤与打分。
#[derive(Debug, Clone)]
pub struct KbSearchQuery {
    /// 已归一化并转义的检索词项
    pub terms: Vec<String>,
    /// 限定空间；None 表示调用者全部可见空间
    pub space_ids: Option<Vec<i64>>,
    /// 返回条数上限
    pub limit: i64,
}

/// 检索命中：仓储层原样返回，服务层生成片段、路径与引用。
#[derive(Debug, Clone)]
pub struct KbSearchHit {
    /// 空间 id
    pub space_id: i64,
    /// 目录 id
    pub folder_id: i64,
    /// 文档 id
    pub doc_id: i64,
    /// 切片 id
    pub chunk_id: i64,
    /// 文档标题
    pub title: String,
    /// 切片正文
    pub content: String,
    /// 切片序号
    pub seq: i32,
    /// 关键词得分
    pub score: f64,
    /// 向量余弦相似度（0..1）；关键词检索为 0
    pub similarity: f64,
}

/// 向量检索请求：模型与维度固定，避免跨模型召回。
#[derive(Debug, Clone)]
pub struct KbVectorQuery {
    /// 查询向量
    pub embedding: Vec<f32>,
    /// 写入时使用的嵌入模型
    pub model: String,
    /// 向量维度
    pub dimension: i32,
    /// 限定空间；None 表示调用者全部可见空间
    pub space_ids: Option<Vec<i64>>,
    /// 返回条数上限
    pub limit: i64,
}

/// 文本嵌入端口：写入与查询共用同一实现，测试可注入确定性向量。
#[async_trait]
pub trait KbEmbedder: Send + Sync {
    /// 写入与查询必须一致的模型标识。
    fn model(&self) -> &str;

    /// 向量维度，必须与 `kb_chunk.embedding` 列定义一致。
    fn dimension(&self) -> usize;

    /// 批量嵌入；返回顺序必须与输入一致。
    async fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>>;

    /// 语义召回的最低余弦相似度：低于该值的向量命中视为无关，不进入检索结果。
    ///
    /// 默认值按 1024 维 bge-m3 的相似度分布设定：无关文本通常低于 0.5，语义相关通常高于 0.5。
    /// 更换嵌入模型时可在适配器中覆盖，保证没有相关文档时引用为空。
    fn min_similarity(&self) -> f64 {
        0.5
    }
}

/// 知识库运行指标：全局聚合，仅供超级管理员查看。
#[derive(Debug, Clone, Default)]
pub struct KbMetrics {
    /// 未删除空间数
    pub spaces: i64,
    /// 归档空间数
    pub archived_spaces: i64,
    /// 未删除目录数
    pub folders: i64,
    /// 未删除文档数
    pub documents: i64,
    /// 已索引文档数
    pub indexed_documents: i64,
    /// 失败文档数
    pub failed_documents: i64,
    /// 切片总数
    pub chunks: i64,
    /// 已写入向量的切片数
    pub embedded_chunks: i64,
    /// 排队 / 执行中的任务数
    pub pending_jobs: i64,
    /// 死信任务数
    pub dead_jobs: i64,
    /// 近 24 小时检索次数
    pub queries_24h: i64,
    /// 近 24 小时无命中次数
    pub no_answer_24h: i64,
    /// 近 24 小时平均耗时（毫秒）
    pub avg_latency_ms_24h: f64,
    /// 近 24 小时 P95 耗时（毫秒）
    pub p95_latency_ms_24h: i64,
}

/// 检索日志条目。
#[derive(Debug, Clone)]
pub struct KbQueryLogEntry {
    /// 检索用户
    pub user_id: i64,
    /// 本次检索覆盖的空间 id
    pub space_ids: Vec<i64>,
    /// 查询文本
    pub query: String,
    /// 命中数
    pub hits: i32,
    /// 耗时毫秒
    pub latency_ms: i64,
    /// 关联 LLM run；可为空
    pub run_id: Option<i64>,
}

/// 文档类型解析端口：v1 只注册 Markdown / TXT。
pub trait KbParser: Send + Sync {
    /// 是否支持该文档类型。
    fn supports(&self, doc_type: &str) -> bool;

    /// 解析为纯文本；失败返回可直接展示的原因。
    fn parse(&self, doc_type: &str, bytes: &[u8]) -> Result<String, String>;
}

/// 切片端口：同一输入必须得到稳定切片，便于幂等重建。
pub trait KbChunker: Send + Sync {
    /// 切分正文；序号从 1 开始。
    fn chunk(&self, text: &str) -> Vec<KbChunkDraft>;
}

/// 知识库仓储：空间、目录、文档与空间授权。
#[async_trait]
pub trait KnowledgeRepository: Send + Sync {
    /// 调用者可见空间（按等级下限过滤，按类型与更新时间排序）。
    async fn list_spaces(
        &self,
        access: &KbAccess,
        query: &KbSpaceQuery,
    ) -> anyhow::Result<Vec<KbSpace>>;

    /// 调用者可见的单个空间；不可见按不存在处理。
    async fn find_space(&self, access: &KbAccess, id: i64) -> anyhow::Result<Option<KbSpace>>;

    /// 创建空间，owner 固定为创建人。
    async fn create_space(&self, draft: &KbSpaceDraft, operator: i64) -> anyhow::Result<KbSpace>;

    /// 更新空间名称与描述。
    async fn update_space(
        &self,
        id: i64,
        name: &str,
        description: Option<&str>,
        operator: i64,
    ) -> anyhow::Result<Option<KbSpace>>;

    /// 启用 / 归档空间。
    async fn set_space_status(
        &self,
        id: i64,
        status: i16,
        operator: i64,
    ) -> anyhow::Result<Option<KbSpace>>;

    /// 软删空间并同步软删目录、文档与授权。
    async fn delete_space(&self, id: i64, operator: i64) -> anyhow::Result<bool>;

    /// 空间内全部目录（未删除）。
    async fn list_folders(&self, space_id: i64) -> anyhow::Result<Vec<KbFolder>>;

    /// 按目录 id 查询（限定空间）。
    async fn find_folder(&self, space_id: i64, id: i64) -> anyhow::Result<Option<KbFolder>>;

    /// 按目录 id 查询（任务处理未知空间时使用）。
    async fn find_folder_by_id(&self, id: i64) -> anyhow::Result<Option<KbFolder>>;

    /// 关键词检索切片：可见空间条件在 SQL 内下推，只返回已索引文档。
    async fn search_chunks(
        &self,
        access: &KbAccess,
        query: &KbSearchQuery,
    ) -> anyhow::Result<Vec<KbSearchHit>>;

    /// 向量检索切片：按余弦距离召回，权限与模型过滤在 SQL 内下推。
    async fn search_chunks_vector(
        &self,
        access: &KbAccess,
        query: &KbVectorQuery,
    ) -> anyhow::Result<Vec<KbSearchHit>>;

    /// 写入检索日志；失败不阻断检索。
    async fn log_query(&self, entry: &KbQueryLogEntry) -> anyhow::Result<()>;

    /// 全局运行指标：空间 / 文档 / 切片 / 任务 / 近 24 小时检索。
    async fn kb_metrics(&self) -> anyhow::Result<KbMetrics>;

    /// 同父目录下名称是否已存在。
    async fn folder_name_exists(
        &self,
        space_id: i64,
        parent_id: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool>;

    /// 直接子目录数量。
    async fn count_child_folders(&self, space_id: i64, id: i64) -> anyhow::Result<i64>;

    /// 目录内未删除文档数量。
    async fn count_documents_in_folder(&self, space_id: i64, id: i64) -> anyhow::Result<i64>;

    /// 用户拥有的未删除空间数量：配额判定使用。
    async fn count_spaces_by_owner(&self, user_id: i64) -> anyhow::Result<i64>;

    /// 空间内未删除文档数量：配额判定使用。
    async fn count_documents_in_space(&self, space_id: i64) -> anyhow::Result<i64>;

    /// 空间内切片数量；可排除指定文档，用于重建前校验配额。
    async fn count_chunks_in_space(
        &self,
        space_id: i64,
        exclude_doc_id: Option<i64>,
    ) -> anyhow::Result<i64>;

    /// 创建目录；父目录由服务层校验。
    async fn create_folder(
        &self,
        space_id: i64,
        draft: &KbFolderDraft,
        operator: i64,
    ) -> anyhow::Result<KbFolder>;

    /// 重命名 / 移动目录并同步子孙 `ancestors`；返回 None 表示目录不存在。
    async fn update_folder(
        &self,
        space_id: i64,
        id: i64,
        draft: &KbFolderUpdate,
        operator: i64,
    ) -> anyhow::Result<Option<KbFolder>>;

    /// 软删空目录；返回是否命中。
    async fn delete_folder(&self, space_id: i64, id: i64, operator: i64) -> anyhow::Result<bool>;

    /// 文档分页。
    async fn page_documents(
        &self,
        space_id: i64,
        query: &KbDocumentQuery,
    ) -> anyhow::Result<KbDocumentPage>;

    /// 按文档 id 查询（限定空间）。
    async fn find_document(&self, space_id: i64, id: i64) -> anyhow::Result<Option<KbDocument>>;

    /// 按文档 id 查询（任务处理未知空间时使用）。
    async fn find_document_by_id(&self, id: i64) -> anyhow::Result<Option<KbDocument>>;

    /// 同空间内按内容哈希查询未删除文档。
    async fn find_document_by_hash(
        &self,
        space_id: i64,
        content_hash: &str,
    ) -> anyhow::Result<Option<KbDocument>>;

    /// 更新文档处理状态与失败原因。
    async fn set_document_status(
        &self,
        id: i64,
        status: i16,
        error_msg: Option<&str>,
    ) -> anyhow::Result<bool>;

    /// 标记文档已索引：写入内容哈希与切片数。
    async fn set_document_indexed(
        &self,
        id: i64,
        content_hash: Option<&str>,
        chunk_count: i32,
    ) -> anyhow::Result<bool>;

    /// 整体替换文档切片；返回写入数量。
    async fn replace_chunks(
        &self,
        space_id: i64,
        doc_id: i64,
        chunks: &[KbChunkDraft],
    ) -> anyhow::Result<usize>;

    /// 目录内文档标题与首个切片片段，供概要编译。
    async fn document_snippets(
        &self,
        space_id: i64,
        folder_id: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<KbDocumentSnippet>>;

    /// 保存目录概要：编译成功递增版本，人工编辑校验乐观锁。
    async fn save_folder_summary(
        &self,
        folder_id: i64,
        save: &KbSummarySave,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<KbFolder>>;

    /// 仅更新概要状态（编译中 / 失败），不改正文与版本。
    async fn set_summary_status(&self, folder_id: i64, status: i16) -> anyhow::Result<bool>;

    /// 创建文档记录；目录由服务层校验。
    async fn create_document(
        &self,
        space_id: i64,
        draft: &KbDocumentDraft,
        operator: i64,
    ) -> anyhow::Result<KbDocument>;

    /// 更新文档标题与目录。
    async fn update_document(
        &self,
        space_id: i64,
        id: i64,
        draft: &KbDocumentUpdate,
        operator: i64,
    ) -> anyhow::Result<Option<KbDocument>>;

    /// 软删文档并删除切片。
    async fn delete_document(&self, space_id: i64, id: i64, operator: i64) -> anyhow::Result<bool>;

    /// 任务入队：同文档 / 目录同类型在途任务复用；返回任务。
    async fn enqueue_job(
        &self,
        doc_id: Option<i64>,
        folder_id: Option<i64>,
        job_type: &str,
    ) -> anyhow::Result<KbIngestJob>;

    /// 领取一个到期任务（租约 + SKIP LOCKED）。
    async fn claim_job(&self) -> anyhow::Result<Option<KbIngestJob>>;

    /// 回收租约过期任务：未达上限重新排队，达到上限进入死信。
    async fn recover_expired_jobs(&self) -> anyhow::Result<u64>;

    /// 结束任务：成功直接完成；失败按尝试次数重排或进入死信。
    async fn finish_job(
        &self,
        id: i64,
        success: bool,
        error: Option<&str>,
    ) -> anyhow::Result<Option<KbIngestJob>>;

    /// 空间授权列表。
    async fn list_grants(&self, space_id: i64) -> anyhow::Result<Vec<KbSpaceGrant>>;

    /// 整体替换空间授权；返回替换后的列表。
    async fn replace_grants(
        &self,
        space_id: i64,
        grants: &[(i64, i16)],
        operator: i64,
    ) -> anyhow::Result<Vec<KbSpaceGrant>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_space_types_and_levels() {
        assert_eq!(KbSpaceType::parse("personal"), Some(KbSpaceType::Personal));
        assert_eq!(
            KbSpaceType::parse("department"),
            Some(KbSpaceType::Department)
        );
        assert_eq!(KbSpaceType::parse("company"), Some(KbSpaceType::Company));
        assert_eq!(KbSpaceType::parse("unknown"), None);

        for level in [
            KbGrantLevel::Read,
            KbGrantLevel::Ask,
            KbGrantLevel::Write,
            KbGrantLevel::Manage,
        ] {
            assert_eq!(KbGrantLevel::from_i16(level.as_i16()), Some(level));
            assert_eq!(KbGrantLevel::from_i16(level.as_i16()), Some(level));
        }
        assert_eq!(KbGrantLevel::from_i16(0), None);
        assert_eq!(KbGrantLevel::from_i16(5), None);
    }

    #[test]
    fn levels_are_cumulative() {
        assert!(KbGrantLevel::Manage > KbGrantLevel::Write);
        assert!(KbGrantLevel::Write > KbGrantLevel::Ask);
        assert!(KbGrantLevel::Ask > KbGrantLevel::Read);
    }

    #[test]
    fn required_tools_accumulate_by_level() {
        let read = KbGrantLevel::Read.required_tools();
        let manage = KbGrantLevel::Manage.required_tools();
        assert_eq!(read, &["kb.read"]);
        assert!(read.iter().all(|tool| manage.contains(tool)));
        assert!(manage.contains(&"kb.grant.manage"));
        assert!(manage.contains(&"kb.ingest"));
    }

    #[test]
    fn document_status_maps_to_api_string() {
        let doc = KbDocument {
            id: 1,
            space_id: 2,
            folder_id: 3,
            title: "文档".to_string(),
            doc_type: "markdown".to_string(),
            file_id: None,
            source_type: "upload".to_string(),
            external_id: None,
            source_url: None,
            content_hash: None,
            status: 2,
            chunk_count: 0,
            error_msg: None,
            created_by: 1,
            created_at: Utc::now(),
            updated_by: None,
            updated_at: Utc::now(),
        };
        assert_eq!(doc.status_str(), "indexed");
    }
}
