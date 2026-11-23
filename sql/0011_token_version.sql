-- 令牌版本：改密、启停、删除时递增，使该用户已签发的 access / refresh 令牌立即失效
ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS token_version BIGINT NOT NULL DEFAULT 1;
