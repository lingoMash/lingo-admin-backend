use std::time::Instant;

use serde_json::{Map, Value, json};

use crate::cache::Cache;
use crate::config::RetrievalMode;
use crate::domain::{
    ConfigRepository, DeptRepository, DictRepository, FileReferenceGuard, FileRepository,
    FinanceRepository, KbEmbedder, KnowledgeRepository, LogRepository, MenuRepository,
    OperLogEntry, PostRepository, PromptRepository, RoleRepository, StorageRepository,
    ToolRepository, UserRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
#[cfg(test)]
use crate::service::audit::AuditService;
use crate::service::dept::DeptDraft;
use crate::service::dict::{DictItemDraft, DictTypeDraft};
use crate::service::file::StoragePolicy;
use crate::service::menu::MenuDraft;
use crate::service::post::PostDraft;
use crate::service::storage_admin::StorageDraft;

mod dispatch;

pub use crate::service::audit::AuditSink;

/// 统一工具网关。
///
/// 固定顺序：查找并判定可用性 → 工具授权判定（默认拒绝）→ `input_schema` 校验
/// → 执行 → 审计。工具实现只能取得仓储接口与调用者范围条件，拿不到连接池。
pub struct ToolGateway<'a> {
    /// 工具注册表：查找与授权判定
    pub tools: &'a dyn ToolRepository,
    /// 用户仓储：工具实现的数据访问
    pub users: &'a dyn UserRepository,
    /// 角色仓储：角色校验与授权关系
    pub roles: &'a dyn RoleRepository,
    /// 菜单仓储：按钮投影与菜单管理
    pub menus: &'a dyn MenuRepository,
    /// 部门仓储：部门子树与归属校验
    pub depts: &'a dyn DeptRepository,
    /// 岗位仓储：用户岗位校验与岗位管理
    pub posts: &'a dyn PostRepository,
    /// 字典仓储：字典读取与配置
    pub dicts: &'a dyn DictRepository,
    /// 日志仓储：日志读取（写入走系统通道）
    pub logs: &'a dyn LogRepository,
    /// 文件仓储：文件读取与删除
    pub files: &'a dyn FileRepository,
    /// 文件引用保护：删除前判定是否仍被业务数据引用
    pub file_refs: &'a dyn FileReferenceGuard,
    /// 存储连接仓储：配置管理与默认连接
    pub storages: &'a dyn StorageRepository,
    /// 配置参数仓储：全局参数读取与维护
    pub configs: &'a dyn ConfigRepository,
    /// 财务仓储：科目、凭证、预算与部门汇总
    pub finance: &'a dyn FinanceRepository,
    /// 知识库仓储：检索与查询日志
    pub knowledge: &'a dyn KnowledgeRepository,
    /// 知识库文本嵌入；None 时检索降级为关键词
    pub kb_embedder: Option<&'a dyn KbEmbedder>,
    /// 知识库检索方式：keyword / vector / hybrid
    pub kb_retrieval: RetrievalMode,
    /// 知识库向量召回的最低相似度
    pub kb_min_similarity: f64,
    /// 提示词仓储：只读检索（prompt.search）
    pub prompts: &'a dyn PromptRepository,
    /// 缓存入口：参数读取走缓存，写后失效
    pub cache: &'a Cache,
    /// 存储策略：上传上限与预签名有效期
    pub storage_policy: &'a StoragePolicy,
    /// 审计写入：成功与拒绝都留痕
    pub audit: &'a dyn AuditSink,
}

impl ToolGateway<'_> {
    /// 调用工具；未授权、不存在与已停用对外返回同一错误，不泄露工具是否存在。
    pub async fn invoke(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        let started = Instant::now();
        let tool = self.tools.find_by_name(name).await?;
        let tool = match tool {
            Some(tool) if tool.status == "registered" => tool,
            Some(_) => {
                return self.deny(caller, name, params, started, "工具已停用").await;
            }
            None => {
                return self.deny(caller, name, params, started, "工具不存在").await;
            }
        };

        if !caller.is_super && ensure_tool(caller, self.tools, name).await.is_err() {
            return self
                .deny(caller, name, params, started, "未授权调用该工具")
                .await;
        }

        if let Err(error) = validate_params(&tool.input_schema, params) {
            let result = format!("400: 参数校验失败: {error}");
            self.record(caller, name, params, result, started).await;
            return Err(AppError::bad_request(
                "common.invalid_param",
                format!("参数校验失败: {error}"),
            ));
        }

        let outcome = self.dispatch(caller, &tool.name, params).await;
        let result = match &outcome {
            Ok(_) => "200".to_string(),
            Err(error) => error_result(error),
        };
        self.record(caller, name, params, result, started).await;
        outcome
    }

    async fn deny(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
        started: Instant,
        reason: &str,
    ) -> Result<Value, AppError> {
        self.record(caller, name, params, format!("403: {reason}"), started)
            .await;
        Err(AppError::forbidden("common.forbidden", "无权执行该操作"))
    }

    /// 审计失败不改变调用结果，只记录错误。
    async fn record(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
        result: String,
        started: Instant,
    ) {
        let entry = OperLogEntry {
            user_id: Some(caller.user_id),
            dept_id: caller.dept_id,
            module: "tool".to_string(),
            action: name.to_string(),
            method: Some("POST".to_string()),
            path: Some(format!("/api/v1/tools/{name}")),
            params: Some(redact_params(params)),
            result: Some(result),
            cost_ms: started.elapsed().as_millis() as i64,
        };
        if let Err(error) = self.audit.record(entry).await {
            tracing::error!(error = %error, tool = name, "写入工具调用审计失败");
        }
    }
}

/// 按工具声明的 `input_schema` 校验入参；schema 非法视为服务内部错误。
pub fn validate_params(schema: &Value, params: &Value) -> Result<(), String> {
    let validator =
        jsonschema::validator_for(schema).map_err(|error| format!("工具 schema 非法: {error}"))?;
    validator
        .validate(params)
        .map_err(|error| error.to_string())
}

/// 审计入参脱敏：密码与存储密钥不落库。
fn redact_params(params: &Value) -> Value {
    const SENSITIVE: [&str; 5] = [
        "password",
        "newPassword",
        "oldPassword",
        "confirmPassword",
        "secretKey",
    ];
    match params {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    if SENSITIVE.contains(&key.as_str()) {
                        (key.clone(), json!("***"))
                    } else {
                        (key.clone(), redact_params(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_params).collect()),
        other => other.clone(),
    }
}

fn error_result(error: &AppError) -> String {
    let (code, message) = match error {
        AppError::BadRequest(message) => (400, message.as_str()),
        AppError::Unauthorized(message) => (401, message.as_str()),
        AppError::Forbidden(message) => (403, message.as_str()),
        AppError::NotFound(message) => (404, message.as_str()),
        AppError::Conflict(message) => (409, message.as_str()),
        AppError::Cache(_) => (500, "基础设施异常"),
        AppError::Internal(_) => (500, "服务内部错误"),
    };
    format!("{code}: {message}")
}

fn post_draft(params: &Value) -> Result<PostDraft, AppError> {
    Ok(PostDraft {
        name: required_str(params, "name")?,
        description: required_str(params, "description")?,
        sort: opt_i32(params, "sort")?.unwrap_or(0),
        status: opt_i16(params, "status")?.unwrap_or(1),
    })
}

fn menu_draft(params: &Value) -> Result<MenuDraft, AppError> {
    Ok(MenuDraft {
        pid: opt_id(params, "pid")?,
        kind: required_str(params, "type")?,
        name: required_str(params, "name")?,
        title: required_str(params, "title")?,
        path: opt_str(params, "path")?,
        component_path: opt_str(params, "componentPath")?,
        icon: opt_str(params, "icon")?,
        sort: opt_i32(params, "order")?.unwrap_or(0),
        tool_id: opt_id(params, "toolId")?,
        meta: params.get("meta").filter(|value| !value.is_null()).cloned(),
        status: opt_i16(params, "status")?.unwrap_or(1),
    })
}

fn storage_draft(params: &Value) -> Result<StorageDraft, AppError> {
    Ok(StorageDraft {
        name: required_str(params, "name")?,
        driver: required_str(params, "driver")?,
        root_path: opt_str(params, "rootPath")?,
        endpoint: opt_str(params, "endpoint")?,
        region: opt_str(params, "region")?,
        bucket: opt_str(params, "bucket")?,
        access_key: opt_str(params, "accessKey")?,
        secret_key: opt_str(params, "secretKey")?,
        status: opt_i16(params, "status")?.unwrap_or(1),
        remark: opt_str(params, "remark")?,
    })
}

fn dept_draft(params: &Value) -> Result<DeptDraft, AppError> {
    Ok(DeptDraft {
        pid: opt_id(params, "pid")?,
        name: required_str(params, "name")?,
        dept_type: required_str(params, "deptType")?,
        sort: opt_i32(params, "sort")?.unwrap_or(0),
        leader: opt_str(params, "leader")?,
        status: opt_i16(params, "status")?.unwrap_or(1),
    })
}

/// 字典类型草稿：`code` 仅新增时使用，编辑接口忽略该字段。
fn dict_type_draft(params: &Value) -> Result<DictTypeDraft, AppError> {
    Ok(DictTypeDraft {
        code: opt_str(params, "code")?.unwrap_or_default(),
        name: required_str(params, "name")?,
        status: opt_i16(params, "status")?.unwrap_or(1),
        remark: opt_str(params, "remark")?,
    })
}

fn dict_item_draft(params: &Value) -> Result<DictItemDraft, AppError> {
    Ok(DictItemDraft {
        type_id: required_id(params, "typeId")?,
        label: required_str(params, "label")?,
        value: required_str(params, "value")?,
        sort: opt_i32(params, "sort")?.unwrap_or(0),
        status: opt_i16(params, "status")?.unwrap_or(1),
        remark: opt_str(params, "remark")?,
    })
}

fn as_object(params: &Value) -> Result<&Map<String, Value>, AppError> {
    params
        .as_object()
        .ok_or_else(|| AppError::bad_request("tool.params_not_object", "工具入参必须是 JSON 对象"))
}

fn required_str(params: &Value, key: &str) -> Result<String, AppError> {
    match as_object(params)?.get(key) {
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(AppError::bad_request(
            "common.invalid_param",
            format!("缺少参数 {key}"),
        )),
    }
}

fn opt_str(params: &Value, key: &str) -> Result<Option<String>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(AppError::bad_request(
            "common.invalid_param",
            format!("参数 {key} 必须是字符串"),
        )),
    }
}

fn opt_i16(params: &Value, key: &str) -> Result<Option<i16>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .and_then(|number| i16::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| {
                AppError::bad_request("common.invalid_param", format!("参数 {key} 必须是整数"))
            }),
    }
}

fn opt_i32(params: &Value, key: &str) -> Result<Option<i32>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| {
                AppError::bad_request("common.invalid_param", format!("参数 {key} 必须是整数"))
            }),
    }
}

fn id_value(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn required_id(params: &Value, key: &str) -> Result<i64, AppError> {
    as_object(params)?
        .get(key)
        .and_then(id_value)
        .ok_or_else(|| AppError::bad_request("common.invalid_param", format!("缺少参数 {key}")))
}

fn opt_id(params: &Value, key: &str) -> Result<Option<i64>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => id_value(value).map(Some).ok_or_else(|| {
            AppError::bad_request("common.invalid_param", format!("参数 {key} 必须是雪花 id"))
        }),
    }
}

fn opt_ids(params: &Value, key: &str) -> Result<Vec<i64>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                id_value(item).ok_or_else(|| {
                    AppError::bad_request("common.invalid_param", format!("参数 {key} 含非法 id"))
                })
            })
            .collect(),
        _ => Err(AppError::bad_request(
            "common.invalid_param",
            format!("参数 {key} 必须是数组"),
        )),
    }
}

fn opt_opt_ids(params: &Value, key: &str) -> Result<Option<Vec<i64>>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(_)) => Ok(Some(opt_ids(params, key)?)),
        _ => Err(AppError::bad_request(
            "common.invalid_param",
            format!("参数 {key} 必须是数组"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_password_fields_recursively() {
        let params = json!({
            "userName": "alice",
            "password": "p@ss",
            "nested": {"newPassword": "x"},
            "secretKey": "sk",
            "list": [{"oldPassword": "y"}]
        });
        let redacted = redact_params(&params);
        assert_eq!(redacted["password"], "***");
        assert_eq!(redacted["secretKey"], "***");
        assert_eq!(redacted["nested"]["newPassword"], "***");
        assert_eq!(redacted["list"][0]["oldPassword"], "***");
        assert_eq!(redacted["userName"], "alice");
    }

    #[test]
    fn schema_rejects_missing_required_and_accepts_text_id() {
        let schema = json!({
            "type": "object",
            "properties": {
                "id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}
            },
            "required": ["id"]
        });
        assert!(validate_params(&schema, &json!({"id": "123"})).is_ok());
        assert!(validate_params(&schema, &json!({})).is_err());
    }

    #[test]
    fn id_fields_accept_number_and_text() {
        assert_eq!(required_id(&json!({"id": "42"}), "id").unwrap(), 42);
        assert_eq!(required_id(&json!({"id": 42}), "id").unwrap(), 42);
        assert_eq!(
            opt_ids(&json!({"ids": ["1", 2]}), "ids").unwrap(),
            vec![1, 2]
        );
        assert!(required_id(&json!({}), "id").is_err());
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::cache::{Cache, MemoryCache};
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, SystemChannel, test_db};
    use crate::service::file::StoragePolicy;
    use crate::service::tool_catalog;
    use crate::utils::id_json;
    use serde_json::json;

    fn storage_policy() -> StoragePolicy {
        StoragePolicy {
            local_root: "data/files".into(),
            max_upload_bytes: 1024 * 1024,
            presign_ttl_seconds: 900,
            public_base_url: String::new(),
            url_secret: "test-secret".into(),
            allow_private_endpoint: false,
        }
    }

    async fn latest_tool_audit(pool: &sqlx::PgPool, tool: &str) -> Option<String> {
        let row: Option<(Option<String>,)> = sqlx::query_as(
            "SELECT result FROM sys_oper_log
             WHERE module = 'tool' AND action = $1
             ORDER BY oper_time DESC, id DESC LIMIT 1",
        )
        .bind(tool)
        .fetch_optional(pool)
        .await
        .unwrap();
        row.and_then(|(result,)| result)
    }

    #[tokio::test]
    async fn gateway_denies_unauthorized_and_audits_success_and_rejection() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        channel
            .reconcile_tools(&tool_catalog::catalog())
            .await
            .unwrap();
        let audit = AuditService::new(channel);
        let policy = storage_policy();
        let cache = Cache::Memory(MemoryCache::new());

        let gateway = ToolGateway {
            tools: &store,
            users: &store,
            roles: &store,
            menus: &store,
            depts: &store,
            posts: &store,
            dicts: &store,
            logs: &store,
            files: &store,
            file_refs: &store,
            storages: &store,
            configs: &store,
            finance: &store,
            knowledge: &store,
            kb_embedder: None,
            kb_retrieval: RetrievalMode::Hybrid,
            kb_min_similarity: 0.5,
            prompts: &store,
            cache: &cache,
            storage_policy: &policy,
            audit: &audit,
        };

        let dept_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_dept (id, pid, name, sort, status, ancestors)
             VALUES ($1, NULL, $2, 0, 1, '0')",
        )
        .bind(dept_id)
        .bind(format!("网关测试部门{dept_id}"))
        .execute(&pool)
        .await
        .unwrap();

        let super_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: Some(dept_id),
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };

        // 入参校验：schema 不通过时不进入实现，并留下 400 审计
        let invalid = gateway
            .invoke(&super_caller, "menu.create", &json!({}))
            .await;
        assert!(matches!(invalid, Err(AppError::BadRequest(_))));
        assert!(
            latest_tool_audit(&pool, "menu.create")
                .await
                .unwrap()
                .starts_with("400:")
        );

        // super 跳过授权判定，成功执行并留 200 审计
        let menu_name = format!("gateway_menu_{dept_id}");
        let created = gateway
            .invoke(
                &super_caller,
                "menu.create",
                &json!({"type": "dir", "name": menu_name, "title": "网关测试目录"}),
            )
            .await
            .unwrap();
        let menu_id: i64 = created["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(
            latest_tool_audit(&pool, "menu.create").await.unwrap(),
            "200"
        );

        // 不存在的工具与未授权同样返回 403，不泄露存在性
        let missing = gateway
            .invoke(&super_caller, "no.such_tool", &json!({}))
            .await;
        assert!(
            matches!(missing, Err(AppError::Forbidden(ref m)) if m.as_str() == "无权执行该操作")
        );

        // 非 super 且无任何角色授权：默认拒绝，并记录未授权原因
        let no_role_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: Some(dept_id),
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: 0 },
            dept_subtree: Some(vec![dept_id]),
            scope_rank: 1,
        };
        let denied = gateway
            .invoke(
                &no_role_caller,
                "menu.delete",
                &json!({"id": menu_id.to_string()}),
            )
            .await;
        assert!(
            matches!(denied, Err(AppError::Forbidden(ref m)) if m.as_str() == "无权执行该操作")
        );
        let reason = latest_tool_audit(&pool, "menu.delete").await.unwrap();
        assert!(reason.starts_with("403:"), "拒绝同样留痕: {reason}");

        // 停用工具与不存在工具返回同一错误
        let disabled_tool = format!("pg.disabled_{dept_id}");
        sqlx::query(
            "INSERT INTO sys_tool
                (id, name, description, input_schema, source, version, status, super_only)
             VALUES ($1, $2, '停用工具', '{\"type\":\"object\"}'::jsonb, 'manual', '0.1.0', 'disabled', FALSE)",
        )
        .bind(ids.next_id().unwrap())
        .bind(&disabled_tool)
        .execute(&pool)
        .await
        .unwrap();
        let disabled = gateway
            .invoke(&super_caller, &disabled_tool, &json!({}))
            .await;
        assert!(
            matches!(disabled, Err(AppError::Forbidden(ref m)) if m.as_str() == "无权执行该操作")
        );

        // 已授权但范围外：范围条件按调用者解析结果注入工具执行
        let caller_id = ids.next_id().unwrap();
        let target_id = ids.next_id().unwrap();
        for (id, name) in [
            (caller_id, format!("gw_caller_{caller_id}")),
            (target_id, format!("gw_target_{target_id}")),
        ] {
            sqlx::query(
                "INSERT INTO sys_user (id, dept_id, user_name, password_hash, status, create_by)
                 VALUES ($1, $2, $3, 'x', 1, $1)",
            )
            .bind(id)
            .bind(dept_id)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
        }
        let role_id = ids.next_id().unwrap();
        sqlx::query(
            "INSERT INTO sys_role (id, code, name, data_scope, status)
             VALUES ($1, $2, '网关授权角色', 'self', 1)",
        )
        .bind(role_id)
        .bind(format!("gw_role_{role_id}"))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO sys_user_role (user_id, role_id) VALUES ($1, $2)")
            .bind(caller_id)
            .bind(role_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO sys_role_tool (role_id, tool_id)
             SELECT $1, id FROM sys_tool WHERE name = 'user.delete'",
        )
        .bind(role_id)
        .execute(&pool)
        .await
        .unwrap();

        let scoped_caller = CallerContext {
            user_id: caller_id,
            dept_id: Some(dept_id),
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: caller_id },
            dept_subtree: Some(vec![dept_id]),
            scope_rank: 1,
        };
        let out_of_scope = gateway
            .invoke(
                &scoped_caller,
                "user.delete",
                &json!({"id": target_id.to_string()}),
            )
            .await;
        assert!(
            matches!(out_of_scope, Err(AppError::Forbidden(ref m)) if m.as_str() == "无权操作该用户"),
            "范围外的目标必须被数据范围拦下"
        );
        let (exists,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM sys_user WHERE id = $1 AND deleted_at IS NULL")
                .bind(target_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(exists, 1, "越权删除不得生效");
    }

    #[tokio::test]
    async fn read_tools_require_grant_and_respect_scope() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        channel
            .reconcile_tools(&tool_catalog::catalog())
            .await
            .unwrap();
        let audit = AuditService::new(channel);
        let policy = storage_policy();
        let cache = Cache::Memory(MemoryCache::new());
        let gateway = ToolGateway {
            tools: &store,
            users: &store,
            roles: &store,
            menus: &store,
            depts: &store,
            posts: &store,
            dicts: &store,
            logs: &store,
            files: &store,
            file_refs: &store,
            storages: &store,
            configs: &store,
            finance: &store,
            knowledge: &store,
            kb_embedder: None,
            kb_retrieval: RetrievalMode::Hybrid,
            kb_min_similarity: 0.5,
            prompts: &store,
            cache: &cache,
            storage_policy: &policy,
            audit: &audit,
        };

        let reader_id =
            test_db::user_with_tools(&pool, &ids, &["user.list", "user.get", "user.me"]).await;
        let other_id = test_db::user_with_tools(&pool, &ids, &[]).await;
        let reader = CallerContext {
            user_id: reader_id,
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::SelfOnly { user_id: reader_id },
            dept_subtree: Some(Vec::new()),
            scope_rank: 1,
        };

        // list：只返回范围内数据
        let page = gateway
            .invoke(&reader, "user.list", &json!({}))
            .await
            .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["list"][0]["id"], id_json::id_text(reader_id));

        // get：本人可读，范围外按不存在处理
        let own = gateway
            .invoke(&reader, "user.get", &json!({"id": reader_id.to_string()}))
            .await
            .unwrap();
        assert_eq!(own["userName"], format!("pg_user_{reader_id}"));
        let hidden = gateway
            .invoke(&reader, "user.get", &json!({"id": other_id.to_string()}))
            .await;
        assert!(matches!(hidden, Err(AppError::NotFound(_))));

        // me：无需传入 id，直接返回调用者本人
        let me = gateway
            .invoke(&reader, "user.me", &json!({}))
            .await
            .unwrap();
        assert_eq!(me["id"], id_json::id_text(reader_id));
        assert_eq!(me["userName"], format!("pg_user_{reader_id}"));

        // 未授权的读取工具默认拒绝
        let outsider = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::Empty,
            dept_subtree: Some(Vec::new()),
            scope_rank: 0,
        };
        let denied = gateway.invoke(&outsider, "user.list", &json!({})).await;
        assert!(matches!(denied, Err(AppError::Forbidden(_))));
        let me_denied = gateway.invoke(&outsider, "user.me", &json!({})).await;
        assert!(matches!(me_denied, Err(AppError::Forbidden(_))));

        // super 跳过授权与范围
        let super_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let all = gateway
            .invoke(&super_caller, "user.list", &json!({"pageSize": 100}))
            .await
            .unwrap();
        assert!(all["total"].as_i64().unwrap() >= 2);
    }

    #[tokio::test]
    async fn write_tools_dispatch_is_wired() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        channel
            .reconcile_tools(&tool_catalog::catalog())
            .await
            .unwrap();
        // 历史对账可能停用过这些工具，用例以可调用为前提恢复注册态。
        let catalog = tool_catalog::catalog();
        let names: Vec<&str> = catalog.iter().map(|tool| tool.name.as_str()).collect();
        test_db::ensure_tools_registered(&pool, &names).await;
        let audit = AuditService::new(channel);
        let policy = storage_policy();
        let cache = Cache::Memory(MemoryCache::new());
        let gateway = ToolGateway {
            tools: &store,
            users: &store,
            roles: &store,
            menus: &store,
            depts: &store,
            posts: &store,
            dicts: &store,
            logs: &store,
            files: &store,
            file_refs: &store,
            storages: &store,
            configs: &store,
            finance: &store,
            knowledge: &store,
            kb_embedder: None,
            kb_retrieval: RetrievalMode::Hybrid,
            kb_min_similarity: 0.5,
            prompts: &store,
            cache: &cache,
            storage_policy: &policy,
            audit: &audit,
        };

        let outsider = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: false,
            scope: ScopeCondition::Empty,
            dept_subtree: Some(Vec::new()),
            scope_rank: 0,
        };
        let denied = gateway
            .invoke(
                &outsider,
                "dept.create",
                &json!({"name": "越权部门", "deptType": "team"}),
            )
            .await;
        assert!(matches!(denied, Err(AppError::Forbidden(_))));

        let super_caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };
        let suffix = ids.next_id().unwrap();

        // 部门：create → update → delete
        let created = gateway
            .invoke(
                &super_caller,
                "dept.create",
                &json!({"name": format!("写工具部门{suffix}"), "deptType": "team"}),
            )
            .await
            .unwrap();
        let dept_id: i64 = created["id"].as_str().unwrap().parse().unwrap();
        gateway
            .invoke(
                &super_caller,
                "dept.update",
                &json!({
                    "id": dept_id.to_string(),
                    "name": format!("写工具部门{suffix}改"),
                    "deptType": "team"
                }),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "dept.delete",
                &json!({"id": dept_id.to_string()}),
            )
            .await
            .unwrap();

        // 字典：类型 create → 项 create/update/delete → 类型 update/delete
        let created = gateway
            .invoke(
                &super_caller,
                "dict.type.create",
                &json!({"code": format!("pg_write_{suffix}"), "name": "写工具字典"}),
            )
            .await
            .unwrap();
        let type_id: i64 = created["id"].as_str().unwrap().parse().unwrap();
        let created_item = gateway
            .invoke(
                &super_caller,
                "dict.item.create",
                &json!({"typeId": type_id.to_string(), "label": "项", "value": "a"}),
            )
            .await
            .unwrap();
        let item_id: i64 = created_item["id"].as_str().unwrap().parse().unwrap();
        gateway
            .invoke(
                &super_caller,
                "dict.item.update",
                &json!({
                    "id": item_id.to_string(),
                    "typeId": type_id.to_string(),
                    "label": "项改",
                    "value": "b"
                }),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "dict.item.delete",
                &json!({"id": item_id.to_string()}),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "dict.type.update",
                &json!({"id": type_id.to_string(), "name": "写工具字典改"}),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "dict.type.delete",
                &json!({"id": type_id.to_string()}),
            )
            .await
            .unwrap();

        // 角色：create → update → grant → data_scope → delete
        let role_code = format!("pg_write_role_{suffix}");
        let created = gateway
            .invoke(
                &super_caller,
                "role.create",
                &json!({"code": role_code, "name": "写工具角色"}),
            )
            .await
            .unwrap();
        let role_id: i64 = created["id"].as_str().unwrap().parse().unwrap();
        gateway
            .invoke(
                &super_caller,
                "role.update",
                &json!({
                    "id": role_id.to_string(),
                    "code": role_code,
                    "name": "写工具角色改"
                }),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "role.grant",
                &json!({"id": role_id.to_string(), "menuIds": [], "toolIds": []}),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "role.data_scope",
                &json!({"id": role_id.to_string(), "dataScope": "self"}),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "role.delete",
                &json!({"id": role_id.to_string()}),
            )
            .await
            .unwrap();

        // 重置密码
        let target_id = test_db::user_with_tools(&pool, &ids, &[]).await;
        gateway
            .invoke(
                &super_caller,
                "user.reset_password",
                &json!({"id": target_id.to_string(), "password": "Passw0rd!123"}),
            )
            .await
            .unwrap();

        // 配置参数：create → list → get → update → delete（读取走缓存，写后失效）
        let config_key = format!("pg.write.config.{suffix}");
        let created = gateway
            .invoke(
                &super_caller,
                "config.create",
                &json!({"key": config_key, "name": "写工具参数", "value": "v1"}),
            )
            .await
            .unwrap();
        let config_id: i64 = created["id"].as_str().unwrap().parse().unwrap();
        gateway
            .invoke(
                &super_caller,
                "config.list",
                &json!({"keyword": config_key.clone()}),
            )
            .await
            .unwrap();
        gateway
            .invoke(&super_caller, "config.get", &json!({"key": config_key}))
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "config.update",
                &json!({"id": config_id.to_string(), "name": "写工具参数改", "value": "v2"}),
            )
            .await
            .unwrap();
        gateway
            .invoke(
                &super_caller,
                "config.delete",
                &json!({"id": config_id.to_string()}),
            )
            .await
            .unwrap();
    }

    fn prompt_draft(code: &str, name: &str) -> crate::domain::PromptDraft {
        crate::domain::PromptDraft {
            code: Some(code.to_string()),
            name: name.to_string(),
            description: Some("网关提示词检索测试".to_string()),
            system_content: "你是提示词检索测试助手".to_string(),
            user_content: String::new(),
            custom_variables: std::collections::BTreeMap::new(),
            post_id: None,
            tool_whitelist: None,
            output_schema: None,
            tool_mode: crate::domain::ToolMode::Auto,
            status: 1,
        }
    }

    #[tokio::test]
    async fn prompt_search_returns_summaries_with_filter_and_limit() {
        let Some(pool) = test_db::connect().await else {
            return;
        };
        let ids = test_db::snowflake();
        let store = PgStore::new(pool.clone(), ids.clone());
        let channel = SystemChannel::new(pool.clone(), ids.clone());
        channel
            .reconcile_tools(&tool_catalog::catalog())
            .await
            .unwrap();
        let audit = AuditService::new(channel);
        let policy = storage_policy();
        let cache = Cache::Memory(MemoryCache::new());
        let gateway = ToolGateway {
            tools: &store,
            users: &store,
            roles: &store,
            menus: &store,
            depts: &store,
            posts: &store,
            dicts: &store,
            logs: &store,
            files: &store,
            file_refs: &store,
            storages: &store,
            configs: &store,
            finance: &store,
            knowledge: &store,
            kb_embedder: None,
            kb_retrieval: RetrievalMode::Hybrid,
            kb_min_similarity: 0.5,
            prompts: &store,
            cache: &cache,
            storage_policy: &policy,
            audit: &audit,
        };
        let caller = CallerContext {
            user_id: ids.next_id().unwrap(),
            dept_id: None,
            is_super: true,
            scope: ScopeCondition::All,
            dept_subtree: None,
            scope_rank: 4,
        };

        let suffix = ids.next_id().unwrap();
        let keyword = format!("网关检索{suffix}");
        let first = PromptRepository::create(
            &store,
            &prompt_draft(&format!("pg_gw_search_a_{suffix}"), &format!("{keyword}A")),
            Some(1),
        )
        .await
        .unwrap();
        let second = PromptRepository::create(
            &store,
            &prompt_draft(&format!("pg_gw_search_b_{suffix}"), &format!("{keyword}B")),
            Some(1),
        )
        .await
        .unwrap();
        let other = PromptRepository::create(
            &store,
            &prompt_draft(&format!("pg_gw_search_x_{suffix}"), "无关提示词"),
            Some(1),
        )
        .await
        .unwrap();
        // 名称与编码都不含关键词，只有描述命中
        let mut described_draft =
            prompt_draft(&format!("pg_gw_search_c_{suffix}"), "描述命中提示词");
        described_draft.description = Some(format!("{keyword} 只在描述中出现"));
        let described = PromptRepository::create(&store, &described_draft, Some(1))
            .await
            .unwrap();

        // 关键词命中名称 / 编码 / 描述，且只返回摘要，不返回完整正文
        let found = gateway
            .invoke(&caller, "prompt.search", &json!({"keyword": keyword}))
            .await
            .unwrap();
        assert_eq!(found["total"], 3);
        assert_eq!(found["returned"], 3);
        let items = found["items"].as_array().unwrap();
        let codes: Vec<&str> = items
            .iter()
            .filter_map(|item| item["code"].as_str())
            .collect();
        for expected in [
            format!("pg_gw_search_a_{suffix}"),
            format!("pg_gw_search_b_{suffix}"),
            format!("pg_gw_search_c_{suffix}"),
        ] {
            assert!(codes.contains(&expected.as_str()), "缺少命中项 {expected}");
        }
        assert!(
            !codes.contains(&format!("pg_gw_search_x_{suffix}").as_str()),
            "无关提示词不应命中"
        );
        assert!(items[0].get("systemSummary").is_some());
        assert!(
            items[0].get("systemContent").is_none(),
            "检索结果不得返回完整正文"
        );

        // limit 截断只影响返回条数，total 保留命中总数
        let limited = gateway
            .invoke(
                &caller,
                "prompt.search",
                &json!({"keyword": keyword, "limit": 1}),
            )
            .await
            .unwrap();
        assert_eq!(limited["total"], 3);
        assert_eq!(limited["returned"], 1);

        // 状态筛选：停用一条后只返回启用项
        sqlx::query("UPDATE sys_prompt SET status = 0 WHERE id = $1")
            .bind(second.id)
            .execute(&pool)
            .await
            .unwrap();
        let enabled = gateway
            .invoke(
                &caller,
                "prompt.search",
                &json!({"keyword": keyword, "status": 1}),
            )
            .await
            .unwrap();
        assert_eq!(enabled["total"], 2);
        let enabled_codes: Vec<&str> = enabled["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["code"].as_str())
            .collect();
        assert!(enabled_codes.contains(&format!("pg_gw_search_a_{suffix}").as_str()));
        assert!(enabled_codes.contains(&format!("pg_gw_search_c_{suffix}").as_str()));
        assert!(!enabled_codes.contains(&format!("pg_gw_search_b_{suffix}").as_str()));

        for id in [first.id, second.id, other.id, described.id] {
            PromptRepository::delete(&store, id, Some(1)).await.unwrap();
        }
    }
}
