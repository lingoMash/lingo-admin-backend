-- 枚举字典补齐：工具箱 / 角色 / 日志等可配置枚举统一收敛到字典管理
-- 说明：0003 已建立字典表与基础字典，本迁移仅增量补登记

INSERT INTO sys_dict_type (id, code, name, status, remark) VALUES
    (7, 'tool_status', '工具状态', 1, '工具注册与停用状态'),
    (8, 'tool_source', '工具来源', 1, '代码宏注册 / 手工接入'),
    (9, 'role_code', '内置角色', 1, '系统内置角色编码'),
    (10, 'log_status', '日志状态', 1, '登录 / 操作日志结果')
ON CONFLICT DO NOTHING;

INSERT INTO sys_dict_item (id, type_id, label, value, sort, status) VALUES
    -- 工具状态
    (18, 7, '已注册', 'registered', 1, 1),
    (19, 7, '已停用', 'disabled', 2, 1),
    -- 工具来源
    (20, 8, '代码注册', 'macro', 1, 1),
    (21, 8, '手工接入', 'manual', 2, 1),
    -- 内置角色
    (22, 9, '超级管理员', 'super', 1, 1),
    (23, 9, '管理员', 'admin', 2, 1),
    (24, 9, '普通用户', 'user', 3, 1),
    -- 日志状态
    (25, 10, '成功', 'success', 1, 1),
    (26, 10, '失败', 'fail', 2, 1)
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('sys_dict_type', 'id'), GREATEST((SELECT MAX(id) FROM sys_dict_type), 1));
SELECT setval(pg_get_serial_sequence('sys_dict_item', 'id'), GREATEST((SELECT MAX(id) FROM sys_dict_item), 1));
