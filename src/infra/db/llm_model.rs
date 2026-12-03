//! 模型元数据仓储：启动期一次性读取，运行期不写库。

use async_trait::async_trait;
use sqlx::FromRow;

use crate::domain::llm::{ModelRepository, ModelSpec};

use super::PgStore;

#[derive(Debug, FromRow)]
struct ModelRow {
    name: String,
    provider: String,
    base_url: String,
    api_key_env: String,
    price_input_micros: i64,
    price_output_micros: i64,
    fallback_order: i32,
    status: i16,
}

impl From<ModelRow> for ModelSpec {
    fn from(row: ModelRow) -> Self {
        Self {
            name: row.name,
            provider: row.provider,
            base_url: row.base_url,
            api_key_env: row.api_key_env,
            price_input_micros: row.price_input_micros,
            price_output_micros: row.price_output_micros,
            fallback_order: row.fallback_order,
            enabled: row.status == 1,
        }
    }
}

#[async_trait]
impl ModelRepository for PgStore {
    async fn list_models(&self) -> anyhow::Result<Vec<ModelSpec>> {
        let rows = sqlx::query_as::<_, ModelRow>(
            "SELECT name, provider, base_url, api_key_env,
                    price_input_micros, price_output_micros, fallback_order, status
             FROM llm_model
             ORDER BY fallback_order, name",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::db::test_db;

    #[tokio::test]
    async fn seeded_default_model_is_readable() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let store = PgStore::new(pool, test_db::snowflake());
        let models = store.list_models().await.expect("读取模型清单");
        let seeded = models
            .iter()
            .find(|model| model.name == "Qwen/Qwen3.8-27B")
            .expect("初始化脚本应种子默认模型");
        assert_eq!(seeded.price_input_micros, 500_000);
        assert_eq!(seeded.price_output_micros, 2_000_000);
        assert!(seeded.enabled);
    }
}
