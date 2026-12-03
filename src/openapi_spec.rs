//! OpenAPI 契约单一源。
//!
//! 路由表是全量 API 路径与方法的唯一清单：`document()` 由该表生成 OpenAPI 3.1 文档，
//! `router_routes_are_documented` 测试解析 `router.rs` 并校验两边完全一致。
//! 新增接口时先在此登记，再在 `router.rs` 注册；CI 会导出 `openapi.json` 并校验前端类型未漂移。

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

/// 单条 API 路由。
pub struct Route {
    /// HTTP 方法（大写）
    pub method: &'static str,
    /// 相对路径；不含 `/api/v1` 前缀
    pub path: &'static str,
}

macro_rules! routes {
    ($( $method:ident $path:literal ),* $(,)?) => {
        &[ $( Route { method: stringify!($method), path: $path } ),* ]
    };
}

/// 全量路由表。顺序按模块分组，便于审阅。
static ROUTES: &[Route] = routes![
    // 认证与本人能力
    GET "/auth/profile",
    GET "/auth/routes",
    POST "/auth/logout",
    PUT "/auth/password",
    POST "/auth/avatar",
    GET "/auth/ws-ticket",
    GET "/auth/captcha",
    POST "/auth/captcha/verify",
    // 用户
    GET "/system/users",
    POST "/system/users",
    PUT "/system/users/{id}",
    DELETE "/system/users/{id}",
    PUT "/system/users/{id}/status",
    PUT "/system/users/{id}/password/reset",
    // 岗位
    GET "/system/posts",
    POST "/system/posts",
    PUT "/system/posts/{id}",
    DELETE "/system/posts/{id}",
    // 部门
    GET "/system/depts",
    POST "/system/depts",
    PUT "/system/depts/{id}",
    DELETE "/system/depts/{id}",
    // 角色
    GET "/system/roles",
    POST "/system/roles",
    GET "/system/roles/config-options",
    PUT "/system/roles/{id}",
    DELETE "/system/roles/{id}",
    GET "/system/roles/{id}/grants",
    PUT "/system/roles/{id}/grants",
    PUT "/system/roles/{id}/data-scope",
    // 字典
    GET "/system/dict-types",
    POST "/system/dict-types",
    PUT "/system/dict-types/{id}",
    DELETE "/system/dict-types/{id}",
    GET "/system/dicts",
    GET "/system/dicts/bundle",
    GET "/system/dict-items",
    POST "/system/dict-items",
    PUT "/system/dict-items/{id}",
    DELETE "/system/dict-items/{id}",
    // 菜单
    GET "/system/menus",
    POST "/system/menus",
    PUT "/system/menus/{id}",
    DELETE "/system/menus/{id}",
    // 提示词
    GET "/system/prompts",
    POST "/system/prompts",
    GET "/system/prompts/variables",
    POST "/system/prompts/preview",
    POST "/system/prompts/generate",
    GET "/system/prompts/{id}",
    PUT "/system/prompts/{id}",
    DELETE "/system/prompts/{id}",
    PUT "/system/prompts/{id}/default",
    PUT "/system/prompts/{id}/status",
    GET "/system/prompts/{id}/versions",
    POST "/system/prompts/{id}/rollback",
    PUT "/system/prompts/{id}/release",
    DELETE "/system/prompts/{id}/release",
    POST "/system/prompts/{id}/release/promote",
    POST "/system/prompts/{id}/release/rollback",
    POST "/system/prompts/{id}/eval",
    GET "/system/prompts/{id}/evals",
    // 知识库
    GET "/kb/spaces",
    POST "/kb/spaces",
    GET "/kb/spaces/{id}",
    PUT "/kb/spaces/{id}",
    DELETE "/kb/spaces/{id}",
    PUT "/kb/spaces/{id}/status",
    GET "/kb/spaces/{id}/folders",
    POST "/kb/spaces/{id}/folders",
    PUT "/kb/spaces/{id}/folders/{folder_id}",
    DELETE "/kb/spaces/{id}/folders/{folder_id}",
    PUT "/kb/spaces/{id}/folders/{folder_id}/summary",
    POST "/kb/spaces/{id}/folders/{folder_id}/summary/rebuild",
    POST "/kb/ingest",
    POST "/kb/search",
    GET "/kb/metrics",
    POST "/kb/spaces/{id}/documents/{doc_id}/reindex",
    GET "/kb/spaces/{id}/documents",
    POST "/kb/spaces/{id}/documents",
    GET "/kb/spaces/{id}/documents/{doc_id}",
    PUT "/kb/spaces/{id}/documents/{doc_id}",
    DELETE "/kb/spaces/{id}/documents/{doc_id}",
    GET "/kb/spaces/{id}/grants",
    PUT "/kb/spaces/{id}/grants",
    // 文件与存储
    GET "/system/files",
    POST "/system/files",
    DELETE "/system/files/{id}",
    GET "/system/storages",
    POST "/system/storages",
    GET "/system/storages/settings",
    PUT "/system/storages/settings",
    PUT "/system/storages/{id}",
    DELETE "/system/storages/{id}",
    PUT "/system/storages/{id}/default",
    POST "/system/storages/{id}/test",
    // 配置参数
    GET "/system/configs",
    POST "/system/configs",
    GET "/system/configs/{key}",
    PUT "/system/configs/{key}",
    DELETE "/system/configs/{key}",
    // 财务
    GET "/system/finance/accounts",
    GET "/system/finance/vouchers",
    GET "/system/finance/vouchers/{id}",
    GET "/system/finance/budgets",
    GET "/system/finance/reports/dept-summary",
    // 工具
    GET "/system/tools",
    GET "/system/tools/options",
    GET "/system/tools/{id}",
    DELETE "/system/tools/{id}",
    PUT "/system/tools/{id}/status",
    POST "/system/tools/{id}/test",
    POST "/tools/{name}",
    // 模型与 Agent
    GET "/system/llm/status",
    POST "/system/llm/test",
    GET "/llm/agents",
    POST "/llm/agents",
    GET "/llm/agents/{id}",
    GET "/llm/agents/{id}/versions",
    POST "/llm/agents/{id}/versions",
    POST "/llm/agents/{id}/versions/{vid}/publish",
    POST "/llm/agents/{id}/rollback",
    POST "/llm/agents/{id}/disable",
    POST "/llm/attachments/links",
    GET "/llm/conversations",
    GET "/llm/conversations/{id}/messages",
    GET "/llm/memories",
    DELETE "/llm/memories/{id}",
    GET "/llm/runs",
    GET "/llm/runs/{id}",
    GET "/llm/usage",
    // 消息
    GET "/system/messages/targets",
    GET "/system/messages/status",
    POST "/system/messages/push",
    GET "/system/messages",
    GET "/system/messages/unread",
    PUT "/system/messages/read-all",
    PUT "/system/messages/{id}/read",
    // 在线用户
    GET "/system/online/users",
    DELETE "/system/online/users/{id}",
    // 日志
    GET "/logs/login",
    GET "/logs/oper",
    // 公开接口与运行时
    POST "/auth/login",
    POST "/auth/refresh",
    GET "/files/{id}/content",
    GET "/ws",
    GET "/api/health",
    GET "/api-docs/openapi.json",
];

/// 生成 OpenAPI 3.1 文档。
pub fn document() -> Value {
    let mut paths = Map::new();
    for route in ROUTES {
        let full = full_path(route.path);
        let entry = paths
            .entry(full.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(map) = entry {
            map.insert(route.method.to_lowercase(), operation(route));
        }
    }

    let tags: BTreeSet<&str> = ROUTES.iter().map(|route| tag_for(route.path)).collect();
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "LingoMesh Admin API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "后台管理基座 API 契约。由 src/openapi_spec.rs 的路由表生成；新增接口必须先登记路由表。"
        },
        "servers": [{ "url": "/" }],
        "tags": tags
            .into_iter()
            .map(|name| json!({ "name": name }))
            .collect::<Vec<_>>(),
        "paths": paths,
        "components": components(),
    })
}

fn full_path(path: &str) -> String {
    if path.starts_with("/api") {
        path.to_string()
    } else {
        format!("/api/v1{path}")
    }
}

fn operation(route: &Route) -> Value {
    let mut op = Map::new();
    op.insert("tags".into(), json!([tag_for(route.path)]));
    op.insert(
        "summary".into(),
        json!(format!("{} {}", route.method, route.path)),
    );
    op.insert("operationId".into(), json!(operation_id(route)));
    if !is_public(route.method, route.path) {
        op.insert("security".into(), json!([{ "bearerAuth": [] }]));
    }
    if let Some(body) = request_body(route) {
        op.insert("requestBody".into(), body);
    }
    op.insert("responses".into(), responses(route));
    Value::Object(op)
}

fn operation_id(route: &Route) -> String {
    let path = route
        .path
        .trim_matches('/')
        .replace('/', "_")
        .replace(['{', '}'], "");
    format!("{}_{}", route.method.to_lowercase(), path)
}

fn request_body(route: &Route) -> Option<Value> {
    let schema = match (route.method, route.path) {
        ("POST", "/auth/login") => "LoginRequest",
        ("POST", "/auth/refresh") => "RefreshRequest",
        ("PUT", "/auth/password") => "ChangePasswordRequest",
        _ => "",
    };
    if !schema.is_empty() {
        return Some(json!({
            "required": true,
            "content": {
                "application/json": {
                    "schema": { "$ref": format!("#/components/schemas/{schema}") }
                }
            }
        }));
    }
    // 其余写接口暂用通用对象占位，模块 schema 可按需逐步细化
    if matches!(route.method, "POST" | "PUT") {
        return Some(json!({
            "required": false,
            "description": "请求体（通用对象）",
            "content": { "application/json": { "schema": { "type": "object" } } }
        }));
    }
    None
}

fn responses(route: &Route) -> Value {
    if route.path == "/files/{id}/content" {
        return json!({
            "200": {
                "description": "文件字节流",
                "content": {
                    "application/octet-stream": {
                        "schema": { "type": "string", "format": "binary" }
                    }
                }
            },
            "404": { "description": "文件不存在" }
        });
    }
    if route.path == "/ws" {
        return json!({
            "101": { "description": "WebSocket 握手成功" }
        });
    }
    let (schema, description) = match (route.method, route.path) {
        ("POST", "/auth/login") => ("LoginResponse", "登录成功"),
        ("POST", "/auth/refresh") => ("TokenPairResponse", "刷新成功"),
        ("GET", "/api/health") => ("HealthResponse", "健康检查结果"),
        _ => ("ApiResponse", "统一响应体"),
    };
    json!({
        "200": {
            "description": description,
            "content": {
                "application/json": {
                    "schema": { "$ref": format!("#/components/schemas/{schema}") }
                }
            }
        },
        "401": {
            "description": "未认证或令牌失效",
            "content": {
                "application/json": {
                    "schema": { "$ref": "#/components/schemas/ApiResponse" }
                }
            }
        }
    })
}

fn is_public(method: &str, path: &str) -> bool {
    matches!(
        (method, path),
        ("POST", "/auth/login")
            | ("POST", "/auth/refresh")
            | ("GET", "/files/{id}/content")
            | ("GET", "/auth/captcha")
            | ("POST", "/auth/captcha/verify")
            | ("GET", "/ws")
            | ("GET", "/api/health")
            | ("GET", "/api-docs/openapi.json")
    )
}

fn tag_for(path: &str) -> &'static str {
    match path {
        "/api/health" => "健康检查",
        "/api-docs/openapi.json" => "契约",
        _ if path.starts_with("/auth") => "认证",
        _ if path.starts_with("/system/users") => "用户",
        _ if path.starts_with("/system/posts") => "岗位",
        _ if path.starts_with("/system/depts") => "部门",
        _ if path.starts_with("/system/roles") => "角色",
        _ if path.starts_with("/system/dict") => "字典",
        _ if path.starts_with("/system/menus") => "菜单",
        _ if path.starts_with("/system/prompts") => "提示词",
        _ if path.starts_with("/kb") => "知识库",
        _ if path.starts_with("/system/files") || path.starts_with("/system/storages") => {
            "文件与存储"
        }
        _ if path.starts_with("/system/configs") => "配置",
        _ if path.starts_with("/system/finance") => "财务",
        _ if path.starts_with("/system/tools") || path.starts_with("/tools") => "工具",
        _ if path.starts_with("/system/llm") => "模型",
        _ if path.starts_with("/llm/agents") => "Agent",
        _ if path.starts_with("/llm") => "LLM",
        _ if path.starts_with("/system/messages") => "消息",
        _ if path.starts_with("/system/online") => "在线用户",
        _ if path.starts_with("/logs") => "日志",
        _ if path.starts_with("/files") => "文件",
        _ if path.starts_with("/ws") => "实时通信",
        _ => "其他",
    }
}

fn components() -> Value {
    json!({
        "securitySchemes": {
            "bearerAuth": {
                "type": "http",
                "scheme": "bearer",
                "bearerFormat": "JWT"
            }
        },
        "schemas": {
            "ApiResponse": {
                "type": "object",
                "required": ["code", "message", "data"],
                "properties": {
                    "code": { "type": "integer", "example": 200 },
                    "errorCode": { "type": ["string", "null"] },
                    "message": { "type": "string" },
                    "data": {}
                }
            },
            "LoginRequest": {
                "type": "object",
                "required": ["userName", "password"],
                "properties": {
                    "userName": { "type": "string" },
                    "password": { "type": "string", "format": "password" },
                    "captchaTicket": { "type": ["string", "null"] }
                }
            },
            "LoginResponse": {
                "type": "object",
                "required": ["code", "message", "data"],
                "properties": {
                    "code": { "type": "integer" },
                    "errorCode": { "type": ["string", "null"] },
                    "message": { "type": "string" },
                    "data": { "$ref": "#/components/schemas/ProfileWithTokens" }
                }
            },
            "ProfileWithTokens": {
                "allOf": [
                    { "$ref": "#/components/schemas/Profile" },
                    {
                        "type": "object",
                        "required": ["accessToken", "refreshToken"],
                        "properties": {
                            "accessToken": { "type": "string" },
                            "refreshToken": { "type": "string" }
                        }
                    }
                ]
            },
            "Profile": {
                "type": "object",
                "required": ["id", "userName", "status", "mustChangePassword", "role", "tools"],
                "properties": {
                    "id": { "type": "string" },
                    "deptId": { "type": "string" },
                    "deptName": { "type": ["string", "null"] },
                    "postId": { "type": ["string", "null"] },
                    "postName": { "type": ["string", "null"] },
                    "userName": { "type": "string" },
                    "nickname": { "type": ["string", "null"] },
                    "avatar": { "type": ["string", "null"] },
                    "gender": { "type": ["integer", "null"], "enum": [0, 1, null] },
                    "email": { "type": ["string", "null"] },
                    "tel": { "type": ["string", "null"] },
                    "status": { "type": "integer" },
                    "mustChangePassword": { "type": "boolean" },
                    "remark": { "type": ["string", "null"] },
                    "role": { "type": "array", "items": { "type": "string" } },
                    "tools": { "type": "array", "items": { "type": "string" } }
                }
            },
            "RefreshRequest": {
                "type": "object",
                "required": ["refreshToken"],
                "properties": {
                    "refreshToken": { "type": "string" }
                }
            },
            "TokenPair": {
                "type": "object",
                "required": ["accessToken", "refreshToken"],
                "properties": {
                    "accessToken": { "type": "string" },
                    "refreshToken": { "type": "string" }
                }
            },
            "TokenPairResponse": {
                "type": "object",
                "required": ["code", "message", "data"],
                "properties": {
                    "code": { "type": "integer" },
                    "errorCode": { "type": ["string", "null"] },
                    "message": { "type": "string" },
                    "data": { "$ref": "#/components/schemas/TokenPair" }
                }
            },
            "ChangePasswordRequest": {
                "type": "object",
                "required": ["oldPassword", "newPassword"],
                "properties": {
                    "oldPassword": { "type": "string", "format": "password" },
                    "newPassword": { "type": "string", "format": "password" }
                }
            },
            "HealthResponse": {
                "type": "object",
                "properties": {
                    "code": { "type": "integer" },
                    "message": { "type": "string" },
                    "data": {
                        "type": "object",
                        "properties": {
                            "status": { "type": "string", "enum": ["ok", "degraded"] },
                            "service": { "type": "string" },
                            "version": { "type": "string" },
                            "cache": { "type": "boolean" },
                            "database": {
                                "type": "object",
                                "properties": { "ok": { "type": "boolean" } }
                            },
                            "bus": {
                                "type": "object",
                                "properties": {
                                    "backend": { "type": "string" },
                                    "connected": { "type": "boolean" }
                                }
                            }
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use regex::Regex;

    use super::*;

    #[test]
    fn router_routes_are_documented() {
        let source = include_str!("router.rs");
        let path_re = Regex::new(r#"(?s)\.route\(\s*"([^"]+)""#).unwrap();
        let method_re = Regex::new(r"\b(get|post|put|delete|any)\(").unwrap();

        let mut registered = HashSet::new();
        for chunk in source.split(".route(").skip(1) {
            let chunk = format!(".route({chunk}");
            let Some(caps) = path_re.captures(&chunk) else {
                continue;
            };
            let path = caps.get(1).unwrap().as_str();
            for method in method_re.captures_iter(&chunk) {
                let method = method.get(1).unwrap().as_str().to_uppercase();
                // `/ws` 使用 any 注册，OpenAPI 按握手方法记为 GET
                let method = if method == "ANY" {
                    "GET".to_string()
                } else {
                    method
                };
                registered.insert((method, path.to_string()));
            }
        }

        let documented: HashSet<(String, String)> = ROUTES
            .iter()
            .map(|route| (route.method.to_string(), route.path.to_string()))
            .collect();

        let missing: Vec<_> = registered.difference(&documented).collect();
        let extra: Vec<_> = documented.difference(&registered).collect();
        assert!(missing.is_empty(), "未登记到 OpenAPI 的路由: {missing:?}");
        assert!(extra.is_empty(), "OpenAPI 中存在未注册的路由: {extra:?}");
    }

    #[test]
    fn core_contract_is_typed() {
        let doc = document();
        let paths = doc["paths"].as_object().expect("paths 应为对象");
        assert!(paths.contains_key("/api/v1/auth/login"));
        assert!(paths.contains_key("/api/v1/auth/password"));
        assert!(paths.contains_key("/api/health"));
        assert!(paths.contains_key("/api-docs/openapi.json"));

        let login = &paths["/api/v1/auth/login"]["post"];
        assert_eq!(
            login["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/LoginRequest"
        );
        assert_eq!(
            login["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/LoginResponse"
        );
        assert_eq!(
            doc["components"]["schemas"]["Profile"]["properties"]["mustChangePassword"]["type"],
            "boolean"
        );
    }
}
