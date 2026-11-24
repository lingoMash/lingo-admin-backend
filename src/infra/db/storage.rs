use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::{Storage, StorageInput, StorageRepository, StorageSetting};

use super::PgStore;

#[derive(Debug, FromRow)]
struct StorageRow {
    id: i64,
    name: String,
    driver: String,
    root_path: Option<String>,
    endpoint: Option<String>,
    region: Option<String>,
    bucket: Option<String>,
    access_key: Option<String>,
    secret_key: Option<String>,
    is_default: bool,
    status: i16,
    remark: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<StorageRow> for Storage {
    fn from(row: StorageRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            driver: row.driver,
            root_path: row.root_path,
            endpoint: row.endpoint,
            region: row.region,
            bucket: row.bucket,
            access_key: row.access_key,
            secret_key: row.secret_key,
            is_default: row.is_default,
            status: row.status,
            remark: row.remark,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! storage_columns {
    () => {
        "id, name, driver, root_path, endpoint, region, bucket, access_key, secret_key, is_default, status, remark, created_at, updated_at"
    };
}

#[async_trait]
impl StorageRepository for PgStore {
    async fn list_all(&self) -> anyhow::Result<Vec<Storage>> {
        let rows = sqlx::query_as::<_, StorageRow>(concat!(
            "SELECT ",
            storage_columns!(),
            " FROM sys_storage ORDER BY is_default DESC, id"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn find(&self, id: i64) -> anyhow::Result<Option<Storage>> {
        let row = sqlx::query_as::<_, StorageRow>(concat!(
            "SELECT ",
            storage_columns!(),
            " FROM sys_storage WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn find_default(&self) -> anyhow::Result<Option<Storage>> {
        let row = sqlx::query_as::<_, StorageRow>(concat!(
            "SELECT ",
            storage_columns!(),
            " FROM sys_storage WHERE is_default LIMIT 1"
        ))
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn name_exists(&self, name: &str, exclude_id: Option<i64>) -> anyhow::Result<bool> {
        let (exists,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(
                SELECT 1 FROM sys_storage
                WHERE name = $1 AND ($2::bigint IS NULL OR id <> $2)
             )",
        )
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    async fn create(&self, input: &StorageInput) -> anyhow::Result<Storage> {
        let id = self.ids.next_id()?;
        let row = sqlx::query_as::<_, StorageRow>(concat!(
            "INSERT INTO sys_storage
                (id, name, driver, root_path, endpoint, region, bucket, access_key, secret_key, status, remark)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             RETURNING ",
            storage_columns!()
        ))
        .bind(id)
        .bind(&input.name)
        .bind(&input.driver)
        .bind(&input.root_path)
        .bind(&input.endpoint)
        .bind(&input.region)
        .bind(&input.bucket)
        .bind(&input.access_key)
        .bind(&input.secret_key)
        .bind(input.status)
        .bind(&input.remark)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    async fn update(&self, id: i64, input: &StorageInput) -> anyhow::Result<Option<Storage>> {
        let row = sqlx::query_as::<_, StorageRow>(concat!(
            "UPDATE sys_storage
             SET name = $2,
                 driver = $3,
                 root_path = $4,
                 endpoint = $5,
                 region = $6,
                 bucket = $7,
                 access_key = $8,
                 secret_key = COALESCE($9, secret_key),
                 status = $10,
                 remark = $11,
                 updated_at = now()
             WHERE id = $1
             RETURNING ",
            storage_columns!()
        ))
        .bind(id)
        .bind(&input.name)
        .bind(&input.driver)
        .bind(&input.root_path)
        .bind(&input.endpoint)
        .bind(&input.region)
        .bind(&input.bucket)
        .bind(&input.access_key)
        .bind(&input.secret_key)
        .bind(input.status)
        .bind(&input.remark)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn delete(&self, id: i64) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM sys_storage WHERE id = $1 AND NOT is_default")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn set_default(&self, id: i64) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE sys_storage SET is_default = FALSE WHERE is_default AND id <> $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query(
            "UPDATE sys_storage SET is_default = TRUE, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            tx.rollback().await?;
            return Ok(false);
        }
        tx.commit().await?;
        Ok(true)
    }

    async fn count_files(&self, id: i64) -> anyhow::Result<i64> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM sys_file WHERE storage_id = $1")
                .bind(id)
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }

    async fn find_setting(&self) -> anyhow::Result<Option<StorageSetting>> {
        let row = sqlx::query_as::<_, SettingRow>(
            "SELECT max_upload_mb, update_by, updated_at FROM sys_storage_setting WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    async fn save_setting(
        &self,
        max_upload_mb: i64,
        update_by: Option<i64>,
    ) -> anyhow::Result<StorageSetting> {
        let row = sqlx::query_as::<_, SettingRow>(
            "INSERT INTO sys_storage_setting (id, max_upload_mb, update_by, updated_at)
             VALUES (1, $1, $2, now())
             ON CONFLICT (id) DO UPDATE
             SET max_upload_mb = EXCLUDED.max_upload_mb,
                 update_by = EXCLUDED.update_by,
                 updated_at = now()
             RETURNING max_upload_mb, update_by, updated_at",
        )
        .bind(max_upload_mb)
        .bind(update_by)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }
}

#[derive(Debug, FromRow)]
struct SettingRow {
    max_upload_mb: i64,
    update_by: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<SettingRow> for StorageSetting {
    fn from(row: SettingRow) -> Self {
        Self {
            max_upload_mb: row.max_upload_mb,
            update_by: row.update_by,
            updated_at: row.updated_at,
        }
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::infra::db::test_db;

    fn input(name: &str, driver: &str) -> StorageInput {
        StorageInput {
            name: name.into(),
            driver: driver.into(),
            root_path: Some("data/files".into()),
            endpoint: None,
            region: None,
            bucket: None,
            access_key: None,
            secret_key: None,
            status: 1,
            remark: None,
        }
    }

    #[tokio::test]
    async fn storage_crud_and_single_default() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());

        let suffix = ids.next_id().unwrap();
        let first = store
            .create(&input(&format!("本地-{suffix}"), "local"))
            .await
            .unwrap();
        let second = store
            .create(&input(&format!("对象-{suffix}"), "s3"))
            .await
            .unwrap();
        assert!(!first.is_default);
        assert!(store.name_exists(&first.name, None).await.unwrap());
        assert!(
            !store
                .name_exists(&first.name, Some(first.id))
                .await
                .unwrap()
        );

        assert!(store.set_default(first.id).await.unwrap());
        assert!(store.set_default(second.id).await.unwrap());
        let defaults = store
            .list_all()
            .await
            .unwrap()
            .into_iter()
            .filter(|storage| storage.is_default)
            .collect::<Vec<_>>();
        assert_eq!(defaults.len(), 1, "只允许一个默认连接");
        assert_eq!(defaults[0].id, second.id);

        // 默认连接不可删除
        assert!(!store.delete(second.id).await.unwrap());

        let updated = store
            .update(
                first.id,
                &StorageInput {
                    name: format!("本地-{suffix}-改"),
                    status: 0,
                    ..input("", "local")
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.status, 0);
        assert_eq!(store.count_files(first.id).await.unwrap(), 0);
        assert!(store.delete(first.id).await.unwrap());
        assert!(store.find(first.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn storage_setting_is_single_row_and_upserted() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool, ids.clone());

        let created = store.save_setting(16, None).await.unwrap();
        assert_eq!(created.max_upload_mb, 16);
        assert!(created.update_by.is_none());

        let updater = ids.next_id().unwrap();
        let updated = store.save_setting(32, Some(updater)).await.unwrap();
        assert_eq!(updated.max_upload_mb, 32);
        assert_eq!(updated.update_by, Some(updater));

        let found = store.find_setting().await.unwrap().unwrap();
        assert_eq!(found.max_upload_mb, 32);
    }
}
