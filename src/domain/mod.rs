pub mod menu;
pub mod role;
pub mod tool;
pub mod user;

pub use menu::{Menu, MenuRepository};
pub use role::{Role, RoleRepository};
pub use tool::{Tool, ToolRepository};
pub use user::{User, UserPage, UserRepository};

/// 数据访问聚合入口：业务模块只依赖本 trait，不感知具体数据库实现（规范 01）。
/// 实现方（PostgreSQL）位于 infra 层，由装配根注入。
pub trait Store:
    UserRepository + RoleRepository + MenuRepository + ToolRepository + Send + Sync
{
}

impl<T> Store for T where
    T: UserRepository + RoleRepository + MenuRepository + ToolRepository + Send + Sync
{
}
