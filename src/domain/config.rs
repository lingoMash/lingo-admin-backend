use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// 配置参数：全局运行参数（如系统名称、登录锁定阈值），不参与数据范围。
///
/// 键是代码读取的唯一标识，一经创建不可修改；值按 key 读取时走缓存，写操作使缓存失效。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigItem {
    /// 雪花 id
    pub id: i64,
    /// 参数键（唯一，代码读取入口）
    pub config_key: String,
    /// 参数名称（展示用）
    pub config_name: String,
    /// 参数值
    pub config_value: String,
    /// 备注
    pub remark: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 配置参数分页查询：按参数键 / 名称模糊筛选，可按状态过滤。
#[derive(Debug, Clone)]
pub struct ConfigPageQuery {
    /// 页号，从 1 开始
    pub page: i64,
    /// 每页条数
    pub page_size: i64,
    /// 参数键或名称模糊匹配
    pub keyword: Option<String>,
    /// 1 启用 / 0 停用；None 表示不限
    pub status: Option<i16>,
}

/// 配置参数分页结果。
#[derive(Debug, Clone, Default)]
pub struct ConfigPage {
    /// 总条数
    pub total: i64,
    /// 当前页数据
    pub list: Vec<ConfigItem>,
}

/// 配置参数仓储：全局运行参数的读写。
#[async_trait]
pub trait ConfigRepository: Send + Sync {
    /// 按条件分页查询配置参数。
    async fn page(&self, query: &ConfigPageQuery) -> anyhow::Result<ConfigPage>;

    /// 按主键查询配置参数。
    async fn find_by_id(&self, id: i64) -> anyhow::Result<Option<ConfigItem>>;

    /// 按参数键查找（含停用项，由服务层决定是否对外可见）。
    async fn find_by_key(&self, key: &str) -> anyhow::Result<Option<ConfigItem>>;

    /// 参数键是否已存在。
    async fn key_exists(&self, key: &str, exclude_id: Option<i64>) -> anyhow::Result<bool>;

    /// 创建配置参数。
    async fn create(
        &self,
        key: &str,
        name: &str,
        value: &str,
        remark: Option<&str>,
        status: i16,
    ) -> anyhow::Result<ConfigItem>;

    /// 更新配置参数。
    async fn update(
        &self,
        id: i64,
        name: &str,
        value: &str,
        remark: Option<&str>,
        status: i16,
    ) -> anyhow::Result<Option<ConfigItem>>;

    /// 按 id 删除配置参数，返回是否命中。
    async fn delete(&self, id: i64) -> anyhow::Result<bool>;
}
