-- 工具与菜单按钮一一绑定
-- 1. 同一工具只允许关联一个菜单节点（排他）
-- 2. 补齐查询类工具（list / get）的按钮节点，使角色配置树可完整授权
-- 3. 新增登录日志 / 操作日志页面，承载 log.* 工具

-- 1. 历史重复绑定清理：同一工具只保留最早创建的按钮节点（防御性处理，正常数据无重复）
WITH ranked AS (
    SELECT id, row_number() OVER (PARTITION BY tool_id ORDER BY id) AS rn
    FROM sys_menu
    WHERE tool_id IS NOT NULL
)
UPDATE sys_menu m
SET tool_id = NULL, updated_at = now()
FROM ranked r
WHERE m.id = r.id AND r.rn > 1;

-- 2. 排他约束：一个工具最多关联一个菜单节点
CREATE UNIQUE INDEX IF NOT EXISTS uq_sys_menu_tool_id
    ON sys_menu (tool_id)
    WHERE tool_id IS NOT NULL;

-- 3. 日志页面：挂在「系统设置」目录下
INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
SELECT 80001, s.id, 'menu', 'loginLogSetting', '登录日志', '/setting/log/login',
       '/setting/log/login/index.vue', 'icon-park-outline:log', 8, NULL, '{}'::jsonb, 1
FROM sys_menu s
WHERE s.name = 'setting'
  AND NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'loginLogSetting')
ON CONFLICT (id) DO NOTHING;

INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
SELECT 80002, s.id, 'menu', 'operLogSetting', '操作日志', '/setting/log/oper',
       '/setting/log/oper/index.vue', 'icon-park-outline:log', 9, NULL, '{}'::jsonb, 1
FROM sys_menu s
WHERE s.name = 'setting'
  AND NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'operLogSetting')
ON CONFLICT (id) DO NOTHING;

-- 4. 未关联工具的按钮补齐：按钮名与工具名一一对应，已存在或工具已绑定则跳过
WITH mapping(button_id, name, title, parent_name, tool_name, sort) AS (
    VALUES
        (80011, 'accountDetail', '用户详情', 'accountSetting', 'user.get', 5),
        (80012, 'roleList', '查询角色', 'roleSetting', 'role.list', 6),
        (80013, 'roleDetail', '查看角色', 'roleSetting', 'role.get', 7),
        (80014, 'deptList', '查询部门', 'deptSetting', 'dept.list', 4),
        (80015, 'deptDetail', '查看部门', 'deptSetting', 'dept.get', 5),
        (80016, 'postList', '查询岗位', 'postSetting', 'post.list', 4),
        (80017, 'postDetail', '查看岗位', 'postSetting', 'post.get', 5),
        (80018, 'menuList', '查询菜单', 'menuSetting', 'menu.list', 4),
        (80019, 'menuDetail', '查看菜单', 'menuSetting', 'menu.get', 5),
        (80020, 'dictTypeList', '查询字典类型', 'dictionarySetting', 'dict.type.list', 7),
        (80021, 'dictTypeDetail', '查看字典类型', 'dictionarySetting', 'dict.type.get', 8),
        (80022, 'dictItemList', '查询字典项', 'dictionarySetting', 'dict.item.list', 9),
        (80023, 'toolDetail', '查看工具详情', 'toolSetting', 'tool.get', 5),
        (80024, 'fileList', '查询文件', 'fileSetting', 'file.list', 9),
        (80025, 'fileDetail', '查看文件详情', 'fileSetting', 'file.get', 10),
        (80026, 'storageList', '查询存储连接', 'fileSetting', 'storage.list', 11),
        (80027, 'storageDetail', '查看存储连接详情', 'fileSetting', 'storage.get', 12),
        (80028, 'loginLogQuery', '查询登录日志', 'loginLogSetting', 'log.login.list', 1),
        (80029, 'operLogQuery', '查询操作日志', 'operLogSetting', 'log.oper.list', 1)
)
INSERT INTO sys_menu (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
SELECT mapping.button_id, parent.id, 'button', mapping.name, mapping.title,
       NULL, NULL, NULL, mapping.sort, tool.id, '{}'::jsonb, 1
FROM mapping
JOIN sys_menu parent ON parent.name = mapping.parent_name
JOIN sys_tool tool ON tool.name = mapping.tool_name
WHERE NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = mapping.name)
  AND NOT EXISTS (SELECT 1 FROM sys_menu WHERE tool_id = tool.id)
ON CONFLICT (id) DO NOTHING;
