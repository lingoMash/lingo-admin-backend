use std::sync::Arc;

use crate::cache::Cache;
use crate::config::AppConfig;
use crate::domain::{
    DeptRepository, DictRepository, LogRepository, MenuRepository, PostRepository, RoleRepository,
    ToolRepository, UserRepository,
};
use crate::service::audit::AuditService;

/// 各模块按需取用的仓库集合。
///
/// 装配根为每个接口注入同一 PgStore 的引用；业务模块只依赖自己需要的接口，
/// 不再持有聚合所有仓库的 Store（规范 01 / 02）。
pub struct Repositories {
    /// 用户仓储
    pub users: Arc<dyn UserRepository>,
    /// 角色仓储
    pub roles: Arc<dyn RoleRepository>,
    /// 菜单仓储
    pub menus: Arc<dyn MenuRepository>,
    /// 工具仓储
    pub tools: Arc<dyn ToolRepository>,
    /// 字典仓储
    pub dicts: Arc<dyn DictRepository>,
    /// 部门仓储
    pub depts: Arc<dyn DeptRepository>,
    /// 岗位仓储（公共配置，不参与数据范围）
    pub posts: Arc<dyn PostRepository>,
    /// 日志仓储（读取限定在范围条件内）
    pub logs: Arc<dyn LogRepository>,
}

/// 全局共享状态：配置、缓存、审计写入与按模块拆分的仓库。
#[derive(Clone)]
pub struct AppState {
    /// 应用配置
    pub config: Arc<AppConfig>,
    /// 缓存入口
    pub cache: Arc<Cache>,
    /// 仓库集合
    pub repos: Arc<Repositories>,
    /// 审计写入：只写不读，不暴露系统通道
    pub audit: Arc<AuditService>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        cache: Arc<Cache>,
        repos: Arc<Repositories>,
        audit: Arc<AuditService>,
    ) -> Self {
        Self {
            config: Arc::new(config),
            cache,
            repos,
            audit,
        }
    }
}
