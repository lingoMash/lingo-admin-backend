-- 提示词输出契约与灰度发布：历史数据库幂等补齐相关列。
-- 新库由 sql/lingomesh_init.sql 直接建出这些列，本迁移对空操作同样安全。

ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS output_schema jsonb;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS tool_mode character varying(16) DEFAULT 'auto'::character varying NOT NULL;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS release_version_no integer;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS release_baseline_version_no integer;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS release_percent smallint DEFAULT 0 NOT NULL;

COMMENT ON COLUMN public.sys_prompt.output_schema IS '最终回复需满足的 JSON Schema；为空表示不校验';
COMMENT ON COLUMN public.sys_prompt.tool_mode IS '工具策略：auto=按授权暴露，none=不向模型暴露工具';
COMMENT ON COLUMN public.sys_prompt.release_version_no IS '灰度目标版本号；为空表示没有进行中的灰度';
COMMENT ON COLUMN public.sys_prompt.release_baseline_version_no IS '灰度对照组版本号；与目标版本一起生效';
COMMENT ON COLUMN public.sys_prompt.release_percent IS '灰度比例（1–99，命中目标版本的百分比）';
