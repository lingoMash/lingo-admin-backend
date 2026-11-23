-- 初始化种子数据：系统角色 / 菜单树 / 工具注册

INSERT INTO sys_role (id, code, name, data_scope, remark) VALUES
    (1, 'super', '超级管理员', 'all', '内置角色，拥有全部授权'),
    (2, 'admin', '管理员', 'all', '内置角色'),
    (3, 'user', '普通用户', 'self', '内置角色')
ON CONFLICT DO NOTHING;

INSERT INTO sys_tool (id, name, description, input_schema, exposure, source, version) VALUES
    (1, 'user.create', '新增用户账号', '{"type":"object","properties":{"userName":{"type":"string"},"password":{"type":"string"},"nickname":{"type":"string"}},"required":["userName","password"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (2, 'user.update', '编辑用户信息', '{"type":"object","properties":{"id":{"type":"integer"},"nickname":{"type":"string"}},"required":["id"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (3, 'user.delete', '删除用户账号', '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (4, 'menu.create', '新增菜单节点', '{"type":"object","properties":{"type":{"type":"string"},"name":{"type":"string"}},"required":["type","name"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (5, 'menu.update', '编辑菜单节点', '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb, 'api', 'macro', '0.1.0'),
    (6, 'menu.delete', '删除菜单节点', '{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}'::jsonb, 'api', 'macro', '0.1.0')
ON CONFLICT DO NOTHING;

INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta) VALUES
    -- 仪表盘
    (1, NULL, 'dir', 'dashboard', '仪表盘', '/dashboard', NULL, 'icon-park-outline:analysis', 1, NULL, '{}'::jsonb),
    (101, 1, 'menu', 'workbench', '工作台', '/dashboard/workbench', '/dashboard/workbench/index.vue', 'icon-park-outline:alarm', 1, NULL, '{"pinTab":true}'::jsonb),
    (102, 1, 'menu', 'monitor', '监控页', '/dashboard/monitor', '/dashboard/monitor/index.vue', 'icon-park-outline:anchor', 2, NULL, '{}'::jsonb),
    -- 系统设置
    (7, NULL, 'dir', 'setting', '系统设置', '/setting', NULL, 'icon-park-outline:setting', 2, NULL, '{}'::jsonb),
    (701, 7, 'menu', 'accountSetting', '用户设置', '/setting/account', '/setting/account/index.vue', 'icon-park-outline:every-user', 1, NULL, '{}'::jsonb),
    (702, 7, 'menu', 'dictionarySetting', '字典设置', '/setting/dictionary', '/setting/dictionary/index.vue', 'icon-park-outline:book-one', 2, NULL, '{}'::jsonb),
    (703, 7, 'menu', 'menuSetting', '菜单设置', '/setting/menu', '/setting/menu/index.vue', 'icon-park-outline:application-menu', 3, NULL, '{}'::jsonb),
    -- 权限演示
    (6, NULL, 'dir', 'permission', '权限', '/permission', NULL, 'icon-park-outline:people-safe', 3, NULL, '{}'::jsonb),
    (601, 6, 'menu', 'permissionDemo', '权限示例', '/permission/permission', '/demo/permission/permission/index.vue', 'icon-park-outline:right-user', 1, NULL, '{}'::jsonb),
    (602, 6, 'menu', 'justSuper', 'super可见', '/permission/just-super', '/demo/permission/just-super/index.vue', 'icon-park-outline:wrong-user', 2, NULL, '{"roles":["super"]}'::jsonb),
    -- 关于
    (8, NULL, 'menu', 'about', '关于', '/about', '/demo/about/index.vue', 'icon-park-outline:info', 4, NULL, '{}'::jsonb),
    -- 按钮节点（绑定工具，不进入路由）
    (70101, 701, 'button', 'accountCreate', '新增用户', NULL, NULL, NULL, 1, 1, '{}'::jsonb),
    (70102, 701, 'button', 'accountUpdate', '编辑用户', NULL, NULL, NULL, 2, 2, '{}'::jsonb),
    (70103, 701, 'button', 'accountDelete', '删除用户', NULL, NULL, NULL, 3, 3, '{}'::jsonb),
    (70301, 703, 'button', 'menuCreate', '新增菜单', NULL, NULL, NULL, 1, 4, '{}'::jsonb),
    (70302, 703, 'button', 'menuUpdate', '编辑菜单', NULL, NULL, NULL, 2, 5, '{}'::jsonb),
    (70303, 703, 'button', 'menuDelete', '删除菜单', NULL, NULL, NULL, 3, 6, '{}'::jsonb)
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('sys_role', 'id'), GREATEST((SELECT MAX(id) FROM sys_role), 1));
SELECT setval(pg_get_serial_sequence('sys_tool', 'id'), GREATEST((SELECT MAX(id) FROM sys_tool), 1));
SELECT setval(pg_get_serial_sequence('sys_menu', 'id'), GREATEST((SELECT MAX(id) FROM sys_menu), 1));
