-- 基线迁移：完整 schema 由 sql/lingomesh_init.sql 快照承载。
--
-- 全新安装：先导入 sql/lingomesh_init.sql，再执行 lingo-admin-migrate。
-- 存量升级：直接执行 lingo-admin-migrate；本迁移只校验基线表存在，不修改 schema。
--
-- 约定：迁移文件一旦发布不得修改（sqlx 会校验 checksum）；
-- 新的模块增量必须新增迁移文件，并同步更新初始化快照供全新安装使用。

DO $$
BEGIN
    IF to_regclass('public.sys_user') IS NULL
       OR to_regclass('public.sys_tool') IS NULL
       OR to_regclass('public.kb_space') IS NULL
       OR to_regclass('public.llm_agent') IS NULL
       OR to_regclass('public.llm_model') IS NULL
       OR to_regclass('public.fin_account') IS NULL
       OR to_regclass('public.sys_message') IS NULL THEN
        RAISE EXCEPTION '基线 schema 缺失：请先导入 sql/lingomesh_init.sql，再执行迁移';
    END IF;
END
$$;
