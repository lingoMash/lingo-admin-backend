//! 模型元数据读取端口：启动期加载模型清单，不涉及运行期写入。

use async_trait::async_trait;

use super::ModelSpec;

/// 模型清单仓储。
#[async_trait]
pub trait ModelRepository: Send + Sync {
    /// 读取全部模型元数据；排序由 [`ModelCatalog`](super::ModelCatalog) 负责。
    async fn list_models(&self) -> anyhow::Result<Vec<ModelSpec>>;
}
