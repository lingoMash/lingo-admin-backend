-- 消息推送：独立的系统通知推送功能（系统设置 → 消息推送）
-- 1. 推送与 WebSocket 联调解耦：工具 message.push 由角色授权，非超级管理员也可使用
-- 2. 按钮绑定工具，角色配置树勾选「发送消息」即完成授权
-- 3. 原 ws.push 已从代码注册表下线，启动对账会自动将其置为 disabled

DO $$
DECLARE
    v_tool_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'message.push') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'message.push', '向在线用户推送系统通知（全部在线或指定多个用户）',
             '{"type":"object","properties":{"scope":{"type":"string","enum":["all","users"]},"userIds":{"type":"array","items":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"title":{"type":"string"},"content":{"type":"string"},"level":{"type":"string","enum":["info","success","warning","error"]},"type":{"type":"integer","enum":[0,1,2]}},"required":["scope","title","content"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;
END $$;

-- 菜单：系统设置 → 消息推送页面与发送按钮
DO $$
DECLARE
    v_setting_id BIGINT;
    v_page_id BIGINT;
    v_tool_id BIGINT;
BEGIN
    SELECT id INTO v_setting_id FROM sys_menu WHERE name = 'setting';
    IF v_setting_id IS NULL THEN
        RAISE EXCEPTION '未找到系统设置目录，无法注册消息推送菜单';
    END IF;

    SELECT id INTO v_page_id FROM sys_menu WHERE name = 'messageSetting';
    IF v_page_id IS NULL THEN
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, meta, status)
        VALUES
            (82001, v_setting_id, 'menu', 'messageSetting', '消息推送',
             '/setting/message', '/setting/message/index.vue', 'icon-park-outline:send', 11, '{}'::jsonb, 1)
        ON CONFLICT (id) DO NOTHING;
        SELECT id INTO v_page_id FROM sys_menu WHERE name = 'messageSetting';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'messagePush') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'message.push';
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (82011, v_page_id, 'button', 'messagePush', '发送消息', 1, v_tool_id)
        ON CONFLICT (id) DO NOTHING;
    END IF;
END $$;
