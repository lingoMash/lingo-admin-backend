use sqlx::PgPool;

/// 0006「雪花 id 重编号」的迁移版本号。
const DESTRUCTIVE_MIGRATION_VERSION: i64 = 6;

/// 0006 会重写的表与对应的备份语句；语句全部为编译期常量，运行期不做字符串拼接。
const BACKUP_STATEMENTS: [(&str, &str); 13] = [
    (
        "sys_dept",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_dept AS TABLE sys_dept",
    ),
    (
        "sys_user",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_user AS TABLE sys_user",
    ),
    (
        "sys_role",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_role AS TABLE sys_role",
    ),
    (
        "sys_tool",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_tool AS TABLE sys_tool",
    ),
    (
        "sys_menu",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_menu AS TABLE sys_menu",
    ),
    (
        "sys_user_role",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_user_role AS TABLE sys_user_role",
    ),
    (
        "sys_role_menu",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_role_menu AS TABLE sys_role_menu",
    ),
    (
        "sys_role_tool",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_role_tool AS TABLE sys_role_tool",
    ),
    (
        "sys_role_dept",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_role_dept AS TABLE sys_role_dept",
    ),
    (
        "sys_dict_type",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_dict_type AS TABLE sys_dict_type",
    ),
    (
        "sys_dict_item",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_dict_item AS TABLE sys_dict_item",
    ),
    (
        "sys_login_log",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_login_log AS TABLE sys_login_log",
    ),
    (
        "sys_oper_log",
        "CREATE TABLE IF NOT EXISTS _bak_0006_sys_oper_log AS TABLE sys_oper_log",
    ),
];

/// 在破坏性迁移执行前自动备份相关表。
///
/// 规范 04 §13：迁移前必须自动备份，备份失败则中止迁移。
/// 仅在迁移记录表已存在且 0006 尚未应用时执行；空库没有存量数据，不需要备份。
pub async fn before_migrations(pool: &PgPool) -> anyhow::Result<()> {
    let has_migrations_table: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM information_schema.tables
             WHERE table_schema = current_schema()
               AND table_name::text = '_sqlx_migrations'
         )",
    )
    .fetch_one(pool)
    .await?;

    let version_applied: bool = if has_migrations_table {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = $1)")
            .bind(DESTRUCTIVE_MIGRATION_VERSION)
            .fetch_one(pool)
            .await?
    } else {
        false
    };

    if !should_backup(has_migrations_table, version_applied) {
        return Ok(());
    }

    for (table, sql) in BACKUP_STATEMENTS {
        sqlx::query(sql)
            .execute(pool)
            .await
            .map_err(|e| anyhow::anyhow!("迁移前备份失败（{table}）: {e}"))?;
    }

    tracing::info!(
        "已在迁移 {} 前完成 {} 张表的自动备份",
        DESTRUCTIVE_MIGRATION_VERSION,
        BACKUP_STATEMENTS.len()
    );
    Ok(())
}

fn should_backup(has_migrations_table: bool, version_applied: bool) -> bool {
    has_migrations_table && !version_applied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_only_runs_for_existing_database_with_pending_version() {
        assert!(should_backup(true, false));
        assert!(!should_backup(true, true));
        assert!(!should_backup(false, false));
    }

    #[test]
    fn backup_table_list_has_no_duplicates() {
        let mut tables: Vec<&str> = BACKUP_STATEMENTS.iter().map(|(table, _)| *table).collect();
        tables.sort_unstable();
        tables.dedup();
        assert_eq!(tables.len(), BACKUP_STATEMENTS.len());
    }

    #[test]
    fn backup_statements_match_their_tables() {
        for (table, sql) in BACKUP_STATEMENTS {
            assert!(sql.contains(table), "备份语句与表名不匹配: {table}");
            assert!(
                sql.contains("_bak_0006_"),
                "备份语句缺少固定备份前缀: {table}"
            );
        }
    }
}
