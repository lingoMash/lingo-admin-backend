mod memory;
#[cfg(feature = "redis-cache")]
mod redis_impl;

use std::fmt;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub use memory::MemoryCache;
#[cfg(feature = "redis-cache")]
pub use redis_impl::RedisCache;

/// 缓存统一入口：业务模块只依赖本类型与 `CacheError`，不感知具体实现。
/// 形态差异只出现在本枚举与装配根（规范 04）；redis 实现随 `redis-cache` feature 可整体剥离。
#[derive(Clone)]
pub enum Cache {
    Memory(MemoryCache),
    #[cfg(feature = "redis-cache")]
    Redis(RedisCache),
}

impl Cache {
    pub async fn get<T>(&self, key: &str) -> CacheResult<Option<T>>
    where
        T: DeserializeOwned + Send,
    {
        match self {
            Cache::Memory(c) => c.get(key).await,
            #[cfg(feature = "redis-cache")]
            Cache::Redis(c) => c.get(key).await,
        }
    }

    pub async fn set<T>(&self, key: &str, value: &T, ttl: Duration) -> CacheResult<()>
    where
        T: Serialize + Send + Sync,
    {
        match self {
            Cache::Memory(c) => c.set(key, value, ttl).await,
            #[cfg(feature = "redis-cache")]
            Cache::Redis(c) => c.set(key, value, ttl).await,
        }
    }

    pub async fn delete(&self, key: &str) -> CacheResult<()> {
        match self {
            Cache::Memory(c) => c.delete(key).await,
            #[cfg(feature = "redis-cache")]
            Cache::Redis(c) => c.delete(key).await,
        }
    }
}

/// 缓存错误：值序列化失败或后端操作失败。
#[derive(Debug)]
pub enum CacheError {
    Serialize(serde_json::Error),
    Backend(String),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CacheError::Serialize(e) => write!(f, "缓存值序列化失败: {e}"),
            CacheError::Backend(e) => write!(f, "缓存后端错误: {e}"),
        }
    }
}

impl std::error::Error for CacheError {}

pub type CacheResult<T> = Result<T, CacheError>;
