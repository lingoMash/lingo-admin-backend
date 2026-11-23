use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 用户领域模型（不含任何数据库驱动类型）
// 部分字段随用户管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct User {
    pub id: i64,
    pub dept_id: Option<i64>,
    pub user_name: String,
    pub password_hash: String,
    pub nickname: Option<String>,
    pub avatar: Option<String>,
    pub gender: Option<i16>,
    pub email: Option<String>,
    pub tel: Option<String>,
    pub status: i16,
    pub remark: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn find_by_username(&self, user_name: &str) -> anyhow::Result<Option<User>>;

    async fn find_by_id(&self, id: i64) -> anyhow::Result<Option<User>>;

    async fn count(&self) -> anyhow::Result<i64>;

    async fn create(
        &self,
        user_name: &str,
        password_hash: &str,
        nickname: Option<&str>,
    ) -> anyhow::Result<User>;

    async fn assign_role_by_code(&self, user_id: i64, role_code: &str) -> anyhow::Result<()>;
}
