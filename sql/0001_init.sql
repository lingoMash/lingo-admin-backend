-- 基础表结构：用户 / 角色 / 菜单 / 工具 / 组织 / 日志

CREATE TABLE IF NOT EXISTS sys_dept (
    id BIGSERIAL PRIMARY KEY,
    pid BIGINT NULL REFERENCES sys_dept (id),
    name TEXT NOT NULL,
    sort INT NOT NULL DEFAULT 0,
    leader TEXT NULL,
    status SMALLINT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_user (
    id BIGSERIAL PRIMARY KEY,
    dept_id BIGINT NULL REFERENCES sys_dept (id),
    user_name TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    nickname TEXT NULL,
    avatar TEXT NULL,
    gender SMALLINT NULL,
    email TEXT NULL,
    tel TEXT NULL,
    status SMALLINT NOT NULL DEFAULT 1,
    remark TEXT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_role (
    id BIGSERIAL PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    data_scope TEXT NOT NULL DEFAULT 'self'
        CHECK (data_scope IN ('all', 'dept', 'dept_and_children', 'self', 'custom')),
    status SMALLINT NOT NULL DEFAULT 1,
    remark TEXT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_tool (
    id BIGSERIAL PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL,
    input_schema JSONB NOT NULL DEFAULT '{}'::jsonb,
    output_schema JSONB NULL,
    exposure TEXT NOT NULL DEFAULT 'both' CHECK (exposure IN ('llm', 'api', 'both')),
    route TEXT NULL,
    source TEXT NOT NULL DEFAULT 'macro',
    version TEXT NOT NULL DEFAULT '0.1.0',
    status TEXT NOT NULL DEFAULT 'registered' CHECK (status IN ('registered', 'disabled')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_menu (
    id BIGSERIAL PRIMARY KEY,
    pid BIGINT NULL REFERENCES sys_menu (id),
    type TEXT NOT NULL CHECK (type IN ('dir', 'menu', 'button')),
    name TEXT NOT NULL,
    title TEXT NOT NULL,
    path TEXT NULL,
    component_path TEXT NULL,
    icon TEXT NULL,
    sort INT NOT NULL DEFAULT 0,
    tool_id BIGINT NULL REFERENCES sys_tool (id) ON DELETE RESTRICT,
    meta JSONB NOT NULL DEFAULT '{}'::jsonb,
    status SMALLINT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_user_role (
    user_id BIGINT NOT NULL REFERENCES sys_user (id) ON DELETE CASCADE,
    role_id BIGINT NOT NULL REFERENCES sys_role (id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, role_id)
);

CREATE TABLE IF NOT EXISTS sys_role_menu (
    role_id BIGINT NOT NULL REFERENCES sys_role (id) ON DELETE CASCADE,
    menu_id BIGINT NOT NULL REFERENCES sys_menu (id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, menu_id)
);

CREATE TABLE IF NOT EXISTS sys_role_tool (
    role_id BIGINT NOT NULL REFERENCES sys_role (id) ON DELETE CASCADE,
    tool_id BIGINT NOT NULL REFERENCES sys_tool (id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, tool_id)
);

CREATE TABLE IF NOT EXISTS sys_role_dept (
    role_id BIGINT NOT NULL REFERENCES sys_role (id) ON DELETE CASCADE,
    dept_id BIGINT NOT NULL REFERENCES sys_dept (id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, dept_id)
);

CREATE TABLE IF NOT EXISTS sys_login_log (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NULL,
    user_name TEXT NOT NULL,
    ip TEXT NULL,
    user_agent TEXT NULL,
    status SMALLINT NOT NULL,
    message TEXT NULL,
    login_time TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_oper_log (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NULL,
    module TEXT NOT NULL,
    action TEXT NOT NULL,
    method TEXT NULL,
    path TEXT NULL,
    params JSONB NULL,
    result TEXT NULL,
    cost_ms BIGINT NULL,
    oper_time TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_menu_pid ON sys_menu (pid);
CREATE INDEX IF NOT EXISTS idx_menu_tool ON sys_menu (tool_id);
CREATE INDEX IF NOT EXISTS idx_user_role_user ON sys_user_role (user_id);
CREATE INDEX IF NOT EXISTS idx_role_menu_role ON sys_role_menu (role_id);
CREATE INDEX IF NOT EXISTS idx_role_tool_role ON sys_role_tool (role_id);
CREATE INDEX IF NOT EXISTS idx_login_log_time ON sys_login_log (login_time DESC);
CREATE INDEX IF NOT EXISTS idx_oper_log_time ON sys_oper_log (oper_time DESC);
