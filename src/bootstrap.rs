use crate::auth::hash_password;
use crate::domain::{DeptRepository, UserCreateInput, UserRepository};

/// 启动引导：首次运行时创建超级管理员，避免把密码哈希写进 SQL。
pub async fn run(users: &dyn UserRepository, depts: &dyn DeptRepository) -> anyhow::Result<()> {
    if users.count().await? == 0 {
        let dept_id = depts
            .root_id()
            .await?
            .ok_or_else(|| anyhow::anyhow!("缺少根部门，无法创建初始管理员"))?;
        let password_hash = hash_password("admin123")?;
        let user = users
            .create(&UserCreateInput {
                user_name: "admin".to_string(),
                password_hash,
                nickname: Some("超级管理员".to_string()),
                gender: None,
                email: None,
                tel: None,
                remark: None,
                dept_id,
                role_ids: Vec::new(),
                status: 1,
                create_by: None,
            })
            .await?;
        users.assign_role_by_code(user.id, "super").await?;
        tracing::warn!("已创建初始管理员 admin / admin123，请登录后立即修改密码");
    }
    Ok(())
}
