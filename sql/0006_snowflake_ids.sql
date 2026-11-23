-- 全部主键改为雪花 id：存量数据重编号 + 移除自增默认值
-- 重编号使用固定迁移时间戳与表序号生成合法的雪花格式 id，
-- 保证同一表内唯一、跨表不冲突，并保留全部主外键关系。

-- 1. 先解除外键，允许重写主键与外键
ALTER TABLE sys_dept DROP CONSTRAINT IF EXISTS sys_dept_pid_fkey;
ALTER TABLE sys_user DROP CONSTRAINT IF EXISTS sys_user_dept_id_fkey;
ALTER TABLE sys_menu DROP CONSTRAINT IF EXISTS sys_menu_pid_fkey;
ALTER TABLE sys_menu DROP CONSTRAINT IF EXISTS sys_menu_tool_id_fkey;
ALTER TABLE sys_user_role DROP CONSTRAINT IF EXISTS sys_user_role_user_id_fkey;
ALTER TABLE sys_user_role DROP CONSTRAINT IF EXISTS sys_user_role_role_id_fkey;
ALTER TABLE sys_role_menu DROP CONSTRAINT IF EXISTS sys_role_menu_role_id_fkey;
ALTER TABLE sys_role_menu DROP CONSTRAINT IF EXISTS sys_role_menu_menu_id_fkey;
ALTER TABLE sys_role_tool DROP CONSTRAINT IF EXISTS sys_role_tool_role_id_fkey;
ALTER TABLE sys_role_tool DROP CONSTRAINT IF EXISTS sys_role_tool_tool_id_fkey;
ALTER TABLE sys_role_dept DROP CONSTRAINT IF EXISTS sys_role_dept_role_id_fkey;
ALTER TABLE sys_role_dept DROP CONSTRAINT IF EXISTS sys_role_dept_dept_id_fkey;
ALTER TABLE sys_dict_item DROP CONSTRAINT IF EXISTS sys_dict_item_type_id_fkey;

-- 2. 建立旧 id 到新雪花 id 的映射
CREATE TEMP TABLE _map_dept ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (1::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_dept;

CREATE TEMP TABLE _map_user ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (2::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_user;

CREATE TEMP TABLE _map_role ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (3::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_role;

CREATE TEMP TABLE _map_tool ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (4::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_tool;

CREATE TEMP TABLE _map_menu ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (5::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_menu;

CREATE TEMP TABLE _map_dict_type ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (6::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_dict_type;

CREATE TEMP TABLE _map_dict_item ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (7::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_dict_item;

CREATE TEMP TABLE _map_login_log ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (8::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_login_log;

CREATE TEMP TABLE _map_oper_log ON COMMIT DROP AS
SELECT id AS old_id,
       (((1760000000000::bigint - 1704067200000::bigint) << 22)
        | (9::bigint << 17)
        | ((ROW_NUMBER() OVER (ORDER BY id)) & 131071)) AS new_id
FROM sys_oper_log;

-- 3. 先改引用列，再改主键列
UPDATE sys_dept d SET pid = m.new_id FROM _map_dept m WHERE d.pid = m.old_id;
UPDATE sys_dept d SET id = m.new_id FROM _map_dept m WHERE d.id = m.old_id;

UPDATE sys_user u SET dept_id = m.new_id FROM _map_dept m WHERE u.dept_id = m.old_id;
UPDATE sys_user u SET create_by = m.new_id FROM _map_user m WHERE u.create_by = m.old_id;
UPDATE sys_user u SET update_by = m.new_id FROM _map_user m WHERE u.update_by = m.old_id;
UPDATE sys_user u SET id = m.new_id FROM _map_user m WHERE u.id = m.old_id;

UPDATE sys_role r SET id = m.new_id FROM _map_role m WHERE r.id = m.old_id;
UPDATE sys_tool t SET id = m.new_id FROM _map_tool m WHERE t.id = m.old_id;

UPDATE sys_menu x SET pid = m.new_id FROM _map_menu m WHERE x.pid = m.old_id;
UPDATE sys_menu x SET tool_id = m.new_id FROM _map_tool m WHERE x.tool_id = m.old_id;
UPDATE sys_menu x SET id = m.new_id FROM _map_menu m WHERE x.id = m.old_id;

UPDATE sys_user_role x SET user_id = m.new_id FROM _map_user m WHERE x.user_id = m.old_id;
UPDATE sys_user_role x SET role_id = m.new_id FROM _map_role m WHERE x.role_id = m.old_id;

UPDATE sys_role_menu x SET role_id = m.new_id FROM _map_role m WHERE x.role_id = m.old_id;
UPDATE sys_role_menu x SET menu_id = m.new_id FROM _map_menu m WHERE x.menu_id = m.old_id;

UPDATE sys_role_tool x SET role_id = m.new_id FROM _map_role m WHERE x.role_id = m.old_id;
UPDATE sys_role_tool x SET tool_id = m.new_id FROM _map_tool m WHERE x.tool_id = m.old_id;

UPDATE sys_role_dept x SET role_id = m.new_id FROM _map_role m WHERE x.role_id = m.old_id;
UPDATE sys_role_dept x SET dept_id = m.new_id FROM _map_dept m WHERE x.dept_id = m.old_id;

UPDATE sys_dict_type t SET id = m.new_id FROM _map_dict_type m WHERE t.id = m.old_id;
UPDATE sys_dict_item i SET type_id = m.new_id FROM _map_dict_type m WHERE i.type_id = m.old_id;
UPDATE sys_dict_item i SET id = m.new_id FROM _map_dict_item m WHERE i.id = m.old_id;

UPDATE sys_login_log l SET user_id = m.new_id FROM _map_user m WHERE l.user_id = m.old_id;
UPDATE sys_login_log l SET create_by = m.new_id FROM _map_user m WHERE l.create_by = m.old_id;
UPDATE sys_login_log l SET dept_id = m.new_id FROM _map_dept m WHERE l.dept_id = m.old_id;
UPDATE sys_login_log l SET id = m.new_id FROM _map_login_log m WHERE l.id = m.old_id;

UPDATE sys_oper_log l SET user_id = m.new_id FROM _map_user m WHERE l.user_id = m.old_id;
UPDATE sys_oper_log l SET create_by = m.new_id FROM _map_user m WHERE l.create_by = m.old_id;
UPDATE sys_oper_log l SET dept_id = m.new_id FROM _map_dept m WHERE l.dept_id = m.old_id;
UPDATE sys_oper_log l SET id = m.new_id FROM _map_oper_log m WHERE l.id = m.old_id;

-- 4. 部门祖先路径按新 id 重建
WITH RECURSIVE tree AS (
    SELECT id, pid, '0'::text AS path
    FROM sys_dept
    WHERE pid IS NULL
    UNION ALL
    SELECT d.id, d.pid, t.path || ',' || d.pid::text
    FROM sys_dept d
    JOIN tree t ON d.pid = t.id
)
UPDATE sys_dept d
SET ancestors = t.path
FROM tree t
WHERE d.id = t.id
  AND d.ancestors IS DISTINCT FROM t.path;

-- 5. 移除自增默认值与序列
ALTER TABLE sys_dept ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_user ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_role ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_tool ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_menu ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_dict_type ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_dict_item ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_login_log ALTER COLUMN id DROP DEFAULT;
ALTER TABLE sys_oper_log ALTER COLUMN id DROP DEFAULT;

DROP SEQUENCE IF EXISTS sys_dept_id_seq;
DROP SEQUENCE IF EXISTS sys_user_id_seq;
DROP SEQUENCE IF EXISTS sys_role_id_seq;
DROP SEQUENCE IF EXISTS sys_tool_id_seq;
DROP SEQUENCE IF EXISTS sys_menu_id_seq;
DROP SEQUENCE IF EXISTS sys_dict_type_id_seq;
DROP SEQUENCE IF EXISTS sys_dict_item_id_seq;
DROP SEQUENCE IF EXISTS sys_login_log_id_seq;
DROP SEQUENCE IF EXISTS sys_oper_log_id_seq;

-- 6. 恢复外键
ALTER TABLE sys_dept ADD CONSTRAINT sys_dept_pid_fkey
    FOREIGN KEY (pid) REFERENCES sys_dept (id);
ALTER TABLE sys_user ADD CONSTRAINT sys_user_dept_id_fkey
    FOREIGN KEY (dept_id) REFERENCES sys_dept (id);
ALTER TABLE sys_menu ADD CONSTRAINT sys_menu_pid_fkey
    FOREIGN KEY (pid) REFERENCES sys_menu (id);
ALTER TABLE sys_menu ADD CONSTRAINT sys_menu_tool_id_fkey
    FOREIGN KEY (tool_id) REFERENCES sys_tool (id) ON DELETE RESTRICT;
ALTER TABLE sys_user_role ADD CONSTRAINT sys_user_role_user_id_fkey
    FOREIGN KEY (user_id) REFERENCES sys_user (id) ON DELETE CASCADE;
ALTER TABLE sys_user_role ADD CONSTRAINT sys_user_role_role_id_fkey
    FOREIGN KEY (role_id) REFERENCES sys_role (id) ON DELETE CASCADE;
ALTER TABLE sys_role_menu ADD CONSTRAINT sys_role_menu_role_id_fkey
    FOREIGN KEY (role_id) REFERENCES sys_role (id) ON DELETE CASCADE;
ALTER TABLE sys_role_menu ADD CONSTRAINT sys_role_menu_menu_id_fkey
    FOREIGN KEY (menu_id) REFERENCES sys_menu (id) ON DELETE CASCADE;
ALTER TABLE sys_role_tool ADD CONSTRAINT sys_role_tool_role_id_fkey
    FOREIGN KEY (role_id) REFERENCES sys_role (id) ON DELETE CASCADE;
ALTER TABLE sys_role_tool ADD CONSTRAINT sys_role_tool_tool_id_fkey
    FOREIGN KEY (tool_id) REFERENCES sys_tool (id) ON DELETE CASCADE;
ALTER TABLE sys_role_dept ADD CONSTRAINT sys_role_dept_role_id_fkey
    FOREIGN KEY (role_id) REFERENCES sys_role (id) ON DELETE CASCADE;
ALTER TABLE sys_role_dept ADD CONSTRAINT sys_role_dept_dept_id_fkey
    FOREIGN KEY (dept_id) REFERENCES sys_dept (id) ON DELETE CASCADE;
ALTER TABLE sys_dict_item ADD CONSTRAINT sys_dict_item_type_id_fkey
    FOREIGN KEY (type_id) REFERENCES sys_dict_type (id) ON DELETE CASCADE;
