-- 在线用户监控菜单与授权（幂等，可重复执行）
--
-- 前置条件：
--   1. 后端已用包含 online.list / online.kick 的代码启动过至少一次，
--      sys_tool 已由 reconcile_tools 自动补登；
--   2. 菜单树中已存在「监控管理」目录（name = monitoringManagement）。
--
-- 执行效果：
--   新增「在线用户」菜单与两个按钮节点，并给内置 admin 角色补页面与工具授权；
--   super 隐式拥有全部菜单与工具，无需写入。重复执行不会插入重复行。

BEGIN;

-- 1. 页面节点：挂在「监控管理」目录下
WITH base AS (
    SELECT COALESCE(MAX(id), 0) AS value FROM sys_menu
),
page_spec(seq, name, title, path, component_path, icon, sort) AS (
    VALUES (1, 'onlineSetting', '在线用户', '/setting/online', '/setting/online/index.vue', 'icon-park-outline:people', 10)
)
INSERT INTO sys_menu
    (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status, created_at, updated_at)
SELECT
    base.value + page_spec.seq,
    parent.id,
    'menu',
    page_spec.name,
    page_spec.title,
    page_spec.path,
    page_spec.component_path,
    page_spec.icon,
    page_spec.sort,
    NULL,
    '{}'::jsonb,
    1,
    now(),
    now()
FROM page_spec
CROSS JOIN base
JOIN sys_menu parent ON parent.name = 'monitoringManagement' AND parent.type = 'dir'
WHERE NOT EXISTS (
    SELECT 1 FROM sys_menu existing WHERE existing.name = page_spec.name
)
RETURNING id, pid, name, title;

-- 2. 按钮节点：查询在线用户 / 强制下线
WITH base AS (
    SELECT COALESCE(MAX(id), 0) AS value FROM sys_menu
),
spec(seq, name, title, parent_name, tool_name, sort) AS (
    VALUES
        (1, 'onlineList', '查询在线用户', 'onlineSetting', 'online.list', 1),
        (2, 'onlineKick', '强制下线', 'onlineSetting', 'online.kick', 2)
)
INSERT INTO sys_menu
    (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status, created_at, updated_at)
SELECT
    base.value + spec.seq,
    parent.id,
    'button',
    spec.name,
    spec.title,
    NULL,
    NULL,
    NULL,
    spec.sort,
    tool.id,
    '{}'::jsonb,
    1,
    now(),
    now()
FROM spec
CROSS JOIN base
JOIN sys_menu parent ON parent.name = spec.parent_name AND parent.type = 'menu'
JOIN sys_tool tool ON tool.name = spec.tool_name AND tool.status = 'registered'
WHERE NOT EXISTS (
        SELECT 1 FROM sys_menu existing WHERE existing.name = spec.name
    )
    AND NOT EXISTS (
        SELECT 1 FROM sys_menu existing WHERE existing.tool_id = tool.id
    )
RETURNING id, pid, name, title, tool_id;

-- 3. 内置 admin 角色默认授权（可按需在角色管理中调整）
INSERT INTO sys_role_menu (role_id, menu_id)
SELECT role.id, menu.id
FROM sys_role role
JOIN sys_menu menu ON menu.name = 'onlineSetting' AND menu.type = 'menu'
WHERE role.code = 'admin'
  AND NOT EXISTS (
      SELECT 1 FROM sys_role_menu existing
      WHERE existing.role_id = role.id AND existing.menu_id = menu.id
  );

INSERT INTO sys_role_tool (role_id, tool_id)
SELECT role.id, tool.id
FROM sys_role role
JOIN sys_tool tool ON tool.name IN ('online.list', 'online.kick') AND tool.status = 'registered'
WHERE role.code = 'admin'
  AND NOT EXISTS (
      SELECT 1 FROM sys_role_tool existing
      WHERE existing.role_id = role.id AND existing.tool_id = tool.id
  );

-- 核对结果：页面挂到监控管理，两个按钮分别绑定对应工具
COMMIT;

SELECT m.id, parent.name AS parent_name, m.name, m.title, t.name AS tool_name
FROM sys_menu m
LEFT JOIN sys_menu parent ON parent.id = m.pid
LEFT JOIN sys_tool t ON t.id = m.tool_id
WHERE m.name IN ('onlineSetting', 'onlineList', 'onlineKick')
ORDER BY m.name;
