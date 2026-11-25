-- 大模型对话：多会话与消息持久化
-- 1. 会话归属用户，标题初始为「新对话」，由首轮回复后的模型总结覆盖
-- 2. 消息按 (conversation_id, seq) 唯一递增；next_seq 在会话行上原子自增，避免并发重号
-- 3. 会话列表按最后消息时间倒序，读取始终限定 user_id

CREATE TABLE IF NOT EXISTS llm_conversation (
    id BIGINT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    title TEXT NOT NULL DEFAULT '新对话',
    next_seq BIGINT NOT NULL DEFAULT 0,
    last_message_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_llm_conversation_user
    ON llm_conversation (user_id, last_message_at DESC);

CREATE TABLE IF NOT EXISTS llm_message (
    id BIGINT PRIMARY KEY,
    conversation_id BIGINT NOT NULL REFERENCES llm_conversation (id) ON DELETE CASCADE,
    seq BIGINT NOT NULL,
    role VARCHAR(16) NOT NULL,
    content TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (conversation_id, seq)
);

CREATE INDEX IF NOT EXISTS idx_llm_message_conversation
    ON llm_message (conversation_id, seq);
