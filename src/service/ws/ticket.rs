//! 一次性连接票据：把已认证的 REST 会话换算成一次性的 WebSocket 入场凭据。
//!
//! 票据只保存最小身份声明，连接建立时仍会复核账号状态、令牌版本与撤销表，
//! 因此票据泄露的最坏影响被限制在有效期内的一次连接尝试。

use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cache::{Cache, CacheError};

const KEY_PREFIX: &str = "ws:ticket:";

/// 连接票据内容。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    /// 票据所属用户 id
    pub user_id: i64,
    /// 访问令牌 jti：连接建立后按撤销表复核
    pub jti: String,
    /// 令牌版本：与账号当前版本不一致时拒绝连接
    pub token_version: i64,
    /// 访问令牌过期时间（秒）：连接生命周期不超过签发它的令牌
    pub exp: i64,
}

/// 票据存取：票据单次使用，取出即删除。
pub struct TicketStore<'a> {
    cache: &'a Cache,
    ttl: Duration,
}

impl<'a> TicketStore<'a> {
    /// 创建票据存取器，有效期至少 1 秒。
    pub fn new(cache: &'a Cache, ttl_seconds: u64) -> Self {
        Self {
            cache,
            ttl: Duration::from_secs(ttl_seconds.max(1)),
        }
    }

    /// 签发票据，返回交给客户端的随机串。
    pub async fn issue(&self, ticket: &Ticket) -> Result<String, CacheError> {
        let token = new_token();
        self.cache
            .set(&format!("{KEY_PREFIX}{token}"), ticket, self.ttl)
            .await?;
        Ok(token)
    }

    /// 消费票据：成功取出后立即失效，重复使用返回 `None`。
    pub async fn consume(&self, token: &str) -> Result<Option<Ticket>, CacheError> {
        self.cache.take(&format!("{KEY_PREFIX}{token}")).await
    }
}

/// 256 位随机票据：两次 UUID v4 拼接，避免引入额外随机源。
fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemoryCache;

    #[tokio::test]
    async fn ticket_is_single_use() {
        let cache = Cache::Memory(MemoryCache::new());
        let store = TicketStore::new(&cache, 30);
        let ticket = Ticket {
            user_id: 1,
            jti: "jti-1".to_string(),
            token_version: 0,
            exp: i64::MAX,
        };

        let token = store.issue(&ticket).await.unwrap();
        let consumed = store.consume(&token).await.unwrap().expect("首次应命中");
        assert_eq!(consumed.user_id, 1);
        assert_eq!(consumed.jti, "jti-1");
        assert!(store.consume(&token).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn unknown_ticket_returns_none() {
        let cache = Cache::Memory(MemoryCache::new());
        let store = TicketStore::new(&cache, 30);
        assert!(store.consume("missing").await.unwrap().is_none());
    }
}
