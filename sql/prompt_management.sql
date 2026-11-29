-- 提示词独立管理：主表、版本动作扩展、运行版本锚点与评测报告
-- 仅用于存量开发库 / 测试库；空库由 lingomesh_full.sql 直接建表与列。

CREATE TABLE IF NOT EXISTS public.sys_prompt (
    id                bigint PRIMARY KEY,
    code              varchar(64)  NOT NULL UNIQUE,
    name              varchar(128) NOT NULL,
    description       text,
    system_content    text         NOT NULL DEFAULT '',
    user_content      text         NOT NULL DEFAULT '',
    custom_variables  jsonb        NOT NULL DEFAULT '{}'::jsonb,
    post_id           bigint,
    tool_whitelist    jsonb,
    status            smallint     NOT NULL DEFAULT 1,
    is_default        boolean      NOT NULL DEFAULT false,
    version_no        integer      NOT NULL DEFAULT 1,
    created_by        bigint,
    updated_by        bigint,
    created_at        timestamptz  NOT NULL DEFAULT now(),
    updated_at        timestamptz  NOT NULL DEFAULT now()
);

COMMENT ON TABLE public.sys_prompt IS '提示词主表：系统提示词、用户提示词与自定义静态变量';
COMMENT ON COLUMN public.sys_prompt.code IS '稳定标识，创建后不可修改';
COMMENT ON COLUMN public.sys_prompt.system_content IS '系统提示词正文，支持声明式变量';
COMMENT ON COLUMN public.sys_prompt.user_content IS '用户提示词正文，每轮前置拼接到最后一条用户消息';
COMMENT ON COLUMN public.sys_prompt.custom_variables IS '自定义静态变量键值对，引用语法 {{custom.key}}';
COMMENT ON COLUMN public.sys_prompt.status IS '1 启用 / 0 停用';
COMMENT ON COLUMN public.sys_prompt.is_default IS '同一条启用中的默认提示词；唯一部分索引兜底';
COMMENT ON COLUMN public.sys_prompt.version_no IS '当前版本号，与 sys_prompt_history.version_no 对齐';

-- 岗位绑定与工具白名单：存量库增量补齐
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS post_id bigint;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS tool_whitelist jsonb;

COMMENT ON COLUMN public.sys_prompt.post_id IS '绑定岗位；为空表示全局提示词';
COMMENT ON COLUMN public.sys_prompt.tool_whitelist IS '工具白名单数组；为空表示不限制，空数组表示无工具';

CREATE UNIQUE INDEX IF NOT EXISTS uq_sys_prompt_default
    ON public.sys_prompt ((is_default))
    WHERE is_default AND status = 1;

-- 一个岗位同时只允许一条启用中的提示词
CREATE UNIQUE INDEX IF NOT EXISTS uq_sys_prompt_post
    ON public.sys_prompt (post_id)
    WHERE post_id IS NOT NULL AND status = 1;

-- 版本历史表：快照中已有则直接复用；缺失的旧库按同一结构补齐
CREATE TABLE IF NOT EXISTS public.sys_prompt_history (
    id               bigint PRIMARY KEY,
    prompt_id        bigint       NOT NULL,
    version_no       integer      NOT NULL,
    action           text         NOT NULL,
    snapshot         jsonb        NOT NULL,
    operator_user_id bigint,
    remark           text,
    created_at       timestamptz  NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_prompt_history_version
    ON public.sys_prompt_history (prompt_id, version_no);

CREATE INDEX IF NOT EXISTS idx_prompt_history_prompt_version
    ON public.sys_prompt_history (prompt_id, version_no DESC);

-- 版本动作扩展：删除主表时保留 delete 快照
ALTER TABLE public.sys_prompt_history
    DROP CONSTRAINT IF EXISTS sys_prompt_history_action_check;
ALTER TABLE public.sys_prompt_history
    ADD CONSTRAINT sys_prompt_history_action_check
    CHECK (action = ANY (ARRAY['create'::text, 'update'::text, 'rollback'::text, 'delete'::text]));

COMMENT ON TABLE public.sys_prompt_history IS '提示词版本历史：create / update / rollback / delete 全量快照';
COMMENT ON COLUMN public.sys_prompt_history.action IS 'create / update / rollback / delete';

-- 运行版本锚点：指向 sys_prompt_history.id，为空表示使用配置兜底
ALTER TABLE public.llm_run
    ADD COLUMN IF NOT EXISTS prompt_version_id bigint;

COMMENT ON COLUMN public.llm_run.prompt_version_id IS
    '本轮固定的提示词版本 id（sys_prompt_history.id）；为空表示使用 llm.system_prompt';

-- 评测报告：显式评测归档，切换默认提示词时据此做门禁校验
CREATE TABLE IF NOT EXISTS public.sys_prompt_eval (
    id                  bigint PRIMARY KEY,
    prompt_id           bigint       NOT NULL,
    prompt_version_id   bigint       NOT NULL,
    version_no          integer      NOT NULL,
    status              varchar(16)  NOT NULL,
    total               integer      NOT NULL DEFAULT 0,
    passed              integer      NOT NULL DEFAULT 0,
    pass_rate           real         NOT NULL DEFAULT 0,
    baseline_pass_rate  real,
    input_tokens        bigint       NOT NULL DEFAULT 0,
    output_tokens       bigint       NOT NULL DEFAULT 0,
    cost_micros         bigint       NOT NULL DEFAULT 0,
    provider            varchar(64),
    model               varchar(128),
    report              jsonb        NOT NULL DEFAULT '{}'::jsonb,
    created_by          bigint,
    created_at          timestamptz  NOT NULL DEFAULT now()
);

COMMENT ON TABLE public.sys_prompt_eval IS '提示词评测报告：显式评测归档，切换默认时读取最新报告做门禁';
COMMENT ON COLUMN public.sys_prompt_eval.status IS 'passed / failed / error';
COMMENT ON COLUMN public.sys_prompt_eval.pass_rate IS '通过率 0-1';
COMMENT ON COLUMN public.sys_prompt_eval.baseline_pass_rate IS '评测时对比的上一版通过率';
COMMENT ON COLUMN public.sys_prompt_eval.report IS '逐任务明细与检查项';

CREATE INDEX IF NOT EXISTS idx_prompt_eval_prompt_version
    ON public.sys_prompt_eval (prompt_id, version_no DESC);

CREATE INDEX IF NOT EXISTS idx_prompt_eval_created
    ON public.sys_prompt_eval (created_at DESC);
