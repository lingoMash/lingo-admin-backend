-- Tier 0 通用工具的按钮节点配置（幂等，可重复执行）
--
-- 前置条件：
--   1. 后端已用包含 file.read / file.text.create / util.compute 的代码启动过至少一次，
--      sys_tool 中已由 reconcile_tools 自动补登这三个工具；
--   2. 菜单树中已存在 fileSetting（文件管理）与 home（首页）两个菜单节点。
--
-- 执行效果：
--   仅新增按钮节点，不产生任何角色授权；随后在「角色管理 → 功能授权」中勾选按钮即可授权。
--   重复执行不会插入重复行（按按钮名与 tool_id 双重判重）。

WITH base AS (
    SELECT COALESCE(MAX(id), 0) AS value FROM sys_menu
),
spec(seq, name, title, parent_name, tool_name, sort) AS (
    VALUES
        (1, 'fileRead',       '读取文件内容', 'fileSetting', 'file.read',        13),
        (2, 'fileTextCreate', '保存文本文件', 'fileSetting', 'file.text.create', 14),
        (3, 'utilCompute',    '通用计算',     'home',        'util.compute',      2)
)
INSERT INTO sys_menu
    (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status)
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
    1
FROM spec
CROSS JOIN base
JOIN sys_menu parent ON parent.name = spec.parent_name AND parent.type IN ('dir', 'menu')
JOIN sys_tool tool ON tool.name = spec.tool_name AND tool.status = 'registered'
WHERE NOT EXISTS (
        SELECT 1 FROM sys_menu existing WHERE existing.name = spec.name
    )
    AND NOT EXISTS (
        SELECT 1 FROM sys_menu existing WHERE existing.tool_id = tool.id
    )
RETURNING id, pid, name, title, tool_id;

-- 核对结果：三个按钮均应挂到预期父级并绑定到对应工具
SELECT
    m.id,
    parent.name AS parent_name,
    m.name,
    m.title,
    t.name AS tool_name
FROM sys_menu m
JOIN sys_menu parent ON parent.id = m.pid
JOIN sys_tool t ON t.id = m.tool_id
WHERE m.name IN ('fileRead', 'fileTextCreate', 'utilCompute')
ORDER BY m.name;
