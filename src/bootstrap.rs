use rand::Rng;

use crate::auth::hash_password;
use crate::domain::{
    DeptRepository, PostRepository, ScopeCondition, UserCreateInput, UserRepository,
};

/// 初始管理员用户名。
const INITIAL_ADMIN_USER_NAME: &str = "admin";

/// 初始管理员口令来源：环境变量优先；未设置时随机生成并打印一次。
const INITIAL_ADMIN_PASSWORD_ENV: &str = "INITIAL_ADMIN_PASSWORD";

/// 初始管理员口令最小长度（对齐 ASVS 5.0 L1 的 8 位下限）。
const INITIAL_ADMIN_PASSWORD_MIN: usize = 8;

/// 随机生成口令的长度。
const GENERATED_PASSWORD_LEN: usize = 20;

/// 初始化快照中的占位哈希：不可用于登录，由启动引导替换为真实口令。
///
/// 快照不再内置任何固定口令哈希，避免 `admin/admin123` 之类的默认凭据。
pub const SEED_PASSWORD_PLACEHOLDER: &str = "!initial-password";

/// 启动引导：首次运行时创建超级管理员，存量库则替换占位口令。
///
/// 工具、菜单、提示词、Agent、存储与上传设置等可配置项统一由
/// `sql/lingomesh_init.sql` 后段人工导入；这里只保留必须计算密码哈希的初始管理员，
/// 避免把密码哈希写进 SQL 脚本。
pub async fn run(
    users: &dyn UserRepository,
    depts: &dyn DeptRepository,
    posts: &dyn PostRepository,
) -> anyhow::Result<()> {
    let (password, generated) = resolve_initial_password()?;

    if users.count().await? == 0 {
        create_initial_admin(users, depts, posts, &password).await?;
        warn_credentials(
            "已创建初始管理员，请登录后立即修改密码",
            generated,
            &password,
        );
        return Ok(());
    }

    // 存量库：快照占位哈希无法登录，启动时按环境变量或随机口令重置一次
    let Some(user) = users.find_by_username(INITIAL_ADMIN_USER_NAME).await? else {
        return Ok(());
    };
    if user.password_hash != SEED_PASSWORD_PLACEHOLDER {
        return Ok(());
    }
    let password_hash = hash_password(&password)?;
    users
        .update_password(user.id, &password_hash, true, user.id, &ScopeCondition::All)
        .await?;
    warn_credentials(
        "初始管理员仍为占位口令，已重置，请登录后立即修改密码",
        generated,
        &password,
    );
    Ok(())
}

/// 创建初始超级管理员。
async fn create_initial_admin(
    users: &dyn UserRepository,
    depts: &dyn DeptRepository,
    posts: &dyn PostRepository,
    password: &str,
) -> anyhow::Result<()> {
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
    let password_hash = hash_password(password)?;
    let user = users
        .create(&UserCreateInput {
            user_name: INITIAL_ADMIN_USER_NAME.to_string(),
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
            must_change_password: true,
            create_by: None,
        })
        .await?;
    users.assign_role_by_code(user.id, "super").await?;
    Ok(())
}

/// 读取初始口令：环境变量优先，长度不足直接拒绝启动；缺省时随机生成。
fn resolve_initial_password() -> anyhow::Result<(String, bool)> {
    if let Ok(value) = std::env::var(INITIAL_ADMIN_PASSWORD_ENV) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            if value.chars().count() < INITIAL_ADMIN_PASSWORD_MIN {
                anyhow::bail!(
                    "环境变量 {INITIAL_ADMIN_PASSWORD_ENV} 长度不得少于 {INITIAL_ADMIN_PASSWORD_MIN} 位"
                );
            }
            return Ok((value, false));
        }
    }
    Ok((generate_password(), true))
}

/// 生成随机初始口令：去除易混淆字符，20 位长度熵约 119 bit。
fn generate_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::rng();
    (0..GENERATED_PASSWORD_LEN)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}

/// 仅在口令为随机生成时打印一次；环境变量方式不回显密钥。
fn warn_credentials(message: &str, generated: bool, password: &str) {
    if generated {
        tracing::warn!(user = INITIAL_ADMIN_USER_NAME, password, "{message}");
    } else {
        tracing::warn!(
            user = INITIAL_ADMIN_USER_NAME,
            source = INITIAL_ADMIN_PASSWORD_ENV,
            "{message}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_password_meets_policy() {
        let password = generate_password();
        assert_eq!(password.chars().count(), GENERATED_PASSWORD_LEN);
        assert!(
            password.chars().all(|value| value.is_ascii_alphanumeric()),
            "随机口令只能是字母与数字"
        );
    }

    #[test]
    fn seed_placeholder_never_authenticates() {
        assert!(!crate::auth::verify_password(
            SEED_PASSWORD_PLACEHOLDER,
            "admin123"
        ));
        assert!(!crate::auth::verify_password(
            SEED_PASSWORD_PLACEHOLDER,
            SEED_PASSWORD_PLACEHOLDER
        ));
    }
}
