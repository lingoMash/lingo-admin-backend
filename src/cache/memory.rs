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
    /// 构造空缓存。
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// 读取并反序列化缓存值；键不存在或已过期返回 `None`。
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

    /// 序列化并写入缓存值，`ttl` 为零表示不过期。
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

    /// 删除缓存键；键不存在视为成功。
    pub async fn delete(&self, key: &str) -> CacheResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|e| CacheError::Backend(e.to_string()))?;
        guard.remove(key);
        Ok(())
    }

    /// 原子取出并删除；键不存在或已过期返回 `None`。
    pub async fn take<T>(&self, key: &str) -> CacheResult<Option<T>>
    where
        T: DeserializeOwned + Send,
    {
        let bytes = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|e| CacheError::Backend(e.to_string()))?;
            match guard.remove(key) {
                Some(entry) if entry.expire_at.is_some_and(|t| t <= Instant::now()) => None,
                Some(entry) => Some(entry.value),
                None => None,
            }
        };
        match bytes {
            None => Ok(None),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(CacheError::Serialize),
        }
    }

    /// 原子自增；首次写入时设置 TTL，后续自增不延长 TTL。
    pub async fn incr(&self, key: &str, ttl: Duration) -> CacheResult<i64> {
        let now = Instant::now();
        let mut guard = self
            .inner
            .lock()
            .map_err(|e| CacheError::Backend(e.to_string()))?;

        let expired = guard
            .get(key)
            .is_some_and(|e| e.expire_at.is_some_and(|t| t <= now));
        if expired {
            guard.remove(key);
        }

        if let Some(entry) = guard.get_mut(key) {
            let current: i64 =
                serde_json::from_slice(&entry.value).map_err(CacheError::Serialize)?;
            let next = current.saturating_add(1);
            entry.value = serde_json::to_vec(&next).map_err(CacheError::Serialize)?;
            return Ok(next);
        }

        let expire_at = (!ttl.is_zero()).then(|| now + ttl);
        guard.insert(
            key.to_string(),
            Entry {
                value: serde_json::to_vec(&1i64).map_err(CacheError::Serialize)?,
                expire_at,
            },
        );
        Ok(1)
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

    #[tokio::test]
    async fn take_returns_value_once() {
        let cache = MemoryCache::new();
        cache.set("k", &"v", Duration::from_secs(60)).await.unwrap();

        let first: Option<String> = cache.take("k").await.unwrap();
        assert_eq!(first.as_deref(), Some("v"));

        let second: Option<String> = cache.take("k").await.unwrap();
        assert!(second.is_none());
    }

    #[tokio::test]
    async fn take_expired_returns_none() {
        let cache = MemoryCache::new();
        cache
            .set("k", &"v", Duration::from_millis(20))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let value: Option<String> = cache.take("k").await.unwrap();
        assert!(value.is_none());
    }

    #[tokio::test]
    async fn incr_starts_at_one() {
        let cache = MemoryCache::new();
        assert_eq!(cache.incr("k", Duration::from_secs(60)).await.unwrap(), 1);
        assert_eq!(cache.incr("k", Duration::from_secs(60)).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn incr_does_not_extend_ttl() {
        let cache = MemoryCache::new();
        let ttl = Duration::from_secs(60);
        cache.incr("k", ttl).await.unwrap();
        let first_expire = {
            let guard = cache.inner.lock().unwrap();
            guard.get("k").unwrap().expire_at.unwrap()
        };

        tokio::time::sleep(Duration::from_millis(10)).await;
        cache.incr("k", ttl).await.unwrap();
        let second_expire = {
            let guard = cache.inner.lock().unwrap();
            guard.get("k").unwrap().expire_at.unwrap()
        };

        assert_eq!(first_expire, second_expire);
    }

    #[tokio::test]
    async fn incr_restarts_after_expiry() {
        let cache = MemoryCache::new();
        assert_eq!(cache.incr("k", Duration::from_millis(20)).await.unwrap(), 1);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(cache.incr("k", Duration::from_millis(20)).await.unwrap(), 1);
    }
}
