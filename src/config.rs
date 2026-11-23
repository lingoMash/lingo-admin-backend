use std::path::Path;

use serde::Deserialize;

/// 应用配置（从 TOML 文件加载）
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub log: LogConfig,
    pub service: ServiceConfig,
    pub cache: CacheConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogConfig {
    pub level: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceConfig {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CacheConfig {
    /// 缓存后端：memory | redis
    pub backend: String,
    /// redis 连接串（backend=redis 时使用；仅 redis-cache feature 编译时读取）
    #[cfg_attr(not(feature = "redis-cache"), allow(dead_code))]
    pub redis_url: String,
}

impl AppConfig {
    /// 从指定路径加载配置；路径缺省时回退到 `config/app.toml`。
    pub fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        let path = path.unwrap_or_else(|| Path::new("config/app.toml"));
        let content = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("读取配置文件 {} 失败: {e}", path.display()))?;
        toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("解析配置文件 {} 失败: {e}", path.display()))
    }

    pub fn listen_addr(&self) -> String {
        format!("{}:{}", self.server.host, self.server.port)
    }
}
