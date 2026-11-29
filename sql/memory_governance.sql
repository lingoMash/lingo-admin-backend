-- 记忆写入治理 P1-3：来源、置信度、去重键与被替代状态
-- 仅用于存量开发库 / 测试库；空库由 lingomesh_full.sql 直接建列与索引。

ALTER TABLE public.llm_memory
    ADD COLUMN IF NOT EXISTS source character varying(16) DEFAULT 'tool' NOT NULL,
    ADD COLUMN IF NOT EXISTS confidence real DEFAULT 1.0 NOT NULL,
    ADD COLUMN IF NOT EXISTS dedupe_key text,
    ADD COLUMN IF NOT EXISTS superseded_by bigint;

COMMENT ON COLUMN public.llm_memory.source IS '记忆来源：explicit / tool / inferred，决定冲突覆盖优先级';
COMMENT ON COLUMN public.llm_memory.confidence IS '置信度 0-1；推断记忆低于显式 / 工具';
COMMENT ON COLUMN public.llm_memory.dedupe_key IS '去重键：同作用域内合并同一条事实；摘要为空';
COMMENT ON COLUMN public.llm_memory.superseded_by IS '被哪条新记忆替代；删除原记忆时按血缘处理';

CREATE UNIQUE INDEX IF NOT EXISTS uq_llm_memory_active_dedupe
    ON public.llm_memory (scope_kind, scope_id, kind, dedupe_key)
    WHERE status = 'active' AND dedupe_key IS NOT NULL;
