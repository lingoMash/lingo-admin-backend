//! 实时通道的安全策略：握手来源校验、票据提取与入站速率限制。
//!
//! 这些规则与具体框架无关，便于单独测试；会话层只负责把结果落成关闭码。

use std::time::{Duration, Instant};

use super::protocol::{SUBPROTOCOL, TICKET_PROTOCOL_PREFIX};

/// 浏览器 Origin 校验。
///
/// - 无 Origin 头（非浏览器客户端）放行：真正的身份凭据是单次票据；
/// - 显式白名单（支持 `*`）优先；
/// - 白名单未命中时按同源处理：比较 Origin 的 authority 与有效 Host（兼容反向代理）。
pub fn origin_allowed(origin: Option<&str>, host: Option<&str>, allowed: &[String]) -> bool {
    let Some(origin) = origin.map(str::trim).filter(|value| !value.is_empty()) else {
        return true;
    };
    if allowed.iter().any(|item| item.trim() == "*") {
        return true;
    }
    if allowed
        .iter()
        .any(|item| item.trim().eq_ignore_ascii_case(origin))
    {
        return true;
    }
    match (origin_authority(origin), host.map(str::trim)) {
        (Some(origin_host), Some(host)) => {
            !host.is_empty() && origin_host.eq_ignore_ascii_case(host)
        }
        _ => false,
    }
}

/// 从握手声明的子协议列表中取一次性票据；未声明返回 `None`。
pub fn ticket_from_protocols<'a>(protocols: impl Iterator<Item = &'a str>) -> Option<String> {
    protocols
        .filter_map(|protocol| protocol.trim().strip_prefix(TICKET_PROTOCOL_PREFIX))
        .map(str::trim)
        .find(|ticket| !ticket.is_empty())
        .map(str::to_string)
}

/// 是否声明了协议版本子协议；用于拒绝未按约定握手的客户端。
pub fn supports_protocol<'a>(protocols: impl Iterator<Item = &'a str>) -> bool {
    protocols
        .map(str::trim)
        .any(|protocol| protocol == SUBPROTOCOL)
}

/// 提取 Origin 中的 authority（host[:port]），非 http(s) 来源返回 `None`。
fn origin_authority(origin: &str) -> Option<&str> {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then_some(authority)
}

/// 固定窗口入站限流：每连接每秒最多 `limit` 条上行消息。
pub struct RateLimiter {
    limit: u32,
    window_start: Instant,
    count: u32,
}

impl RateLimiter {
    /// 创建固定窗口限流器，窗口为 1 秒。
    pub fn new(limit: u32) -> Self {
        Self {
            limit: limit.max(1),
            window_start: Instant::now(),
            count: 0,
        }
    }

    /// 判断当前时刻是否允许通过；被拒绝的请求不计入计数。
    pub fn allow(&mut self) -> bool {
        self.allow_at(Instant::now())
    }

    /// 允许注入时间，便于测试窗口滚动。
    pub fn allow_at(&mut self, now: Instant) -> bool {
        if now.duration_since(self.window_start) >= Duration::from_secs(1) {
            self.window_start = now;
            self.count = 0;
        }
        if self.count >= self.limit {
            return false;
        }
        self.count += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowlist(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn allows_non_browser_clients_without_origin() {
        assert!(origin_allowed(None, Some("api.example.com"), &[]));
        assert!(origin_allowed(Some("   "), Some("api.example.com"), &[]));
    }

    #[test]
    fn allows_same_origin_by_host_header() {
        assert!(origin_allowed(
            Some("http://127.0.0.1:8080"),
            Some("127.0.0.1:8080"),
            &[]
        ));
        assert!(origin_allowed(
            Some("https://admin.example.com"),
            Some("admin.example.com"),
            &[]
        ));
    }

    #[test]
    fn rejects_cross_origin_unless_allowlisted() {
        let allowed = allowlist(&["http://localhost:9980"]);
        assert!(!origin_allowed(
            Some("http://evil.example.com"),
            Some("admin.example.com"),
            &allowed
        ));
        assert!(origin_allowed(
            Some("http://localhost:9980"),
            Some("admin.example.com"),
            &allowed
        ));
    }

    #[test]
    fn rejects_non_http_origin_and_null() {
        assert!(!origin_allowed(
            Some("file://local"),
            Some("admin.example.com"),
            &[]
        ));
        assert!(!origin_allowed(
            Some("null"),
            Some("admin.example.com"),
            &[]
        ));
    }

    #[test]
    fn wildcard_disables_origin_check() {
        let allowed = allowlist(&["*"]);
        assert!(origin_allowed(
            Some("http://any.example.com"),
            Some("admin.example.com"),
            &allowed
        ));
    }

    #[test]
    fn extracts_ticket_and_protocol_version() {
        let protocols = ["lingo.v1", "lingo.ticket.abc123"];
        assert!(supports_protocol(protocols.into_iter()));
        assert_eq!(
            ticket_from_protocols(protocols.into_iter()).as_deref(),
            Some("abc123")
        );
        assert_eq!(ticket_from_protocols(["lingo.v1"].into_iter()), None);
        assert!(!supports_protocol(["lingo.v2"].into_iter()));
    }

    #[test]
    fn rate_limiter_resets_per_window() {
        let start = Instant::now();
        let mut limiter = RateLimiter::new(2);
        assert!(limiter.allow_at(start));
        assert!(limiter.allow_at(start + Duration::from_millis(10)));
        assert!(!limiter.allow_at(start + Duration::from_millis(20)));
        assert!(limiter.allow_at(start + Duration::from_secs(2)));
    }
}
