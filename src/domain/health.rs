use async_trait::async_trait;

/// 依赖健康探针：供 `/api/health` 探测数据库等基础设施。
///
/// 与业务仓库分离，避免健康检查入口取得任意业务读写能力。
#[async_trait]
pub trait HealthRepository: Send + Sync {
    /// 轻量探活；返回错误表示依赖不可用。
    async fn ping(&self) -> anyhow::Result<()>;
}
