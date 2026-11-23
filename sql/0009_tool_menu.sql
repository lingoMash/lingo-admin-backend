-- 工具管理菜单：系统设置下的工具页面与操作按钮（按钮绑定工具，供角色授权）

DO $$
DECLARE
    v_tool_id BIGINT;
    v_menu_id BIGINT;
    v_button_id BIGINT;
BEGIN
    -- 1. 管理工具：启动对账也会补登，这里先落库保证按钮可绑定
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'tool.list') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'tool.list', '查询工具清单（按名称 / 暴露面 / 状态筛选）',
             '{"type":"object","properties":{"keyword":{"type":"string"},"exposure":{"type":"string","enum":["llm","api","both"]},"status":{"type":"string","enum":["registered","disabled"]}}}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'tool.status') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'tool.status', '启停工具',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]},"status":{"type":"string","enum":["registered","disabled"]}},"required":["id","status"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'tool.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'tool.delete', '删除已停用且无按钮引用的工具',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'tool.test') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'tool.test', '在线调用测试指定工具',
             '{"type":"object","properties":{"name":{"type":"string"},"params":{"type":"object"}},"required":["name"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    -- 2. 工具页面：挂在「系统设置」目录下
    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'toolSetting') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_menu_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
        VALUES
            (v_menu_id,
             (SELECT id FROM sys_menu WHERE name = 'setting' LIMIT 1),
             'menu', 'toolSetting', '工具设置', '/setting/tool',
             '/setting/tool/index.vue', 'icon-park-outline:tool', 4,
             NULL, '{}'::jsonb, 1);
    ELSE
        SELECT id INTO v_menu_id FROM sys_menu WHERE name = 'toolSetting' LIMIT 1;
    END IF;

    -- 3. 页面操作按钮：角色配置树勾选按钮即授权对应工具
    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'toolQuery') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_button_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
        VALUES
            (v_button_id, v_menu_id, 'button', 'toolQuery', '查询工具',
             NULL, NULL, NULL, 1,
             (SELECT id FROM sys_tool WHERE name = 'tool.list' LIMIT 1), '{}'::jsonb, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'toolStatus') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_button_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
        VALUES
            (v_button_id, v_menu_id, 'button', 'toolStatus', '启停工具',
             NULL, NULL, NULL, 2,
             (SELECT id FROM sys_tool WHERE name = 'tool.status' LIMIT 1), '{}'::jsonb, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'toolDelete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_button_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
        VALUES
            (v_button_id, v_menu_id, 'button', 'toolDelete', '删除工具',
             NULL, NULL, NULL, 3,
             (SELECT id FROM sys_tool WHERE name = 'tool.delete' LIMIT 1), '{}'::jsonb, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'toolTest') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_button_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
        VALUES
            (v_button_id, v_menu_id, 'button', 'toolTest', '在线测试',
             NULL, NULL, NULL, 4,
             (SELECT id FROM sys_tool WHERE name = 'tool.test' LIMIT 1), '{}'::jsonb, 1);
    END IF;
END $$;
