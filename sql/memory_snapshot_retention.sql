-- 记忆快照保留策略：按步骤类别与创建时间扫描超期快照
-- 仅用于存量开发库 / 测试库；空库由 lingomesh_full.sql 直接建索引。

CREATE INDEX IF NOT EXISTS idx_llm_run_step_kind_created
    ON public.llm_run_step (kind, created_at);
