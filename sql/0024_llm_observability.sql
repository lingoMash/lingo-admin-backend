-- 大模型可观测性：成本、追踪标识、首包耗时与按天用量聚合
-- 1. llm_run 追加 dept_id / cost_micros / trace_id / started_at / finished_at，用于队列指标与成本汇总
-- 2. llm_run_step 追加 cost_micros / first_token_ms，一次模型调用即可查到成本与首包延迟
-- 3. llm_usage_daily 以 (user_id, day, model) 为联合主键，由 step 落库事务原子累加
--    - 当前为单模型取自配置，未建 llm_model 表，故用 model 文本而不是 model_id
--    - day 固定按 Asia/Shanghai 自然日切分，避免数据库时区差异导致跨天错账
-- 4. 历史行保持默认值，不回溯重算；列可空以便旧数据继续读取

ALTER TABLE llm_run ADD COLUMN IF NOT EXISTS dept_id BIGINT;
ALTER TABLE llm_run ADD COLUMN IF NOT EXISTS cost_micros BIGINT NOT NULL DEFAULT 0;
ALTER TABLE llm_run ADD COLUMN IF NOT EXISTS trace_id VARCHAR(64);
ALTER TABLE llm_run ADD COLUMN IF NOT EXISTS started_at TIMESTAMPTZ;
ALTER TABLE llm_run ADD COLUMN IF NOT EXISTS finished_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_llm_run_trace ON llm_run (trace_id);

ALTER TABLE llm_run_step ADD COLUMN IF NOT EXISTS cost_micros BIGINT NOT NULL DEFAULT 0;
ALTER TABLE llm_run_step ADD COLUMN IF NOT EXISTS first_token_ms INT;

CREATE TABLE IF NOT EXISTS llm_usage_daily (
    user_id BIGINT NOT NULL,
    dept_id BIGINT NOT NULL DEFAULT 0,
    day DATE NOT NULL,
    model TEXT NOT NULL,
    calls BIGINT NOT NULL DEFAULT 0,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    cost_micros BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, day, model)
);

CREATE INDEX IF NOT EXISTS idx_llm_usage_daily_dept
    ON llm_usage_daily (dept_id, day);

COMMENT ON COLUMN llm_run.dept_id IS '发起用户所属部门 id；用量按部门聚合时使用';
COMMENT ON COLUMN llm_run.cost_micros IS '累计成本（微元），由 step 落库事务累加';
COMMENT ON COLUMN llm_run.trace_id IS '追踪标识：串起 run、模型调用与工具执行';
COMMENT ON COLUMN llm_run.started_at IS '首次领取时间；领取延迟 = started_at - created_at';
COMMENT ON COLUMN llm_run.finished_at IS '进入终态的时间';
COMMENT ON COLUMN llm_run_step.cost_micros IS '本次调用成本（微元）';
COMMENT ON COLUMN llm_run_step.first_token_ms IS '流式首包耗时（毫秒）；工具步骤为空';

COMMENT ON TABLE llm_usage_daily IS '大模型用量按天聚合：用户 × 自然日 × 模型，由 step 落库事务原子累加';
COMMENT ON COLUMN llm_usage_daily.user_id IS '发起用户 id';
COMMENT ON COLUMN llm_usage_daily.dept_id IS '发起用户所属部门 id；无部门时为 0';
COMMENT ON COLUMN llm_usage_daily.day IS '自然日（Asia/Shanghai）';
COMMENT ON COLUMN llm_usage_daily.model IS '模型标识；未建 llm_model 表前使用模型名';
COMMENT ON COLUMN llm_usage_daily.calls IS '成功模型调用次数';
COMMENT ON COLUMN llm_usage_daily.input_tokens IS '累计输入 token';
COMMENT ON COLUMN llm_usage_daily.output_tokens IS '累计输出 token';
COMMENT ON COLUMN llm_usage_daily.cost_micros IS '累计成本（微元）';
COMMENT ON COLUMN llm_usage_daily.updated_at IS '最后更新时间';
