use crate::auth::hash_password;
use crate::domain::{
    DeptRepository, PostRepository, StorageInput, StorageRepository, ToolSpec, UserCreateInput,
    UserRepository,
};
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

/// 启动引导：提示词管理菜单（页面 + 按钮），幂等且不产生授权。
///
/// 必须在 [`reconcile_tools`] 之后调用：按钮按工具名绑定，工具未登记时会跳过。
pub async fn ensure_prompt_menus(system: &SystemChannel) -> anyhow::Result<()> {
    let inserted = system.ensure_prompt_menus().await?;
    if inserted > 0 {
        tracing::info!(inserted, "已补充提示词管理菜单与按钮（未产生授权）");
    }
    Ok(())
}

/// 启动引导：知识库目录、管理页与按钮，幂等且不产生授权。
///
/// 必须在 [`reconcile_tools`] 之后调用：按钮按工具名绑定，工具未登记时会跳过。
pub async fn ensure_kb_menus(system: &SystemChannel) -> anyhow::Result<()> {
    let inserted = system.ensure_kb_menus().await?;
    if inserted > 0 {
        tracing::info!(inserted, "已补充知识库菜单与按钮（未产生授权）");
    }
    Ok(())
}

/// 启动引导：首次运行时创建超级管理员，避免把密码哈希写进 SQL。
pub async fn run(
    users: &dyn UserRepository,
    depts: &dyn DeptRepository,
    posts: &dyn PostRepository,
    storages: &dyn StorageRepository,
    local_root: &str,
    default_max_upload_mb: i64,
) -> anyhow::Result<()> {
    ensure_default_storage(storages, local_root).await?;
    ensure_upload_setting(storages, default_max_upload_mb).await?;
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

/// 全局上传设置首次初始化：以配置值为默认，之后由管理员在存储配置中调整。
async fn ensure_upload_setting(
    storages: &dyn StorageRepository,
    default_max_upload_mb: i64,
) -> anyhow::Result<()> {
    if storages.find_setting().await?.is_none() {
        storages.save_setting(default_max_upload_mb, None).await?;
        tracing::info!(
            max_upload_mb = default_max_upload_mb,
            "已初始化全局上传设置"
        );
    }
    Ok(())
}

/// 保证始终存在可用的默认存储连接：优先补设已有连接，否则创建本地连接。
async fn ensure_default_storage(
    storages: &dyn StorageRepository,
    local_root: &str,
) -> anyhow::Result<()> {
    if storages.find_default().await?.is_some() {
        return Ok(());
    }
    if let Some(storage) = storages
        .list_all()
        .await?
        .into_iter()
        .find(|storage| storage.status == 1)
    {
        storages.set_default(storage.id).await?;
        tracing::warn!(name = %storage.name, "已补设默认存储连接");
        return Ok(());
    }
    let storage = storages
        .create(&StorageInput {
            name: "本地存储".to_string(),
            driver: "local".to_string(),
            root_path: Some(local_root.to_string()),
            endpoint: None,
            region: None,
            bucket: None,
            access_key: None,
            secret_key: None,
            status: 1,
            remark: Some("系统初始化创建的本地存储连接".to_string()),
        })
        .await?;
    storages.set_default(storage.id).await?;
    tracing::warn!(root = %local_root, "已创建默认本地存储连接");
    Ok(())
}
