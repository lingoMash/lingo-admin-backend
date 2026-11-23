-- 字典管理：字典类型 / 字典项
-- 约定：可配置枚举统一收敛到字典管理，前端按 code 拉取启用字典项渲染

CREATE TABLE IF NOT EXISTS sys_dict_type (
    id BIGSERIAL PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    status SMALLINT NOT NULL DEFAULT 1,
    remark TEXT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sys_dict_item (
    id BIGSERIAL PRIMARY KEY,
    type_id BIGINT NOT NULL REFERENCES sys_dict_type (id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    value TEXT NOT NULL,
    sort INT NOT NULL DEFAULT 0,
    status SMALLINT NOT NULL DEFAULT 1,
    remark TEXT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (type_id, value)
);

CREATE INDEX IF NOT EXISTS idx_dict_item_type ON sys_dict_item (type_id);

-- 内置字典类型
INSERT INTO sys_dict_type (id, code, name, status, remark) VALUES
    (1, 'gender', '性别', 1, '用户性别'),
    (2, 'common_status', '通用状态', 1, '启用 / 禁用'),
    (3, 'menu_type', '菜单类型', 1, '目录 / 菜单 / 按钮'),
    (4, 'tool_exposure', '工具暴露面', 1, '大模型 / 接口 / 两者'),
    (5, 'data_scope', '数据权限范围', 1, '角色可访问的数据范围'),
    (6, 'yes_no', '是否', 1, '通用是 / 否')
ON CONFLICT DO NOTHING;

-- 内置字典项
INSERT INTO sys_dict_item (id, type_id, label, value, sort, status) VALUES
    -- 性别
    (1, 1, '女', '0', 1, 1),
    (2, 1, '男', '1', 2, 1),
    -- 通用状态
    (3, 2, '启用', '1', 1, 1),
    (4, 2, '禁用', '0', 2, 1),
    -- 菜单类型
    (5, 3, '目录', 'dir', 1, 1),
    (6, 3, '菜单', 'menu', 2, 1),
    (7, 3, '按钮', 'button', 3, 1),
    -- 工具暴露面
    (8, 4, '仅大模型', 'llm', 1, 1),
    (9, 4, '仅接口', 'api', 2, 1),
    (10, 4, '两者', 'both', 3, 1),
    -- 数据权限范围
    (11, 5, '全部数据', 'all', 1, 1),
    (12, 5, '本部门', 'dept', 2, 1),
    (13, 5, '本部门及以下', 'dept_and_children', 3, 1),
    (14, 5, '本人', 'self', 4, 1),
    (15, 5, '自定义部门', 'custom', 5, 1),
    -- 是否
    (16, 6, '是', '1', 1, 1),
    (17, 6, '否', '0', 2, 1)
ON CONFLICT DO NOTHING;

-- 字典管理工具（按钮绑定的能力单元；注册不产生授权）
INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version) VALUES
    (7, 'dict.type.create', '新增字典类型', '{"type":"object","properties":{"code":{"type":"string"},"name":{"type":"string"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["code","name"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (8, 'dict.type.update', '编辑字典类型', '{"type":"object","properties":{"id":{"type":"integer"},"name":{"type":"string"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["id","name"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (9, 'dict.type.delete', '删除字典类型', '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (10, 'dict.item.create', '新增字典项', '{"type":"object","properties":{"typeId":{"type":"integer"},"label":{"type":"string"},"value":{"type":"string"},"sort":{"type":"integer"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["typeId","label","value"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (11, 'dict.item.update', '编辑字典项', '{"type":"object","properties":{"id":{"type":"integer"},"label":{"type":"string"},"value":{"type":"string"},"sort":{"type":"integer"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["id","label","value"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (12, 'dict.item.delete', '删除字典项', '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb, 'api', 'macro', '0.1.0')
ON CONFLICT DO NOTHING;

-- 新增功能同步加入菜单：字典设置页的操作按钮（按钮绑定工具，不进入路由）
INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta) VALUES
    (70201, 702, 'button', 'dictTypeCreate', '新增字典类型', NULL, NULL, NULL, 1, 7, '{}'::jsonb),
    (70202, 702, 'button', 'dictTypeUpdate', '编辑字典类型', NULL, NULL, NULL, 2, 8, '{}'::jsonb),
    (70203, 702, 'button', 'dictTypeDelete', '删除字典类型', NULL, NULL, NULL, 3, 9, '{}'::jsonb),
    (70204, 702, 'button', 'dictItemCreate', '新增字典项', NULL, NULL, NULL, 4, 10, '{}'::jsonb),
    (70205, 702, 'button', 'dictItemUpdate', '编辑字典项', NULL, NULL, NULL, 5, 11, '{}'::jsonb),
    (70206, 702, 'button', 'dictItemDelete', '删除字典项', NULL, NULL, NULL, 6, 12, '{}'::jsonb)
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('sys_dict_type', 'id'), GREATEST((SELECT MAX(id) FROM sys_dict_type), 1));
SELECT setval(pg_get_serial_sequence('sys_dict_item', 'id'), GREATEST((SELECT MAX(id) FROM sys_dict_item), 1));
SELECT setval(pg_get_serial_sequence('sys_tool', 'id'), GREATEST((SELECT MAX(id) FROM sys_tool), 1));
SELECT setval(pg_get_serial_sequence('sys_menu', 'id'), GREATEST((SELECT MAX(id) FROM sys_menu), 1));
