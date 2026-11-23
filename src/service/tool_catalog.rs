use serde_json::{Value, json};

use crate::domain::ToolSpec;

/// 代码注册表：以声明方式描述全部工具能力，启动时由系统通道对账入库。
///
/// 注册只描述能力，不产生任何授权；工具实现与入口在统一网关中挂接。
pub fn catalog() -> Vec<ToolSpec> {
    vec![
        tool(
            "user.create",
            "新增用户账号",
            json!({
                "type": "object",
                "properties": {
                    "userName": {"type": "string"},
                    "password": {"type": "string"},
                    "nickname": {"type": "string"},
                    "gender": {"type": "integer"},
                    "email": {"type": "string"},
                    "tel": {"type": "string"},
                    "remark": {"type": "string"},
                    "deptId": id_schema(),
                    "postId": id_schema(),
                    "roleIds": id_array_schema(),
                    "status": {"type": "integer"}
                },
                "required": ["userName", "password", "deptId", "postId"]
            }),
        ),
        tool(
            "user.update",
            "编辑用户信息",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "nickname": {"type": "string"},
                    "gender": {"type": "integer"},
                    "email": {"type": "string"},
                    "tel": {"type": "string"},
                    "remark": {"type": "string"},
                    "deptId": id_schema(),
                    "postId": id_schema(),
                    "roleIds": id_array_schema(),
                    "status": {"type": "integer"}
                },
                "required": ["id"]
            }),
        ),
        tool(
            "user.delete",
            "删除用户账号",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "menu.create",
            "新增菜单节点",
            json!({
                "type": "object",
                "properties": {
                    "pid": id_schema(),
                    "type": {"type": "string", "enum": ["dir", "menu", "button"]},
                    "name": {"type": "string"},
                    "title": {"type": "string"},
                    "path": {"type": "string"},
                    "componentPath": {"type": "string"},
                    "icon": {"type": "string"},
                    "order": {"type": "integer"},
                    "toolId": id_schema(),
                    "meta": {"type": "object"},
                    "status": {"type": "integer"}
                },
                "required": ["type", "name", "title"]
            }),
        ),
        tool(
            "menu.update",
            "编辑菜单节点",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "pid": id_schema(),
                    "name": {"type": "string"},
                    "title": {"type": "string"},
                    "path": {"type": "string"},
                    "componentPath": {"type": "string"},
                    "icon": {"type": "string"},
                    "order": {"type": "integer"},
                    "toolId": id_schema(),
                    "meta": {"type": "object"},
                    "status": {"type": "integer"}
                },
                "required": ["id", "type", "name", "title"]
            }),
        ),
        tool(
            "menu.delete",
            "删除菜单节点",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "user.reset_password",
            "重置用户登录密码",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "password": {"type": "string"}
                },
                "required": ["id", "password"]
            }),
        ),
        tool(
            "dept.create",
            "新增部门节点",
            json!({
                "type": "object",
                "properties": {
                    "pid": id_schema(),
                    "name": {"type": "string"},
                    "deptType": {"type": "string"},
                    "sort": {"type": "integer"},
                    "leader": {"type": "string"},
                    "status": {"type": "integer"}
                },
                "required": ["name", "deptType"]
            }),
        ),
        tool(
            "dept.update",
            "编辑部门节点",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "pid": id_schema(),
                    "name": {"type": "string"},
                    "deptType": {"type": "string"},
                    "sort": {"type": "integer"},
                    "leader": {"type": "string"},
                    "status": {"type": "integer"}
                },
                "required": ["id", "name", "deptType"]
            }),
        ),
        tool(
            "dept.delete",
            "删除部门节点",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "post.create",
            "新增岗位",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "description": {"type": "string"},
                    "sort": {"type": "integer"},
                    "status": {"type": "integer"}
                },
                "required": ["name", "description"]
            }),
        ),
        tool(
            "post.update",
            "编辑岗位",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "name": {"type": "string"},
                    "description": {"type": "string"},
                    "sort": {"type": "integer"},
                    "status": {"type": "integer"}
                },
                "required": ["id", "name", "description"]
            }),
        ),
        tool(
            "post.delete",
            "删除岗位",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "dict.type.create",
            "新增字典类型",
            json!({
                "type": "object",
                "properties": {
                    "code": {"type": "string"},
                    "name": {"type": "string"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["code", "name"]
            }),
        ),
        tool(
            "dict.type.update",
            "编辑字典类型",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "name": {"type": "string"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["id", "name"]
            }),
        ),
        tool(
            "dict.type.delete",
            "删除字典类型",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "dict.item.create",
            "新增字典项",
            json!({
                "type": "object",
                "properties": {
                    "typeId": id_schema(),
                    "label": {"type": "string"},
                    "value": {"type": "string"},
                    "sort": {"type": "integer"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["typeId", "label", "value"]
            }),
        ),
        tool(
            "dict.item.update",
            "编辑字典项",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "label": {"type": "string"},
                    "value": {"type": "string"},
                    "sort": {"type": "integer"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["id", "label", "value"]
            }),
        ),
        tool(
            "dict.item.delete",
            "删除字典项",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "role.create",
            "新增角色",
            json!({
                "type": "object",
                "properties": {
                    "code": {"type": "string"},
                    "name": {"type": "string"},
                    "dataScope": {"type": "string"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["code", "name"]
            }),
        ),
        tool(
            "role.update",
            "编辑角色",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "code": {"type": "string"},
                    "name": {"type": "string"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["id", "name"]
            }),
        ),
        tool(
            "role.delete",
            "删除角色",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "role.grant",
            "配置角色菜单与工具授权",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "menuIds": id_array_schema(),
                    "toolIds": id_array_schema()
                },
                "required": ["id"]
            }),
        ),
        tool(
            "role.data_scope",
            "配置角色数据范围",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "dataScope": {"type": "string"},
                    "deptIds": id_array_schema()
                },
                "required": ["id", "dataScope"]
            }),
        ),
        tool(
            "tool.list",
            "查询工具清单（按名称 / 暴露面 / 状态筛选）",
            json!({
                "type": "object",
                "properties": {
                    "keyword": {"type": "string"},
                    "exposure": {"type": "string", "enum": ["llm", "api", "both"]},
                    "status": {"type": "string", "enum": ["registered", "disabled"]}
                }
            }),
        ),
        tool(
            "tool.status",
            "启停工具",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "status": {"type": "string", "enum": ["registered", "disabled"]}
                },
                "required": ["id", "status"]
            }),
        ),
        tool(
            "tool.delete",
            "删除已停用且无按钮引用的工具",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "tool.test",
            "在线调用测试指定工具",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "params": {"type": "object"}
                },
                "required": ["name"]
            }),
        ),
    ]
}

/// 雪花 id 入参：兼容数字与数字字符串（JSON 中大整数用字符串传递）。
fn id_schema() -> Value {
    json!({"oneOf": [{"type": "integer"}, {"type": "string"}]})
}

fn id_array_schema() -> Value {
    json!({
        "type": "array",
        "items": id_schema()
    })
}

fn tool(name: &str, description: &str, input_schema: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
        output_schema: None,
        exposure: "api".to_string(),
        route: None,
        version: "0.1.0".to_string(),
        super_only: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_names_are_unique_and_stable() {
        let tools = catalog();
        let mut names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), tools.len(), "工具名必须唯一");
        assert!(tools.iter().all(|tool| tool.name.contains('.')));
    }

    #[test]
    fn every_schema_is_an_object() {
        for tool in catalog() {
            assert_eq!(
                tool.input_schema.get("type").and_then(Value::as_str),
                Some("object"),
                "工具 {} 的入参 schema 必须是对象",
                tool.name
            );
        }
    }
}
