use async_trait::async_trait;
use chrono::{DateTime, Utc};

/// 字典类型（一类可配置枚举，如 gender / common_status）
#[derive(Debug, Clone)]
pub struct DictType {
    /// 主键
    pub id: i64,
    /// 字典编码（唯一，代码按编码读取）
    pub code: String,
    /// 字典类型名称
    pub name: String,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
    /// 该类型下的字典项数量（列表展示用）
    pub item_count: i64,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 字典项（某个字典类型下的可选值与展示文案）
#[derive(Debug, Clone)]
pub struct DictItem {
    /// 主键
    pub id: i64,
    /// 所属字典类型 id
    pub type_id: i64,
    /// 展示文案
    pub label: String,
    /// 存储值
    pub value: String,
    /// 同级展示顺序，升序排列，非负
    pub sort: i32,
    /// 1 启用 / 0 停用
    pub status: i16,
    /// 备注
    pub remark: Option<String>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: DateTime<Utc>,
}

/// 带字典编码的启用字典项（前端一次性拉取全部字典使用）
#[derive(Debug, Clone)]
pub struct DictEntry {
    /// 所属字典编码
    pub type_code: String,
    /// 字典项内容
    pub item: DictItem,
}

/// 字典仓储：字典类型与字典项的读写。
#[async_trait]
pub trait DictRepository: Send + Sync {
    /// 全部字典类型（含停用）。
    async fn list_dict_types(&self) -> anyhow::Result<Vec<DictType>>;

    /// 全部启用字典项（按字典类型聚合前的扁平结果）
    async fn list_enabled_dict_entries(&self) -> anyhow::Result<Vec<DictEntry>>;

    /// 按 id 查询字典类型。
    async fn find_dict_type(&self, id: i64) -> anyhow::Result<Option<DictType>>;

    /// 按编码查询字典类型（含停用）。
    async fn find_dict_type_by_code(&self, code: &str) -> anyhow::Result<Option<DictType>>;

    /// 创建字典类型。
    async fn create_dict_type(
        &self,
        code: &str,
        name: &str,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<DictType>;

    /// 更新字典类型名称、状态与备注。
    async fn update_dict_type(
        &self,
        id: i64,
        name: &str,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<Option<DictType>>;

    /// 按 id 删除字典类型，返回是否命中。
    async fn delete_dict_type(&self, id: i64) -> anyhow::Result<bool>;

    /// 按字典编码返回启用状态的字典项（前端消费入口）
    async fn list_enabled_dict_items(&self, code: &str) -> anyhow::Result<Vec<DictItem>>;

    /// 管理端：返回字典类型下全部字典项（含停用）
    async fn list_dict_items(&self, type_id: i64) -> anyhow::Result<Vec<DictItem>>;

    /// 同一类型下字典项值是否重复。
    async fn dict_item_value_exists(
        &self,
        type_id: i64,
        value: &str,
        exclude_id: Option<i64>,
    ) -> anyhow::Result<bool>;

    /// 在指定类型下创建字典项。
    async fn create_dict_item(
        &self,
        type_id: i64,
        label: &str,
        value: &str,
        sort: i32,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<DictItem>;

    /// 更新字典项。
    async fn update_dict_item(
        &self,
        id: i64,
        label: &str,
        value: &str,
        sort: i32,
        status: i16,
        remark: Option<&str>,
    ) -> anyhow::Result<Option<DictItem>>;

    /// 按 id 删除字典项，返回是否命中。
    async fn delete_dict_item(&self, id: i64) -> anyhow::Result<bool>;
}
