use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};

use crate::domain::{
    KbAccess, KbChunkDraft, KbDocument, KbDocumentDraft, KbDocumentPage, KbDocumentQuery,
    KbDocumentSnippet, KbDocumentUpdate, KbFolder, KbFolderDraft, KbFolderUpdate, KbGrantLevel,
    KbIngestJob, KbMetrics, KbQueryLogEntry, KbSearchHit, KbSearchQuery, KbSpace, KbSpaceDraft,
    KbSpaceGrant, KbSpaceQuery, KbSpaceType, KbSummarySave, KbVectorQuery, KnowledgeRepository,
};

use super::PgStore;
use super::scope_sql::{push_kb_level_expr, push_kb_scope};

/// 知识库表结构：存量库增量补齐；空库由初始化脚本建表。
const KNOWLEDGE_SCHEMA: &str = r#"
-- 知识库模块（L0）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_init.sql 初始化建表。
-- 约定：bigint 主键由应用层雪花 id 生成；时间使用 timestamptz；软删使用 deleted_at。

CREATE TABLE IF NOT EXISTS public.kb_space (
    id bigint NOT NULL,
    name character varying(128) NOT NULL,
    description text,
    space_type smallint NOT NULL,
    owner_id bigint NOT NULL REFERENCES public.sys_user(id),
    dept_id bigint REFERENCES public.sys_dept(id),
    status smallint DEFAULT 1 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT pk_kb_space PRIMARY KEY (id),
    CONSTRAINT ck_kb_space_type CHECK (space_type IN (1, 2, 3)),
    CONSTRAINT ck_kb_space_status CHECK (status IN (1, 2))
);

COMMENT ON TABLE public.kb_space IS '知识库空间：个人 / 部门 / 公司三级资源容器';
COMMENT ON COLUMN public.kb_space.id IS '空间主键（雪花 id）';
COMMENT ON COLUMN public.kb_space.name IS '空间名称';
COMMENT ON COLUMN public.kb_space.description IS '空间描述';
COMMENT ON COLUMN public.kb_space.space_type IS '空间类型：1=个人，2=部门，3=公司';
COMMENT ON COLUMN public.kb_space.owner_id IS '空间 owner，拥有全部等级';
COMMENT ON COLUMN public.kb_space.dept_id IS '部门空间归属部门；个人/公司为空';
COMMENT ON COLUMN public.kb_space.status IS '状态：1=启用，2=归档';
COMMENT ON COLUMN public.kb_space.created_by IS '创建人';
COMMENT ON COLUMN public.kb_space.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_space.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_space.updated_at IS '更新时间';
COMMENT ON COLUMN public.kb_space.deleted_at IS '软删时间；空表示未删除';

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_space_name
    ON public.kb_space (space_type, COALESCE(owner_id, 0), COALESCE(dept_id, 0), name)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_kb_space_owner ON public.kb_space (owner_id);
CREATE INDEX IF NOT EXISTS idx_kb_space_dept ON public.kb_space (dept_id);

CREATE TABLE IF NOT EXISTS public.kb_space_grant (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    role_id bigint NOT NULL REFERENCES public.sys_role(id),
    grant_level smallint NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_space_grant PRIMARY KEY (id),
    CONSTRAINT uq_kb_space_grant_space_role UNIQUE (space_id, role_id),
    CONSTRAINT ck_kb_space_grant_level CHECK (grant_level IN (1, 2, 3, 4))
);

COMMENT ON TABLE public.kb_space_grant IS '空间额外授权：角色 × 空间 × 等级；基线可见性不落此表';
COMMENT ON COLUMN public.kb_space_grant.id IS '授权主键（雪花 id）';
COMMENT ON COLUMN public.kb_space_grant.space_id IS '知识库空间 id';
COMMENT ON COLUMN public.kb_space_grant.role_id IS '角色 id，授权以角色为唯一来源';
COMMENT ON COLUMN public.kb_space_grant.grant_level IS '等级：1=读，2=问，3=写，4=管理';
COMMENT ON COLUMN public.kb_space_grant.created_by IS '创建人';
COMMENT ON COLUMN public.kb_space_grant.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_space_grant.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_space_grant.updated_at IS '更新时间';

CREATE INDEX IF NOT EXISTS idx_kb_space_grant_role
    ON public.kb_space_grant (role_id, space_id);

CREATE TABLE IF NOT EXISTS public.kb_folder (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    parent_id bigint REFERENCES public.kb_folder(id),
    name character varying(128) NOT NULL,
    ancestors text DEFAULT '' NOT NULL,
    summary text,
    summary_status smallint DEFAULT 0 NOT NULL,
    summary_version integer DEFAULT 0 NOT NULL,
    summary_source smallint DEFAULT 0 NOT NULL,
    summary_prompt_version character varying(64),
    summary_compiled_at timestamp with time zone,
    doc_count integer DEFAULT 0 NOT NULL,
    sort integer DEFAULT 0 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT pk_kb_folder PRIMARY KEY (id),
    CONSTRAINT ck_kb_folder_summary_status CHECK (summary_status IN (0, 1, 2, 3)),
    CONSTRAINT ck_kb_folder_summary_source CHECK (summary_source IN (0, 1, 2))
);

-- 存量库增量补齐：概要来源与编译信息
ALTER TABLE public.kb_folder ADD COLUMN IF NOT EXISTS summary_source smallint DEFAULT 0 NOT NULL;
ALTER TABLE public.kb_folder ADD COLUMN IF NOT EXISTS summary_prompt_version character varying(64);
ALTER TABLE public.kb_folder ADD COLUMN IF NOT EXISTS summary_compiled_at timestamp with time zone;

COMMENT ON TABLE public.kb_folder IS '知识库目录：空间内树形组织，承载 llm_wiki 概要';
COMMENT ON COLUMN public.kb_folder.id IS '目录主键（雪花 id）';
COMMENT ON COLUMN public.kb_folder.space_id IS '所属空间 id';
COMMENT ON COLUMN public.kb_folder.parent_id IS '父目录 id；根目录为空';
COMMENT ON COLUMN public.kb_folder.name IS '目录名称';
COMMENT ON COLUMN public.kb_folder.ancestors IS '祖先路径，形如 /1/2/';
COMMENT ON COLUMN public.kb_folder.summary IS '目录概要正文';
COMMENT ON COLUMN public.kb_folder.summary_status IS '概要状态：0=无，1=编译中，2=已编译，3=失败';
COMMENT ON COLUMN public.kb_folder.summary_version IS '概要版本号，编译成功后递增';
COMMENT ON COLUMN public.kb_folder.summary_source IS '概要来源：0=无，1=AI 编译，2=人工编辑';
COMMENT ON COLUMN public.kb_folder.summary_prompt_version IS '编译所用提示词版本；人工编辑为空';
COMMENT ON COLUMN public.kb_folder.summary_compiled_at IS '最近一次编译 / 人工编辑时间';
COMMENT ON COLUMN public.kb_folder.doc_count IS '目录内文档数缓存';
COMMENT ON COLUMN public.kb_folder.sort IS '同级排序值';
COMMENT ON COLUMN public.kb_folder.created_by IS '创建人';
COMMENT ON COLUMN public.kb_folder.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_folder.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_folder.updated_at IS '更新时间';
COMMENT ON COLUMN public.kb_folder.deleted_at IS '软删时间；空表示未删除';

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_folder_name
    ON public.kb_folder (space_id, COALESCE(parent_id, 0), name)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_kb_folder_space_parent
    ON public.kb_folder (space_id, parent_id);

CREATE TABLE IF NOT EXISTS public.kb_document (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    folder_id bigint NOT NULL REFERENCES public.kb_folder(id),
    title character varying(256) NOT NULL,
    doc_type character varying(32) NOT NULL,
    file_id bigint REFERENCES public.sys_file(id),
    source_type character varying(32) DEFAULT 'upload' NOT NULL,
    external_id character varying(256),
    source_url text,
    sync_cursor text,
    source_meta jsonb,
    content_hash character varying(64),
    status smallint DEFAULT 0 NOT NULL,
    chunk_count integer DEFAULT 0 NOT NULL,
    error_msg text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT pk_kb_document PRIMARY KEY (id),
    CONSTRAINT ck_kb_document_status CHECK (status IN (0, 1, 2, 3, 4))
);

COMMENT ON TABLE public.kb_document IS '知识库文档：引用 sys_file 或外部来源，不复制文件正文';
COMMENT ON COLUMN public.kb_document.id IS '文档主键（雪花 id）';
COMMENT ON COLUMN public.kb_document.space_id IS '所属空间 id';
COMMENT ON COLUMN public.kb_document.folder_id IS '所属目录 id';
COMMENT ON COLUMN public.kb_document.title IS '文档标题';
COMMENT ON COLUMN public.kb_document.doc_type IS '文档类型：markdown/text/pdf/docx/xlsx/html/image 等';
COMMENT ON COLUMN public.kb_document.file_id IS 'sys_file id；外部来源可为空';
COMMENT ON COLUMN public.kb_document.source_type IS '来源类型：upload/connector/url 等';
COMMENT ON COLUMN public.kb_document.external_id IS '外部来源唯一 id，做增量同步幂等';
COMMENT ON COLUMN public.kb_document.source_url IS '外部来源地址';
COMMENT ON COLUMN public.kb_document.sync_cursor IS '连接器同步游标';
COMMENT ON COLUMN public.kb_document.source_meta IS '来源扩展元数据';
COMMENT ON COLUMN public.kb_document.content_hash IS '内容哈希，用于同空间去重';
COMMENT ON COLUMN public.kb_document.status IS '状态：0=草稿，1=解析中，2=已索引，3=失败，4=归档';
COMMENT ON COLUMN public.kb_document.chunk_count IS '切片数缓存';
COMMENT ON COLUMN public.kb_document.error_msg IS '最近一次失败原因';
COMMENT ON COLUMN public.kb_document.created_by IS '创建人';
COMMENT ON COLUMN public.kb_document.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_document.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_document.updated_at IS '更新时间';
COMMENT ON COLUMN public.kb_document.deleted_at IS '软删时间；空表示未删除';

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_document_hash
    ON public.kb_document (space_id, content_hash)
    WHERE content_hash IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_kb_document_space_folder
    ON public.kb_document (space_id, folder_id);

CREATE INDEX IF NOT EXISTS idx_kb_document_status
    ON public.kb_document (status);

CREATE TABLE IF NOT EXISTS public.kb_chunk (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    doc_id bigint NOT NULL REFERENCES public.kb_document(id),
    seq integer NOT NULL,
    content text NOT NULL,
    token_count integer DEFAULT 0 NOT NULL,
    modality character varying(16) DEFAULT 'text' NOT NULL,
    asset_id bigint,
    page_no integer,
    bbox jsonb,
    ocr_confidence real,
    meta jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_chunk PRIMARY KEY (id),
    CONSTRAINT uq_kb_chunk_doc_seq UNIQUE (doc_id, seq)
);

-- L6：向量检索列；写入与查询必须同一模型同一维度
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedding vector(1024);
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedding_model character varying(128);
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedding_dimension integer;
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedded_at timestamp with time zone;

COMMENT ON TABLE public.kb_chunk IS '知识库切片：检索单位；L6 起按同一模型写入向量，关键词检索保持可用';
COMMENT ON COLUMN public.kb_chunk.id IS '切片主键（雪花 id）';
COMMENT ON COLUMN public.kb_chunk.space_id IS '所属空间 id，冗余用于权限过滤';
COMMENT ON COLUMN public.kb_chunk.doc_id IS '所属文档 id';
COMMENT ON COLUMN public.kb_chunk.seq IS '文档内切片序号';
COMMENT ON COLUMN public.kb_chunk.content IS '切片正文';
COMMENT ON COLUMN public.kb_chunk.token_count IS '估算 token 数';
COMMENT ON COLUMN public.kb_chunk.modality IS '模态：text/ocr/caption/image，默认 text';
COMMENT ON COLUMN public.kb_chunk.asset_id IS '视觉资产 id，预留字段';
COMMENT ON COLUMN public.kb_chunk.page_no IS '页码，预留视觉/PDF 引用';
COMMENT ON COLUMN public.kb_chunk.bbox IS '区域坐标，预留视觉引用';
COMMENT ON COLUMN public.kb_chunk.ocr_confidence IS 'OCR 置信度，预留';
COMMENT ON COLUMN public.kb_chunk.meta IS '切片扩展元数据';
COMMENT ON COLUMN public.kb_chunk.embedding IS '文本嵌入，pgvector 余弦距离；未启用嵌入时为空';
COMMENT ON COLUMN public.kb_chunk.embedding_model IS '嵌入模型标识；不同模型不互相召回';
COMMENT ON COLUMN public.kb_chunk.embedding_dimension IS '向量维度，必须与列定义一致';
COMMENT ON COLUMN public.kb_chunk.embedded_at IS '最近一次写入向量的时间';
COMMENT ON COLUMN public.kb_chunk.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_kb_chunk_space ON public.kb_chunk (space_id);
CREATE INDEX IF NOT EXISTS idx_kb_chunk_doc ON public.kb_chunk (doc_id);

CREATE INDEX IF NOT EXISTS idx_kb_chunk_embedding_hnsw
    ON public.kb_chunk USING hnsw (embedding vector_cosine_ops)
    WHERE embedding IS NOT NULL;

CREATE TABLE IF NOT EXISTS public.kb_ingest_job (
    id bigint NOT NULL,
    doc_id bigint REFERENCES public.kb_document(id),
    folder_id bigint REFERENCES public.kb_folder(id),
    job_type character varying(16) DEFAULT 'ingest' NOT NULL,
    stage character varying(32),
    status smallint DEFAULT 0 NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 3 NOT NULL,
    next_run_at timestamp with time zone DEFAULT now() NOT NULL,
    lease_until timestamp with time zone,
    last_error text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_ingest_job PRIMARY KEY (id),
    CONSTRAINT ck_kb_ingest_job_status CHECK (status IN (0, 1, 2, 3, 4))
);

-- 存量库增量补齐：编译任务以目录为单位，doc_id 允许为空
ALTER TABLE public.kb_ingest_job ALTER COLUMN doc_id DROP NOT NULL;
ALTER TABLE public.kb_ingest_job ADD COLUMN IF NOT EXISTS folder_id bigint REFERENCES public.kb_folder(id);

COMMENT ON TABLE public.kb_ingest_job IS '知识库异步任务：摄取 / 编译 / 重建，支持租约与重试';
COMMENT ON COLUMN public.kb_ingest_job.id IS '任务主键（雪花 id）';
COMMENT ON COLUMN public.kb_ingest_job.doc_id IS '关联文档 id；编译任务为空';
COMMENT ON COLUMN public.kb_ingest_job.folder_id IS '关联目录 id；编译任务使用';
COMMENT ON COLUMN public.kb_ingest_job.job_type IS '任务类型：ingest/compile/reindex';
COMMENT ON COLUMN public.kb_ingest_job.stage IS '当前阶段：queued/parse/chunk/index/compile 等';
COMMENT ON COLUMN public.kb_ingest_job.status IS '状态：0=排队，1=运行，2=成功，3=失败，4=死信';
COMMENT ON COLUMN public.kb_ingest_job.attempt IS '已尝试次数';
COMMENT ON COLUMN public.kb_ingest_job.max_attempts IS '最大尝试次数';
COMMENT ON COLUMN public.kb_ingest_job.next_run_at IS '下次可执行时间';
COMMENT ON COLUMN public.kb_ingest_job.lease_until IS '租约到期时间，防并发领取';
COMMENT ON COLUMN public.kb_ingest_job.last_error IS '最近一次错误';
COMMENT ON COLUMN public.kb_ingest_job.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_ingest_job.updated_at IS '更新时间';

CREATE INDEX IF NOT EXISTS idx_kb_ingest_job_claim
    ON public.kb_ingest_job (status, next_run_at);

CREATE INDEX IF NOT EXISTS idx_kb_ingest_job_doc
    ON public.kb_ingest_job (doc_id);

CREATE INDEX IF NOT EXISTS idx_kb_ingest_job_folder
    ON public.kb_ingest_job (folder_id);

-- 同一文档 / 目录同一类型最多一个在途任务，重复入队由唯一索引兜底
CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_ingest_job_active_doc
    ON public.kb_ingest_job (doc_id, job_type)
    WHERE status IN (0, 1) AND doc_id IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_ingest_job_active_folder
    ON public.kb_ingest_job (folder_id, job_type)
    WHERE status IN (0, 1) AND folder_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS public.kb_query_log (
    id bigint NOT NULL,
    user_id bigint NOT NULL REFERENCES public.sys_user(id),
    space_ids bigint[] DEFAULT '{}' NOT NULL,
    query text NOT NULL,
    hits integer DEFAULT 0 NOT NULL,
    latency_ms integer DEFAULT 0 NOT NULL,
    run_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_query_log PRIMARY KEY (id)
);

COMMENT ON TABLE public.kb_query_log IS '知识库检索日志：用于审计、调优与评测';
COMMENT ON COLUMN public.kb_query_log.id IS '日志主键（雪花 id）';
COMMENT ON COLUMN public.kb_query_log.user_id IS '检索用户 id';
COMMENT ON COLUMN public.kb_query_log.space_ids IS '本次检索覆盖的空间 id 集合';
COMMENT ON COLUMN public.kb_query_log.query IS '查询文本';
COMMENT ON COLUMN public.kb_query_log.hits IS '命中数';
COMMENT ON COLUMN public.kb_query_log.latency_ms IS '耗时毫秒';
COMMENT ON COLUMN public.kb_query_log.run_id IS '关联 LLM run id，可为空';
COMMENT ON COLUMN public.kb_query_log.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_kb_query_log_user_time
    ON public.kb_query_log (user_id, created_at);

CREATE INDEX IF NOT EXISTS idx_kb_query_log_spaces
    ON public.kb_query_log USING GIN (space_ids);
"#;

/// 建表咨询锁：并行测试会同时触发迁移，串行化 `CREATE TABLE IF NOT EXISTS`。
const KNOWLEDGE_SCHEMA_LOCK: i64 = 20261201;

/// 知识库表结构：只建表与索引，不写业务数据。
///
/// 已含最新列时直接返回，避免每次连接都执行 DDL、与业务事务争抢表锁。
pub(crate) async fn ensure_schema(pool: &PgPool) -> anyhow::Result<()> {
    let up_to_date: bool = sqlx::query_scalar(
        "SELECT
            EXISTS (SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public' AND table_name = 'kb_folder'
                      AND column_name = 'summary_compiled_at')
            AND EXISTS (SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public' AND table_name = 'kb_ingest_job'
                          AND column_name = 'folder_id')
            AND EXISTS (SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public' AND table_name = 'kb_chunk'
                          AND column_name = 'embedding')
            AND EXISTS (SELECT 1 FROM pg_constraint
                        WHERE conrelid = 'public.kb_folder'::regclass
                          AND conname = 'ck_kb_folder_summary_source')",
    )
    .fetch_one(pool)
    .await?;
    if up_to_date {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(KNOWLEDGE_SCHEMA_LOCK)
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(KNOWLEDGE_SCHEMA).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

const SPACE_RETURNING: &str = "id, name, description, space_type, owner_id, dept_id, status,
     created_by, created_at, updated_by, updated_at";

const FOLDER_RETURNING: &str = "id, space_id, parent_id, name, ancestors, summary, summary_status,
     summary_version, summary_source, summary_prompt_version, summary_compiled_at, doc_count,
     sort, created_by, created_at, updated_by, updated_at";

const DOCUMENT_RETURNING: &str = "id, space_id, folder_id, title, doc_type, file_id, source_type,
     external_id, source_url, content_hash, status, chunk_count, error_msg, created_by,
     created_at, updated_by, updated_at";

#[derive(Debug, FromRow)]
struct SpaceRow {
    id: i64,
    name: String,
    description: Option<String>,
    space_type: i16,
    owner_id: i64,
    dept_id: Option<i64>,
    status: i16,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
    grant_level: i16,
}

impl From<SpaceRow> for KbSpace {
    fn from(row: SpaceRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            space_type: KbSpaceType::from_i16(row.space_type).unwrap_or(KbSpaceType::Personal),
            owner_id: row.owner_id,
            dept_id: row.dept_id,
            status: row.status,
            grant_level: KbGrantLevel::from_i16(row.grant_level).unwrap_or(KbGrantLevel::Read),
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct FolderRow {
    id: i64,
    space_id: i64,
    parent_id: Option<i64>,
    name: String,
    ancestors: String,
    summary: Option<String>,
    summary_status: i16,
    summary_version: i32,
    summary_source: i16,
    summary_prompt_version: Option<String>,
    summary_compiled_at: Option<DateTime<Utc>>,
    doc_count: i32,
    sort: i32,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<FolderRow> for KbFolder {
    fn from(row: FolderRow) -> Self {
        Self {
            id: row.id,
            space_id: row.space_id,
            parent_id: row.parent_id,
            name: row.name,
            ancestors: row.ancestors,
            summary: row.summary,
            summary_status: row.summary_status,
            summary_version: row.summary_version,
            summary_source: row.summary_source,
            summary_prompt_version: row.summary_prompt_version,
            summary_compiled_at: row.summary_compiled_at,
            doc_count: row.doc_count,
            sort: row.sort,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct DocumentRow {
    id: i64,
    space_id: i64,
    folder_id: i64,
    title: String,
    doc_type: String,
    file_id: Option<i64>,
    source_type: String,
    external_id: Option<String>,
    source_url: Option<String>,
    content_hash: Option<String>,
    status: i16,
    chunk_count: i32,
    error_msg: Option<String>,
    created_by: i64,
    created_at: DateTime<Utc>,
    updated_by: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<DocumentRow> for KbDocument {
    fn from(row: DocumentRow) -> Self {
        Self {
            id: row.id,
            space_id: row.space_id,
            folder_id: row.folder_id,
            title: row.title,
            doc_type: row.doc_type,
            file_id: row.file_id,
            source_type: row.source_type,
            external_id: row.external_id,
            source_url: row.source_url,
            content_hash: row.content_hash,
            status: row.status,
            chunk_count: row.chunk_count,
            error_msg: row.error_msg,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct GrantRow {
    id: i64,
    space_id: i64,
    role_id: i64,
    role_code: String,
    role_name: String,
    grant_level: i16,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<GrantRow> for KbSpaceGrant {
    fn from(row: GrantRow) -> Self {
        Self {
            id: row.id,
            space_id: row.space_id,
            role_id: row.role_id,
            role_code: row.role_code,
            role_name: row.role_name,
            grant_level: KbGrantLevel::from_i16(row.grant_level).unwrap_or(KbGrantLevel::Read),
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const JOB_RETURNING: &str = "id, doc_id, folder_id, job_type, stage, status, attempt, max_attempts,
     next_run_at, lease_until, last_error, created_at, updated_at";

/// 带表别名的 RETURNING 列，供 `UPDATE ... FROM` 使用，避免 id 歧义。
const JOB_RETURNING_ALIASED: &str =
    "j.id, j.doc_id, j.folder_id, j.job_type, j.stage, j.status, j.attempt, j.max_attempts,
     j.next_run_at, j.lease_until, j.last_error, j.created_at, j.updated_at";

#[derive(Debug, FromRow)]
struct JobRow {
    id: i64,
    doc_id: Option<i64>,
    folder_id: Option<i64>,
    job_type: String,
    stage: Option<String>,
    status: i16,
    attempt: i32,
    max_attempts: i32,
    next_run_at: DateTime<Utc>,
    lease_until: Option<DateTime<Utc>>,
    last_error: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<JobRow> for KbIngestJob {
    fn from(row: JobRow) -> Self {
        Self {
            id: row.id,
            doc_id: row.doc_id,
            folder_id: row.folder_id,
            job_type: row.job_type,
            stage: row.stage,
            status: row.status,
            attempt: row.attempt,
            max_attempts: row.max_attempts,
            next_run_at: row.next_run_at,
            lease_until: row.lease_until,
            last_error: row.last_error,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct SearchHitRow {
    space_id: i64,
    folder_id: i64,
    doc_id: i64,
    chunk_id: i64,
    title: String,
    content: String,
    seq: i32,
    score: f64,
    similarity: f64,
}

#[derive(Debug, FromRow)]
struct MetricsRow {
    spaces: i64,
    archived_spaces: i64,
    folders: i64,
    documents: i64,
    indexed_documents: i64,
    failed_documents: i64,
    chunks: i64,
    embedded_chunks: i64,
    pending_jobs: i64,
    dead_jobs: i64,
    queries_24h: i64,
    no_answer_24h: i64,
    avg_latency_ms_24h: f64,
    p95_latency_ms_24h: f64,
}

impl From<MetricsRow> for KbMetrics {
    fn from(row: MetricsRow) -> Self {
        Self {
            spaces: row.spaces,
            archived_spaces: row.archived_spaces,
            folders: row.folders,
            documents: row.documents,
            indexed_documents: row.indexed_documents,
            failed_documents: row.failed_documents,
            chunks: row.chunks,
            embedded_chunks: row.embedded_chunks,
            pending_jobs: row.pending_jobs,
            dead_jobs: row.dead_jobs,
            queries_24h: row.queries_24h,
            no_answer_24h: row.no_answer_24h,
            avg_latency_ms_24h: row.avg_latency_ms_24h,
            p95_latency_ms_24h: row.p95_latency_ms_24h.round() as i64,
        }
    }
}

impl From<SearchHitRow> for KbSearchHit {
    fn from(row: SearchHitRow) -> Self {
        Self {
            space_id: row.space_id,
            folder_id: row.folder_id,
            doc_id: row.doc_id,
            chunk_id: row.chunk_id,
            title: row.title,
            content: row.content,
            seq: row.seq,
            score: row.score,
            similarity: row.similarity,
        }
    }
}

/// 由父目录 ancestors 与父目录 id 计算子目录 ancestors（始终以 `/` 开头与结尾）。
fn child_ancestors(parent_ancestors: &str, parent_id: i64) -> String {
    format!("{}/{parent_id}/", parent_ancestors.trim_end_matches('/'))
}

/// 目录自身的路径：根目录为 `/id/`，子目录为 `祖先/id/`。
fn folder_path(ancestors: &str, id: i64) -> String {
    child_ancestors(ancestors, id)
}

/// pgvector 文本字面量：`[0.1,0.2,...]`，由 SQL 侧 `::vector` 转换。
fn vector_literal(values: &[f32]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(f32::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// 空间查询的列与有效等级表达式：别名固定为 `s`。
fn push_space_select(qb: &mut QueryBuilder<'_, Postgres>, access: &KbAccess) {
    qb.push(
        "SELECT s.id, s.name, s.description, s.space_type, s.owner_id, s.dept_id, s.status,
             s.created_by, s.created_at, s.updated_by, s.updated_at, ",
    );
    push_kb_level_expr(qb, access);
    qb.push(" AS grant_level FROM kb_space s");
}

/// 文档筛选条件：别名固定为 `d`。
fn push_document_filters(qb: &mut QueryBuilder<'_, Postgres>, query: &KbDocumentQuery) {
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        qb.push(" AND d.title ILIKE ")
            .push_bind(format!("%{keyword}%"));
    }
    if let Some(status) = query.status {
        qb.push(" AND d.status = ").push_bind(status);
    }
    if let Some(folder_id) = query.folder_id {
        qb.push(" AND d.folder_id = ").push_bind(folder_id);
    }
}

#[async_trait]
impl KnowledgeRepository for PgStore {
    async fn list_spaces(
        &self,
        access: &KbAccess,
        query: &KbSpaceQuery,
    ) -> anyhow::Result<Vec<KbSpace>> {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new("");
        push_space_select(&mut qb, access);
        qb.push(" WHERE s.deleted_at IS NULL AND (");
        push_kb_scope(&mut qb, access, KbGrantLevel::Read);
        qb.push(")");
        if let Some(keyword) = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            qb.push(" AND s.name ILIKE ")
                .push_bind(format!("%{keyword}%"));
        }
        if let Some(space_type) = query.space_type {
            qb.push(" AND s.space_type = ")
                .push_bind(space_type.as_i16());
        }
        if let Some(status) = query.status {
            qb.push(" AND s.status = ").push_bind(status);
        }
        qb.push(" ORDER BY s.space_type, s.updated_at DESC, s.id DESC");
        let rows = qb
            .build_query_as::<SpaceRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_space(&self, access: &KbAccess, id: i64) -> anyhow::Result<Option<KbSpace>> {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new("");
        push_space_select(&mut qb, access);
        qb.push(" WHERE s.deleted_at IS NULL AND s.id = ")
            .push_bind(id)
            .push(" AND (");
        push_kb_scope(&mut qb, access, KbGrantLevel::Read);
        qb.push(")");
        let row = qb
            .build_query_as::<SpaceRow>()
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn create_space(&self, draft: &KbSpaceDraft, operator: i64) -> anyhow::Result<KbSpace> {
        let id = self.ids.next_id()?;
        let sql = format!(
            "INSERT INTO kb_space
                (id, name, description, space_type, owner_id, dept_id, status, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, 1, $7, $7)
             RETURNING {SPACE_RETURNING}, 4::smallint AS grant_level"
        );
        let row = sqlx::query_as::<_, SpaceRow>(&sql)
            .bind(id)
            .bind(&draft.name)
            .bind(&draft.description)
            .bind(draft.space_type.as_i16())
            .bind(operator)
            .bind(draft.dept_id)
            .bind(operator)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.into())
    }

    async fn update_space(
        &self,
        id: i64,
        name: &str,
        description: Option<&str>,
        operator: i64,
    ) -> anyhow::Result<Option<KbSpace>> {
        let sql = format!(
            "UPDATE kb_space
             SET name = $2, description = $3, updated_by = $4, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING {SPACE_RETURNING}, 4::smallint AS grant_level"
        );
        let row = sqlx::query_as::<_, SpaceRow>(&sql)
            .bind(id)
            .bind(name)
            .bind(description)
            .bind(operator)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn set_space_status(
        &self,
        id: i64,
        status: i16,
        operator: i64,
    ) -> anyhow::Result<Option<KbSpace>> {
        let sql = format!(
            "UPDATE kb_space
             SET status = $2, updated_by = $3, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING {SPACE_RETURNING}, 4::smallint AS grant_level"
        );
        let row = sqlx::query_as::<_, SpaceRow>(&sql)
            .bind(id)
            .bind(status)
            .bind(operator)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn delete_space(&self, id: i64, operator: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let deleted = sqlx::query(
            "UPDATE kb_space SET deleted_at = now(), updated_by = $2, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        if deleted.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        sqlx::query("DELETE FROM kb_chunk WHERE space_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE kb_ingest_job SET status = 4, lease_until = NULL,
                last_error = '空间已删除', updated_at = now()
             WHERE status IN (0, 1)
               AND (doc_id IN (SELECT id FROM kb_document WHERE space_id = $1)
                    OR folder_id IN (SELECT id FROM kb_folder WHERE space_id = $1))",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE kb_document SET deleted_at = now(), updated_by = $2, updated_at = now()
             WHERE space_id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE kb_folder SET deleted_at = now(), updated_by = $2, updated_at = now()
             WHERE space_id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM kb_space_grant WHERE space_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn list_folders(&self, space_id: i64) -> anyhow::Result<Vec<KbFolder>> {
        let rows = sqlx::query_as::<_, FolderRow>(&format!(
            "SELECT {FOLDER_RETURNING} FROM kb_folder
             WHERE space_id = $1 AND deleted_at IS NULL
             ORDER BY sort, name, id"
        ))
        .bind(space_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find_folder(&self, space_id: i64, id: i64) -> anyhow::Result<Option<KbFolder>> {
        let rows = sqlx::query_as::<_, FolderRow>(&format!(
            "SELECT {FOLDER_RETURNING} FROM kb_folder
             WHERE space_id = $1 AND id = $2 AND deleted_at IS NULL"
        ))
        .bind(space_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(rows.map(Into::into))
    }

    async fn folder_name_exists(
        &self,
        space_id: i64,
        parent_id: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM kb_folder
                WHERE space_id = $1 AND COALESCE(parent_id, 0) = COALESCE($2, 0)
                  AND name = $3 AND deleted_at IS NULL
                  AND ($4::bigint IS NULL OR id <> $4)
             )",
        )
        .bind(space_id)
        .bind(parent_id)
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn count_child_folders(&self, space_id: i64, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_folder
             WHERE space_id = $1 AND parent_id = $2 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn count_documents_in_folder(&self, space_id: i64, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_document
             WHERE space_id = $1 AND folder_id = $2 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn count_spaces_by_owner(&self, user_id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_space WHERE owner_id = $1 AND deleted_at IS NULL",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn count_documents_in_space(&self, space_id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_document WHERE space_id = $1 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn count_chunks_in_space(
        &self,
        space_id: i64,
        exclude_doc_id: Option<i64>,
    ) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM kb_chunk
             WHERE space_id = $1 AND ($2::bigint IS NULL OR doc_id <> $2)",
        )
        .bind(space_id)
        .bind(exclude_doc_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    async fn create_folder(
        &self,
        space_id: i64,
        draft: &KbFolderDraft,
        operator: i64,
    ) -> anyhow::Result<KbFolder> {
        let mut tx = self.pool.begin().await?;
        let ancestors = match draft.parent_id {
            None => String::new(),
            Some(parent_id) => {
                let parent: Option<(String,)> = sqlx::query_as(
                    "SELECT ancestors FROM kb_folder
                     WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
                )
                .bind(parent_id)
                .bind(space_id)
                .fetch_optional(&mut *tx)
                .await?;
                let Some((parent_ancestors,)) = parent else {
                    anyhow::bail!("父目录不存在");
                };
                child_ancestors(&parent_ancestors, parent_id)
            }
        };
        let id = self.ids.next_id()?;
        let sql = format!(
            "INSERT INTO kb_folder
                (id, space_id, parent_id, name, ancestors, sort, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
             RETURNING {FOLDER_RETURNING}"
        );
        let row = sqlx::query_as::<_, FolderRow>(&sql)
            .bind(id)
            .bind(space_id)
            .bind(draft.parent_id)
            .bind(&draft.name)
            .bind(&ancestors)
            .bind(draft.sort)
            .bind(operator)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.into())
    }

    async fn update_folder(
        &self,
        space_id: i64,
        id: i64,
        draft: &KbFolderUpdate,
        operator: i64,
    ) -> anyhow::Result<Option<KbFolder>> {
        let mut tx = self.pool.begin().await?;
        let current: Option<(String,)> = sqlx::query_as(
            "SELECT ancestors FROM kb_folder
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((old_ancestors,)) = current else {
            tx.rollback().await?;
            return Ok(None);
        };

        let new_ancestors = match draft.parent_id {
            None => String::new(),
            Some(parent_id) => {
                let parent: Option<(String,)> = sqlx::query_as(
                    "SELECT ancestors FROM kb_folder
                     WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
                )
                .bind(parent_id)
                .bind(space_id)
                .fetch_optional(&mut *tx)
                .await?;
                let Some((parent_ancestors,)) = parent else {
                    anyhow::bail!("父目录不存在");
                };
                if parent_id == id || parent_ancestors.contains(&format!("/{id}/")) {
                    anyhow::bail!("不能移动到自身或下级目录");
                }
                child_ancestors(&parent_ancestors, parent_id)
            }
        };

        let sql = format!(
            "UPDATE kb_folder
             SET parent_id = $2, name = $3, sort = $4, ancestors = $5,
                 summary_status = 0, updated_by = $6, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
             RETURNING {FOLDER_RETURNING}"
        );
        let row = sqlx::query_as::<_, FolderRow>(&sql)
            .bind(id)
            .bind(draft.parent_id)
            .bind(&draft.name)
            .bind(draft.sort)
            .bind(&new_ancestors)
            .bind(operator)
            .fetch_one(&mut *tx)
            .await?;

        // 目录自身路径变化时，同步全部子孙的 ancestors 前缀
        let old_path = folder_path(&old_ancestors, id);
        let new_path = folder_path(&new_ancestors, id);
        if old_path != new_path {
            sqlx::query(
                "UPDATE kb_folder
                 SET ancestors = $2 || substring(ancestors from $3),
                     summary_status = 0, updated_by = $4, updated_at = now()
                 WHERE space_id = $1 AND ancestors LIKE $5 || '%'
                   AND id <> $6 AND deleted_at IS NULL",
            )
            .bind(space_id)
            .bind(&new_path)
            .bind(i32::try_from(old_path.chars().count() + 1).unwrap_or(i32::MAX))
            .bind(operator)
            .bind(&old_path)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn delete_folder(&self, space_id: i64, id: i64, operator: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(
            "UPDATE kb_folder SET deleted_at = now(), updated_by = $3, updated_at = now()
             WHERE space_id = $1 AND id = $2 AND deleted_at IS NULL",
        )
        .bind(space_id)
        .bind(id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE kb_ingest_job SET status = 4, lease_until = NULL,
                last_error = '目录已删除', updated_at = now()
             WHERE folder_id = $1 AND status IN (0, 1)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn page_documents(
        &self,
        space_id: i64,
        query: &KbDocumentQuery,
    ) -> anyhow::Result<KbDocumentPage> {
        let mut count_qb: QueryBuilder<'_, Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM kb_document d WHERE d.space_id = ");
        count_qb
            .push_bind(space_id)
            .push(" AND d.deleted_at IS NULL");
        push_document_filters(&mut count_qb, query);
        let (total,): (i64,) = count_qb.build_query_as().fetch_one(&self.pool).await?;

        let mut list_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
            "SELECT {DOCUMENT_RETURNING} FROM kb_document d WHERE d.space_id = "
        ));
        list_qb
            .push_bind(space_id)
            .push(" AND d.deleted_at IS NULL");
        push_document_filters(&mut list_qb, query);
        list_qb
            .push(" ORDER BY d.updated_at DESC, d.id DESC LIMIT ")
            .push_bind(query.page_size)
            .push(" OFFSET ")
            .push_bind((query.page.max(1) - 1) * query.page_size);
        let rows = list_qb
            .build_query_as::<DocumentRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(KbDocumentPage {
            total,
            list: rows.into_iter().map(Into::into).collect(),
        })
    }

    async fn find_document(&self, space_id: i64, id: i64) -> anyhow::Result<Option<KbDocument>> {
        let row = sqlx::query_as::<_, DocumentRow>(&format!(
            "SELECT {DOCUMENT_RETURNING} FROM kb_document
             WHERE space_id = $1 AND id = $2 AND deleted_at IS NULL"
        ))
        .bind(space_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_document_by_id(&self, id: i64) -> anyhow::Result<Option<KbDocument>> {
        let row = sqlx::query_as::<_, DocumentRow>(&format!(
            "SELECT {DOCUMENT_RETURNING} FROM kb_document
             WHERE id = $1 AND deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_document_by_hash(
        &self,
        space_id: i64,
        content_hash: &str,
    ) -> anyhow::Result<Option<KbDocument>> {
        let row = sqlx::query_as::<_, DocumentRow>(&format!(
            "SELECT {DOCUMENT_RETURNING} FROM kb_document
             WHERE space_id = $1 AND content_hash = $2 AND deleted_at IS NULL
             ORDER BY id DESC LIMIT 1"
        ))
        .bind(space_id)
        .bind(content_hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn set_document_status(
        &self,
        id: i64,
        status: i16,
        error_msg: Option<&str>,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE kb_document
             SET status = $2, error_msg = $3, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(status)
        .bind(error_msg)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn set_document_indexed(
        &self,
        id: i64,
        content_hash: Option<&str>,
        chunk_count: i32,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE kb_document
             SET status = 2, error_msg = NULL,
                 content_hash = COALESCE($2, content_hash), chunk_count = $3,
                 updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(content_hash)
        .bind(chunk_count)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn replace_chunks(
        &self,
        space_id: i64,
        doc_id: i64,
        chunks: &[KbChunkDraft],
    ) -> anyhow::Result<usize> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM kb_chunk WHERE doc_id = $1")
            .bind(doc_id)
            .execute(&mut *tx)
            .await?;
        for chunk in chunks {
            let embedding = match &chunk.embedding {
                Some(values) => {
                    if values.iter().any(|value| !value.is_finite()) {
                        anyhow::bail!("切片向量包含非法数值");
                    }
                    Some(vector_literal(values))
                }
                None => None,
            };
            let embedded_at = embedding.as_ref().map(|_| Utc::now());
            sqlx::query(
                "INSERT INTO kb_chunk
                    (id, space_id, doc_id, seq, content, token_count,
                     embedding, embedding_model, embedding_dimension, embedded_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7::vector, $8, $9, $10)",
            )
            .bind(self.ids.next_id()?)
            .bind(space_id)
            .bind(doc_id)
            .bind(chunk.seq)
            .bind(&chunk.content)
            .bind(chunk.token_count)
            .bind(embedding)
            .bind(&chunk.embedding_model)
            .bind(chunk.embedding_dimension)
            .bind(embedded_at)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(chunks.len())
    }

    async fn document_snippets(
        &self,
        space_id: i64,
        folder_id: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<KbDocumentSnippet>> {
        let rows = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT d.title, c.content
             FROM kb_document d
             LEFT JOIN LATERAL (
                 SELECT content FROM kb_chunk WHERE doc_id = d.id ORDER BY seq LIMIT 1
             ) c ON TRUE
             WHERE d.space_id = $1 AND d.folder_id = $2
               AND d.deleted_at IS NULL AND d.status = 2
             ORDER BY d.updated_at DESC, d.id DESC
             LIMIT $3",
        )
        .bind(space_id)
        .bind(folder_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(title, snippet)| KbDocumentSnippet { title, snippet })
            .collect())
    }

    async fn save_folder_summary(
        &self,
        folder_id: i64,
        save: &KbSummarySave,
        operator: Option<i64>,
    ) -> anyhow::Result<Option<KbFolder>> {
        let sql = format!(
            "UPDATE kb_folder SET
                summary = $2,
                summary_status = $3,
                summary_source = $4,
                summary_prompt_version = $5,
                summary_compiled_at = $6,
                summary_version = summary_version + CASE WHEN $7 THEN 1 ELSE 0 END,
                updated_by = $8,
                updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL
               AND ($9::integer IS NULL OR summary_version = $9)
             RETURNING {FOLDER_RETURNING}"
        );
        let row = sqlx::query_as::<_, FolderRow>(&sql)
            .bind(folder_id)
            .bind(save.summary.as_deref())
            .bind(save.status)
            .bind(save.source)
            .bind(save.prompt_version.as_deref())
            .bind(save.compiled_at)
            .bind(save.bump_version)
            .bind(operator)
            .bind(save.expected_version)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Into::into))
    }

    async fn set_summary_status(&self, folder_id: i64, status: i16) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE kb_folder SET summary_status = $2, updated_at = now()
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(folder_id)
        .bind(status)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn enqueue_job(
        &self,
        doc_id: Option<i64>,
        folder_id: Option<i64>,
        job_type: &str,
    ) -> anyhow::Result<KbIngestJob> {
        let id = self.ids.next_id()?;
        let row = if let Some(doc_id) = doc_id {
            sqlx::query_as::<_, JobRow>(&format!(
                "INSERT INTO kb_ingest_job
                    (id, doc_id, folder_id, job_type, stage, status, attempt, max_attempts,
                     next_run_at, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 'queued', 0, 0, 3, now(), now(), now())
                 ON CONFLICT (doc_id, job_type) WHERE status IN (0, 1) AND doc_id IS NOT NULL
                 DO NOTHING
                 RETURNING {JOB_RETURNING}"
            ))
            .bind(id)
            .bind(doc_id)
            .bind(folder_id)
            .bind(job_type)
            .fetch_optional(&self.pool)
            .await?
        } else if let Some(folder_id) = folder_id {
            sqlx::query_as::<_, JobRow>(&format!(
                "INSERT INTO kb_ingest_job
                    (id, doc_id, folder_id, job_type, stage, status, attempt, max_attempts,
                     next_run_at, created_at, updated_at)
                 VALUES ($1, NULL, $2, $3, 'queued', 0, 0, 3, now(), now(), now())
                 ON CONFLICT (folder_id, job_type) WHERE status IN (0, 1) AND folder_id IS NOT NULL
                 DO NOTHING
                 RETURNING {JOB_RETURNING}"
            ))
            .bind(id)
            .bind(folder_id)
            .bind(job_type)
            .fetch_optional(&self.pool)
            .await?
        } else {
            anyhow::bail!("任务必须关联文档或目录");
        };
        if let Some(row) = row {
            return Ok(row.into());
        }
        // 已有在途任务：直接复用
        let existing = if let Some(doc_id) = doc_id {
            sqlx::query_as::<_, JobRow>(&format!(
                "SELECT {JOB_RETURNING} FROM kb_ingest_job
                 WHERE doc_id = $1 AND job_type = $2 AND status IN (0, 1)
                 ORDER BY id DESC LIMIT 1"
            ))
            .bind(doc_id)
            .bind(job_type)
            .fetch_optional(&self.pool)
            .await?
        } else {
            let folder_id = folder_id.expect("已校验任务归属");
            sqlx::query_as::<_, JobRow>(&format!(
                "SELECT {JOB_RETURNING} FROM kb_ingest_job
                 WHERE folder_id = $1 AND job_type = $2 AND status IN (0, 1)
                 ORDER BY id DESC LIMIT 1"
            ))
            .bind(folder_id)
            .bind(job_type)
            .fetch_optional(&self.pool)
            .await?
        };
        existing
            .map(Into::into)
            .ok_or_else(|| anyhow::anyhow!("任务入队失败：未找到在途任务"))
    }

    async fn claim_job(&self) -> anyhow::Result<Option<KbIngestJob>> {
        let row = sqlx::query_as::<_, JobRow>(&format!(
            "WITH claimed AS (
                SELECT id FROM kb_ingest_job
                WHERE status = 0 AND next_run_at <= now()
                ORDER BY next_run_at, id
                FOR UPDATE SKIP LOCKED
                LIMIT 1
             )
             UPDATE kb_ingest_job j
             SET status = 1,
                 stage = CASE j.job_type WHEN 'compile' THEN 'compile' ELSE 'parse' END,
                 attempt = j.attempt + 1,
                 lease_until = now() + interval '10 minutes',
                 updated_at = now()
             FROM claimed c
             WHERE j.id = c.id
             RETURNING {JOB_RETURNING_ALIASED}"
        ))
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn recover_expired_jobs(&self) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "UPDATE kb_ingest_job SET
                status = CASE WHEN attempt >= max_attempts THEN 4 ELSE 0 END,
                lease_until = NULL,
                next_run_at = CASE WHEN attempt >= max_attempts THEN next_run_at
                    ELSE now() + (LEAST(10::float8 * power(2, GREATEST(attempt - 1, 0)), 300::float8)
                        * interval '1 second') END,
                last_error = CASE WHEN attempt >= max_attempts THEN '租约过期，进入死信'
                    ELSE '租约过期，重新排队' END,
                updated_at = now()
             WHERE status = 1 AND lease_until IS NOT NULL AND lease_until < now()",
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    async fn finish_job(
        &self,
        id: i64,
        success: bool,
        error: Option<&str>,
    ) -> anyhow::Result<Option<KbIngestJob>> {
        let row = sqlx::query_as::<_, JobRow>(&format!(
            "UPDATE kb_ingest_job SET
                status = CASE WHEN $2 THEN 2 WHEN attempt >= max_attempts THEN 4 ELSE 0 END,
                stage = CASE WHEN $2 THEN 'done' ELSE stage END,
                lease_until = NULL,
                next_run_at = CASE WHEN $2 THEN next_run_at
                    ELSE now() + (LEAST(10::float8 * power(2, GREATEST(attempt - 1, 0)), 300::float8)
                        * interval '1 second') END,
                last_error = CASE WHEN $2 THEN NULL ELSE $3 END,
                updated_at = now()
             WHERE id = $1 AND status = 1
             RETURNING {JOB_RETURNING}"
        ))
        .bind(id)
        .bind(success)
        .bind(error)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_folder_by_id(&self, id: i64) -> anyhow::Result<Option<KbFolder>> {
        let row = sqlx::query_as::<_, FolderRow>(&format!(
            "SELECT {FOLDER_RETURNING} FROM kb_folder
             WHERE id = $1 AND deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn search_chunks(
        &self,
        access: &KbAccess,
        query: &KbSearchQuery,
    ) -> anyhow::Result<Vec<KbSearchHit>> {
        if query.terms.is_empty() || query.limit <= 0 {
            return Ok(Vec::new());
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "SELECT s.id AS space_id, d.folder_id, d.id AS doc_id, c.id AS chunk_id,
                    d.title, c.content, c.seq, sc.score, 0.0::float8 AS similarity
             FROM kb_chunk c
             JOIN kb_document d ON d.id = c.doc_id
             JOIN kb_folder f ON f.id = d.folder_id AND f.deleted_at IS NULL
             JOIN kb_space s ON s.id = c.space_id
             CROSS JOIN LATERAL (
                 SELECT COALESCE(SUM(
                     (CASE WHEN d.title ILIKE '%' || term || '%' ESCAPE '\\' THEN 2.0 ELSE 0.0 END) +
                     (CASE WHEN c.content ILIKE '%' || term || '%' ESCAPE '\\' THEN 3.0 ELSE 0.0 END)
                 ), 0.0)::float8 AS score
                 FROM unnest(",
        );
        qb.push_bind(query.terms.clone()).push(
            "::text[]) AS term) sc
             WHERE d.deleted_at IS NULL AND d.status = 2
               AND s.deleted_at IS NULL AND sc.score > 0 AND (",
        );
        push_kb_scope(&mut qb, access, KbGrantLevel::Ask);
        qb.push(")");
        if let Some(space_ids) = &query.space_ids {
            if space_ids.is_empty() {
                return Ok(Vec::new());
            }
            qb.push(" AND s.id = ANY(")
                .push_bind(space_ids.clone())
                .push(")");
        }
        qb.push(" ORDER BY sc.score DESC, c.id DESC LIMIT ")
            .push_bind(query.limit.clamp(1, 50));
        let rows = qb
            .build_query_as::<SearchHitRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn search_chunks_vector(
        &self,
        access: &KbAccess,
        query: &KbVectorQuery,
    ) -> anyhow::Result<Vec<KbSearchHit>> {
        if query.embedding.is_empty() || query.limit <= 0 {
            return Ok(Vec::new());
        }
        if query.embedding.iter().any(|value| !value.is_finite()) {
            anyhow::bail!("查询向量包含非法数值");
        }
        let literal = vector_literal(&query.embedding);
        // 向量字面量只绑定一次：CTE 同时用于相似度计算与排序
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new("WITH q AS (SELECT ");
        qb.push_bind(literal)
            .push(
                "::vector AS v)
             SELECT s.id AS space_id, d.folder_id, d.id AS doc_id, c.id AS chunk_id,
                    d.title, c.content, c.seq, 0.0::float8 AS score,
                    (1 - (c.embedding <=> q.v))::float8 AS similarity
             FROM kb_chunk c
             CROSS JOIN q
             JOIN kb_document d ON d.id = c.doc_id
             JOIN kb_folder f ON f.id = d.folder_id AND f.deleted_at IS NULL
             JOIN kb_space s ON s.id = c.space_id
             WHERE d.deleted_at IS NULL AND d.status = 2
               AND s.deleted_at IS NULL
               AND c.embedding IS NOT NULL
               AND c.embedding_model = ",
            )
            .push_bind(query.model.clone())
            .push(" AND c.embedding_dimension = ")
            .push_bind(query.dimension)
            .push(" AND (");
        push_kb_scope(&mut qb, access, KbGrantLevel::Ask);
        qb.push(")");
        if let Some(space_ids) = &query.space_ids {
            if space_ids.is_empty() {
                return Ok(Vec::new());
            }
            qb.push(" AND s.id = ANY(")
                .push_bind(space_ids.clone())
                .push(")");
        }
        qb.push(" ORDER BY c.embedding <=> q.v LIMIT ")
            .push_bind(query.limit.clamp(1, 50));
        let rows = qb
            .build_query_as::<SearchHitRow>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn log_query(&self, entry: &KbQueryLogEntry) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO kb_query_log
                (id, user_id, space_ids, query, hits, latency_ms, run_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(self.ids.next_id()?)
        .bind(entry.user_id)
        .bind(&entry.space_ids)
        .bind(&entry.query)
        .bind(entry.hits)
        .bind(entry.latency_ms)
        .bind(entry.run_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn kb_metrics(&self) -> anyhow::Result<KbMetrics> {
        let row = sqlx::query_as::<_, MetricsRow>(
            "SELECT
                (SELECT COUNT(*) FROM kb_space WHERE deleted_at IS NULL) AS spaces,
                (SELECT COUNT(*) FROM kb_space WHERE deleted_at IS NULL AND status = 2) AS archived_spaces,
                (SELECT COUNT(*) FROM kb_folder WHERE deleted_at IS NULL) AS folders,
                (SELECT COUNT(*) FROM kb_document WHERE deleted_at IS NULL) AS documents,
                (SELECT COUNT(*) FROM kb_document WHERE deleted_at IS NULL AND status = 2) AS indexed_documents,
                (SELECT COUNT(*) FROM kb_document WHERE deleted_at IS NULL AND status = 3) AS failed_documents,
                (SELECT COUNT(*) FROM kb_chunk) AS chunks,
                (SELECT COUNT(*) FROM kb_chunk WHERE embedding IS NOT NULL) AS embedded_chunks,
                (SELECT COUNT(*) FROM kb_ingest_job WHERE status IN (0, 1)) AS pending_jobs,
                (SELECT COUNT(*) FROM kb_ingest_job WHERE status = 4) AS dead_jobs,
                (SELECT COUNT(*) FROM kb_query_log
                  WHERE created_at >= now() - interval '24 hours') AS queries_24h,
                (SELECT COUNT(*) FROM kb_query_log
                  WHERE created_at >= now() - interval '24 hours' AND hits = 0) AS no_answer_24h,
                (SELECT COALESCE(AVG(latency_ms), 0)::float8 FROM kb_query_log
                  WHERE created_at >= now() - interval '24 hours') AS avg_latency_ms_24h,
                (SELECT COALESCE(
                    percentile_cont(0.95) WITHIN GROUP (ORDER BY latency_ms), 0
                 )::float8 FROM kb_query_log
                  WHERE created_at >= now() - interval '24 hours') AS p95_latency_ms_24h",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn create_document(
        &self,
        space_id: i64,
        draft: &KbDocumentDraft,
        operator: i64,
    ) -> anyhow::Result<KbDocument> {
        let mut tx = self.pool.begin().await?;
        let folder_exists: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM kb_folder
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(draft.folder_id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        if folder_exists.is_none() {
            anyhow::bail!("目录不存在");
        }
        let id = self.ids.next_id()?;
        let sql = format!(
            "INSERT INTO kb_document
                (id, space_id, folder_id, title, doc_type, file_id, source_type, content_hash,
                 status, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 0, $9, $9)
             RETURNING {DOCUMENT_RETURNING}"
        );
        let row = sqlx::query_as::<_, DocumentRow>(&sql)
            .bind(id)
            .bind(space_id)
            .bind(draft.folder_id)
            .bind(&draft.title)
            .bind(&draft.doc_type)
            .bind(draft.file_id)
            .bind(&draft.source_type)
            .bind(&draft.content_hash)
            .bind(operator)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query("UPDATE kb_folder SET doc_count = doc_count + 1 WHERE id = $1")
            .bind(draft.folder_id)
            .execute(&mut *tx)
            .await?;
        // 目录内容变化：旧概要标记为待重编译
        sqlx::query("UPDATE kb_folder SET summary_status = 0 WHERE id = $1")
            .bind(draft.folder_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row.into())
    }

    async fn update_document(
        &self,
        space_id: i64,
        id: i64,
        draft: &KbDocumentUpdate,
        operator: i64,
    ) -> anyhow::Result<Option<KbDocument>> {
        let mut tx = self.pool.begin().await?;
        let current: Option<(i64,)> = sqlx::query_as(
            "SELECT folder_id FROM kb_document
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((old_folder_id,)) = current else {
            tx.rollback().await?;
            return Ok(None);
        };
        let folder_exists: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM kb_folder
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(draft.folder_id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        if folder_exists.is_none() {
            anyhow::bail!("目录不存在");
        }
        let sql = format!(
            "UPDATE kb_document
             SET folder_id = $3, title = $4, updated_by = $5, updated_at = now()
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL
             RETURNING {DOCUMENT_RETURNING}"
        );
        let row = sqlx::query_as::<_, DocumentRow>(&sql)
            .bind(id)
            .bind(space_id)
            .bind(draft.folder_id)
            .bind(&draft.title)
            .bind(operator)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(None);
        };
        if old_folder_id != draft.folder_id {
            sqlx::query(
                "UPDATE kb_folder SET doc_count = GREATEST(doc_count - 1, 0), summary_status = 0
                 WHERE id = $1",
            )
            .bind(old_folder_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE kb_folder SET doc_count = doc_count + 1, summary_status = 0 WHERE id = $1",
            )
            .bind(draft.folder_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(Some(row.into()))
    }

    async fn delete_document(&self, space_id: i64, id: i64, operator: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let current: Option<(i64,)> = sqlx::query_as(
            "SELECT folder_id FROM kb_document
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((folder_id,)) = current else {
            tx.rollback().await?;
            return Ok(false);
        };
        sqlx::query(
            "UPDATE kb_document SET deleted_at = now(), updated_by = $3, updated_at = now()
             WHERE id = $1 AND space_id = $2 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(space_id)
        .bind(operator)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM kb_chunk WHERE doc_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE kb_ingest_job SET status = 4, lease_until = NULL,
                last_error = '文档已删除', updated_at = now()
             WHERE doc_id = $1 AND status IN (0, 1)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE kb_folder SET doc_count = GREATEST(doc_count - 1, 0), summary_status = 0
             WHERE id = $1",
        )
        .bind(folder_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn list_grants(&self, space_id: i64) -> anyhow::Result<Vec<KbSpaceGrant>> {
        let rows = sqlx::query_as::<_, GrantRow>(
            "SELECT g.id, g.space_id, g.role_id, r.code AS role_code, r.name AS role_name,
                    g.grant_level, g.created_at, g.updated_at
             FROM kb_space_grant g
             JOIN sys_role r ON r.id = g.role_id
             WHERE g.space_id = $1
             ORDER BY g.grant_level DESC, g.role_id",
        )
        .bind(space_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn replace_grants(
        &self,
        space_id: i64,
        grants: &[(i64, i16)],
        operator: i64,
    ) -> anyhow::Result<Vec<KbSpaceGrant>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM kb_space_grant WHERE space_id = $1")
            .bind(space_id)
            .execute(&mut *tx)
            .await?;
        for (role_id, grant_level) in grants {
            sqlx::query(
                "INSERT INTO kb_space_grant
                    (id, space_id, role_id, grant_level, created_by, updated_by)
                 VALUES ($1, $2, $3, $4, $5, $5)",
            )
            .bind(self.ids.next_id()?)
            .bind(space_id)
            .bind(role_id)
            .bind(grant_level)
            .bind(operator)
            .execute(&mut *tx)
            .await?;
        }
        let rows = sqlx::query_as::<_, GrantRow>(
            "SELECT g.id, g.space_id, g.role_id, r.code AS role_code, r.name AS role_name,
                    g.grant_level, g.created_at, g.updated_at
             FROM kb_space_grant g
             JOIN sys_role r ON r.id = g.role_id
             WHERE g.space_id = $1
             ORDER BY g.grant_level DESC, g.role_id",
        )
        .bind(space_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;
    use crate::utils::id::Snowflake;

    const KB_TOOLS: &[&str] = &[
        "kb.read",
        "kb.ask",
        "kb.doc.create",
        "kb.doc.update",
        "kb.doc.delete",
        "kb.folder.manage",
        "kb.summary.edit",
        "kb.ingest",
        "kb.space.manage",
        "kb.grant.manage",
    ];

    /// 测试库不会启动对账，先补齐知识库工具，满足 `user_with_tools` 的前置条件。
    async fn register_tools(pool: &PgPool, ids: &Snowflake) {
        for name in KB_TOOLS {
            sqlx::query(
                "INSERT INTO sys_tool (id, name, description, status)
                 VALUES ($1, $2, $3, 'registered')
                 ON CONFLICT (name) DO UPDATE SET status = 'registered'",
            )
            .bind(ids.next_id().unwrap())
            .bind(*name)
            .bind(format!("测试工具 {name}"))
            .execute(pool)
            .await
            .unwrap();
        }
    }

    async fn role_of(pool: &PgPool, user_id: i64) -> i64 {
        let (role_id,): (i64,) =
            sqlx::query_as("SELECT role_id FROM sys_user_role WHERE user_id = $1 LIMIT 1")
                .bind(user_id)
                .fetch_one(pool)
                .await
                .unwrap();
        role_id
    }

    async fn dept_of(pool: &PgPool, user_id: i64) -> i64 {
        let (dept_id,): (i64,) = sqlx::query_as("SELECT dept_id FROM sys_user WHERE id = $1")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .unwrap();
        dept_id
    }

    #[tokio::test]
    async fn space_visibility_follows_baseline_and_grants() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;

        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let other_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let role_id = role_of(&pool, user_id).await;
        let dept_id = dept_of(&pool, user_id).await;
        let access = KbAccess {
            user_id,
            dept_ids: vec![dept_id],
            role_ids: vec![role_id],
            is_super: false,
        };

        let suffix = ids.next_id().unwrap();
        let personal = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("个人库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Personal,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();
        let department = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("部门库-{suffix}"),
                    description: Some("部门基线".to_string()),
                    space_type: KbSpaceType::Department,
                    dept_id: Some(dept_id),
                },
                other_id,
            )
            .await
            .unwrap();
        let company = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("公司库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                other_id,
            )
            .await
            .unwrap();
        let other_personal = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("他人个人库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Personal,
                    dept_id: None,
                },
                other_id,
            )
            .await
            .unwrap();

        let visible = store
            .list_spaces(&access, &KbSpaceQuery::default())
            .await
            .unwrap();
        let ids_visible: Vec<i64> = visible.iter().map(|space| space.id).collect();
        assert!(ids_visible.contains(&personal.id));
        assert!(ids_visible.contains(&department.id));
        assert!(ids_visible.contains(&company.id));
        assert!(
            !ids_visible.contains(&other_personal.id),
            "他人个人库不得出现在列表"
        );

        assert_eq!(
            store
                .find_space(&access, personal.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Manage,
            "owner 拥有管理等级"
        );
        assert_eq!(
            store
                .find_space(&access, department.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Ask,
            "部门基线只给读和问"
        );
        assert_eq!(
            store
                .find_space(&access, company.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Ask,
            "公司基线只给读和问"
        );
        assert!(
            store
                .find_space(&access, other_personal.id)
                .await
                .unwrap()
                .is_none(),
            "越权个人空间按不存在处理"
        );

        // 显式授予写等级后，部门空间从问提升到写
        sqlx::query(
            "INSERT INTO kb_space_grant (id, space_id, role_id, grant_level, created_by)
             VALUES ($1, $2, $3, 3, $4)",
        )
        .bind(ids.next_id().unwrap())
        .bind(department.id)
        .bind(role_id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            store
                .find_space(&access, department.id)
                .await
                .unwrap()
                .unwrap()
                .grant_level,
            KbGrantLevel::Write
        );

        // 个人空间的授权行不产生任何效果（纵深防御）
        sqlx::query(
            "INSERT INTO kb_space_grant (id, space_id, role_id, grant_level, created_by)
             VALUES ($1, $2, $3, 4, $4)",
        )
        .bind(ids.next_id().unwrap())
        .bind(other_personal.id)
        .bind(role_id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            store
                .find_space(&access, other_personal.id)
                .await
                .unwrap()
                .is_none(),
            "个人空间禁止 grant，等级不得提升"
        );

        let super_access = KbAccess {
            is_super: true,
            ..access.clone()
        };
        let all = store
            .list_spaces(&super_access, &KbSpaceQuery::default())
            .await
            .unwrap();
        assert!(
            all.iter().any(|space| space.id == other_personal.id),
            "super 可见全部空间"
        );

        for space_id in [personal.id] {
            assert!(store.delete_space(space_id, user_id).await.unwrap());
        }
        for space_id in [department.id, company.id, other_personal.id] {
            assert!(store.delete_space(space_id, other_id).await.unwrap());
        }
    }

    #[tokio::test]
    async fn folder_move_refreshes_descendants_and_document_counts() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("目录测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();

        let root = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "根目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let child = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: Some(root.id),
                    name: "子目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let grand = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: Some(child.id),
                    name: "孙目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let other = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "另一个根".to_string(),
                    sort: 1,
                },
                user_id,
            )
            .await
            .unwrap();
        assert_eq!(child.ancestors, format!("/{}/", root.id));
        assert_eq!(grand.ancestors, format!("/{}/{}/", root.id, child.id));
        assert!(
            store
                .folder_name_exists(space.id, None, "根目录", None)
                .await
                .unwrap(),
            "同父目录下名称唯一"
        );

        // 移动子目录：自身与孙目录的 ancestors 同步刷新
        store
            .update_folder(
                space.id,
                child.id,
                &KbFolderUpdate {
                    parent_id: Some(other.id),
                    name: "子目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let moved = store
            .find_folder(space.id, child.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moved.ancestors, format!("/{}/", other.id));
        let moved_grand = store
            .find_folder(space.id, grand.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            moved_grand.ancestors,
            format!("/{}/{}/", other.id, child.id)
        );

        let document = store
            .create_document(
                space.id,
                &KbDocumentDraft {
                    folder_id: grand.id,
                    title: "主板维修记录".to_string(),
                    doc_type: "markdown".to_string(),
                    file_id: None,
                    source_type: "upload".to_string(),
                    content_hash: None,
                },
                user_id,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .find_folder(space.id, grand.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            1
        );
        let page = store
            .page_documents(
                space.id,
                &KbDocumentQuery {
                    keyword: Some("维修".to_string()),
                    ..KbDocumentQuery::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.list[0].id, document.id);

        // 移动文档：旧目录减一，新目录加一
        store
            .update_document(
                space.id,
                document.id,
                &KbDocumentUpdate {
                    folder_id: other.id,
                    title: "主板维修记录（归档）".to_string(),
                },
                user_id,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .find_folder(space.id, grand.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            0
        );
        assert_eq!(
            store
                .find_folder(space.id, other.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            1
        );

        assert!(
            store
                .delete_document(space.id, document.id, user_id)
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .find_folder(space.id, other.id)
                .await
                .unwrap()
                .unwrap()
                .doc_count,
            0
        );

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }

    #[tokio::test]
    async fn grants_replace_returns_role_view() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let role_id = role_of(&pool, user_id).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("授权测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();

        let grants = store
            .replace_grants(space.id, &[(role_id, 2)], user_id)
            .await
            .unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].role_id, role_id);
        assert_eq!(grants[0].grant_level, KbGrantLevel::Ask);
        assert!(grants[0].role_code.starts_with("pg_role_"));

        let replaced = store.replace_grants(space.id, &[], user_id).await.unwrap();
        assert!(replaced.is_empty(), "整体替换为空表示清空授权");

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }

    /// 建一条真实 sys_file 元数据，满足 kb_document.file_id 外键；返回 (file_id, hash)。
    async fn create_file(
        pool: &PgPool,
        ids: &Snowflake,
        dept_id: i64,
        name: &str,
        mime: &str,
    ) -> (i64, String) {
        let storage_id: Option<i64> = sqlx::query_scalar("SELECT id FROM sys_storage LIMIT 1")
            .fetch_optional(pool)
            .await
            .unwrap();
        let storage_id = match storage_id {
            Some(id) => id,
            None => {
                let id = ids.next_id().unwrap();
                sqlx::query(
                    "INSERT INTO sys_storage (id, name, driver, root_path, is_default, status)
                     VALUES ($1, $2, 'local', 'data/files', false, 1)",
                )
                .bind(id)
                .bind(format!("测试存储{id}"))
                .execute(pool)
                .await
                .unwrap();
                id
            }
        };
        let file_id = ids.next_id().unwrap();
        let hash = format!("test-hash-{file_id}");
        sqlx::query(
            "INSERT INTO sys_file
                (id, storage_id, content_hash, name, ext, mime, size, dept_id, create_by)
             VALUES ($1, $2, $3, $4, 'md', $5, 32, $6, $6)",
        )
        .bind(file_id)
        .bind(storage_id)
        .bind(&hash)
        .bind(name)
        .bind(mime)
        .bind(dept_id)
        .execute(pool)
        .await
        .unwrap();
        (file_id, hash)
    }

    #[tokio::test]
    async fn job_claim_finish_retry_and_recover() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        // claim_job 是全局队列：先清理历史测试遗留的在途任务，避免领取到其它用例的数据
        sqlx::query(
            "UPDATE kb_ingest_job SET status = 4, lease_until = NULL,
                last_error = '测试清理', updated_at = now()
             WHERE status IN (0, 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("任务测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();
        let folder = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "任务目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let document = store
            .create_document(
                space.id,
                &KbDocumentDraft {
                    folder_id: folder.id,
                    title: "任务文档".to_string(),
                    doc_type: "markdown".to_string(),
                    file_id: None,
                    source_type: "upload".to_string(),
                    content_hash: None,
                },
                user_id,
            )
            .await
            .unwrap();

        let job = store
            .enqueue_job(Some(document.id), None, crate::domain::KB_JOB_INGEST)
            .await
            .unwrap();
        assert_eq!(job.status, 0);
        let duplicate = store
            .enqueue_job(Some(document.id), None, crate::domain::KB_JOB_INGEST)
            .await
            .unwrap();
        assert_eq!(duplicate.id, job.id, "同文档在途任务应复用");

        let claimed = store.claim_job().await.unwrap().expect("应领取到任务");
        assert_eq!(claimed.id, job.id);
        assert_eq!(claimed.status, 1);
        assert_eq!(claimed.attempt, 1);
        let finished = store
            .finish_job(claimed.id, true, None)
            .await
            .unwrap()
            .expect("成功任务应回写");
        assert_eq!(finished.status, 2);

        let reindex = store
            .enqueue_job(Some(document.id), None, crate::domain::KB_JOB_REINDEX)
            .await
            .unwrap();
        let claimed = store.claim_job().await.unwrap().unwrap();
        assert_eq!(claimed.id, reindex.id);
        let retried = store
            .finish_job(claimed.id, false, Some("解析失败"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(retried.status, 0, "未达上限应重新排队");
        assert_eq!(retried.last_error.as_deref(), Some("解析失败"));

        // 达到上限后进入死信
        sqlx::query(
            "UPDATE kb_ingest_job SET next_run_at = now(), attempt = max_attempts WHERE id = $1",
        )
        .bind(reindex.id)
        .execute(&pool)
        .await
        .unwrap();
        let claimed = store.claim_job().await.unwrap().unwrap();
        let dead = store
            .finish_job(claimed.id, false, Some("仍然失败"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(dead.status, 4);

        // 租约过期：未达上限重新排队
        let recover_job = store
            .enqueue_job(Some(document.id), None, crate::domain::KB_JOB_INGEST)
            .await
            .unwrap();
        let claimed = store.claim_job().await.unwrap().unwrap();
        assert_eq!(claimed.id, recover_job.id);
        sqlx::query(
            "UPDATE kb_ingest_job SET lease_until = now() - interval '1 minute' WHERE id = $1",
        )
        .bind(recover_job.id)
        .execute(&pool)
        .await
        .unwrap();
        assert!(store.recover_expired_jobs().await.unwrap() >= 1);
        let recovered =
            sqlx::query_as::<_, (i16,)>("SELECT status FROM kb_ingest_job WHERE id = $1")
                .bind(recover_job.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(recovered.0, 0);

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }

    #[tokio::test]
    async fn ingest_parses_chunks_and_indexes_document() {
        use crate::domain::FileReferenceGuard;
        use crate::service::knowledge_ingest::{
            KbFileContent, KbFileContentData, KnowledgeIngestService, MarkdownTextParser,
            ParagraphChunker,
        };

        struct FakeContent {
            hash: String,
            bytes: Vec<u8>,
        }

        #[async_trait]
        impl KbFileContent for FakeContent {
            async fn read(&self, _file_id: i64) -> anyhow::Result<KbFileContentData> {
                Ok(KbFileContentData {
                    content_hash: self.hash.clone(),
                    bytes: self.bytes.clone(),
                })
            }
        }

        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let dept_id = dept_of(&pool, user_id).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("摄取测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();
        let folder = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "摄取目录".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let (file_id, hash) = create_file(&pool, &ids, dept_id, "手册.md", "text/markdown").await;
        let document = store
            .create_document(
                space.id,
                &KbDocumentDraft {
                    folder_id: folder.id,
                    title: "主板维修手册".to_string(),
                    doc_type: "markdown".to_string(),
                    file_id: Some(file_id),
                    source_type: "upload".to_string(),
                    content_hash: Some(hash.clone()),
                },
                user_id,
            )
            .await
            .unwrap();
        assert!(
            store.file_referenced(file_id).await.unwrap(),
            "知识库引用应阻止文件直接删除"
        );
        assert_eq!(
            store.release_soft_deleted(file_id).await.unwrap(),
            0,
            "未删除文档不得释放文件引用"
        );

        let content = FakeContent {
            hash,
            bytes: "# 主板维修\n\n先检查供电，再测量时钟。\n\n最后替换电容。"
                .as_bytes()
                .to_vec(),
        };
        let parser = MarkdownTextParser;
        let chunker = ParagraphChunker::default();
        let ingest = KnowledgeIngestService::new(
            &store,
            &content,
            &parser,
            &chunker,
            None,
            Default::default(),
        );
        let (space_id, folder_id) = ingest.process_document(document.id).await.unwrap();
        assert_eq!(space_id, space.id);
        assert_eq!(folder_id, folder.id);

        let indexed = store
            .find_document(space.id, document.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(indexed.status, 2);
        assert!(indexed.chunk_count > 0);
        let (chunk_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM kb_chunk WHERE doc_id = $1")
                .bind(document.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(chunk_count, i64::from(indexed.chunk_count));
        let (first_seq,): (i32,) =
            sqlx::query_as("SELECT MIN(seq) FROM kb_chunk WHERE doc_id = $1")
                .bind(document.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(first_seq, 1);

        // 重建切片不产生重复
        ingest.process_document(document.id).await.unwrap();
        let (rebuilt_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM kb_chunk WHERE doc_id = $1")
                .bind(document.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rebuilt_count, chunk_count);

        assert!(
            store
                .delete_document(space.id, document.id, user_id)
                .await
                .unwrap()
        );
        let (remaining,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM kb_chunk WHERE doc_id = $1")
                .bind(document.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(remaining, 0, "删除文档应同步删除切片");
        assert!(
            !store.file_referenced(file_id).await.unwrap(),
            "文档软删后文件不再被知识库引用"
        );
        assert_eq!(
            store.release_soft_deleted(file_id).await.unwrap(),
            1,
            "软删文档的悬挂引用应在删除文件前释放"
        );
        sqlx::query("DELETE FROM sys_file WHERE id = $1")
            .bind(file_id)
            .execute(&pool)
            .await
            .expect("释放引用后文件应可删除，不得触发外键约束");

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }

    #[tokio::test]
    async fn compiles_folder_summary_and_keeps_manual_version() {
        use chrono::Utc;

        use crate::service::knowledge_compile::KnowledgeCompileService;

        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        register_tools(&pool, &ids).await;
        let user_id = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("编译测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                user_id,
            )
            .await
            .unwrap();
        let folder = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "售后手册".to_string(),
                    sort: 0,
                },
                user_id,
            )
            .await
            .unwrap();
        let document = store
            .create_document(
                space.id,
                &KbDocumentDraft {
                    folder_id: folder.id,
                    title: "主板维修记录".to_string(),
                    doc_type: "markdown".to_string(),
                    file_id: None,
                    source_type: "upload".to_string(),
                    content_hash: None,
                },
                user_id,
            )
            .await
            .unwrap();
        store
            .replace_chunks(
                space.id,
                document.id,
                &[KbChunkDraft {
                    seq: 1,
                    content: "先检查供电，再测量时钟。".to_string(),
                    token_count: 12,
                    embedding: None,
                    embedding_model: None,
                    embedding_dimension: None,
                }],
            )
            .await
            .unwrap();
        store
            .set_document_indexed(document.id, None, 1)
            .await
            .unwrap();

        let compile = KnowledgeCompileService::new(&store);
        let summary = compile.compile(folder.id, None).await.unwrap();
        assert!(summary.contains("售后手册"));
        let compiled = store
            .find_folder(space.id, folder.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(compiled.summary_status, 2);
        assert_eq!(compiled.summary_version, 1);
        assert_eq!(compiled.summary_source, 1);
        assert!(compiled.summary_prompt_version.is_none());
        assert!(compiled.summary_compiled_at.is_some());

        // 人工编辑：版本号匹配才成功，并递增版本
        let saved = store
            .save_folder_summary(
                folder.id,
                &KbSummarySave {
                    summary: Some("人工修订后的概要".to_string()),
                    status: 2,
                    source: 2,
                    prompt_version: None,
                    compiled_at: Some(Utc::now()),
                    bump_version: true,
                    expected_version: Some(1),
                },
                Some(user_id),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.summary_version, 2);
        assert_eq!(saved.summary_source, 2);
        assert_eq!(saved.summary.as_deref(), Some("人工修订后的概要"));

        let conflict = store
            .save_folder_summary(
                folder.id,
                &KbSummarySave {
                    summary: Some("旧版本提交".to_string()),
                    status: 2,
                    source: 2,
                    prompt_version: None,
                    compiled_at: Some(Utc::now()),
                    bump_version: true,
                    expected_version: Some(1),
                },
                Some(user_id),
            )
            .await
            .unwrap();
        assert!(conflict.is_none(), "过期版本号必须冲突");

        assert!(store.delete_space(space.id, user_id).await.unwrap());
    }

    fn unit_vector(index: usize) -> Vec<f32> {
        let mut vector = vec![0.0f32; crate::config::KB_EMBEDDING_DIMENSION as usize];
        vector[index] = 1.0;
        vector
    }

    async fn seed_embedded_document(
        store: &PgStore,
        space_id: i64,
        folder_id: i64,
        title: &str,
        model: &str,
        vector: Vec<f32>,
        user_id: i64,
    ) -> i64 {
        let document = store
            .create_document(
                space_id,
                &KbDocumentDraft {
                    folder_id,
                    title: title.to_string(),
                    doc_type: "markdown".to_string(),
                    file_id: None,
                    source_type: "upload".to_string(),
                    content_hash: None,
                },
                user_id,
            )
            .await
            .unwrap();
        store
            .replace_chunks(
                space_id,
                document.id,
                &[KbChunkDraft {
                    seq: 1,
                    content: title.to_string(),
                    token_count: 8,
                    embedding: Some(vector),
                    embedding_model: Some(model.to_string()),
                    embedding_dimension: Some(crate::config::KB_EMBEDDING_DIMENSION as i32),
                }],
            )
            .await
            .unwrap();
        store
            .set_document_indexed(document.id, None, 1)
            .await
            .unwrap();
        document.id
    }

    #[tokio::test]
    async fn vector_search_filters_model_and_scope() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let owner = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let other = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let caller = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let suffix = ids.next_id().unwrap();

        let company = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("向量公司库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                owner,
            )
            .await
            .unwrap();
        let company_folder = store
            .create_folder(
                company.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "向量目录".to_string(),
                    sort: 0,
                },
                owner,
            )
            .await
            .unwrap();
        let hit_doc = seed_embedded_document(
            &store,
            company.id,
            company_folder.id,
            "向量命中",
            "test-model",
            unit_vector(0),
            owner,
        )
        .await;
        seed_embedded_document(
            &store,
            company.id,
            company_folder.id,
            "其他模型",
            "other-model",
            unit_vector(0),
            owner,
        )
        .await;
        seed_embedded_document(
            &store,
            company.id,
            company_folder.id,
            "正交向量",
            "test-model",
            unit_vector(1),
            owner,
        )
        .await;

        let personal = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("向量个人库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Personal,
                    dept_id: None,
                },
                other,
            )
            .await
            .unwrap();
        let personal_folder = store
            .create_folder(
                personal.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "私密目录".to_string(),
                    sort: 0,
                },
                other,
            )
            .await
            .unwrap();
        let secret_doc = seed_embedded_document(
            &store,
            personal.id,
            personal_folder.id,
            "私密向量",
            "test-model",
            unit_vector(0),
            other,
        )
        .await;

        let caller_access = KbAccess {
            user_id: caller,
            dept_ids: vec![dept_of(&pool, caller).await],
            role_ids: vec![role_of(&pool, caller).await],
            is_super: false,
        };
        let hits = store
            .search_chunks_vector(
                &caller_access,
                &KbVectorQuery {
                    embedding: unit_vector(0),
                    model: "test-model".to_string(),
                    dimension: crate::config::KB_EMBEDDING_DIMENSION as i32,
                    space_ids: None,
                    limit: 10,
                },
            )
            .await
            .unwrap();
        assert_eq!(hits.len(), 2, "只包含同模型的可见公司切片");
        assert_eq!(hits[0].doc_id, hit_doc);
        assert!((hits[0].similarity - 1.0).abs() < 1e-6);
        assert!(hits.iter().all(|hit| hit.doc_id != secret_doc));

        let scoped = store
            .search_chunks_vector(
                &caller_access,
                &KbVectorQuery {
                    embedding: unit_vector(0),
                    model: "test-model".to_string(),
                    dimension: crate::config::KB_EMBEDDING_DIMENSION as i32,
                    space_ids: Some(vec![personal.id]),
                    limit: 10,
                },
            )
            .await
            .unwrap();
        assert!(scoped.is_empty(), "显式指定不可见空间也必须零命中");

        assert!(store.delete_space(company.id, owner).await.unwrap());
        assert!(store.delete_space(personal.id, other).await.unwrap());
    }

    #[tokio::test]
    async fn metrics_aggregate_counts_and_latency() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let owner = test_db::user_with_tools(&pool, &ids, KB_TOOLS).await;
        let suffix = ids.next_id().unwrap();

        let space = store
            .create_space(
                &KbSpaceDraft {
                    name: format!("指标测试库-{suffix}"),
                    description: None,
                    space_type: KbSpaceType::Company,
                    dept_id: None,
                },
                owner,
            )
            .await
            .unwrap();
        let folder = store
            .create_folder(
                space.id,
                &KbFolderDraft {
                    parent_id: None,
                    name: "指标目录".to_string(),
                    sort: 0,
                },
                owner,
            )
            .await
            .unwrap();
        let document_id = seed_embedded_document(
            &store,
            space.id,
            folder.id,
            "指标文档",
            "test-model",
            unit_vector(0),
            owner,
        )
        .await;
        assert!(store.count_spaces_by_owner(owner).await.unwrap() >= 1);
        assert!(store.count_documents_in_space(space.id).await.unwrap() >= 1);
        assert_eq!(
            store
                .count_chunks_in_space(space.id, Some(document_id))
                .await
                .unwrap(),
            0,
            "排除当前文档后应无切片"
        );
        store
            .log_query(&KbQueryLogEntry {
                user_id: owner,
                space_ids: vec![space.id],
                query: "指标查询".to_string(),
                hits: 0,
                latency_ms: 42,
                run_id: None,
            })
            .await
            .unwrap();

        let metrics = store.kb_metrics().await.unwrap();
        assert!(metrics.spaces >= 1);
        assert!(metrics.folders >= 1);
        assert!(metrics.documents >= 1);
        assert!(metrics.indexed_documents >= 1);
        assert!(metrics.chunks >= 1);
        assert!(metrics.embedded_chunks >= 1);
        assert!(metrics.queries_24h >= 1);
        assert!(metrics.no_answer_24h >= 1);
        assert!(metrics.avg_latency_ms_24h >= 0.0);
        assert!(metrics.p95_latency_ms_24h >= 0);

        assert!(store.delete_space(space.id, owner).await.unwrap());
    }
}
