use std::path::Path;

use serde::Deserialize;

/// 应用配置（从 TOML 文件加载，敏感项由环境变量覆盖）
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub log: LogConfig,
    pub service: ServiceConfig,
    pub cache: CacheConfig,
    pub database: DatabaseConfig,
    pub auth: AuthConfig,
    pub snowflake: SnowflakeConfig,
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

#[derive(Debug, Clone, Deserialize)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthConfig {
    pub jwt_secret: String,
    pub access_ttl_minutes: i64,
    pub refresh_ttl_days: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SnowflakeConfig {
    /// 工作节点，多实例部署时必须互不相同（0-31）
    pub worker_id: u8,
    /// 数据中心（0-31）
    pub datacenter_id: u8,
}

impl AppConfig {
    /// 从指定路径加载配置；路径缺省时回退到 `config/app.toml`。
    pub fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        let path = path.unwrap_or_else(|| Path::new("config/app.toml"));
        let content = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("读取配置文件 {} 失败: {e}", path.display()))?;
        let mut config: AppConfig = toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("解析配置文件 {} 失败: {e}", path.display()))?;
        config.apply_env();
        config.validate()?;
        Ok(config)
    }

    /// 敏感配置只从环境变量注入，不落配置文件。
    fn apply_env(&mut self) {
        if let Ok(url) = std::env::var("DATABASE_URL")
            && !url.is_empty()
        {
            self.database.url = url;
        }
        if let Ok(secret) = std::env::var("JWT_SECRET")
            && !secret.is_empty()
        {
            self.auth.jwt_secret = secret;
        }
    }

    fn validate(&self) -> anyhow::Result<()> {
        if self.database.url.is_empty() {
            anyhow::bail!("数据库连接串未配置：请设置环境变量 DATABASE_URL");
        }
        if self.auth.jwt_secret.is_empty() {
            anyhow::bail!("JWT 密钥未配置：请设置环境变量 JWT_SECRET");
        }
        Ok(())
    }

    pub fn listen_addr(&self) -> String {
        format!("{}:{}", self.server.host, self.server.port)
    }
}
