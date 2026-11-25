-- 大模型消息附件：消息正文保持纯文本，附件只记 sys_file.id 与展示快照
-- 1. file_id 是唯一权威引用；name / mime / size / path 为展示快照，文件改名不影响历史展示
-- 2. 归属维度为 user_id（会话）→ conversation_id → message_id → attachment.id → file_id
-- 3. sort 取客户端上传顺序；batch_id 标记同一次批量 / 文件夹上传分组
-- 4. 同一消息内同一文件只允许一行，避免重复引用

CREATE TABLE IF NOT EXISTS llm_message_attachment (
    id BIGINT PRIMARY KEY,
    conversation_id BIGINT NOT NULL REFERENCES llm_conversation (id) ON DELETE CASCADE,
    message_id BIGINT NOT NULL REFERENCES llm_message (id) ON DELETE CASCADE,
    file_id BIGINT NOT NULL,
    name TEXT NOT NULL,
    mime TEXT,
    size BIGINT NOT NULL,
    path TEXT,
    sort INT NOT NULL DEFAULT 0,
    batch_id BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (message_id, file_id)
);

CREATE INDEX IF NOT EXISTS idx_llm_attachment_message
    ON llm_message_attachment (message_id, sort);
CREATE INDEX IF NOT EXISTS idx_llm_attachment_file
    ON llm_message_attachment (file_id);
