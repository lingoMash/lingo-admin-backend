-- 上下文工程 P0-3：运行步骤记录上下文装配元数据
-- 仅用于存量开发库 / 测试库；空库由 lingomesh_full.sql 直接建列。

ALTER TABLE public.llm_run_step
    ADD COLUMN IF NOT EXISTS context_meta jsonb;

COMMENT ON COLUMN public.llm_run_step.context_meta IS
    '上下文装配元数据：段 token、记忆 / 摘要 / 工作记忆标记与估算偏差';
