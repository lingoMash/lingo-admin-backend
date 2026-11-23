-- 部门类型 / 角色管理 / 用户与角色部门连接
-- 部门类型为宽松标签：仅用于分类与展示，不约束父子组合

-- 1. 部门类型
ALTER TABLE sys_dept ADD COLUMN IF NOT EXISTS dept_type TEXT NOT NULL DEFAULT 'department';

ALTER TABLE sys_dept DROP CONSTRAINT IF EXISTS sys_dept_dept_type_check;
ALTER TABLE sys_dept ADD CONSTRAINT sys_dept_dept_type_check
    CHECK (dept_type IN ('group', 'department', 'project', 'team'));

UPDATE sys_dept SET dept_type = 'group' WHERE pid IS NULL;

-- 2. 用户逻辑删除：删除后账号不可登录、不再出现在列表，审计与日志保留
ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMPTZ NULL;
CREATE INDEX IF NOT EXISTS idx_user_deleted ON sys_user (deleted_at);

-- 3. 部门类型字典
DO $$
DECLARE
    v_type_id BIGINT;
    v_next_id BIGINT;
BEGIN
    SELECT id INTO v_type_id FROM sys_dict_type WHERE code = 'dept_type';
    IF v_type_id IS NULL THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_type_id FROM sys_dict_type;
        INSERT INTO sys_dict_type (id, code, name, status, remark)
        VALUES (v_type_id, 'dept_type', '部门类型', 1, '集团 / 部门 / 项目 / 小组');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_dict_item WHERE type_id = v_type_id AND value = 'group') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_dict_item;
        INSERT INTO sys_dict_item (id, type_id, label, value, sort, status)
        VALUES (v_next_id, v_type_id, '集团', 'group', 1, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_dict_item WHERE type_id = v_type_id AND value = 'department') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_dict_item;
        INSERT INTO sys_dict_item (id, type_id, label, value, sort, status)
        VALUES (v_next_id, v_type_id, '部门', 'department', 2, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_dict_item WHERE type_id = v_type_id AND value = 'project') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_dict_item;
        INSERT INTO sys_dict_item (id, type_id, label, value, sort, status)
        VALUES (v_next_id, v_type_id, '项目', 'project', 3, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_dict_item WHERE type_id = v_type_id AND value = 'team') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_dict_item;
        INSERT INTO sys_dict_item (id, type_id, label, value, sort, status)
        VALUES (v_next_id, v_type_id, '小组', 'team', 4, 1);
    END IF;
END $$;

-- 4. 新增能力单元（注册不产生授权）
DO $$
DECLARE
    v_next_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'dept.create') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'dept.create', '新增部门节点',
                '{"type":"object","properties":{"pid":{"type":"integer"},"name":{"type":"string"},"deptType":{"type":"string"},"sort":{"type":"integer"},"leader":{"type":"string"},"status":{"type":"integer"}},"required":["name","deptType"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'dept.update') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'dept.update', '编辑部门节点',
                '{"type":"object","properties":{"id":{"type":"integer"},"pid":{"type":"integer"},"name":{"type":"string"},"deptType":{"type":"string"},"sort":{"type":"integer"},"leader":{"type":"string"},"status":{"type":"integer"}},"required":["id","name","deptType"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'dept.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'dept.delete', '删除部门节点',
                '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'role.create') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'role.create', '新增角色',
                '{"type":"object","properties":{"code":{"type":"string"},"name":{"type":"string"},"dataScope":{"type":"string"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["code","name"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'role.update') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'role.update', '编辑角色',
                '{"type":"object","properties":{"id":{"type":"integer"},"code":{"type":"string"},"name":{"type":"string"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["id","name"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'role.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'role.delete', '删除角色',
                '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'role.grant') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'role.grant', '配置角色菜单与工具授权',
                '{"type":"object","properties":{"id":{"type":"integer"},"menuIds":{"type":"array","items":{"type":"integer"}},"toolIds":{"type":"array","items":{"type":"integer"}}},"required":["id"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'role.data_scope') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'role.data_scope', '配置角色数据范围',
                '{"type":"object","properties":{"id":{"type":"integer"},"dataScope":{"type":"string"},"deptIds":{"type":"array","items":{"type":"integer"}}},"required":["id","dataScope"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;
END $$;

-- 5. 用户管理工具元数据对齐（部门、角色与状态随用户编辑一并提交）
UPDATE sys_tool
SET input_schema = '{
      "type": "object",
      "properties": {
        "id": {"type": "integer"},
        "nickname": {"type": "string"},
        "gender": {"type": "integer"},
        "email": {"type": "string"},
        "tel": {"type": "string"},
        "remark": {"type": "string"},
        "deptId": {"type": "integer"},
        "roleIds": {"type": "array", "items": {"type": "integer"}},
        "status": {"type": "integer"}
      },
      "required": ["id"]
    }'::jsonb,
    updated_at = now()
WHERE name = 'user.update';

UPDATE sys_tool
SET input_schema = '{
      "type": "object",
      "properties": {
        "userName": {"type": "string"},
        "password": {"type": "string"},
        "nickname": {"type": "string"},
        "gender": {"type": "integer"},
        "email": {"type": "string"},
        "tel": {"type": "string"},
        "remark": {"type": "string"},
        "deptId": {"type": "integer"},
        "roleIds": {"type": "array", "items": {"type": "integer"}},
        "status": {"type": "integer"}
      },
      "required": ["userName", "password", "deptId"]
    }'::jsonb,
    updated_at = now()
WHERE name = 'user.create';

-- 6. 菜单：角色管理 / 部门管理及操作按钮
DO $$
DECLARE
    v_setting_id BIGINT;
    v_role_page_id BIGINT;
    v_dept_page_id BIGINT;
    v_next_id BIGINT;
    v_tool_id BIGINT;
BEGIN
    SELECT id INTO v_setting_id FROM sys_menu WHERE name = 'setting';
    IF v_setting_id IS NULL THEN
        RAISE EXCEPTION '未找到系统设置目录，无法注册角色与部门菜单';
    END IF;

    SELECT id INTO v_role_page_id FROM sys_menu WHERE name = 'roleSetting';
    IF v_role_page_id IS NULL THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_role_page_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, meta)
        VALUES (v_role_page_id, v_setting_id, 'menu', 'roleSetting', '角色管理',
                '/setting/role', '/setting/role/index.vue', 'icon-park-outline:permissions', 4, '{}'::jsonb);
    END IF;

    SELECT id INTO v_dept_page_id FROM sys_menu WHERE name = 'deptSetting';
    IF v_dept_page_id IS NULL THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_dept_page_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, meta)
        VALUES (v_dept_page_id, v_setting_id, 'menu', 'deptSetting', '部门管理',
                '/setting/dept', '/setting/dept/index.vue', 'icon-park-outline:tree-list', 5, '{}'::jsonb);
    END IF;

    -- 角色管理按钮
    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'roleCreate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'role.create';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_role_page_id, 'button', 'roleCreate', '新增角色', 1, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'roleUpdate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'role.update';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_role_page_id, 'button', 'roleUpdate', '编辑角色', 2, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'roleDelete') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'role.delete';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_role_page_id, 'button', 'roleDelete', '删除角色', 3, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'roleGrant') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'role.grant';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_role_page_id, 'button', 'roleGrant', '配置授权', 4, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'roleDataScope') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'role.data_scope';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_role_page_id, 'button', 'roleDataScope', '配置数据范围', 5, v_tool_id);
    END IF;

    -- 部门管理按钮
    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'deptCreate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'dept.create';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_dept_page_id, 'button', 'deptCreate', '新增部门', 1, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'deptUpdate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'dept.update';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_dept_page_id, 'button', 'deptUpdate', '编辑部门', 2, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'deptDelete') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'dept.delete';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_dept_page_id, 'button', 'deptDelete', '删除部门', 3, v_tool_id);
    END IF;
END $$;
