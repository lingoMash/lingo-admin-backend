//! 跨出口响应视图序列化。
//!
//! HTTP 处理器与统一工具网关面向同一实体时，复用本模块的字段映射，
//! 避免同一 DTO 在两处各写一份 JSON 而出现漂移。

use serde_json::{Value, json};

use crate::domain::{
    Dept, DictItem, DictType, Menu, Post, Prompt, PromptEvalReport, PromptVersion, Role, User,
};
use crate::service::dept::DeptNode;
use crate::service::role::RoleView;
use crate::service::user::{UserListItem, UserPageView};
use crate::utils::{id_json, time::unix_millis};

/// 角色简要 JSON（用户所属角色）。
pub fn role_brief_json(id: i64, code: &str, name: &str) -> Value {
    json!({
        "id": id_json::id_text(id),
        "code": code,
        "name": name,
    })
}

/// 用户对外 JSON 白名单：不含密码哈希等内部字段。
pub fn user_json(
    user: &User,
    dept_name: Option<&str>,
    post_name: Option<&str>,
    roles: Vec<Value>,
) -> Value {
    json!({
        "id": id_json::id_text(user.id),
        "deptId": id_json::id_text(user.dept_id),
        "deptName": dept_name,
        "postId": id_json::opt_id_text(user.post_id),
        "postName": post_name,
        "userName": user.user_name,
        "nickname": user.nickname,
        "avatar": user.avatar,
        "gender": user.gender,
        "email": user.email,
        "tel": user.tel,
        "status": user.status,
        "remark": user.remark,
        "roles": roles,
        "createdAt": unix_millis(user.create_time),
        "updatedAt": unix_millis(user.update_time),
    })
}

/// 用户列表项 JSON：在用户基础字段上补齐部门名称、岗位名称与角色。
pub fn user_item_json(item: &UserListItem) -> Value {
    let roles = item
        .roles
        .iter()
        .map(|role| role_brief_json(role.role_id, &role.role_code, &role.role_name))
        .collect();
    user_json(
        &item.user,
        item.dept_name.as_deref(),
        item.post_name.as_deref(),
        roles,
    )
}

/// 用户分页 JSON。
pub fn user_page_json(view: UserPageView) -> Value {
    json!({
        "total": view.total,
        "list": view.list.iter().map(user_item_json).collect::<Vec<Value>>(),
    })
}

/// 角色基础 JSON。
pub fn role_json(role: &Role) -> Value {
    json!({
        "id": id_json::id_text(role.id),
        "code": role.code,
        "name": role.name,
        "dataScope": role.data_scope,
        "ownerDeptId": id_json::opt_id_text(role.owner_dept_id),
        "visibilityScope": role.visibility_scope,
        "status": role.status,
        "remark": role.remark,
        "createdAt": unix_millis(role.created_at),
        "updatedAt": unix_millis(role.updated_at),
    })
}

/// 角色列表项 JSON：基础字段 + 授权数量 + 可编辑标记。
pub fn role_view_json(view: &RoleView) -> Value {
    let mut value = role_json(&view.role);
    if let Value::Object(map) = &mut value {
        map.insert("menuCount".to_string(), json!(view.menu_count));
        map.insert("toolCount".to_string(), json!(view.tool_count));
        map.insert("editable".to_string(), json!(view.editable));
    }
    value
}

/// 部门基础 JSON。
pub fn dept_json(dept: &Dept) -> Value {
    json!({
        "id": id_json::id_text(dept.id),
        "pid": id_json::opt_id_text(dept.pid),
        "name": dept.name,
        "deptType": dept.dept_type,
        "sort": dept.sort,
        "leader": dept.leader,
        "status": dept.status,
        "userCount": dept.user_count,
        "createdAt": unix_millis(dept.created_at),
        "updatedAt": unix_millis(dept.updated_at),
    })
}

/// 部门树节点 JSON：基础字段 + 递归子节点。
pub fn dept_node_json(node: &DeptNode) -> Value {
    let mut value = dept_json(&node.dept);
    if let Value::Object(map) = &mut value {
        map.insert(
            "children".to_string(),
            Value::Array(node.children.iter().map(dept_node_json).collect()),
        );
    }
    value
}

/// 岗位 JSON。
pub fn post_json(post: &Post) -> Value {
    json!({
        "id": id_json::id_text(post.id),
        "name": post.name,
        "description": post.description,
        "sort": post.sort,
        "status": post.status,
        "createdAt": unix_millis(post.created_at),
        "updatedAt": unix_millis(post.updated_at),
    })
}

/// 菜单节点 JSON（工具网关读取用：仅基础字段）。
pub fn menu_json(menu: &Menu) -> Value {
    json!({
        "id": id_json::id_text(menu.id),
        "pid": id_json::opt_id_text(menu.pid),
        "type": menu.kind,
        "name": menu.name,
        "title": menu.title,
        "path": menu.path,
        "componentPath": menu.component_path,
        "icon": menu.icon,
        "sort": menu.sort,
        "toolId": id_json::opt_id_text(menu.tool_id),
        "meta": menu.meta,
        "status": menu.status,
    })
}

/// 菜单管理端 JSON：基础字段 + 前端导航所需的派生字段。
pub fn menu_nav_json(menu: &Menu) -> Value {
    let mut value = menu_json(menu);
    if let Value::Object(map) = &mut value {
        map.insert(
            "menuType".to_string(),
            json!(if menu.kind == "dir" { "dir" } else { "page" }),
        );
        map.insert("order".to_string(), json!(menu.sort));
        map.insert("requiresAuth".to_string(), json!(true));
    }
    value
}

/// 字典类型 JSON。
pub fn dict_type_json(entry: &DictType) -> Value {
    json!({
        "id": id_json::id_text(entry.id),
        "code": entry.code,
        "name": entry.name,
        "status": entry.status,
        "remark": entry.remark,
        "itemCount": entry.item_count,
        "createdAt": unix_millis(entry.created_at),
        "updatedAt": unix_millis(entry.updated_at),
    })
}

/// 字典项 JSON。
pub fn dict_item_json(item: &DictItem) -> Value {
    json!({
        "id": id_json::id_text(item.id),
        "typeId": id_json::id_text(item.type_id),
        "label": item.label,
        "value": item.value,
        "sort": item.sort,
        "status": item.status,
        "remark": item.remark,
        "createdAt": unix_millis(item.created_at),
        "updatedAt": unix_millis(item.updated_at),
    })
}

/// 提示词列表项 JSON：正文只给摘要，避免列表体积过大。
pub fn prompt_summary_json(prompt: &Prompt) -> Value {
    json!({
        "id": id_json::id_text(prompt.id),
        "code": prompt.code,
        "name": prompt.name,
        "description": prompt.description,
        "systemSummary": summarize(&prompt.system_content),
        "userSummary": summarize(&prompt.user_content),
        "customVariableCount": prompt.custom_variables.len(),
        "postId": id_json::opt_id_text(prompt.post_id),
        "toolWhitelist": prompt.tool_whitelist,
        "hasOutputSchema": prompt.output_schema.is_some(),
        "toolMode": prompt.tool_mode.as_str(),
        "releaseVersionNo": prompt.release_version_no,
        "releasePercent": prompt.release_percent,
        "status": prompt.status,
        "isDefault": prompt.is_default,
        "versionNo": prompt.version_no,
        "updatedBy": id_json::opt_id_text(prompt.updated_by),
        "createdAt": unix_millis(prompt.created_at),
        "updatedAt": unix_millis(prompt.updated_at),
    })
}

/// 提示词检索结果 JSON：面向大模型的精简投影，只保留定位信息与摘要。
pub fn prompt_search_json(prompt: &Prompt) -> Value {
    json!({
        "id": id_json::id_text(prompt.id),
        "code": prompt.code,
        "name": prompt.name,
        "description": prompt.description,
        "status": prompt.status,
        "isDefault": prompt.is_default,
        "postId": id_json::opt_id_text(prompt.post_id),
        "versionNo": prompt.version_no,
        "systemSummary": summarize(&prompt.system_content),
        "userSummary": summarize(&prompt.user_content),
        "updatedAt": unix_millis(prompt.updated_at),
    })
}

/// 提示词详情 JSON：正文与自定义变量全量返回。
pub fn prompt_json(prompt: &Prompt) -> Value {
    json!({
        "id": id_json::id_text(prompt.id),
        "code": prompt.code,
        "name": prompt.name,
        "description": prompt.description,
        "systemContent": prompt.system_content,
        "userContent": prompt.user_content,
        "customVariables": prompt.custom_variables,
        "postId": id_json::opt_id_text(prompt.post_id),
        "toolWhitelist": prompt.tool_whitelist,
        "outputSchema": prompt.output_schema,
        "toolMode": prompt.tool_mode.as_str(),
        "releaseVersionNo": prompt.release_version_no,
        "releaseBaselineVersionNo": prompt.release_baseline_version_no,
        "releasePercent": prompt.release_percent,
        "status": prompt.status,
        "isDefault": prompt.is_default,
        "versionNo": prompt.version_no,
        "createdBy": id_json::opt_id_text(prompt.created_by),
        "updatedBy": id_json::opt_id_text(prompt.updated_by),
        "createdAt": unix_millis(prompt.created_at),
        "updatedAt": unix_millis(prompt.updated_at),
    })
}

/// 提示词草稿 JSON：与新增 / 编辑入参同构，供前端直接回填。
pub fn prompt_draft_json(draft: &crate::domain::PromptDraft) -> Value {
    json!({
        "code": draft.code,
        "name": draft.name,
        "description": draft.description,
        "systemContent": draft.system_content,
        "userContent": draft.user_content,
        "customVariables": draft.custom_variables,
        "postId": id_json::opt_id_text(draft.post_id),
        "toolWhitelist": draft.tool_whitelist,
        "outputSchema": draft.output_schema,
        "toolMode": draft.tool_mode.as_str(),
        "status": draft.status,
    })
}

/// 提示词版本 JSON。
pub fn prompt_version_json(version: &PromptVersion) -> Value {
    json!({
        "id": id_json::id_text(version.id),
        "promptId": id_json::id_text(version.prompt_id),
        "versionNo": version.version_no,
        "action": version.action.as_str(),
        "snapshot": version.snapshot,
        "operatorUserId": id_json::opt_id_text(version.operator_user_id),
        "remark": version.remark,
        "createdAt": unix_millis(version.created_at),
    })
}

/// 评测报告 JSON。
pub fn prompt_eval_json(report: &PromptEvalReport) -> Value {
    json!({
        "id": id_json::id_text(report.id),
        "promptId": id_json::id_text(report.prompt_id),
        "promptVersionId": id_json::id_text(report.prompt_version_id),
        "versionNo": report.version_no,
        "status": report.status,
        "total": report.total,
        "passed": report.passed,
        "passRate": report.pass_rate,
        "baselinePassRate": report.baseline_pass_rate,
        "inputTokens": report.input_tokens,
        "outputTokens": report.output_tokens,
        "costMicros": report.cost_micros,
        "provider": report.provider,
        "model": report.model,
        "report": report.report,
        "createdBy": id_json::opt_id_text(report.created_by),
        "createdAt": unix_millis(report.created_at),
    })
}

/// 正文摘要：换行压成空格并截断到 80 字。
fn summarize(content: &str) -> String {
    let single_line = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut summary: String = single_line.chars().take(80).collect();
    if single_line.chars().count() > 80 {
        summary.push('…');
    }
    summary
}
