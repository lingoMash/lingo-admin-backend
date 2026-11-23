-- 数据权限基础：公共字段 / 部门祖先 / 日志快照 / 工具 super_only

-- 1. 部门祖先路径
ALTER TABLE sys_dept ADD COLUMN IF NOT EXISTS ancestors TEXT NOT NULL DEFAULT '';

-- 没有根部门时补一个，保证系统创建的账号有默认归属
INSERT INTO sys_dept (pid, name, sort, status, ancestors)
SELECT NULL, '总部', 0, 1, '0'
WHERE NOT EXISTS (SELECT 1 FROM sys_dept WHERE pid IS NULL);

-- 回填祖先路径：根为 '0'，子部门为 '0,<父 id>,...'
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

-- 2. 用户表公共字段
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'sys_user'
          AND column_name = 'created_at'
    ) THEN
        ALTER TABLE sys_user RENAME COLUMN created_at TO create_time;
    END IF;

    IF EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'sys_user'
          AND column_name = 'updated_at'
    ) THEN
        ALTER TABLE sys_user RENAME COLUMN updated_at TO update_time;
    END IF;
END $$;

ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS create_by BIGINT NULL;
ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS update_by BIGINT NULL;

-- 历史数据回填：归属根部门，创建人与修改人先记为自身
UPDATE sys_user
SET dept_id = (SELECT id FROM sys_dept WHERE pid IS NULL ORDER BY id LIMIT 1)
WHERE dept_id IS NULL;

UPDATE sys_user SET create_by = id WHERE create_by IS NULL;
UPDATE sys_user SET update_by = id WHERE update_by IS NULL;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'sys_user'
          AND column_name = 'dept_id'
          AND is_nullable = 'YES'
    ) THEN
        ALTER TABLE sys_user ALTER COLUMN dept_id SET NOT NULL;
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS idx_user_dept ON sys_user (dept_id);
CREATE INDEX IF NOT EXISTS idx_user_create_by ON sys_user (create_by);

-- 3. 日志快照：部门与操作人在写入时固定
ALTER TABLE sys_login_log ADD COLUMN IF NOT EXISTS dept_id BIGINT NULL;
ALTER TABLE sys_login_log ADD COLUMN IF NOT EXISTS create_by BIGINT NULL;
ALTER TABLE sys_oper_log ADD COLUMN IF NOT EXISTS dept_id BIGINT NULL;
ALTER TABLE sys_oper_log ADD COLUMN IF NOT EXISTS create_by BIGINT NULL;

UPDATE sys_login_log l
SET create_by = l.user_id
WHERE l.create_by IS NULL AND l.user_id IS NOT NULL;

UPDATE sys_login_log l
SET dept_id = u.dept_id
FROM sys_user u
WHERE l.dept_id IS NULL AND l.user_id = u.id;

UPDATE sys_oper_log l
SET create_by = l.user_id
WHERE l.create_by IS NULL AND l.user_id IS NOT NULL;

UPDATE sys_oper_log l
SET dept_id = u.dept_id
FROM sys_user u
WHERE l.dept_id IS NULL AND l.user_id = u.id;

CREATE INDEX IF NOT EXISTS idx_login_log_dept ON sys_login_log (dept_id, create_by);
CREATE INDEX IF NOT EXISTS idx_oper_log_dept ON sys_oper_log (dept_id, create_by);

-- 4. 工具标记：super_only 不进入角色授权池
ALTER TABLE sys_tool ADD COLUMN IF NOT EXISTS super_only BOOLEAN NOT NULL DEFAULT FALSE;

-- 5. 根部门使用序列后同步
SELECT setval(pg_get_serial_sequence('sys_dept', 'id'), GREATEST((SELECT MAX(id) FROM sys_dept), 1));
