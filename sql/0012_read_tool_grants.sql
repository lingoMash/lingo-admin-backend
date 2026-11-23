-- 读工具登记（id 由迁移生成，代码注册表启动对账时会刷新描述与 schema）
WITH base AS (
    SELECT COALESCE(MAX(id), 0) AS max_id FROM sys_tool
),
specs(name, description) AS (VALUES
    ('user.list', '分页查询用户'),
    ('user.get', '按 id 查询用户详情'),
    ('role.list', '查询可见角色清单'),
    ('role.get', '按 id 查询角色详情'),
    ('dept.list', '查询可见部门树'),
    ('dept.get', '按 id 查询部门详情'),
    ('post.list', '查询岗位清单'),
    ('post.get', '按 id 查询岗位详情'),
    ('menu.list', '查询菜单节点清单'),
    ('menu.get', '按 id 查询菜单节点'),
    ('dict.type.list', '查询字典类型清单'),
    ('dict.type.get', '按 id 查询字典类型'),
    ('dict.item.list', '查询字典项'),
    ('tool.get', '按 id 查询工具详情'),
    ('log.login.list', '分页查询登录日志'),
    ('log.oper.list', '分页查询操作日志')
),
numbered AS (
    SELECT name, description, row_number() OVER (ORDER BY name) AS rn
    FROM specs
)
INSERT INTO sys_tool
    (id, name, description, input_schema, exposure, source, version, status, super_only)
SELECT base.max_id + numbered.rn, numbered.name, numbered.description,
       '{"type":"object"}'::jsonb, 'both', 'macro', '0.1.0', 'registered', FALSE
FROM numbered CROSS JOIN base
ON CONFLICT (name) DO NOTHING;

-- 1. 内置管理员角色补齐全部管理面读取工具
INSERT INTO sys_role_tool (role_id, tool_id)
SELECT r.id, t.id
FROM sys_role r
CROSS JOIN sys_tool t
WHERE r.code = 'admin'
  AND t.name IN (
      'user.list', 'user.get', 'role.list', 'role.get', 'dept.list', 'dept.get',
      'post.list', 'post.get', 'menu.list', 'menu.get',
      'dict.type.list', 'dict.type.get', 'dict.item.list', 'tool.get',
      'log.login.list', 'log.oper.list'
  )
ON CONFLICT DO NOTHING;

-- 2. 其它角色按已有写工具映射补齐对应读取工具
WITH mapping(write_name, read_name) AS (VALUES
    ('user.create', 'user.list'), ('user.create', 'user.get'),
    ('user.create', 'dept.list'), ('user.create', 'post.list'), ('user.create', 'role.list'),
    ('user.update', 'user.list'), ('user.update', 'user.get'),
    ('user.update', 'dept.list'), ('user.update', 'post.list'), ('user.update', 'role.list'),
    ('user.delete', 'user.list'), ('user.reset_password', 'user.list'),
    ('dept.create', 'dept.list'), ('dept.create', 'dept.get'),
    ('dept.update', 'dept.list'), ('dept.update', 'dept.get'),
    ('dept.delete', 'dept.list'),
    ('post.create', 'post.list'), ('post.create', 'post.get'),
    ('post.update', 'post.list'), ('post.update', 'post.get'),
    ('post.delete', 'post.list'),
    ('menu.create', 'menu.list'), ('menu.create', 'menu.get'),
    ('menu.update', 'menu.list'), ('menu.update', 'menu.get'),
    ('menu.delete', 'menu.list'),
    ('dict.type.create', 'dict.type.list'), ('dict.type.create', 'dict.type.get'),
    ('dict.type.update', 'dict.type.list'), ('dict.type.update', 'dict.type.get'),
    ('dict.type.delete', 'dict.type.list'),
    ('dict.item.create', 'dict.item.list'), ('dict.item.update', 'dict.item.list'),
    ('dict.item.delete', 'dict.item.list'),
    ('role.create', 'role.list'), ('role.create', 'role.get'),
    ('role.update', 'role.list'), ('role.update', 'role.get'),
    ('role.delete', 'role.list'),
    ('role.grant', 'role.list'), ('role.grant', 'role.get'),
    ('role.data_scope', 'role.list'), ('role.data_scope', 'role.get')
)
INSERT INTO sys_role_tool (role_id, tool_id)
SELECT DISTINCT rt.role_id, read_tool.id
FROM sys_role_tool rt
JOIN sys_tool write_tool ON write_tool.id = rt.tool_id
JOIN mapping m ON m.write_name = write_tool.name
JOIN sys_tool read_tool ON read_tool.name = m.read_name
ON CONFLICT DO NOTHING;
