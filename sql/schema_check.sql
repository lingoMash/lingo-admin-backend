-- 初始化快照结构校验：schema 由 sql/lingomesh_init.sql 单一承载，不再维护版本化迁移。
-- 校验必需列是否存在、类型是否与快照一致；缺失或类型漂移直接抛错。
-- 本脚本只读，不执行任何 DDL。结构变更时须同步更新本清单、快照与 sql/upgrade/ 下的对齐脚本。

DO $$
DECLARE
    problems text;
BEGIN
    SELECT string_agg(
               format('%s.%s（期望 %s，实际 %s）', req.t, req.c, req.udt, COALESCE(col.udt_name, '缺失')),
               '；' ORDER BY req.t, req.c
           )
      INTO problems
      FROM (VALUES
            ('llm_memory', 'source_ids', '_int8'),
            ('sys_prompt', 'output_schema', 'jsonb'),
            ('sys_prompt', 'tool_mode', 'varchar'),
            ('sys_prompt', 'release_version_no', 'int4'),
            ('sys_prompt', 'release_baseline_version_no', 'int4'),
            ('sys_prompt', 'release_percent', 'int2'),
            ('sys_role', 'owner_dept_id', 'int8'),
            ('sys_role', 'visibility_scope', 'text'),
            ('sys_user', 'must_change_password', 'bool')
           ) AS req(t, c, udt)
      LEFT JOIN information_schema.columns col
             ON col.table_schema = 'public'
            AND col.table_name = req.t
            AND col.column_name = req.c
     WHERE col.column_name IS NULL
        OR col.udt_name <> req.udt;

    IF problems IS NOT NULL THEN
        RAISE EXCEPTION '数据库结构与当前快照不一致：%；请备份后按 sql/lingomesh_init.sql 人工对齐（对齐脚本留存于 sql/upgrade/）', problems;
    END IF;
END
$$;
