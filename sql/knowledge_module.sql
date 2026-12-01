-- 知识库模块（L0）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_full.sql 快照建表。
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
