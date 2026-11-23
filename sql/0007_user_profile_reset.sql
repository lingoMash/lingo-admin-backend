-- 用户管理：资料编辑字段对齐 + 重置密码工具注册

-- 1. 工具元数据对齐：user.update 现在可编辑昵称与基础资料
UPDATE sys_tool
SET input_schema = '{
      "type": "object",
      "properties": {
        "id": {"type": "integer"},
        "nickname": {"type": "string"},
        "gender": {"type": "integer"},
        "email": {"type": "string"},
        "tel": {"type": "string"},
        "remark": {"type": "string"}
      },
      "required": ["id"]
    }'::jsonb,
    updated_at = now()
WHERE name = 'user.update';

-- 2. 注册重置密码工具（注册不产生授权；0006 已移除自增与序列，新行 id 取 MAX+1）
INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
SELECT (SELECT COALESCE(MAX(id), 0) + 1 FROM sys_tool), 'user.reset_password', '重置用户登录密码',
       '{
          "type": "object",
          "properties": {
            "id": {"type": "integer"},
            "password": {"type": "string"}
          },
          "required": ["id", "password"]
        }'::jsonb,
       'api', 'macro', '0.1.0'
WHERE NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'user.reset_password');

-- 3. 用户设置页新增「重置密码」按钮节点（按钮绑定工具，不进入路由）
DO $$
DECLARE
    v_parent_id BIGINT;
    v_tool_id BIGINT;
BEGIN
    SELECT id INTO v_parent_id
    FROM sys_menu
    WHERE type = 'menu' AND component_path = '/setting/account/index.vue';

    IF v_parent_id IS NULL THEN
        RAISE EXCEPTION '未找到用户设置菜单，无法注册重置密码按钮';
    END IF;

    SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'user.reset_password';

    IF v_tool_id IS NULL THEN
        RAISE EXCEPTION '未找到 user.reset_password 工具';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'accountResetPassword') THEN
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        SELECT COALESCE(MAX(id), 0) + 1, v_parent_id, 'button',
               'accountResetPassword', '重置密码', 4, v_tool_id
        FROM sys_menu;
    END IF;
END $$;
