-- 大模型运行步骤：一次模型调用或一次工具执行各记一条，支持重启后续跑
-- 1. (run_id, seq) 唯一：续跑时按已完成 step 还原工具轮次，不重复执行
-- 2. 流式 delta 不落 step，正文由最终完成态记录；一次模型调用 = 一个 model_call step
-- 3. request / response 为 JSONB 快照：模型调用记正文与工具调用，工具执行记调用参数与输出
-- 4. status 取值 succeeded / failed；失败原因写 error

CREATE TABLE IF NOT EXISTS llm_run_step (
    id BIGINT PRIMARY KEY,
    run_id BIGINT NOT NULL REFERENCES llm_run (id) ON DELETE CASCADE,
    seq INT NOT NULL,
    kind VARCHAR(16) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'succeeded',
    request JSONB,
    response JSONB,
    error TEXT,
    model TEXT,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    latency_ms INT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (run_id, seq)
);

COMMENT ON TABLE llm_run_step IS '大模型运行步骤：一次模型调用或一次工具执行各一条，按 (run_id, seq) 幂等';
COMMENT ON COLUMN llm_run_step.id IS '步骤主键（雪花 id）';
COMMENT ON COLUMN llm_run_step.run_id IS '所属运行 id';
COMMENT ON COLUMN llm_run_step.seq IS '运行内递增序号，与 run_id 组合唯一；续跑按此顺序还原';
COMMENT ON COLUMN llm_run_step.kind IS '步骤类别：model_call 模型调用 / tool_execute 工具执行';
COMMENT ON COLUMN llm_run_step.status IS '步骤结果：succeeded 成功 / failed 失败';
COMMENT ON COLUMN llm_run_step.request IS '请求快照 JSON：工具调用参数等';
COMMENT ON COLUMN llm_run_step.response IS '响应快照 JSON：模型正文与工具调用，或工具输出';
COMMENT ON COLUMN llm_run_step.error IS '失败原因';
COMMENT ON COLUMN llm_run_step.model IS '本次调用使用的模型标识';
COMMENT ON COLUMN llm_run_step.input_tokens IS '本次调用输入 token';
COMMENT ON COLUMN llm_run_step.output_tokens IS '本次调用输出 token';
COMMENT ON COLUMN llm_run_step.latency_ms IS '本次调用耗时，单位毫秒';
COMMENT ON COLUMN llm_run_step.created_at IS '创建时间';
