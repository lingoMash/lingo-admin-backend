use async_trait::async_trait;

use crate::domain::HealthRepository;

use super::PgStore;

#[async_trait]
impl HealthRepository for PgStore {
    async fn ping(&self) -> anyhow::Result<()> {
        sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(&self.pool)
            .await?;
        Ok(())
    }
}
