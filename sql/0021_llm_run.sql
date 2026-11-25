-- 大模型运行：run 表即队列，状态由持久化事实驱动
-- 1. status 取值 queued / running / waiting_approval / completed / failed / cancelled，与领域 RunStatus 一致
-- 2. 领取按 (status, run_after, id) 走 FOR UPDATE SKIP LOCKED；lease_until 过期视为可回收
-- 3. step_count / tool_call_count / input_tokens / output_tokens 只由 step 落库事务累加，重启后可据此续跑
-- 4. version 乐观锁，写入一律带受影响行数检查（规范 07）

CREATE TABLE IF NOT EXISTS llm_run (
    id BIGINT PRIMARY KEY,
    conversation_id BIGINT NOT NULL REFERENCES llm_conversation (id) ON DELETE CASCADE,
    user_id BIGINT NOT NULL,
    status VARCHAR(24) NOT NULL DEFAULT 'queued',
    stop_reason VARCHAR(32),
    step_count INT NOT NULL DEFAULT 0,
    tool_call_count INT NOT NULL DEFAULT 0,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    max_steps INT NOT NULL DEFAULT 0,
    max_tool_calls INT NOT NULL DEFAULT 0,
    deadline_at TIMESTAMPTZ,
    cancel_requested BOOLEAN NOT NULL DEFAULT FALSE,
    lease_owner TEXT,
    lease_until TIMESTAMPTZ,
    attempt INT NOT NULL DEFAULT 0,
    max_attempts INT NOT NULL DEFAULT 3,
    run_after TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_error TEXT,
    version BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_llm_run_claim
    ON llm_run (status, run_after, id);
CREATE INDEX IF NOT EXISTS idx_llm_run_user
    ON llm_run (user_id, created_at DESC);

COMMENT ON TABLE llm_run IS '大模型运行：run 表即队列，状态与计数由持久化事实驱动';
COMMENT ON COLUMN llm_run.id IS '运行主键（雪花 id）';
COMMENT ON COLUMN llm_run.conversation_id IS '所属会话 id；删除会话级联清理运行';
COMMENT ON COLUMN llm_run.user_id IS '发起用户 id，领取后用于恢复调用者上下文';
COMMENT ON COLUMN llm_run.status IS '状态：queued / running / waiting_approval / completed / failed / cancelled';
COMMENT ON COLUMN llm_run.stop_reason IS '终止原因：completed / cancelled / deadline / max_steps / max_tool_calls / token_budget / repeated_tool_call / empty_output / irrelevant_content';
COMMENT ON COLUMN llm_run.step_count IS '已完成 step 数，由 step 落库事务累加';
COMMENT ON COLUMN llm_run.tool_call_count IS '已执行工具调用次数，由 step 落库事务累加';
COMMENT ON COLUMN llm_run.input_tokens IS '累计输入 token，按 step 累加';
COMMENT ON COLUMN llm_run.output_tokens IS '累计输出 token，按 step 累加';
COMMENT ON COLUMN llm_run.max_steps IS '创建时的最大 step 数快照；0 表示不限';
COMMENT ON COLUMN llm_run.max_tool_calls IS '创建时的最大工具调用次数快照；0 表示不限';
COMMENT ON COLUMN llm_run.deadline_at IS '截止时间；为空表示不限';
COMMENT ON COLUMN llm_run.cancel_requested IS '取消标记：持久事实，执行器每步检查';
COMMENT ON COLUMN llm_run.lease_owner IS '租约持有者标识，用于续租与回收判定';
COMMENT ON COLUMN llm_run.lease_until IS '租约到期时间；过期后允许其他执行者接管';
COMMENT ON COLUMN llm_run.attempt IS '已领取次数；恢复扫描据此判定死信（L4 使用）';
COMMENT ON COLUMN llm_run.max_attempts IS '最大领取次数；超过后置 failed（L4 使用）';
COMMENT ON COLUMN llm_run.run_after IS '最早可执行时间，退避重试在此延后（L4 使用）';
COMMENT ON COLUMN llm_run.last_error IS '最近一次失败原因';
COMMENT ON COLUMN llm_run.version IS '乐观锁版本号，每次状态或计数变更递增';
COMMENT ON COLUMN llm_run.created_at IS '创建时间';
COMMENT ON COLUMN llm_run.updated_at IS '更新时间';
