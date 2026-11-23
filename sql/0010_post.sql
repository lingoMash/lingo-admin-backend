-- 岗位管理：公共配置，不归属部门，不参与数据范围
-- 岗位说明必填；用户通过 post_id 关联岗位

-- 1. 岗位表
CREATE TABLE IF NOT EXISTS sys_post (
    id BIGINT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL,
    sort INT NOT NULL DEFAULT 0,
    status SMALLINT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 2. 用户关联岗位（历史用户可为空；新增用户由接口强制选择）
ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS post_id BIGINT NULL REFERENCES sys_post (id);
CREATE INDEX IF NOT EXISTS idx_user_post ON sys_user (post_id);

-- 3. 初始管理员岗位：仅在库内无岗位时写入，供首次启动创建 admin 使用
DO $$
DECLARE
    v_post_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_post) THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_post_id FROM sys_post;
        INSERT INTO sys_post (id, name, description, sort, status)
        VALUES (v_post_id, '系统管理员', '系统内置岗位，负责后台管理与维护', 1, 1);
    END IF;
END $$;

-- 4. 新增能力单元（注册不产生授权）
DO $$
DECLARE
    v_next_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'post.create') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'post.create', '新增岗位',
                '{"type":"object","properties":{"name":{"type":"string"},"description":{"type":"string"},"sort":{"type":"integer"},"status":{"type":"integer"}},"required":["name","description"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'post.update') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'post.update', '编辑岗位',
                '{"type":"object","properties":{"id":{"type":"integer"},"name":{"type":"string"},"description":{"type":"string"},"sort":{"type":"integer"},"status":{"type":"integer"}},"required":["id","name","description"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'post.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_tool;
        INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version)
        VALUES (v_next_id, 'post.delete', '删除岗位',
                '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb,
                'api', 'macro', '0.1.0');
    END IF;
END $$;

-- 5. 用户管理工具元数据对齐：新增 / 编辑均可携带岗位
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
        "postId": {"type": "integer"},
        "roleIds": {"type": "array", "items": {"type": "integer"}},
        "status": {"type": "integer"}
      },
      "required": ["userName", "password", "deptId", "postId"]
    }'::jsonb,
    updated_at = now()
WHERE name = 'user.create';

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
        "postId": {"type": "integer"},
        "roleIds": {"type": "array", "items": {"type": "integer"}},
        "status": {"type": "integer"}
      },
      "required": ["id"]
    }'::jsonb,
    updated_at = now()
WHERE name = 'user.update';

-- 6. 菜单：系统设置下的岗位管理页面与操作按钮
DO $$
DECLARE
    v_setting_id BIGINT;
    v_post_page_id BIGINT;
    v_next_id BIGINT;
    v_tool_id BIGINT;
BEGIN
    SELECT id INTO v_setting_id FROM sys_menu WHERE name = 'setting';
    IF v_setting_id IS NULL THEN
        RAISE EXCEPTION '未找到系统设置目录，无法注册岗位管理菜单';
    END IF;

    SELECT id INTO v_post_page_id FROM sys_menu WHERE name = 'postSetting';
    IF v_post_page_id IS NULL THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_post_page_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, meta)
        VALUES
            (v_post_page_id, v_setting_id, 'menu', 'postSetting', '岗位管理',
             '/setting/post', '/setting/post/index.vue', 'icon-park-outline:id-card', 6, '{}'::jsonb);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'postCreate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'post.create';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_post_page_id, 'button', 'postCreate', '新增岗位', 1, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'postUpdate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'post.update';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_post_page_id, 'button', 'postUpdate', '编辑岗位', 2, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'postDelete') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'post.delete';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_post_page_id, 'button', 'postDelete', '删除岗位', 3, v_tool_id);
    END IF;
END $$;
