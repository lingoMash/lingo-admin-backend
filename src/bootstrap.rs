use crate::auth::hash_password;
use crate::domain::{DeptRepository, PostRepository, ToolSpec, UserCreateInput, UserRepository};
use crate::infra::db::SystemChannel;

/// 启动对账：代码注册表与库内工具对齐。
///
/// 只描述能力，不产生任何授权；补登工具默认 registered 且无角色可调用。
pub async fn reconcile_tools(system: &SystemChannel, code: &[ToolSpec]) -> anyhow::Result<()> {
    let report = system.reconcile_tools(code).await?;
    if !report.inserted.is_empty() {
        tracing::info!(
            count = report.inserted.len(),
            tools = ?report.inserted,
            "补登工具（无任何授权）"
        );
    }
    if !report.disabled.is_empty() {
        tracing::warn!(
            count = report.disabled.len(),
            tools = ?report.disabled,
            "停用已下线工具"
        );
    }
    tracing::info!(
        refreshed = report.refreshed.len(),
        inserted = report.inserted.len(),
        disabled = report.disabled.len(),
        "工具注册表对账完成"
    );
    Ok(())
}

/// 启动引导：首次运行时创建超级管理员，避免把密码哈希写进 SQL。
pub async fn run(
    users: &dyn UserRepository,
    depts: &dyn DeptRepository,
    posts: &dyn PostRepository,
) -> anyhow::Result<()> {
    if users.count().await? == 0 {
        let dept_id = depts
            .root_id()
            .await?
            .ok_or_else(|| anyhow::anyhow!("缺少根部门，无法创建初始管理员"))?;
        let post_id = posts
            .list_all()
            .await?
            .first()
            .map(|post| post.id)
            .ok_or_else(|| anyhow::anyhow!("缺少岗位，无法创建初始管理员"))?;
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
                post_id,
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
