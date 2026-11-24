-- 配置参数 M8：全局运行参数（系统名称、登录锁定阈值等）
-- 1. 参数是全局配置，不参与数据范围；读取按 key 走缓存，写操作使缓存失效（规范 03）
-- 2. 参数键是代码读取的唯一标识，创建后不可修改
-- 3. 工具注册只描述能力，授权仍由角色勾选按钮完成

CREATE TABLE IF NOT EXISTS sys_config (
    id BIGINT PRIMARY KEY,
    config_key TEXT NOT NULL UNIQUE,
    config_name TEXT NOT NULL,
    config_value TEXT NOT NULL DEFAULT '',
    remark TEXT,
    status SMALLINT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_config_status CHECK (status IN (0, 1))
);

CREATE INDEX IF NOT EXISTS idx_config_status ON sys_config (status);

-- 能力单元登记：代码注册表会在启动对账时刷新描述与入参 schema
DO $$
DECLARE
    v_tool_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'config.list') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'config.list', '分页查询配置参数（按参数键 / 名称筛选）',
             '{"type":"object","properties":{"page":{"type":"integer","minimum":1},"pageSize":{"type":"integer","minimum":1,"maximum":100},"keyword":{"type":"string"},"status":{"type":"integer","enum":[0,1]}}}'::jsonb,
             'both', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'config.get') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'config.get', '按 key 查询启用中的配置参数（读取命中缓存）',
             '{"type":"object","properties":{"key":{"type":"string"}},"required":["key"]}'::jsonb,
             'both', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'config.create') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'config.create', '新增配置参数（参数键唯一且创建后不可修改）',
             '{"type":"object","properties":{"key":{"type":"string"},"name":{"type":"string"},"value":{"type":"string"},"remark":{"type":"string"},"status":{"type":"integer","enum":[0,1]}},"required":["key","name"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'config.update') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'config.update', '编辑配置参数（写成功后使该键缓存失效）',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]},"name":{"type":"string"},"value":{"type":"string"},"remark":{"type":"string"},"status":{"type":"integer","enum":[0,1]}},"required":["id","name"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'config.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'config.delete', '删除配置参数（同时使该键缓存失效）',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;
END $$;

-- 菜单：系统设置 → 配置参数页面与操作按钮
DO $$
DECLARE
    v_setting_id BIGINT;
    v_page_id BIGINT;
    v_tool_id BIGINT;
BEGIN
    SELECT id INTO v_setting_id FROM sys_menu WHERE name = 'setting';
    IF v_setting_id IS NULL THEN
        RAISE EXCEPTION '未找到系统设置目录，无法注册配置参数菜单';
    END IF;

    SELECT id INTO v_page_id FROM sys_menu WHERE name = 'configSetting';
    IF v_page_id IS NULL THEN
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, meta, status)
        VALUES
            (81001, v_setting_id, 'menu', 'configSetting', '配置参数',
             '/setting/config', '/setting/config/index.vue', 'icon-park-outline:setting-two', 10, '{}'::jsonb, 1)
        ON CONFLICT (id) DO NOTHING;
        SELECT id INTO v_page_id FROM sys_menu WHERE name = 'configSetting';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'configList') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'config.list';
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (81011, v_page_id, 'button', 'configList', '查询参数', 1, v_tool_id)
        ON CONFLICT (id) DO NOTHING;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'configDetail') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'config.get';
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (81012, v_page_id, 'button', 'configDetail', '按 key 查询参数', 2, v_tool_id)
        ON CONFLICT (id) DO NOTHING;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'configCreate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'config.create';
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (81013, v_page_id, 'button', 'configCreate', '新增参数', 3, v_tool_id)
        ON CONFLICT (id) DO NOTHING;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'configUpdate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'config.update';
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (81014, v_page_id, 'button', 'configUpdate', '编辑参数', 4, v_tool_id)
        ON CONFLICT (id) DO NOTHING;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'configDelete') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'config.delete';
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (81015, v_page_id, 'button', 'configDelete', '删除参数', 5, v_tool_id)
        ON CONFLICT (id) DO NOTHING;
    END IF;
END $$;
