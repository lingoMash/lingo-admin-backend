-- LLM Agent 版本化（L4）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_full.sql 快照建表。
-- 约定：bigint 主键由应用层雪花 id 生成；提示词只引用 sys_prompt_history.id，不复制正文。

CREATE TABLE IF NOT EXISTS public.llm_agent (
    id bigint NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    description character varying(512),
    status smallint DEFAULT 0 NOT NULL,
    current_version_id bigint,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_agent PRIMARY KEY (id),
    CONSTRAINT uq_llm_agent_code UNIQUE (code),
    CONSTRAINT ck_llm_agent_status CHECK (status IN (0, 1, 2))
);

COMMENT ON TABLE public.llm_agent IS 'LLM Agent：稳定身份与当前发布版本指针';
COMMENT ON COLUMN public.llm_agent.id IS 'Agent 主键（雪花 id）';
COMMENT ON COLUMN public.llm_agent.code IS '稳定编码，创建后不可修改';
COMMENT ON COLUMN public.llm_agent.name IS '展示名称';
COMMENT ON COLUMN public.llm_agent.description IS '描述';
COMMENT ON COLUMN public.llm_agent.status IS '状态：0=草稿，1=已发布，2=已停用';
COMMENT ON COLUMN public.llm_agent.current_version_id IS '当前发布版本 id；只指向已发布版本';
COMMENT ON COLUMN public.llm_agent.created_by IS '创建人';
COMMENT ON COLUMN public.llm_agent.created_at IS '创建时间';
COMMENT ON COLUMN public.llm_agent.updated_by IS '更新人';
COMMENT ON COLUMN public.llm_agent.updated_at IS '更新时间';

CREATE TABLE IF NOT EXISTS public.llm_agent_version (
    id bigint NOT NULL,
    agent_id bigint NOT NULL REFERENCES public.llm_agent(id),
    version_no integer NOT NULL,
    prompt_version_id bigint NOT NULL REFERENCES public.sys_prompt_history(id),
    tool_whitelist jsonb,
    kb_space_ids bigint[],
    model_config jsonb DEFAULT '{}'::jsonb NOT NULL,
    status smallint DEFAULT 0 NOT NULL,
    published_by bigint,
    published_at timestamp with time zone,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_agent_version PRIMARY KEY (id),
    CONSTRAINT uq_llm_agent_version_no UNIQUE (agent_id, version_no),
    CONSTRAINT ck_llm_agent_version_status CHECK (status IN (0, 1, 2))
);

COMMENT ON TABLE public.llm_agent_version IS 'Agent 版本：提示词引用、工具白名单、知识空间与模型参数';
COMMENT ON COLUMN public.llm_agent_version.id IS '版本主键（雪花 id）';
COMMENT ON COLUMN public.llm_agent_version.agent_id IS '所属 Agent';
COMMENT ON COLUMN public.llm_agent_version.version_no IS 'Agent 内版本号，从 1 递增';
COMMENT ON COLUMN public.llm_agent_version.prompt_version_id IS 'sys_prompt_history.id；不复制提示词正文';
COMMENT ON COLUMN public.llm_agent_version.tool_whitelist IS '工具白名单：null=不限制，[]=无工具';
COMMENT ON COLUMN public.llm_agent_version.kb_space_ids IS '知识空间范围：null/空=不额外收窄';
COMMENT ON COLUMN public.llm_agent_version.model_config IS '模型参数：model/temperature/maxTokens';
COMMENT ON COLUMN public.llm_agent_version.status IS '状态：0=草稿，1=已发布，2=归档';
COMMENT ON COLUMN public.llm_agent_version.published_by IS '发布人';
COMMENT ON COLUMN public.llm_agent_version.published_at IS '发布时间';
COMMENT ON COLUMN public.llm_agent_version.created_by IS '创建人';
COMMENT ON COLUMN public.llm_agent_version.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_llm_agent_version_agent
    ON public.llm_agent_version (agent_id, version_no DESC);

-- run 固定 Agent 与版本；旧 run 两列为空，仍按原 prompt_version_id 回放
ALTER TABLE public.llm_run ADD COLUMN IF NOT EXISTS agent_id bigint;
ALTER TABLE public.llm_run ADD COLUMN IF NOT EXISTS agent_version_id bigint;
ALTER TABLE public.llm_conversation ADD COLUMN IF NOT EXISTS agent_id bigint;
