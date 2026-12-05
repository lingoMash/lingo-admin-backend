-- 初始化快照结构校验：schema 由 sql/lingomesh_init.sql 单一承载，不再维护版本化迁移。
-- 缺失关键列时直接抛错，提示人工对齐快照；本脚本只读，不执行任何 DDL。
-- 结构变更时须同步更新本清单与 sql/lingomesh_init.sql。

DO $$
DECLARE
    missing text;
BEGIN
    SELECT string_agg(format('%s.%s', required.t, required.c), ', ' ORDER BY required.t, required.c)
      INTO missing
      FROM (VALUES
            ('llm_memory', 'source_ids'),
            ('sys_prompt', 'output_schema'),
            ('sys_prompt', 'tool_mode'),
            ('sys_prompt', 'release_version_no'),
            ('sys_prompt', 'release_baseline_version_no'),
            ('sys_prompt', 'release_percent'),
            ('sys_role', 'owner_dept_id'),
            ('sys_role', 'visibility_scope'),
            ('sys_user', 'must_change_password')
           ) AS required(t, c)
     WHERE NOT EXISTS (
           SELECT 1
             FROM information_schema.columns existing
            WHERE existing.table_schema = 'public'
              AND existing.table_name = required.t
              AND existing.column_name = required.c
     );

    IF missing IS NOT NULL THEN
        RAISE EXCEPTION '数据库结构落后于当前快照，缺少列：%；请备份后人工对齐 sql/lingomesh_init.sql', missing;
    END IF;
END
$$;
