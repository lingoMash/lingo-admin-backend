//! 出站地址治理：对用户可控的出站端点做统一的协议、凭据与地址校验。
//!
//! 硬拦截在任何配置下始终生效：非 HTTP(S) 协议、带 userinfo 的 URL、回环、
//! 链路本地（含云元数据 169.254.169.254）、未指定、组播、广播与保留地址。
//! 私网 / CGNAT / IPv6 唯一本地地址默认拦截，仅当显式开启内网端点后放行，
//! 以支持内网 MinIO 等部署。
//!
//! 域名解析结果在建立连接前由 [`GuardedResolver`] 复核，避免用域名或 DNS
//! 重绑定绕过字面量检查；客户端同时关闭重定向，防止公网端点跳转到内网。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// 校验用户可控的出站端点：仅允许无 userinfo 的 http(s) URL。
///
/// 返回解析后的 URL 供调用方复用；错误信息可直接作为业务提示。
pub fn validate_endpoint(raw: &str, allow_private: bool) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "端点必须是合法的 http(s) URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("端点仅支持 http / https 协议".to_string());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("端点不得携带账号信息".to_string());
    }
    let host = url.host_str().ok_or_else(|| "端点缺少主机名".to_string())?;
    // Url::host_str 对 IPv6 会带方括号，解析 IP 前先去掉
    let literal = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = literal.parse::<IpAddr>()
        && is_blocked_ip(ip, allow_private)
    {
        return Err("端点指向内网或保留地址，已拒绝".to_string());
    }
    Ok(url)
}

/// 地址是否禁止作为出站目标。
///
/// `allow_private` 只影响私网、CGNAT 与 IPv6 唯一本地地址；回环、链路本地、
/// 云元数据、未指定、组播与广播地址在任何配置下都会被拒绝。
pub fn is_blocked_ip(ip: IpAddr, allow_private: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4, allow_private),
        IpAddr::V6(v6) => is_blocked_v6(v6, allow_private),
    }
}

fn is_blocked_v4(ip: Ipv4Addr, allow_private: bool) -> bool {
    let octets = ip.octets();
    if ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || octets[0] == 0
        || octets[0] >= 240
        || ip.is_documentation()
    {
        return true;
    }
    if allow_private {
        return false;
    }
    ip.is_private()
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        || (octets[0] == 198 && matches!(octets[1], 18 | 19))
}

fn is_blocked_v6(ip: Ipv6Addr, allow_private: bool) -> bool {
    // IPv4 映射地址按其内嵌 IPv4 判定
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_v4(v4, allow_private);
    }
    let segments = ip.segments();
    // ::/96（IPv4 兼容地址）与回环、未指定、组播、链路本地、站点本地始终拦截
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || segments[..6].iter().all(|&segment| segment == 0)
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xffc0) == 0xfec0
    {
        return true;
    }
    !allow_private && (segments[0] & 0xfe00) == 0xfc00
}

/// 构造受约束的出站客户端：禁用重定向与系统代理，并在建连前复核 DNS 结果。
///
/// 代理会代替本进程解析并访问目标，绕过地址守卫，因此这里显式直连。
pub fn guarded_client(allow_private: bool, timeout: Duration) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .dns_resolver(GuardedResolver::new(allow_private))
        .build()
}

/// DNS 解析守卫：任一解析结果命中禁止地址即拒绝整次连接。
struct GuardedResolver {
    allow_private: bool,
}

impl GuardedResolver {
    fn new(allow_private: bool) -> Self {
        Self { allow_private }
    }
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let allow_private = self.allow_private;
        Box::pin(async move {
            // 标准库解析是阻塞调用，放到阻塞线程池，避免占用异步运行时
            let addrs = tokio::task::spawn_blocking(move || {
                use std::net::ToSocketAddrs;
                (host.as_str(), 0u16)
                    .to_socket_addrs()
                    .map(|addrs| addrs.collect::<Vec<_>>())
            })
            .await
            .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> { Box::new(error) })?
            .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> { Box::new(error) })?;
            if addrs.is_empty() {
                return Err("DNS 解析结果为空，已拒绝出站".to_string().into());
            }
            if addrs
                .iter()
                .any(|addr| is_blocked_ip(addr.ip(), allow_private))
            {
                return Err("目标地址位于内网或保留网段，已拒绝出站".to_string().into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(value: &str) -> IpAddr {
        value.parse().unwrap()
    }

    #[test]
    fn always_blocks_loopback_link_local_and_metadata() {
        let addresses = [
            "127.0.0.1",
            "127.8.9.10",
            "::1",
            "169.254.169.254",
            "fe80::1",
            "0.0.0.0",
            "::",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
        ];
        for value in addresses {
            assert!(is_blocked_ip(ip(value), true), "{value} 必须始终拦截");
            assert!(is_blocked_ip(ip(value), false), "{value} 必须始终拦截");
        }
    }

    #[test]
    fn private_ranges_follow_the_explicit_switch() {
        let addresses = [
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.10",
            "100.64.0.1",
            "198.18.0.1",
            "fc00::1",
            "fd12::1",
            "::ffff:10.0.0.1",
        ];
        for value in addresses {
            assert!(is_blocked_ip(ip(value), false), "{value} 默认拦截");
            assert!(
                !is_blocked_ip(ip(value), true),
                "{value} 开启内网端点后放行"
            );
        }
    }

    #[test]
    fn public_addresses_are_allowed() {
        for value in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(!is_blocked_ip(ip(value), false), "{value} 应放行");
        }
    }

    #[test]
    fn validate_endpoint_rejects_scheme_userinfo_and_internal_hosts() {
        assert!(validate_endpoint("ftp://example.com", false).is_err());
        assert!(validate_endpoint("http://user:pass@example.com", false).is_err());
        assert!(validate_endpoint("http://127.0.0.1:9000", false).is_err());
        assert!(validate_endpoint("http://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_endpoint("http://[::1]:9000", false).is_err());
        assert!(validate_endpoint("https://s3.example.com", false).is_ok());
        assert!(validate_endpoint("http://10.0.0.8:9000", true).is_ok());
        assert!(
            validate_endpoint("http://127.0.0.1:9000", true).is_err(),
            "回环地址不受内网开关影响"
        );
    }

    #[tokio::test]
    async fn guarded_resolver_rejects_loopback_hostname() {
        let resolver = GuardedResolver::new(false);
        let name: Name = "localhost".parse().unwrap();
        assert!(
            resolver.resolve(name).await.is_err(),
            "解析到回环地址的域名必须拒绝"
        );
    }
}
