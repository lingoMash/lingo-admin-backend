use async_trait::async_trait;

/// 角色领域模型
// 授权配置字段随角色管理模块落地后使用
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Role {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub data_scope: String,
    pub status: i16,
}

#[async_trait]
pub trait RoleRepository: Send + Sync {
    /// 用户所属的全部角色（授权唯一来源）
    async fn roles_of_user(&self, user_id: i64) -> anyhow::Result<Vec<Role>>;
}
