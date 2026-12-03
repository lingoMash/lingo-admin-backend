-- 首次登录强制改密：新用户、管理员重置密码后必须先修改初始密码。
-- 本人改密成功后由 update_password 清除该标记。

ALTER TABLE public.sys_user
    ADD COLUMN IF NOT EXISTS must_change_password boolean DEFAULT false NOT NULL;

COMMENT ON COLUMN public.sys_user.must_change_password IS '是否必须先修改初始密码：首次登录、管理员重置后为 true，本人改密后清除';

-- 内置 admin 仍使用默认口令，升级后强制改密。
UPDATE public.sys_user SET must_change_password = true WHERE user_name = 'admin';
