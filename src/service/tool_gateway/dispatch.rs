//! 统一工具网关的分发实现。
//!
//! 按工具名首段路由到各域，域内再做精确匹配；避免单一巨型 `match`。
//! 所有分支只依赖服务与仓储接口，不接触连接池。

use serde_json::{Value, json};

use crate::domain::{
    ConfigPageQuery, FilePageQuery, FinVoucherQuery, LoginLogQuery, OperLogQuery, PromptQuery,
    ToolPageQuery, ToolQuery, UserPageQuery,
};
use crate::error::AppError;
use crate::service::access::CallerContext;
use crate::service::config::{
    ConfigDraft, ConfigEditDraft, ConfigService, config_json, config_page_json,
};
use crate::service::dept::DeptService;
use crate::service::dict::DictService;
use crate::service::file::{
    FileService, file_json, file_page_json, file_text_created_json, file_text_json,
};
use crate::service::finance::{
    FinanceService, account_json, budget_json, dept_report_bundle_json, voucher_json,
    voucher_page_json,
};
use crate::service::knowledge_search::{KnowledgeSearchService, search_result_json};
use crate::service::menu::MenuService;
use crate::service::post::PostService;
use crate::service::role::{
    DEFAULT_VISIBILITY_SCOPE, RoleConfigDraft, RoleDraft, RoleEditDraft, RoleService,
};
use crate::service::storage_admin::{StorageService, setting_json, storage_json};
use crate::service::tool_admin::{TOOL_TEST, ToolAdminService, tool_json, tool_page_json};
use crate::service::user::{UserCreateDraft, UserEditDraft, UserListItem, UserService};
use crate::service::util;
use crate::service::view;
use crate::utils::id_json;
use crate::utils::time::unix_millis;

use super::{
    ToolGateway, dept_draft, dict_item_draft, dict_type_draft, menu_draft, opt_i16, opt_i32,
    opt_id, opt_ids, opt_opt_ids, opt_str, post_draft, required_id, required_str, storage_draft,
};

/// 已注册但未挂接实现的工具统一返回内部错误。
fn unmapped(name: &str) -> AppError {
    AppError::Internal(anyhow::anyhow!("工具 {name} 已注册但未挂接实现"))
}

impl ToolGateway<'_> {
    /// 工具实现入口：按工具名首段路由到域分发。
    pub(super) async fn dispatch(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name.split('.').next().unwrap_or_default() {
            "user" => self.dispatch_user(caller, name, params).await,
            "post" => self.dispatch_post(caller, name, params).await,
            "menu" => self.dispatch_menu(caller, name, params).await,
            "dept" => self.dispatch_dept(caller, name, params).await,
            "dict" => self.dispatch_dict(caller, name, params).await,
            "role" => self.dispatch_role(caller, name, params).await,
            "tool" => self.dispatch_tool(caller, name, params).await,
            "log" => self.dispatch_log(caller, name, params).await,
            "file" => self.dispatch_file(caller, name, params).await,
            "storage" => self.dispatch_storage(caller, name, params).await,
            "config" => self.dispatch_config(caller, name, params).await,
            "finance" => self.dispatch_finance(caller, name, params).await,
            "kb" => self.dispatch_kb(caller, name, params).await,
            "prompt" => self.dispatch_prompt(caller, name, params).await,
            "util" => util::compute(params),
            "online" => Err(AppError::bad_request(
                "tool.online_use_dedicated_api",
                "在线用户工具请使用 /system/online 专用接口",
            )),
            _ => Err(unmapped(name)),
        }
    }

    /// 用户域：增删改、重置密码与查询。
    async fn dispatch_user(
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
            "user.reset_password" => {
                let id = required_id(params, "id")?;
                let password = required_str(params, "password")?;
                UserService::new(self.users, self.roles, self.tools, self.depts, self.posts)
                    .reset_password(caller, id, &password)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "user.list" => {
                let query = UserPageQuery {
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                    keyword: opt_str(params, "keyword")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    status: opt_i16(params, "status")?,
                    dept_ids: None,
                };
                let page =
                    UserService::new(self.users, self.roles, self.tools, self.depts, self.posts)
                        .page(caller, query, opt_id(params, "deptId")?)
                        .await?;
                Ok(view::user_page_json(page))
            }
            "user.get" => {
                let item =
                    UserService::new(self.users, self.roles, self.tools, self.depts, self.posts)
                        .get(caller, required_id(params, "id")?)
                        .await?;
                Ok(view::user_item_json(&item))
            }
            // 本人信息：只读调用者自身记录，不受数据范围收窄；工具授权已由网关判定。
            "user.me" => {
                let user = self
                    .users
                    .find_by_id(caller.user_id)
                    .await?
                    .ok_or_else(|| AppError::not_found("user.not_found", "用户不存在"))?;
                let roles = self.roles.roles_of_users(&[user.id]).await?;
                let dept_name = self.depts.find(user.dept_id).await?.map(|dept| dept.name);
                let post_name = match user.post_id {
                    Some(post_id) => self.posts.find(post_id).await?.map(|post| post.name),
                    None => None,
                };
                Ok(view::user_item_json(&UserListItem {
                    user,
                    dept_name,
                    post_name,
                    roles,
                }))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 岗位域：增删改与查询。
    async fn dispatch_post(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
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
            "post.list" => {
                let posts = PostService::new(self.posts, self.tools)
                    .list(caller)
                    .await?;
                Ok(Value::Array(posts.iter().map(view::post_json).collect()))
            }
            "post.get" => {
                let post = PostService::new(self.posts, self.tools)
                    .get(caller, required_id(params, "id")?)
                    .await?;
                Ok(view::post_json(&post))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 菜单域：增删改与查询。
    async fn dispatch_menu(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "menu.create" => {
                let draft = menu_draft(params)?;
                let menu = MenuService::new(self.menus, self.tools)
                    .create(caller, &draft)
                    .await?;
                Ok(json!({ "id": id_json::id_text(menu.id) }))
            }
            "menu.update" => {
                let id = required_id(params, "id")?;
                let draft = menu_draft(params)?;
                let menu = MenuService::new(self.menus, self.tools)
                    .update(caller, id, &draft)
                    .await?;
                Ok(json!({ "id": id_json::id_text(menu.id) }))
            }
            "menu.delete" => {
                let id = required_id(params, "id")?;
                MenuService::new(self.menus, self.tools)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "menu.list" => {
                let menus = MenuService::new(self.menus, self.tools)
                    .list(caller)
                    .await?;
                Ok(Value::Array(menus.iter().map(view::menu_json).collect()))
            }
            "menu.get" => {
                let menu = MenuService::new(self.menus, self.tools)
                    .get(caller, required_id(params, "id")?)
                    .await?;
                Ok(view::menu_json(&menu))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 部门域：增删改与查询。
    async fn dispatch_dept(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "dept.create" => {
                let draft = dept_draft(params)?;
                let dept = DeptService::new(self.depts, self.tools)
                    .create(caller, &draft)
                    .await?;
                Ok(json!({ "id": id_json::id_text(dept.id) }))
            }
            "dept.update" => {
                let id = required_id(params, "id")?;
                let draft = dept_draft(params)?;
                DeptService::new(self.depts, self.tools)
                    .update(caller, id, &draft)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "dept.delete" => {
                let id = required_id(params, "id")?;
                DeptService::new(self.depts, self.tools)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "dept.list" => {
                let nodes = DeptService::new(self.depts, self.tools)
                    .tree(caller)
                    .await?;
                Ok(Value::Array(
                    nodes.iter().map(view::dept_node_json).collect(),
                ))
            }
            "dept.get" => {
                let dept = DeptService::new(self.depts, self.tools)
                    .get(caller, required_id(params, "id")?)
                    .await?;
                Ok(view::dept_json(&dept))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 字典域：类型与字典项的增删改查。
    async fn dispatch_dict(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "dict.type.create" => {
                let draft = dict_type_draft(params)?;
                let entry = DictService::new(self.dicts, self.tools)
                    .create_type(caller, &draft)
                    .await?;
                Ok(view::dict_type_json(&entry))
            }
            "dict.type.update" => {
                let id = required_id(params, "id")?;
                let draft = dict_type_draft(params)?;
                let entry = DictService::new(self.dicts, self.tools)
                    .update_type(caller, id, &draft)
                    .await?;
                Ok(view::dict_type_json(&entry))
            }
            "dict.type.delete" => {
                let id = required_id(params, "id")?;
                DictService::new(self.dicts, self.tools)
                    .delete_type(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "dict.item.create" => {
                let draft = dict_item_draft(params)?;
                let item = DictService::new(self.dicts, self.tools)
                    .create_item(caller, &draft)
                    .await?;
                Ok(view::dict_item_json(&item))
            }
            "dict.item.update" => {
                let id = required_id(params, "id")?;
                let draft = dict_item_draft(params)?;
                let item = DictService::new(self.dicts, self.tools)
                    .update_item(caller, id, &draft)
                    .await?;
                Ok(view::dict_item_json(&item))
            }
            "dict.item.delete" => {
                let id = required_id(params, "id")?;
                DictService::new(self.dicts, self.tools)
                    .delete_item(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "dict.type.list" => {
                let types = DictService::new(self.dicts, self.tools)
                    .list_types(caller)
                    .await?;
                Ok(Value::Array(
                    types.iter().map(view::dict_type_json).collect(),
                ))
            }
            "dict.type.get" => {
                let entry = DictService::new(self.dicts, self.tools)
                    .get_type(caller, required_id(params, "id")?)
                    .await?;
                Ok(view::dict_type_json(&entry))
            }
            "dict.item.list" => {
                let service = DictService::new(self.dicts, self.tools);
                let code = opt_str(params, "code")?
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty());
                let items = match (code, opt_id(params, "typeId")?) {
                    (Some(code), _) => service.list_by_code(Some(&code)).await?,
                    (None, Some(type_id)) => service.list_items(caller, type_id).await?,
                    (None, None) => {
                        return Err(AppError::bad_request(
                            "dict.selector_required",
                            "请提供 code 或 typeId",
                        ));
                    }
                };
                Ok(Value::Array(
                    items.iter().map(view::dict_item_json).collect(),
                ))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 角色域：增删改、授权、数据范围与查询。
    async fn dispatch_role(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "role.create" => {
                let draft = RoleDraft {
                    code: required_str(params, "code")?,
                    name: required_str(params, "name")?,
                    data_scope: opt_str(params, "dataScope")?.unwrap_or_else(|| "self".to_string()),
                    visibility_scope: opt_str(params, "visibilityScope")?
                        .unwrap_or_else(|| DEFAULT_VISIBILITY_SCOPE.to_string()),
                    status: opt_i16(params, "status")?.unwrap_or(1),
                    remark: opt_str(params, "remark")?,
                };
                let role = RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .create(caller, &draft, &RoleConfigDraft::default())
                    .await?;
                Ok(view::role_json(&role))
            }
            "role.update" => {
                let id = required_id(params, "id")?;
                let draft = RoleEditDraft {
                    code: required_str(params, "code")?,
                    name: required_str(params, "name")?,
                    visibility_scope: opt_str(params, "visibilityScope")?
                        .unwrap_or_else(|| DEFAULT_VISIBILITY_SCOPE.to_string()),
                    status: opt_i16(params, "status")?.unwrap_or(1),
                    remark: opt_str(params, "remark")?,
                };
                let role = RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .update(caller, id, &draft, &RoleConfigDraft::default())
                    .await?;
                Ok(view::role_json(&role))
            }
            "role.delete" => {
                let id = required_id(params, "id")?;
                RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "role.grant" => {
                let id = required_id(params, "id")?;
                RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .replace_grants(
                        caller,
                        id,
                        &opt_ids(params, "menuIds")?,
                        &opt_ids(params, "toolIds")?,
                    )
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "role.data_scope" => {
                let id = required_id(params, "id")?;
                let data_scope = required_str(params, "dataScope")?;
                let role = RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .save_data_scope(caller, id, &data_scope, &opt_ids(params, "deptIds")?)
                    .await?;
                Ok(view::role_json(&role))
            }
            "role.list" => {
                let views = RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .list(caller)
                    .await?;
                Ok(Value::Array(
                    views.iter().map(view::role_view_json).collect(),
                ))
            }
            "role.get" => {
                let role_view = RoleService::new(self.roles, self.menus, self.tools, self.depts)
                    .get(caller, required_id(params, "id")?)
                    .await?;
                Ok(view::role_view_json(&role_view))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 工具域：清单、详情、启停、删除与在线测试。
    async fn dispatch_tool(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "tool.list" => {
                let query = ToolPageQuery {
                    filter: ToolQuery {
                        keyword: opt_str(params, "keyword")?,
                        exposure: opt_str(params, "exposure")?,
                        status: opt_str(params, "status")?,
                    },
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                };
                let page = ToolAdminService::new(self.tools, self.menus)
                    .list(caller, &query)
                    .await?;
                Ok(tool_page_json(&page))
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
                    return Err(AppError::bad_request(
                        "tool.cannot_call_self",
                        "不能通过工具测试调用自身",
                    ));
                }
                let inner = params
                    .get("params")
                    .filter(|value| !value.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                Box::pin(self.invoke(caller, &target, &inner)).await
            }
            "tool.get" => {
                let tool = self
                    .tools
                    .find_tool(required_id(params, "id")?)
                    .await?
                    .ok_or_else(|| AppError::not_found("tool.not_found", "工具不存在"))?;
                Ok(tool_json(&tool))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 日志域：登录日志与操作日志查询。
    async fn dispatch_log(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "log.login.list" => {
                let query = LoginLogQuery {
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                    user_name: opt_str(params, "userName")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    status: opt_i16(params, "status")?,
                };
                let page = self.logs.login_logs(&query, &caller.scope).await?;
                Ok(json!({
                    "total": page.total,
                    "list": page.list.iter().map(|log| json!({
                        "id": id_json::id_text(log.id),
                        "userId": log.user_id.map(id_json::id_text),
                        "userName": log.user_name,
                        "deptId": log.dept_id.map(id_json::id_text),
                        "ip": log.ip,
                        "userAgent": log.user_agent,
                        "status": log.status,
                        "message": log.message,
                        "loginTime": unix_millis(log.login_time),
                    })).collect::<Vec<Value>>(),
                }))
            }
            "log.oper.list" => {
                let query = OperLogQuery {
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                    operator_id: opt_id(params, "operatorId")?,
                    module: opt_str(params, "module")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    action: opt_str(params, "action")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                };
                let page = self.logs.oper_logs(&query, &caller.scope).await?;
                Ok(json!({
                    "total": page.total,
                    "list": page.list.iter().map(|log| json!({
                        "id": id_json::id_text(log.id),
                        "userId": log.user_id.map(id_json::id_text),
                        "deptId": log.dept_id.map(id_json::id_text),
                        "module": log.module,
                        "action": log.action,
                        "method": log.method,
                        "path": log.path,
                        "params": log.params,
                        "result": log.result,
                        "costMs": log.cost_ms,
                        "operTime": unix_millis(log.oper_time),
                    })).collect::<Vec<Value>>(),
                }))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 文件域：上传提示、列表、详情与删除。
    async fn dispatch_file(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "file.upload" => Err(AppError::bad_request(
                "file.upload_use_endpoint",
                "文件上传请使用 POST /api/v1/system/files（multipart）",
            )),
            "file.list" => {
                let query = FilePageQuery {
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                    keyword: opt_str(params, "keyword")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    storage_id: opt_id(params, "storageId")?,
                    mime: opt_str(params, "mime")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                };
                let (total, views) = FileService::new(
                    self.files,
                    self.storages,
                    self.tools,
                    self.file_refs,
                    self.storage_policy,
                )
                .page(caller, query)
                .await?;
                Ok(file_page_json(total, &views))
            }
            "file.get" => {
                let view = FileService::new(
                    self.files,
                    self.storages,
                    self.tools,
                    self.file_refs,
                    self.storage_policy,
                )
                .get(caller, required_id(params, "id")?)
                .await?;
                Ok(file_json(&view))
            }
            "file.read" => {
                let offset = opt_i32(params, "offset")?.map(|value| value.max(0) as usize);
                let limit = opt_i32(params, "limit")?.map(|value| value.max(1) as usize);
                let text = FileService::new(
                    self.files,
                    self.storages,
                    self.tools,
                    self.file_refs,
                    self.storage_policy,
                )
                .read_text(caller, required_id(params, "id")?, offset, limit)
                .await?;
                Ok(file_text_json(&text))
            }
            "file.text.create" => {
                let name = required_str(params, "name")?;
                let content = required_str(params, "content")?;
                let mime = opt_str(params, "mime")?;
                let view = FileService::new(
                    self.files,
                    self.storages,
                    self.tools,
                    self.file_refs,
                    self.storage_policy,
                )
                .create_text(
                    caller,
                    &name,
                    &content,
                    mime.as_deref(),
                    opt_id(params, "storageId")?,
                )
                .await?;
                Ok(file_text_created_json(&view))
            }
            "file.delete" => {
                let id = required_id(params, "id")?;
                FileService::new(
                    self.files,
                    self.storages,
                    self.tools,
                    self.file_refs,
                    self.storage_policy,
                )
                .delete(caller, id)
                .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 存储域：连接配置的增删改查、默认连接与联通测试。
    async fn dispatch_storage(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "storage.list" => {
                let storages = StorageService::new(self.storages, self.tools, self.storage_policy)
                    .list(caller)
                    .await?;
                Ok(Value::Array(storages.iter().map(storage_json).collect()))
            }
            "storage.get" => {
                let storage = StorageService::new(self.storages, self.tools, self.storage_policy)
                    .get(caller, required_id(params, "id")?)
                    .await?;
                Ok(storage_json(&storage))
            }
            "storage.create" => {
                let draft = storage_draft(params)?;
                let storage = StorageService::new(self.storages, self.tools, self.storage_policy)
                    .create(caller, &draft)
                    .await?;
                Ok(storage_json(&storage))
            }
            "storage.update" => {
                let id = required_id(params, "id")?;
                let draft = storage_draft(params)?;
                let storage = StorageService::new(self.storages, self.tools, self.storage_policy)
                    .update(caller, id, &draft)
                    .await?;
                Ok(storage_json(&storage))
            }
            "storage.delete" => {
                let id = required_id(params, "id")?;
                StorageService::new(self.storages, self.tools, self.storage_policy)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            "storage.set_default" => {
                let storage = StorageService::new(self.storages, self.tools, self.storage_policy)
                    .set_default(caller, required_id(params, "id")?)
                    .await?;
                Ok(storage_json(&storage))
            }
            "storage.test" => {
                StorageService::new(self.storages, self.tools, self.storage_policy)
                    .test(caller, required_id(params, "id")?)
                    .await?;
                Ok(json!({ "ok": true }))
            }
            "storage.settings.update" => {
                let max_upload_mb = opt_i32(params, "maxUploadMb")?.ok_or_else(|| {
                    AppError::bad_request("tool.missing_input", "缺少参数 maxUploadMb")
                })? as i64;
                let setting = StorageService::new(self.storages, self.tools, self.storage_policy)
                    .save_settings(caller, max_upload_mb)
                    .await?;
                Ok(setting_json(&setting))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 配置参数域：分页、按 key 读取与维护。
    async fn dispatch_config(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "config.list" => {
                let query = ConfigPageQuery {
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                    keyword: opt_str(params, "keyword")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    status: opt_i16(params, "status")?,
                };
                let page = ConfigService::new(self.configs, self.tools, self.cache)
                    .page(caller, &query)
                    .await?;
                Ok(config_page_json(&page))
            }
            "config.get" => {
                let item = ConfigService::new(self.configs, self.tools, self.cache)
                    .get_by_key(caller, &required_str(params, "key")?)
                    .await?;
                Ok(config_json(&item))
            }
            "config.create" => {
                let draft = ConfigDraft {
                    key: required_str(params, "key")?,
                    name: required_str(params, "name")?,
                    value: opt_str(params, "value")?.unwrap_or_default(),
                    remark: opt_str(params, "remark")?,
                    status: opt_i16(params, "status")?.unwrap_or(1),
                };
                let item = ConfigService::new(self.configs, self.tools, self.cache)
                    .create(caller, &draft)
                    .await?;
                Ok(config_json(&item))
            }
            "config.update" => {
                let id = required_id(params, "id")?;
                let draft = ConfigEditDraft {
                    name: required_str(params, "name")?,
                    value: opt_str(params, "value")?.unwrap_or_default(),
                    remark: opt_str(params, "remark")?,
                    status: opt_i16(params, "status")?.unwrap_or(1),
                };
                let item = ConfigService::new(self.configs, self.tools, self.cache)
                    .update(caller, id, &draft)
                    .await?;
                Ok(config_json(&item))
            }
            "config.delete" => {
                let id = required_id(params, "id")?;
                ConfigService::new(self.configs, self.tools, self.cache)
                    .delete(caller, id)
                    .await?;
                Ok(json!({ "id": id_json::id_text(id) }))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 财务域：科目、凭证、预算与部门财务汇总。
    async fn dispatch_finance(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        let service = FinanceService::new(self.finance, self.tools);
        match name {
            "finance.account.list" => {
                let accounts = service.accounts(caller).await?;
                Ok(json!({
                    "list": accounts.iter().map(account_json).collect::<Vec<Value>>(),
                }))
            }
            "finance.voucher.list" => {
                let query = FinVoucherQuery {
                    page: opt_i32(params, "page")?.unwrap_or(1).max(1) as i64,
                    page_size: opt_i32(params, "pageSize")?.unwrap_or(10).clamp(1, 100) as i64,
                    period: opt_str(params, "period")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    dept_id: opt_id(params, "deptId")?,
                    category: opt_str(params, "category")?
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                };
                let page = service.vouchers(caller, &query).await?;
                Ok(voucher_page_json(&page))
            }
            "finance.voucher.get" => {
                let voucher = service.voucher(caller, required_id(params, "id")?).await?;
                Ok(voucher_json(&voucher))
            }
            "finance.budget.list" => {
                let period = opt_str(params, "period")?;
                let budgets = service
                    .budgets(caller, period.as_deref(), opt_id(params, "deptId")?)
                    .await?;
                Ok(json!({
                    "list": budgets.iter().map(budget_json).collect::<Vec<Value>>(),
                }))
            }
            "finance.report.dept_summary" => {
                let period = opt_str(params, "period")?;
                let bundle = service
                    .dept_report(caller, period.as_deref(), opt_id(params, "deptId")?)
                    .await?;
                Ok(dept_report_bundle_json(&bundle))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 知识库域：只挂接检索入口，管理类 kb 工具走专用 REST 接口。
    async fn dispatch_kb(
        &self,
        caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "kb.search" | "kb.ask" => {
                let query = required_str(params, "query")?;
                let space_ids = opt_ids(params, "spaceIds")?;
                let limit = opt_i32(params, "limit")?.map(i64::from).unwrap_or(8);
                let service = KnowledgeSearchService::new(self.knowledge, self.roles, self.tools)
                    .with_embedder(self.kb_embedder)
                    .with_retrieval(self.kb_retrieval, self.kb_min_similarity);
                let result = service
                    .search(
                        caller,
                        &query,
                        (!space_ids.is_empty()).then_some(space_ids),
                        limit,
                        None,
                        name,
                    )
                    .await?;
                Ok(search_result_json(&result))
            }
            _ => Err(unmapped(name)),
        }
    }

    /// 提示词域：只读检索，供大模型定位可复用提示词；管理写操作走专用 REST 接口。
    async fn dispatch_prompt(
        &self,
        _caller: &CallerContext,
        name: &str,
        params: &Value,
    ) -> Result<Value, AppError> {
        match name {
            "prompt.search" => {
                let limit = opt_i32(params, "limit")?.unwrap_or(10).clamp(1, 20);
                let prompts = self
                    .prompts
                    .list(&PromptQuery {
                        keyword: opt_str(params, "keyword")?,
                        status: opt_i16(params, "status")?,
                    })
                    .await?;
                let total = prompts.len();
                let items: Vec<Value> = prompts
                    .iter()
                    .take(limit as usize)
                    .map(view::prompt_search_json)
                    .collect();
                Ok(json!({
                    "total": total,
                    "returned": items.len(),
                    "items": items,
                }))
            }
            _ => Err(unmapped(name)),
        }
    }
}
