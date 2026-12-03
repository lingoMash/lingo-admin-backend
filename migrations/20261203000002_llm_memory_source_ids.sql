-- 记忆血缘：派生记忆记录来源记忆 id，删除原记忆时按 source_ids 级联失效。
-- 历史数据库可能缺少该列与 GIN 索引，本迁移幂等补齐。

ALTER TABLE public.llm_memory
    ADD COLUMN IF NOT EXISTS source_ids bigint[] DEFAULT '{}'::bigint[] NOT NULL;

COMMENT ON COLUMN public.llm_memory.source_ids IS '派生记忆所依据的原记忆 id；删除原记忆时级联失效';

CREATE INDEX IF NOT EXISTS idx_llm_memory_source_ids
    ON public.llm_memory USING gin (source_ids);
