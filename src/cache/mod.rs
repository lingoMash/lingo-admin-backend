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
/// 枚举只在装配根构造一次并存入 `Arc`，Redis 变体较大但不需要为热点路径装箱。
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum Cache {
    /// 内存实现
    Memory(MemoryCache),
    /// Redis 实现
    #[cfg(feature = "redis-cache")]
    Redis(RedisCache),
}

impl Cache {
    /// 读取并反序列化缓存值；键不存在或已过期返回 `None`。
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

    /// 序列化并写入缓存值，到期后自动失效。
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

    /// 删除缓存键；键不存在视为成功。
    pub async fn delete(&self, key: &str) -> CacheResult<()> {
        match self {
            Cache::Memory(c) => c.delete(key).await,
            #[cfg(feature = "redis-cache")]
            Cache::Redis(c) => c.delete(key).await,
        }
    }

    /// 原子取出并删除：验证码票据等一次性凭据使用。
    pub async fn take<T>(&self, key: &str) -> CacheResult<Option<T>>
    where
        T: DeserializeOwned + Send,
    {
        match self {
            Cache::Memory(c) => c.take(key).await,
            #[cfg(feature = "redis-cache")]
            Cache::Redis(c) => c.take(key).await,
        }
    }

    /// 原子自增：键不存在时写入并设置 TTL，已存在时只自增、不延长 TTL。
    pub async fn incr(&self, key: &str, ttl: Duration) -> CacheResult<i64> {
        match self {
            Cache::Memory(c) => c.incr(key, ttl).await,
            #[cfg(feature = "redis-cache")]
            Cache::Redis(c) => c.incr(key, ttl).await,
        }
    }
}

/// 缓存错误：值序列化失败或后端操作失败。
#[derive(Debug)]
pub enum CacheError {
    /// 缓存值序列化或反序列化失败
    Serialize(serde_json::Error),
    /// 缓存后端操作失败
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

/// 缓存操作结果类型。
pub type CacheResult<T> = Result<T, CacheError>;
