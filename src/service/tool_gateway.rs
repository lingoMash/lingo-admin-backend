use std::time::Instant;

use async_trait::async_trait;
use serde_json::{Map, Value, json};

use crate::domain::{
    DeptRepository, MenuRepository, OperLogEntry, PostRepository, RoleRepository, ToolQuery,
    ToolRepository, UserRepository,
};
use crate::error::AppError;
use crate::service::access::{CallerContext, ensure_tool};
use crate::service::audit::AuditService;
use crate::service::menu::{MenuDraft, MenuService};
use crate::service::post::{PostDraft, PostService};
use crate::service::tool_admin::{TOOL_TEST, ToolAdminService, tool_json};
use crate::service::user::{UserCreateDraft, UserEditDraft, UserService};
use crate::shared::id_json;

/// 审计接收端：网关只依赖写入能力，测试可替换为内存实现。
#[async_trait]
pub trait AuditSink: Send + Sync {
    async fn record(&self, entry: OperLogEntry) -> anyhow::Result<()>;
}

#[async_trait]
impl AuditSink for AuditService {
    async fn record(&self, entry: OperLogEntry) -> anyhow::Result<()> {
        self.oper(&entry).await
    }
}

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
            return Err(AppError::BadRequest(format!("参数校验失败: {error}")));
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
        Err(AppError::Forbidden("无权执行该操作".into()))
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

    /// 工具实现：只依赖服务与仓储接口，不接触连接池。
    async fn dispatch(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "user.create" => {
                let draft = UserCreateDraft {
                    user_name: required_str(params, "userName")?,
                    password: required_str(params, "password")?,
                    nickname: opt_str(params, "nickname")?,
                    gender: opt_i16(params, "gender")?,
                    email: opt_str(params, "email")?,
                    tel: opt_str(params, "tel")?,
                    remark: opt_str(params, "remark")?,
                    dept_id: required_id(params, "deptId")?,
                    post_id: required_id(params, "postId")?,
                    role_ids: opt_ids(params, "roleIds")?,
                    status: opt_i16(params, "status")?.unwrap_or(1),
                };
                let user =
                    UserService::new(self.users, self.roles, self.tools, self.depts, self.posts)
                        .create(caller, &draft)
                        .await?;
                Ok(json!({
                    "id": id_json::id_text(user.id),
                    "userName": user.user_name,
                }))
            }
            "user.update" => {
                let id = required_id(params, "id")?;
                let draft = UserEditDraft {
                    profile: crate::domain::UserProfileInput {
                        nickname: opt_str(params, "nickname")?,
                        gender: opt_i16(params, "gender")?,
                        email: opt_str(params, "email")?,
                        tel: opt_str(params, "tel")?,
                        remark: opt_str(params, "remark")?,
                    },
                    dept_id: opt_id(params, "deptId")?,
                    post_id: opt_id(params, "postId")?,
                    role_ids: opt_opt_ids(params, "roleIds")?,
                    status: opt_i16(params, "status")?,
                };
                let user =
                    UserService::new(self.users, self.roles, self.tools, self.depts, self.posts)
                        .update(caller, id, &draft)
                        .await?;
                Ok(json!({
                    "id": id_json::id_text(user.id),
                    "userName": user.user_name,
                }))
            }
            "user.delete" => {
                let id = required_id(params, "id")?;
                UserService::new(self.users, self.roles, self.tools, self.depts, self.posts)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "post.create" => {
                let draft = post_draft(params)?;
                let post = PostService::new(self.posts, self.tools)
                    .create(caller, &draft)
                    .await?;
                Ok(json!({
                    "id": id_json::id_text(post.id),
                    "name": post.name,
                }))
            }
            "post.update" => {
                let id = required_id(params, "id")?;
                let draft = post_draft(params)?;
                let post = PostService::new(self.posts, self.tools)
                    .update(caller, id, &draft)
                    .await?;
                Ok(json!({
                    "id": id_json::id_text(post.id),
                    "name": post.name,
                }))
            }
            "post.delete" => {
                let id = required_id(params, "id")?;
                PostService::new(self.posts, self.tools)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "menu.create" => {
                let draft = menu_draft(params)?;
                let menu = MenuService::new(self.menus, self.tools)
                    .create(&draft)
                    .await?;
                Ok(json!({ "id": id_json::id_text(menu.id) }))
            }
            "menu.update" => {
                let id = required_id(params, "id")?;
                let draft = menu_draft(params)?;
                let menu = MenuService::new(self.menus, self.tools)
                    .update(id, &draft)
                    .await?;
                Ok(json!({ "id": id_json::id_text(menu.id) }))
            }
            "menu.delete" => {
                let id = required_id(params, "id")?;
                MenuService::new(self.menus, self.tools).delete(id).await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "tool.list" => {
                let query = ToolQuery {
                    keyword: opt_str(params, "keyword")?,
                    exposure: opt_str(params, "exposure")?,
                    status: opt_str(params, "status")?,
                };
                let tools = ToolAdminService::new(self.tools, self.menus)
                    .list(caller, &query)
                    .await?;
                Ok(Value::Array(tools.iter().map(tool_json).collect()))
            }
            "tool.status" => {
                let id = required_id(params, "id")?;
                let status = required_str(params, "status")?;
                ToolAdminService::new(self.tools, self.menus)
                    .update_status(caller, id, &status)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id), "status": status }))
            }
            "tool.delete" => {
                let id = required_id(params, "id")?;
                ToolAdminService::new(self.tools, self.menus)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "tool.test" => {
                let target = required_str(params, "name")?;
                if target == TOOL_TEST {
                    return Err(AppError::BadRequest("不能通过工具测试调用自身".into()));
                }
                let inner = params
                    .get("params")
                    .filter(|value| !value.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                Box::pin(self.invoke(caller, &target, &inner)).await
            }
            other => Err(AppError::Internal(anyhow::anyhow!(
                "工具 {other} 已注册但未挂接实现"
            ))),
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

/// 审计入参脱敏：密码类字段不落库。
fn redact_params(params: &Value) -> Value {
    const SENSITIVE: [&str; 4] = ["password", "newPassword", "oldPassword", "confirmPassword"];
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

fn as_object(params: &Value) -> Result<&Map<String, Value>, AppError> {
    params
        .as_object()
        .ok_or_else(|| AppError::BadRequest("工具入参必须是 JSON 对象".into()))
}

fn required_str(params: &Value, key: &str) -> Result<String, AppError> {
    match as_object(params)?.get(key) {
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(AppError::BadRequest(format!("缺少参数 {key}"))),
    }
}

fn opt_str(params: &Value, key: &str) -> Result<Option<String>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(AppError::BadRequest(format!("参数 {key} 必须是字符串"))),
    }
}

fn opt_i16(params: &Value, key: &str) -> Result<Option<i16>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .and_then(|number| i16::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| AppError::BadRequest(format!("参数 {key} 必须是整数"))),
    }
}

fn opt_i32(params: &Value, key: &str) -> Result<Option<i32>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| AppError::BadRequest(format!("参数 {key} 必须是整数"))),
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
        .ok_or_else(|| AppError::BadRequest(format!("缺少参数 {key}")))
}

fn opt_id(params: &Value, key: &str) -> Result<Option<i64>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => id_value(value)
            .map(Some)
            .ok_or_else(|| AppError::BadRequest(format!("参数 {key} 必须是雪花 id"))),
    }
}

fn opt_ids(params: &Value, key: &str) -> Result<Vec<i64>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                id_value(item).ok_or_else(|| AppError::BadRequest(format!("参数 {key} 含非法 id")))
            })
            .collect(),
        _ => Err(AppError::BadRequest(format!("参数 {key} 必须是数组"))),
    }
}

fn opt_opt_ids(params: &Value, key: &str) -> Result<Option<Vec<i64>>, AppError> {
    match as_object(params)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(_)) => Ok(Some(opt_ids(params, key)?)),
        _ => Err(AppError::BadRequest(format!("参数 {key} 必须是数组"))),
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
            "list": [{"oldPassword": "y"}]
        });
        let redacted = redact_params(&params);
        assert_eq!(redacted["password"], "***");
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
    use crate::domain::ScopeCondition;
    use crate::infra::db::{PgStore, SystemChannel, test_db};
    use crate::service::tool_catalog;
    use serde_json::json;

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

        let gateway = ToolGateway {
            tools: &store,
            users: &store,
            roles: &store,
            menus: &store,
            depts: &store,
            posts: &store,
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
        assert!(matches!(missing, Err(AppError::Forbidden(ref m)) if m == "无权执行该操作"));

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
        assert!(matches!(denied, Err(AppError::Forbidden(ref m)) if m == "无权执行该操作"));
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
        assert!(matches!(disabled, Err(AppError::Forbidden(ref m)) if m == "无权执行该操作"));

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
            matches!(out_of_scope, Err(AppError::Forbidden(ref m)) if m == "无权操作该用户"),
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
}
