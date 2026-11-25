use std::time::Duration;

use redis::AsyncCommands;
use redis::aio::ConnectionManager;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{CacheError, CacheResult};

/// Redis 缓存：仅在编译启用 `redis-cache` feature 时可用。
/// 连接与命令细节全部收敛在本实现内，业务模块与上层零感知（规范 01：方言只出现在数据访问层）。
#[derive(Clone)]
pub struct RedisCache {
    conn: ConnectionManager,
}

impl RedisCache {
    /// 连接 Redis 并建立连接管理器。
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        let client = redis::Client::open(url)?;
        let conn = client.get_connection_manager().await?;
        Ok(Self { conn })
    }

    /// 读取并反序列化缓存值；键不存在或已过期返回 `None`。
    pub async fn get<T>(&self, key: &str) -> CacheResult<Option<T>>
    where
        T: DeserializeOwned + Send,
    {
        let mut conn = self.conn.clone();
        let raw: Option<String> = conn
            .get(key)
            .await
            .map_err(|e| CacheError::Backend(e.to_string()))?;
        raw.map(|s| serde_json::from_str(&s).map_err(CacheError::Serialize))
            .transpose()
    }

    /// 序列化并写入缓存值；TTL 取整后至少为 1 秒。
    pub async fn set<T>(&self, key: &str, value: &T, ttl: Duration) -> CacheResult<()>
    where
        T: Serialize + Send + Sync,
    {
        let raw = serde_json::to_string(value).map_err(CacheError::Serialize)?;
        let mut conn = self.conn.clone();
        conn.set_ex(key, raw, ttl.as_secs().max(1))
            .await
            .map_err(|e| CacheError::Backend(e.to_string()))
    }

    /// 删除缓存键；键不存在视为成功。
    pub async fn delete(&self, key: &str) -> CacheResult<()> {
        let mut conn = self.conn.clone();
        let _: i64 = conn
            .del(key)
            .await
            .map_err(|e| CacheError::Backend(e.to_string()))?;
        Ok(())
    }

    /// 原子取出并删除；键不存在或已过期返回 `None`。
    pub async fn take<T>(&self, key: &str) -> CacheResult<Option<T>>
    where
        T: DeserializeOwned + Send,
    {
        let mut conn = self.conn.clone();
        let raw: Option<String> = redis::cmd("GETDEL")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(|e| CacheError::Backend(e.to_string()))?;
        raw.map(|s| serde_json::from_str(&s).map_err(CacheError::Serialize))
            .transpose()
    }

    /// 原子自增；首次写入时设置 TTL，后续自增不延长 TTL。
    pub async fn incr(&self, key: &str, ttl: Duration) -> CacheResult<i64> {
        // INCR 与首次设置 TTL 必须原子完成，避免并发下计数键永不过期。
        let script = redis::Script::new(
            r"
            local value = redis.call('INCR', KEYS[1])
            if value == 1 then
                redis.call('PEXPIRE', KEYS[1], ARGV[1])
            end
            return value
            ",
        );
        let mut conn = self.conn.clone();
        script
            .key(key)
            .arg(ttl.as_millis() as u64)
            .invoke_async(&mut conn)
            .await
            .map_err(|e| CacheError::Backend(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// 连接测试 Redis；未配置 `REDIS_URL` 或不可用时跳过（与 PostgreSQL 集成测试一致）。
    async fn test_cache() -> Option<RedisCache> {
        dotenvy::dotenv().ok();
        let url = match std::env::var("REDIS_URL") {
            Ok(url) if !url.is_empty() => url,
            _ => {
                eprintln!("跳过 Redis 缓存集成测试：未配置 REDIS_URL");
                return None;
            }
        };
        match RedisCache::connect(&url).await {
            Ok(cache) => Some(cache),
            Err(error) => {
                eprintln!("跳过 Redis 缓存集成测试：连接失败（{error}）");
                None
            }
        }
    }

    #[tokio::test]
    async fn take_and_incr_roundtrip() {
        let Some(cache) = test_cache().await else {
            return;
        };

        let prefix = format!("test:captcha:{}", Uuid::new_v4());
        let value_key = format!("{prefix}:value");
        cache
            .set(&value_key, &"v", Duration::from_secs(30))
            .await
            .unwrap();
        let first: Option<String> = cache.take(&value_key).await.unwrap();
        assert_eq!(first.as_deref(), Some("v"));
        let second: Option<String> = cache.take(&value_key).await.unwrap();
        assert!(second.is_none());

        let count_key = format!("{prefix}:count");
        assert_eq!(
            cache
                .incr(&count_key, Duration::from_secs(30))
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            cache
                .incr(&count_key, Duration::from_secs(30))
                .await
                .unwrap(),
            2
        );

        let mut conn = cache.conn.clone();
        let ttl: i64 = redis::cmd("TTL")
            .arg(&count_key)
            .query_async(&mut conn)
            .await
            .unwrap();
        assert!((1..=30).contains(&ttl));

        cache.delete(&count_key).await.unwrap();
    }
}
