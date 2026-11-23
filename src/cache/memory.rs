use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{CacheError, CacheResult};

/// 内存缓存：默认实现，零外部依赖，适合开发期与单实例部署。
/// 值以 JSON 字节存储，序列化语义与 redis 实现一致（set 序列化、get 反序列化）。
#[derive(Clone)]
pub struct MemoryCache {
    inner: Arc<Mutex<HashMap<String, Entry>>>,
}

struct Entry {
    value: Vec<u8>,
    expire_at: Option<Instant>,
}

impl MemoryCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn get<T>(&self, key: &str) -> CacheResult<Option<T>>
    where
        T: DeserializeOwned + Send,
    {
        let bytes = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|e| CacheError::Backend(e.to_string()))?;
            let expired = guard
                .get(key)
                .is_some_and(|e| e.expire_at.is_some_and(|t| t <= Instant::now()));
            if expired {
                guard.remove(key);
                None
            } else {
                guard.get(key).map(|e| e.value.clone())
            }
        };
        match bytes {
            None => Ok(None),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(CacheError::Serialize),
        }
    }

    pub async fn set<T>(&self, key: &str, value: &T, ttl: Duration) -> CacheResult<()>
    where
        T: Serialize + Send + Sync,
    {
        let bytes = serde_json::to_vec(value).map_err(CacheError::Serialize)?;
        let expire_at = (!ttl.is_zero()).then(|| Instant::now() + ttl);
        let mut guard = self
            .inner
            .lock()
            .map_err(|e| CacheError::Backend(e.to_string()))?;
        guard.insert(
            key.to_string(),
            Entry {
                value: bytes,
                expire_at,
            },
        );
        Ok(())
    }

    pub async fn delete(&self, key: &str) -> CacheResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|e| CacheError::Backend(e.to_string()))?;
        guard.remove(key);
        Ok(())
    }
}

impl Default for MemoryCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn set_get_roundtrip() {
        let cache = MemoryCache::new();
        cache
            .set(
                "user:1",
                &serde_json::json!({"name": "lemon"}),
                Duration::from_secs(60),
            )
            .await
            .unwrap();
        let value: Option<serde_json::Value> = cache.get("user:1").await.unwrap();
        assert_eq!(value.unwrap()["name"], "lemon");
    }

    #[tokio::test]
    async fn get_missing_returns_none() {
        let cache = MemoryCache::new();
        let value: Option<serde_json::Value> = cache.get("not-exist").await.unwrap();
        assert!(value.is_none());
    }

    #[tokio::test]
    async fn delete_removes_key() {
        let cache = MemoryCache::new();
        cache.set("k", &"v", Duration::from_secs(60)).await.unwrap();
        cache.delete("k").await.unwrap();
        let value: Option<String> = cache.get("k").await.unwrap();
        assert!(value.is_none());
    }

    #[tokio::test]
    async fn ttl_expires() {
        let cache = MemoryCache::new();
        cache
            .set("k", &"v", Duration::from_millis(50))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let value: Option<String> = cache.get("k").await.unwrap();
        assert!(value.is_none());
    }
}
