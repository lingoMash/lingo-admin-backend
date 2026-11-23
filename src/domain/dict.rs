use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 字典类型（一类可配置枚举，如 gender / common_status）
#[derive(Debug, Clone)]
pub struct DictType {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub status: i16,
    pub remark: Option<String>,
    /// 该类型下的字典项数量（列表展示用）
    pub item_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// 字典项（某个字典类型下的可选值与展示文案）
#[derive(Debug, Clone)]
pub struct DictItem {
    pub id: i64,
    pub type_id: i64,
    pub label: String,
    pub value: String,
    pub sort: i32,
    pub status: i16,
    pub remark: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// 带字典编码的启用字典项（前端一次性拉取全部字典使用）
#[derive(Debug, Clone)]
pub struct DictEntry {
    pub type_code: String,
    pub item: DictItem,
}

#[async_trait]
pub trait DictRepository: Send + Sync {
    async fn list_dict_types(&self) -> anyhow::Result<Vec<DictType>>;

    /// 全部启用字典项（按字典类型聚合前的扁平结果）
    async fn list_enabled_dict_entries(&self) -> anyhow::Result<Vec<DictEntry>>;

    async fn find_dict_type(&self, id: i64) -> anyhow::Result<Option<DictType>>;

    async fn find_dict_type_by_code(&self, code: &str) -> anyhow::Result<Option<DictType>>;

    async fn create_dict_type(
        &self,
        code: &str,
        name: &str,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<DictType>;

    async fn update_dict_type(
        &self,
        id: i64,
        name: &str,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<Option<DictType>>;

    async fn delete_dict_type(&self, id: i64) -> anyhow::Result<bool>;

    /// 按字典编码返回启用状态的字典项（前端消费入口）
    async fn list_enabled_dict_items(&self, code: &str) -> anyhow::Result<Vec<DictItem>>;

    /// 管理端：返回字典类型下全部字典项（含停用）
    async fn list_dict_items(&self, type_id: i64) -> anyhow::Result<Vec<DictItem>>;

    async fn dict_item_value_exists(
        &self,
        type_id: i64,
        value: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool>;

    async fn create_dict_item(
        &self,
        type_id: i64,
        label: &str,
        value: &str,
        sort: i32,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<DictItem>;

    async fn update_dict_item(
        &self,
        id: i64,
        label: &str,
        value: &str,
        sort: i32,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<Option<DictItem>>;

    async fn delete_dict_item(&self, id: i64) -> anyhow::Result<bool>;
}
