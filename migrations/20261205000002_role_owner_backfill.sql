-- 角色归属部门回填：owner_dept_id 取创建者部门，快照内置角色由系统创建，归属根部门。
-- 若归属为空而可见范围为 dept / dept_and_children，将缺少判定锚点，导致对非超管一律不可见。

UPDATE public.sys_role r
SET owner_dept_id = (
        SELECT d.id
        FROM public.sys_dept d
        WHERE d.pid IS NULL
        ORDER BY d.id
        LIMIT 1
    ),
    updated_at = now()
WHERE r.owner_dept_id IS NULL
  AND EXISTS (SELECT 1 FROM public.sys_dept d WHERE d.pid IS NULL);

COMMENT ON COLUMN public.sys_role.owner_dept_id IS '角色归属部门 id（创建者部门），可见范围判定锚点；存量全局角色回填为根部门';
