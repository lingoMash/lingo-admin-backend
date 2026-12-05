-- 角色可见范围：控制谁能看到并选用该角色本身，解决大规模组织中下级部门重复建角。
-- owner_dept_id 为角色归属部门（创建者部门），是 visibility_scope 的判定锚点。
-- 存量角色默认全部可见（visibility_scope=all、owner_dept_id=NULL），保持迁移后可见行为不变。

ALTER TABLE public.sys_role
    ADD COLUMN IF NOT EXISTS owner_dept_id bigint NULL;

ALTER TABLE public.sys_role
    ADD COLUMN IF NOT EXISTS visibility_scope text NOT NULL DEFAULT 'all';

ALTER TABLE public.sys_role
    DROP CONSTRAINT IF EXISTS sys_role_visibility_scope_check;
ALTER TABLE public.sys_role
    ADD CONSTRAINT sys_role_visibility_scope_check
    CHECK (visibility_scope = ANY (ARRAY['all'::text, 'dept'::text, 'dept_and_children'::text]));

COMMENT ON COLUMN public.sys_role.owner_dept_id IS '角色归属部门 id（创建者部门），可见范围判定锚点；NULL 表示全局角色';
COMMENT ON COLUMN public.sys_role.visibility_scope IS '角色可见范围：all 全部部门 / dept 本部门 / dept_and_children 本部门及以下';
