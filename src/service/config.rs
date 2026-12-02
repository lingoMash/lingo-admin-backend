use std::time::Duration;

use serde_json::{Value, json};

use crate::cache::Cache;
use crate::domain::{ConfigItem, ConfigPage, ConfigPageQuery, ConfigRepository, ToolRepository};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::utils::{id_json, time::unix_millis};

/// 参数清单所需工具。
pub const CONFIG_LIST: &str = "config.list";
/// 按 key 查询参数所需工具。
pub const CONFIG_GET: &str = "config.get";
/// 新增参数所需工具。
pub const CONFIG_CREATE: &str = "config.create";
/// 编辑参数所需工具。
pub const CONFIG_UPDATE: &str = "config.update";
/// 删除参数所需工具。
pub const CONFIG_DELETE: &str = "config.delete";

/// 参数缓存前缀：`config:value:<key>`。
const CACHE_PREFIX: &str = "config:value:";
/// 参数缓存有效期；写操作立即失效，TTL 仅作兜底。
const CACHE_TTL: Duration = Duration::from_secs(300);

/// 配置参数新增草稿。
#[derive(Debug, Clone)]
pub struct ConfigDraft {
    /// 参数键（唯一）
    pub key: String,
    /// 参数名称
    pub name: String,
    /// 参数值
    pub value: String,
    /// 备注
    pub remark: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 配置参数编辑草稿：参数键不可修改。
#[derive(Debug, Clone)]
pub struct ConfigEditDraft {
    /// 参数名称
    pub name: String,
    /// 参数值
    pub value: String,
    /// 备注
    pub remark: Option<String>,
    /// 1 启用 / 0 停用
    pub status: i16,
}

/// 配置参数服务：集中承载参数键规则、启停与读写缓存。
///
/// 缓存只增强读取性能，数据库始终是唯一可信源（规范 03「缓存不是事务层」）。
pub struct ConfigService<'a> {
    configs: &'a dyn ConfigRepository,
    tools: &'a dyn ToolRepository,
    cache: &'a Cache,
}

impl<'a> ConfigService<'a> {
    /// 绑定参数仓储、工具授权与缓存。
    pub fn new(
        configs: &'a dyn ConfigRepository,
        tools: &'a dyn ToolRepository,
        cache: &'a Cache,
    ) -> Self {
        Self {
            configs,
            tools,
            cache,
        }
    }

    /// 分页查询：全量参数，不参与数据范围。
    pub async fn page(
        &self,
        caller: &CallerContext,
        query: &ConfigPageQuery,
    ) -> Result<ConfigPage, AppError> {
        ensure_tool(caller, self.tools, CONFIG_LIST).await?;
        if let Some(status) = query.status {
            validate_status(status)?;
        }
        Ok(self.configs.page(query).await?)
    }

    /// 按 key 读取启用中的参数：先读缓存，未命中回源并回填。
    pub async fn get_by_key(
        &self,
        caller: &CallerContext,
        key: &str,
    ) -> Result<ConfigItem, AppError> {
        ensure_tool(caller, self.tools, CONFIG_GET).await?;
        let key = validate_key(key)?;

        match self.cache.get::<ConfigItem>(&cache_key(&key)).await {
            Ok(Some(item)) => return Ok(item),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(error = %error, key = %key, "读取参数缓存失败，回源数据库")
            }
        }

        let item = self
            .configs
            .find_by_key(&key)
            .await?
            .ok_or_else(|| AppError::not_found("config.not_found", "参数不存在"))?;
        if item.status != 1 {
            return Err(AppError::not_found(
                "config.not_found",
                "参数不存在或已停用",
            ));
        }

        if let Err(error) = self.cache.set(&cache_key(&key), &item, CACHE_TTL).await {
            tracing::warn!(error = %error, key = %key, "写入参数缓存失败");
        }
        Ok(item)
    }

    /// 新增参数：键唯一，注册与授权分离，授权由角色勾选工具完成。
    pub async fn create(
        &self,
        caller: &CallerContext,
        draft: &ConfigDraft,
    ) -> Result<ConfigItem, AppError> {
        ensure_tool(caller, self.tools, CONFIG_CREATE).await?;
        let key = validate_key(&draft.key)?;
        let name = validate_required(&draft.name, "参数名称")?;
        validate_status(draft.status)?;

        if self.configs.key_exists(&key, None).await? {
            return Err(AppError::bad_request("config.key_exists", "参数键已存在"));
        }

        Ok(self
            .configs
            .create(
                &key,
                &name,
                &draft.value,
                draft.remark.as_deref(),
                draft.status,
            )
            .await?)
    }

    /// 编辑参数：参数键不可修改，写成功后使该键缓存失效。
    pub async fn update(
        &self,
        caller: &CallerContext,
        id: i64,
        draft: &ConfigEditDraft,
    ) -> Result<ConfigItem, AppError> {
        ensure_tool(caller, self.tools, CONFIG_UPDATE).await?;
        let name = validate_required(&draft.name, "参数名称")?;
        validate_status(draft.status)?;

        let item = self
            .configs
            .update(
                id,
                &name,
                &draft.value,
                draft.remark.as_deref(),
                draft.status,
            )
            .await?
            .ok_or_else(|| AppError::not_found("config.not_found", "参数不存在"))?;

        self.invalidate(&item.config_key).await;
        Ok(item)
    }

    /// 删除参数：物理删除，成功后使该键缓存失效。
    pub async fn delete(&self, caller: &CallerContext, id: i64) -> Result<(), AppError> {
        ensure_tool(caller, self.tools, CONFIG_DELETE).await?;
        let item = self
            .configs
            .find_by_id(id)
            .await?
            .ok_or_else(|| AppError::not_found("config.not_found", "参数不存在"))?;
        if !self.configs.delete(id).await? {
            return Err(AppError::not_found("config.not_found", "参数不存在"));
        }
        self.invalidate(&item.config_key).await;
        Ok(())
    }

    /// 缓存失效失败只记日志：数据库写入已成功，TTL 兜底（规范 03）。
    async fn invalidate(&self, key: &str) {
        if let Err(error) = self.cache.delete(&cache_key(key)).await {
            tracing::warn!(error = %error, key = %key, "失效参数缓存失败");
        }
    }
}

fn cache_key(key: &str) -> String {
    format!("{CACHE_PREFIX}{key}")
}

/// 参数视图：接口与工具调用共用同一份字段映射。
pub fn config_json(item: &ConfigItem) -> Value {
    json!({
        "id": id_json::id_text(item.id),
        "key": item.config_key,
        "name": item.config_name,
        "value": item.config_value,
        "remark": item.remark,
        "status": item.status,
        "createdAt": unix_millis(item.created_at),
        "updatedAt": unix_millis(item.updated_at),
    })
}

/// 参数分页视图。
pub fn config_page_json(page: &ConfigPage) -> Value {
    json!({
        "total": page.total,
        "list": page.list.iter().map(config_json).collect::<Vec<Value>>(),
    })
}

fn validate_required(raw: &str, field: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::bad_request(
            "common.invalid_param",
            format!("{field}不能为空"),
        ));
    }
    Ok(value.to_string())
}

/// 参数键：字母开头，允许字母、数字、下划线、点与短横线。
fn validate_key(raw: &str) -> Result<String, AppError> {
    let key = raw.trim();
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => {
            return Err(AppError::bad_request(
                "config.key_invalid",
                "参数键需以字母开头，仅可包含字母、数字、下划线、点与短横线",
            ));
        }
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return Err(AppError::bad_request(
            "config.key_invalid",
            "参数键需以字母开头，仅可包含字母、数字、下划线、点与短横线",
        ));
    }
    Ok(key.to_string())
}

fn validate_status(status: i16) -> Result<(), AppError> {
    if status != 0 && status != 1 {
        return Err(AppError::bad_request(
            "user.status_invalid",
            "状态只能为 0 或 1",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_accepts_expected_formats() {
        assert!(validate_key("system.name").is_ok());
        assert!(validate_key("login.lock_threshold").is_ok());
        assert!(validate_key("feature-flag").is_ok());
        assert_eq!(validate_key("  system.name  ").unwrap(), "system.name");
    }

    #[test]
    fn key_rejects_invalid_formats() {
        assert!(validate_key("").is_err());
        assert!(validate_key("1system").is_err());
        assert!(validate_key("_system").is_err());
        assert!(validate_key("system name").is_err());
        assert!(validate_key("system/name").is_err());
        assert!(validate_key("系统名称").is_err());
    }

    #[test]
    fn status_only_accepts_zero_or_one() {
        assert!(validate_status(0).is_ok());
        assert!(validate_status(1).is_ok());
        assert!(validate_status(2).is_err());
        assert!(validate_status(-1).is_err());
    }

    #[test]
    fn required_field_trims_and_rejects_blank() {
        assert_eq!(
            validate_required(" 系统名称 ", "参数名称").unwrap(),
            "系统名称"
        );
        assert!(matches!(
            validate_required("   ", "参数名称"),
            Err(AppError::BadRequest(_))
        ));
    }

    #[test]
    fn cache_keys_are_prefixed() {
        assert_eq!(cache_key("system.name"), "config:value:system.name");
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::cache::MemoryCache;
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, test_db};

    fn super_caller() -> CallerContext {
        CallerContext {
            user_id: 1,
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        }
    }

    #[tokio::test]
    async fn config_cache_reads_and_writes_invalidate() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let cache = Cache::Memory(MemoryCache::new());
        let service = ConfigService::new(&store, &store, &cache);
        let caller = super_caller();
        let key = format!("pg.config.{}", ids.next_id().unwrap());

        let created = service
            .create(
                &caller,
                &ConfigDraft {
                    key: key.clone(),
                    name: "测试参数".into(),
                    value: "v1".into(),
                    remark: None,
                    status: 1,
                },
            )
            .await
            .unwrap();

        // 首次读取回源并回填缓存
        let first = service.get_by_key(&caller, &key).await.unwrap();
        assert_eq!(first.config_value, "v1");

        // 绕过服务直改数据库：第二次读取命中缓存，仍返回旧值
        sqlx::query("UPDATE sys_config SET config_value = 'bypass' WHERE id = $1")
            .bind(created.id)
            .execute(&pool)
            .await
            .unwrap();
        let cached = service.get_by_key(&caller, &key).await.unwrap();
        assert_eq!(cached.config_value, "v1", "第二次读取应命中缓存");

        // 经服务编辑：缓存失效，下一次读取回源得到新值
        service
            .update(
                &caller,
                created.id,
                &ConfigEditDraft {
                    name: "测试参数".into(),
                    value: "v2".into(),
                    remark: None,
                    status: 1,
                },
            )
            .await
            .unwrap();
        let fresh = service.get_by_key(&caller, &key).await.unwrap();
        assert_eq!(fresh.config_value, "v2", "写操作必须使缓存失效");

        // 停用后按不存在处理
        service
            .update(
                &caller,
                created.id,
                &ConfigEditDraft {
                    name: "测试参数".into(),
                    value: "v2".into(),
                    remark: None,
                    status: 0,
                },
            )
            .await
            .unwrap();
        assert!(matches!(
            service.get_by_key(&caller, &key).await,
            Err(AppError::NotFound(_))
        ));

        service.delete(&caller, created.id).await.unwrap();
        assert!(matches!(
            service.get_by_key(&caller, &key).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn config_writes_require_tool_grant() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let cache = Cache::Memory(MemoryCache::new());
        let service = ConfigService::new(&store, &store, &cache);
        let draft = ConfigDraft {
            key: format!("pg.grant.{}", ids.next_id().unwrap()),
            name: "授权测试参数".into(),
            value: "v".into(),
            remark: None,
            status: 1,
        };

        // 无任何授权：默认拒绝
        let outsider = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::Empty,
            dept_subtree: Some(Vec::new()),
            scope_rank: 0,
        };
        assert!(matches!(
            service.create(&outsider, &draft).await,
            Err(AppError::Forbidden(_))
        ));

        // 只授予 config.create：可新增，不可编辑或删除
        let creator_id = test_db::user_with_tools(&pool, &ids, &["config.create"]).await;
        let creator = CallerContext {
            user_id: creator_id,
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::Empty,
            dept_subtree: Some(Vec::new()),
            scope_rank: 0,
        };
        let created = service.create(&creator, &draft).await.unwrap();
        assert!(matches!(
            service
                .update(
                    &creator,
                    created.id,
                    &ConfigEditDraft {
                        name: "改名".into(),
                        value: "v2".into(),
                        remark: None,
                        status: 1,
                    },
                )
                .await,
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            service.delete(&creator, created.id).await,
            Err(AppError::Forbidden(_))
        ));
        service.delete(&super_caller(), created.id).await.unwrap();
    }
}
