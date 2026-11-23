use crate::auth::hash_password;
use crate::domain::Store;

/// 启动引导：首次运行时创建超级管理员，避免把密码哈希写进 SQL。
pub async fn run(store: &dyn Store) -> anyhow::Result<()> {
    if store.count().await? == 0 {
        let password_hash = hash_password("admin123")?;
        let user = store
            .create("admin", &password_hash, Some("超级管理员"))
            .await?;
        store.assign_role_by_code(user.id, "super").await?;
        tracing::warn!("已创建初始管理员 admin / admin123，请登录后立即修改密码");
    }
    Ok(())
}
