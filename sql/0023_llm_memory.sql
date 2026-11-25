-- 长期记忆：作用域内关键词 + 重要度 + 时间衰减检索，向量能力按可选运维步骤引入
-- 1. scope_kind / scope_id 决定可见范围：user 跨会话，conversation 只在本会话内可见
-- 2. status 取值 active / expired / deleted；expires_at 为空表示不过期
-- 3. source_message_id 回填给模型标注出处；删除消息不级联删除记忆（记忆是独立事实）
-- 4. 检索在应用侧打分，SQL 只按作用域与有效期粗筛，避免中文分词扩展进入默认迁移链

CREATE TABLE IF NOT EXISTS llm_memory (
    id BIGINT PRIMARY KEY,
    scope_kind VARCHAR(16) NOT NULL,
    scope_id BIGINT NOT NULL,
    kind VARCHAR(16) NOT NULL DEFAULT 'fact',
    content TEXT NOT NULL,
    source_message_id BIGINT,
    importance SMALLINT NOT NULL DEFAULT 3,
    status VARCHAR(16) NOT NULL DEFAULT 'active',
    expires_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_llm_memory_scope
    ON llm_memory (scope_kind, scope_id, updated_at DESC);
-- 过期扫描只关心仍有效且有到期时间的记录
CREATE INDEX IF NOT EXISTS idx_llm_memory_expiry
    ON llm_memory (expires_at)
    WHERE status = 'active' AND expires_at IS NOT NULL;

COMMENT ON TABLE llm_memory IS '长期记忆：按作用域检索并在上下文装配时注入';
COMMENT ON COLUMN llm_memory.id IS '记忆主键（雪花 id）';
COMMENT ON COLUMN llm_memory.scope_kind IS '作用域类别：user（跨会话）/ conversation（单会话）';
COMMENT ON COLUMN llm_memory.scope_id IS '作用域 id：用户 id 或会话 id';
COMMENT ON COLUMN llm_memory.kind IS '记忆类别：fact / preference / summary';
COMMENT ON COLUMN llm_memory.content IS '记忆正文；注入时折叠换行';
COMMENT ON COLUMN llm_memory.source_message_id IS '来源消息 id，注入时标注出处';
COMMENT ON COLUMN llm_memory.importance IS '重要度 1-5，参与检索评分';
COMMENT ON COLUMN llm_memory.status IS '状态：active / expired / deleted；非 active 不再注入';
COMMENT ON COLUMN llm_memory.expires_at IS '过期时间；为空表示不过期';
COMMENT ON COLUMN llm_memory.created_at IS '创建时间';
COMMENT ON COLUMN llm_memory.updated_at IS '更新时间，同时作为时间衰减基准';
