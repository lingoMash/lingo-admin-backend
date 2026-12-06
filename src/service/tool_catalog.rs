use serde_json::{Value, json};

use crate::domain::ToolSpec;

/// 代码注册表：以声明方式描述全部工具能力，是 `sql/lingomesh_init.sql` 工具种子的生成依据。
///
/// 运行时以数据库 `sys_tool` 为准；本模块供测试校验与配置脚本维护，不再在启动时对账入库。
pub fn catalog() -> Vec<ToolSpec> {
    let mut tools = Vec::new();
    tools.extend(management_tools());
    tools.extend(org_tools());
    tools.extend(governance_tools());
    tools.extend(query_tools());
    tools.extend(asset_tools());
    tools.extend(platform_tools());
    tools.extend(prompt_tools());
    tools.extend(knowledge_tools());
    tools.extend(agent_tools());
    tools.extend(online_tools());
    tools.extend(util_tools());
    tools.extend(finance_tools());
    tools
}

/// 管理类写工具：用户、菜单、部门、岗位、字典、角色与工具的增删改。
fn management_tools() -> Vec<ToolSpec> {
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
    ]
}

/// 组织管理工具：部门与岗位的增删改。
fn org_tools() -> Vec<ToolSpec> {
    vec![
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
    ]
}

/// 治理工具：字典、角色与工具的增删改。
fn governance_tools() -> Vec<ToolSpec> {
    vec![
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
                    "typeId": id_schema(),
                    "label": {"type": "string"},
                    "value": {"type": "string"},
                    "sort": {"type": "integer"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["id", "typeId", "label", "value"]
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
                "required": ["id", "code", "name"]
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
            "配置角色菜单与工具授权（整组覆盖，提交空数组表示清空）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "menuIds": id_array_schema(),
                    "toolIds": id_array_schema()
                },
                "required": ["id", "menuIds", "toolIds"]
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
            "按功能模块分组分页查询工具清单（按名称 / 暴露面 / 状态筛选）",
            json!({
                "type": "object",
                "properties": {
                    "keyword": {"type": "string"},
                    "exposure": {"type": "string", "enum": ["llm", "api", "both"]},
                    "status": {"type": "string", "enum": ["registered", "disabled"]},
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100}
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

/// 读取能力：列表与详情工具。
fn query_tools() -> Vec<ToolSpec> {
    vec![
        // 读取能力：list 取集合，get 取单条；跨模块 / 大模型取数依赖这些工具。
        read_tool(
            "user.list",
            "分页查询用户（按调用者数据范围收窄）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "keyword": {"type": "string"},
                    "status": {"type": "integer", "enum": [0, 1]},
                    "deptId": id_schema()
                }
            }),
        ),
        read_tool(
            "user.get",
            "按 id 查询用户详情",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "user.me",
            "查询调用者本人的账号信息（部门、岗位、角色）",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "role.list",
            "查询调用者可见的角色清单（含授权数量）",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "role.get",
            "按 id 查询角色详情",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "dept.list",
            "查询调用者可见的部门树",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "dept.get",
            "按 id 查询部门详情",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "post.list",
            "查询岗位清单",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "post.get",
            "按 id 查询岗位详情",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "menu.list",
            "查询菜单节点清单（目录 / 菜单 / 按钮）",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "menu.get",
            "按 id 查询菜单节点",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "dict.type.list",
            "查询字典类型清单",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "dict.type.get",
            "按 id 查询字典类型",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "dict.item.list",
            "按字典类型 id 或字典编码查询字典项",
            json!({
                "type": "object",
                "properties": {
                    "typeId": id_schema(),
                    "code": {"type": "string"}
                }
            }),
        ),
        read_tool(
            "tool.get",
            "按 id 查询工具详情（含 schema）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "log.login.list",
            "分页查询登录日志（按调用者数据范围收窄）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "userName": {"type": "string"},
                    "status": {"type": "integer", "enum": [0, 1]}
                }
            }),
        ),
        read_tool(
            "log.oper.list",
            "分页查询操作日志（按调用者数据范围收窄）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "operatorId": id_schema(),
                    "module": {"type": "string"},
                    "action": {"type": "string"}
                }
            }),
        ),
    ]
}

/// 文件与存储类工具。
fn asset_tools() -> Vec<ToolSpec> {
    vec![
        // 文件上传：二进制经 multipart 接口传输，网关仅登记能力与授权
        tool(
            "file.upload",
            "上传文件（使用 multipart 上传接口，网关仅登记能力）",
            json!({
                "type": "object",
                "properties": {"storageId": id_schema()}
            }),
        ),
        read_tool(
            "file.list",
            "分页查询文件（按调用者数据范围收窄）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "keyword": {"type": "string"},
                    "storageId": id_schema(),
                    "mime": {"type": "string"}
                }
            }),
        ),
        read_tool(
            "file.get",
            "按 id 查询文件详情",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        with_output(
            read_tool(
                "file.read",
                "读取文本文件内容（offset 与 limit 为字符数，默认 4000、上限 12000；返回 nextOffset 供续读；非文本或超过 8MB 拒绝）",
                json!({
                    "type": "object",
                    "properties": {
                        "id": id_schema(),
                        "offset": {"type": "integer", "minimum": 0},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 12000}
                    },
                    "required": ["id"]
                }),
            ),
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "name": {"type": "string"},
                    "mime": {"type": ["string", "null"]},
                    "size": {"type": "integer"},
                    "encoding": {"type": "string"},
                    "offset": {"type": "integer"},
                    "limit": {"type": "integer"},
                    "totalChars": {"type": "integer"},
                    "content": {"type": "string"},
                    "truncated": {"type": "boolean"},
                    "nextOffset": {"type": ["integer", "null"]}
                }
            }),
        ),
        with_output(
            tool(
                "file.text.create",
                "将文本或 Markdown 内容保存为文件（单文件不超过 1MB；同一上传人相同内容复用已有文件）",
                json!({
                    "type": "object",
                    "properties": {
                        "name": {"type": "string"},
                        "content": {"type": "string"},
                        "mime": {"type": "string"},
                        "storageId": id_schema()
                    },
                    "required": ["name", "content"]
                }),
            ),
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "name": {"type": "string"},
                    "mime": {"type": ["string", "null"]},
                    "size": {"type": "integer"},
                    "hash": {"type": "string"}
                }
            }),
        ),
        tool(
            "file.delete",
            "删除文件（无其它引用时同时删除存储对象）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "storage.list",
            "查询存储连接清单",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "storage.get",
            "按 id 查询存储连接详情",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "storage.create",
            "新增存储连接",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "driver": {"type": "string", "enum": ["local", "s3"]},
                    "rootPath": {"type": "string"},
                    "endpoint": {"type": "string"},
                    "region": {"type": "string"},
                    "bucket": {"type": "string"},
                    "accessKey": {"type": "string"},
                    "secretKey": {"type": "string"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["name", "driver"]
            }),
        ),
        tool(
            "storage.update",
            "编辑存储连接（secretKey 留空表示保持原值）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "name": {"type": "string"},
                    "driver": {"type": "string", "enum": ["local", "s3"]},
                    "rootPath": {"type": "string"},
                    "endpoint": {"type": "string"},
                    "region": {"type": "string"},
                    "bucket": {"type": "string"},
                    "accessKey": {"type": "string"},
                    "secretKey": {"type": "string"},
                    "status": {"type": "integer"},
                    "remark": {"type": "string"}
                },
                "required": ["id", "name", "driver"]
            }),
        ),
        tool(
            "storage.delete",
            "删除存储连接（默认连接或仍有文件引用时拒绝）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "storage.set_default",
            "设为默认存储连接",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "storage.test",
            "测试存储连接连通性",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "storage.settings.update",
            "修改全局上传设置（单文件上限，单位 MB，全部存储连接共用）",
            json!({
                "type": "object",
                "properties": {
                    "maxUploadMb": {"type": "integer", "minimum": 1, "maximum": 1024}
                },
                "required": ["maxUploadMb"]
            }),
        ),
    ]
}

/// 配置、消息与模型类工具。
fn platform_tools() -> Vec<ToolSpec> {
    vec![
        read_tool(
            "config.list",
            "分页查询配置参数（按参数键 / 名称筛选）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "keyword": {"type": "string"},
                    "status": {"type": "integer", "enum": [0, 1]}
                }
            }),
        ),
        read_tool(
            "config.get",
            "按 key 查询启用中的配置参数（读取命中缓存）",
            json!({
                "type": "object",
                "properties": {"key": {"type": "string"}},
                "required": ["key"]
            }),
        ),
        tool(
            "config.create",
            "新增配置参数（参数键唯一且创建后不可修改）",
            json!({
                "type": "object",
                "properties": {
                    "key": {"type": "string"},
                    "name": {"type": "string"},
                    "value": {"type": "string"},
                    "remark": {"type": "string"},
                    "status": {"type": "integer", "enum": [0, 1]}
                },
                "required": ["key", "name"]
            }),
        ),
        tool(
            "config.update",
            "编辑配置参数（写成功后使该键缓存失效）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "name": {"type": "string"},
                    "value": {"type": "string"},
                    "remark": {"type": "string"},
                    "status": {"type": "integer", "enum": [0, 1]}
                },
                "required": ["id", "name"]
            }),
        ),
        tool(
            "config.delete",
            "删除配置参数（同时使该键缓存失效）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        tool(
            "message.push",
            "向在线用户推送系统通知（全部在线或指定多个用户，经实时通道 system.notice 下发，并按接收人落库到消息中心）",
            json!({
                "type": "object",
                "properties": {
                    "scope": {"type": "string", "enum": ["all", "users"]},
                    "userIds": id_array_schema(),
                    "title": {"type": "string"},
                    "content": {"type": "string"},
                    "level": {"type": "string", "enum": ["info", "success", "warning", "error"]},
                    "type": {"type": "integer", "enum": [0, 1, 2]}
                },
                "required": ["scope", "title", "content"]
            }),
        ),
        tool(
            "llm.chat",
            "与大模型对话（经实时通道 chat.message 发起，按 requestId 流式回填 chat.delta / chat.done；conversationId 缺省时新建会话并通过 chat.started 下发 id）",
            json!({
                "type": "object",
                "properties": {
                    "content": {"type": "string"},
                    "conversationId": {"type": "string"}
                },
                "required": ["content"]
            }),
        ),
    ]
}

/// 提示词工具：管理写操作仅面向管理接口，避免模型改写自身指令；
/// `prompt.search` 是只读检索例外，作为稳定能力暴露给大模型。
fn prompt_tools() -> Vec<ToolSpec> {
    vec![
        with_output(
            read_tool(
                "prompt.search",
                "按名称 / 编码 / 描述模糊搜索提示词并返回摘要（只读，供大模型定位可复用提示词）",
                json!({
                    "type": "object",
                    "properties": {
                        "keyword": {"type": "string", "description": "名称或编码关键词，留空返回最近更新"},
                        "status": {"type": "integer", "enum": [0, 1], "description": "启用状态筛选，缺省不限"},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 20, "description": "返回条数，缺省 10"}
                    }
                }),
            ),
            json!({
                "type": "object",
                "properties": {
                    "total": {"type": "integer"},
                    "returned": {"type": "integer"},
                    "items": {"type": "array", "items": {"type": "object"}}
                }
            }),
        ),
        api_tool(
            "prompt.list",
            "查询提示词清单（按名称 / 编码 / 描述与状态筛选）",
            json!({
                "type": "object",
                "properties": {
                    "keyword": {"type": "string"},
                    "status": {"type": "integer", "enum": [0, 1]}
                }
            }),
        ),
        api_tool(
            "prompt.get",
            "按 id 查询提示词详情与版本历史",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        api_tool(
            "prompt.create",
            "新增提示词（生成 v1 与 create 历史）",
            json!({
                "type": "object",
                "properties": {
                    "code": {"type": "string"},
                    "name": {"type": "string"},
                    "description": {"type": "string"},
                    "systemContent": {"type": "string"},
                    "userContent": {"type": "string"},
                    "customVariables": {"type": "object"},
                    "postId": id_schema(),
                    "toolWhitelist": {"type": "array", "items": {"type": "string"}},
                    "status": {"type": "integer", "enum": [0, 1]}
                },
                "required": ["code", "name"]
            }),
        ),
        api_tool(
            "prompt.update",
            "编辑提示词（body 带 versionNo 乐观锁，生成新版本）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "name": {"type": "string"},
                    "description": {"type": "string"},
                    "systemContent": {"type": "string"},
                    "userContent": {"type": "string"},
                    "customVariables": {"type": "object"},
                    "postId": id_schema(),
                    "toolWhitelist": {"type": "array", "items": {"type": "string"}},
                    "status": {"type": "integer", "enum": [0, 1]},
                    "versionNo": {"type": "integer"}
                },
                "required": ["id", "name", "versionNo"]
            }),
        ),
        api_tool(
            "prompt.delete",
            "删除提示词主表（历史与运行锚点保留）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        api_tool(
            "prompt.default",
            "设为默认提示词（事务内清空其它默认，并校验评测门禁）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        api_tool(
            "prompt.status",
            "启用 / 停用提示词（停用默认项时同步取消默认）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "status": {"type": "integer", "enum": [0, 1]}
                },
                "required": ["id", "status"]
            }),
        ),
        api_tool(
            "prompt.rollback",
            "回滚到指定版本（复制旧快照为新版本）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "versionNo": {"type": "integer"}
                },
                "required": ["id", "versionNo"]
            }),
        ),
        api_tool(
            "prompt.preview",
            "渲染预览提示词（复用后端渲染器，返回 token 估算）",
            json!({
                "type": "object",
                "properties": {
                    "systemContent": {"type": "string"},
                    "userContent": {"type": "string"},
                    "customVariables": {"type": "object"}
                }
            }),
        ),
        api_tool(
            "prompt.eval",
            "对提示词当前版本运行显式评测并归档报告",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        api_tool(
            "prompt.release",
            "提示词灰度：按版本与比例放量，支持停止、转正与一键回滚",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "action": {"type": "string", "enum": ["start", "stop", "promote", "rollback"]},
                    "versionNo": {"type": "integer"},
                    "baselineVersionNo": {"type": "integer"},
                    "percent": {"type": "integer", "minimum": 1, "maximum": 99}
                },
                "required": ["id", "action"]
            }),
        ),
    ]
}

/// 知识库工具：管理接口与对话检索分离。
///
/// `kb.ingest` 只面向接口，由前端确认后调用，不进入模型工具面；
/// `kb.search` 同时面向接口与大模型，作为 L3 检索能力的稳定名称。
fn knowledge_tools() -> Vec<ToolSpec> {
    vec![
        api_tool(
            "kb.read",
            "查看知识库空间、目录与文档（按调用者可见空间过滤）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "folderId": id_schema(),
                    "docId": id_schema()
                }
            }),
        ),
        api_tool(
            "kb.ask",
            "在对话中检索知识库并返回引用（按调用者可见空间过滤）",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "spaceIds": id_array_schema(),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                },
                "required": ["query"]
            }),
        ),
        read_tool(
            "kb.search",
            "检索知识库切片并返回引用（按调用者可见空间过滤，引用可回链）",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "spaceIds": id_array_schema(),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                },
                "required": ["query"]
            }),
        ),
        api_tool(
            "kb.doc.create",
            "在知识库目录下新建文档记录（正文解析与索引由摄取任务完成）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "folderId": id_schema(),
                    "title": {"type": "string"},
                    "docType": {"type": "string"},
                    "fileId": id_schema()
                },
                "required": ["spaceId", "folderId", "title", "docType"]
            }),
        ),
        api_tool(
            "kb.doc.update",
            "更新知识库文档标题与所属目录",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "docId": id_schema(),
                    "folderId": id_schema(),
                    "title": {"type": "string"}
                },
                "required": ["spaceId", "docId", "folderId", "title"]
            }),
        ),
        api_tool(
            "kb.doc.delete",
            "删除知识库文档并同步切片（需要空间管理等级）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "docId": id_schema()
                },
                "required": ["spaceId", "docId"]
            }),
        ),
        api_tool(
            "kb.folder.manage",
            "新建 / 移动 / 重命名 / 删除知识库目录（需要空间管理等级）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "action": {"type": "string", "enum": ["create", "update", "delete"]},
                    "folderId": id_schema(),
                    "parentId": id_schema(),
                    "name": {"type": "string"},
                    "sort": {"type": "integer"}
                },
                "required": ["spaceId", "action"]
            }),
        ),
        api_tool(
            "kb.summary.edit",
            "编辑目录概要（llm_wiki 只生成草稿，人工可编辑）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "folderId": id_schema(),
                    "summary": {"type": "string"}
                },
                "required": ["spaceId", "folderId", "summary"]
            }),
        ),
        api_tool(
            "kb.ingest",
            "上传文件并入库（前端确认后调用；不暴露给大模型，避免静默入库）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "folderId": id_schema(),
                    "fileId": id_schema(),
                    "title": {"type": "string"},
                    "docType": {"type": "string"}
                },
                "required": ["spaceId", "folderId", "fileId"]
            }),
        ),
        api_tool(
            "kb.space.manage",
            "新建部门 / 公司空间、编辑空间设置与删除空间",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "action": {"type": "string", "enum": ["create", "update", "status", "delete"]},
                    "name": {"type": "string"},
                    "description": {"type": "string"},
                    "spaceType": {"type": "string", "enum": ["personal", "department", "company"]},
                    "deptId": id_schema(),
                    "status": {"type": "integer", "enum": [1, 2]}
                },
                "required": ["action"]
            }),
        ),
        api_tool(
            "kb.grant.manage",
            "查询 / 整体替换知识空间授权（四档累计，角色为唯一授权来源）",
            json!({
                "type": "object",
                "properties": {
                    "spaceId": id_schema(),
                    "grants": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "roleId": id_schema(),
                                "grantLevel": {"type": "integer", "enum": [1, 2, 3, 4]}
                            },
                            "required": ["roleId", "grantLevel"]
                        }
                    }
                },
                "required": ["spaceId"]
            }),
        ),
    ]
}

/// Agent 管理工具：仅面向管理接口，避免模型改写自身版本配置。
fn agent_tools() -> Vec<ToolSpec> {
    vec![
        api_tool(
            "agent.read",
            "查询 Agent 清单、版本历史与当前发布版本",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema()
                }
            }),
        ),
        api_tool(
            "agent.edit",
            "创建 Agent 与草稿版本（不改变当前发布版本）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "code": {"type": "string"},
                    "name": {"type": "string"},
                    "description": {"type": "string"},
                    "promptVersionId": id_schema(),
                    "toolWhitelist": {"type": "array", "items": {"type": "string"}},
                    "kbSpaceIds": id_array_schema(),
                    "modelConfig": {"type": "object"}
                }
            }),
        ),
        api_tool(
            "agent.publish",
            "发布 Agent 草稿版本或回滚到历史版本（复制为新版本号后发布）",
            json!({
                "type": "object",
                "properties": {
                    "id": id_schema(),
                    "versionId": id_schema()
                },
                "required": ["id"]
            }),
        ),
        api_tool(
            "agent.disable",
            "停用 Agent：阻止新 run，在途 run 继续",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
    ]
}

/// 在线用户工具：仅面向接口，不暴露给大模型（含 IP / UA 等敏感信息）。
fn online_tools() -> Vec<ToolSpec> {
    vec![
        api_tool(
            "online.list",
            "查询当前节点的实时连接用户（按用户聚合，含连接数、IP、User-Agent 与连接时间）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "keyword": {"type": "string"}
                }
            }),
        ),
        api_tool(
            "online.kick",
            "强制指定用户下线（提升令牌版本使该用户全部令牌失效，并断开其全部实时连接）",
            json!({
                "type": "object",
                "properties": {"userId": id_schema()},
                "required": ["userId"]
            }),
        ),
    ]
}

/// 通用确定性工具：一个工具覆盖时间、计算、JSON、正则与编解码。
fn util_tools() -> Vec<ToolSpec> {
    let ops = crate::service::util::OPS;
    vec![with_output(
        read_tool(
            "util.compute",
            &format!("确定性计算与转换工具，op 选择具体操作：{}", ops.join(" / ")),
            json!({
                "type": "object",
                "properties": {
                    "op": {"type": "string", "enum": ops},
                    "input": {"type": "string", "description": "主输入：表达式、文本、JSON 或毫秒时间戳"},
                    "pattern": {"type": "string", "description": "正则表达式（regex.* 必填）"},
                    "replacement": {"type": "string", "description": "正则替换内容，支持 $1 分组引用"},
                    "pointer": {"type": "string", "description": "RFC 6901 JSON Pointer（json.pointer 必填）"},
                    "offsetMinutes": {"type": "integer", "minimum": -720, "maximum": 840, "description": "时区偏移分钟，缺省 0（UTC）"},
                    "format": {"type": "string", "description": "chrono 时间格式串，缺省 %Y-%m-%d %H:%M:%S"},
                    "count": {"type": "integer", "minimum": 1, "maximum": 100, "description": "uuid.v4 生成数量，缺省 1"}
                },
                "required": ["op"]
            }),
        ),
        json!({"type": "object", "description": "结果字段随 op 变化"}),
    )]
}

/// 财务模块读取工具：科目、凭证、预算与部门汇总。
///
/// 金额统一以元输出；凭证与预算的查询自动叠加调用者数据范围，工具实现内不感知范围。
fn finance_tools() -> Vec<ToolSpec> {
    vec![
        read_tool(
            "finance.account.list",
            "查询财务科目清单（收入 / 费用两类）",
            json!({"type": "object", "properties": {}}),
        ),
        read_tool(
            "finance.voucher.list",
            "分页查询财务凭证（按调用者数据范围收窄；金额单位为元）",
            json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "pageSize": {"type": "integer", "minimum": 1, "maximum": 100},
                    "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省不过滤"},
                    "deptId": id_schema(),
                    "category": {"type": "string", "enum": ["revenue", "expense"]}
                }
            }),
        ),
        read_tool(
            "finance.voucher.get",
            "按 id 查询财务凭证详情（范围外按不存在返回）",
            json!({
                "type": "object",
                "properties": {"id": id_schema()},
                "required": ["id"]
            }),
        ),
        read_tool(
            "finance.budget.list",
            "查询部门预算（按调用者数据范围收窄；金额单位为元）",
            json!({
                "type": "object",
                "properties": {
                    "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省当前月"},
                    "deptId": id_schema()
                }
            }),
        ),
        with_output(
            read_tool(
                "finance.report.dept_summary",
                "部门财务汇总（生成财务报告的首选工具）：按部门汇总指定期间的收入、费用、利润与预算执行，金额单位为元，自动按调用者数据范围收窄。每个部门行只统计该部门自身，不含下级；需要本部门及下级时不要传 deptId。",
                json!({
                    "type": "object",
                    "properties": {
                        "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省当前月"},
                        "deptId": id_schema()
                    }
                }),
            ),
            json!({
                "type": "object",
                "properties": {
                    "period": {"type": "string"},
                    "unit": {"type": "string"},
                    "departments": {"type": "array", "items": {"type": "object"}},
                    "total": {"type": "object"}
                }
            }),
        ),
    ]
}

/// 为工具补充出参 schema：供工具管理端展示，不参与运行时校验。
fn with_output(spec: ToolSpec, output_schema: Value) -> ToolSpec {
    ToolSpec {
        output_schema: Some(output_schema),
        ..spec
    }
}

/// 读取工具：同时面向接口与大模型，供跨模块先读后写。
fn read_tool(name: &str, description: &str, input_schema: Value) -> ToolSpec {
    ToolSpec {
        exposure: "both".to_string(),
        ..tool(name, description, input_schema)
    }
}

/// 接口专用工具：不暴露给大模型（含敏感信息或依赖进程内实时状态）。
fn api_tool(name: &str, description: &str, input_schema: Value) -> ToolSpec {
    ToolSpec {
        exposure: "api".to_string(),
        ..tool(name, description, input_schema)
    }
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
        exposure: "both".to_string(),
        route: None,
        version: "0.1.0".to_string(),
        super_only: false,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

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

    #[test]
    fn every_domain_exposes_list_and_get() {
        let tools = catalog();
        let names: HashSet<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        for domain in [
            "user",
            "role",
            "dept",
            "post",
            "menu",
            "dict.type",
            "tool",
            "file",
            "storage",
            "config",
            "prompt",
        ] {
            let list = format!("{domain}.list");
            let get = format!("{domain}.get");
            assert!(names.contains(list.as_str()), "缺少 {list}");
            assert!(names.contains(get.as_str()), "缺少 {get}");
        }
        for name in ["dict.item.list", "log.login.list", "log.oper.list"] {
            assert!(names.contains(name), "缺少 {name}");
        }
    }

    #[test]
    fn online_tools_are_api_only() {
        let tools = catalog();
        for name in ["online.list", "online.kick"] {
            let tool = tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap_or_else(|| panic!("缺少工具 {name}"));
            assert_eq!(tool.exposure, "api", "{name} 不应暴露给大模型");
            assert!(!tool.super_only, "{name} 应可经角色授权");
        }
    }

    #[test]
    fn prompt_management_tools_are_api_only() {
        let tools = catalog();
        for name in [
            "prompt.list",
            "prompt.get",
            "prompt.create",
            "prompt.update",
            "prompt.delete",
            "prompt.default",
            "prompt.status",
            "prompt.rollback",
            "prompt.preview",
            "prompt.eval",
            "prompt.release",
        ] {
            let tool = tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap_or_else(|| panic!("缺少工具 {name}"));
            assert_eq!(tool.exposure, "api", "{name} 不应暴露给大模型");
        }
    }

    #[test]
    fn prompt_search_is_exposed_to_model() {
        let tool = catalog()
            .into_iter()
            .find(|tool| tool.name == "prompt.search")
            .expect("缺少工具 prompt.search");
        assert_eq!(tool.exposure, "both", "搜索能力应同时面向接口与大模型");
        assert!(!tool.super_only, "prompt.search 应可经角色授权");
        assert!(
            tool.output_schema.is_some(),
            "prompt.search 应声明出参 schema"
        );
    }

    #[test]
    fn agent_tools_are_api_only() {
        let tools = catalog();
        for name in ["agent.read", "agent.edit", "agent.publish", "agent.disable"] {
            let tool = tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap_or_else(|| panic!("缺少工具 {name}"));
            assert_eq!(tool.exposure, "api", "{name} 不应暴露给大模型");
        }
    }

    #[test]
    fn knowledge_tools_keep_ingest_out_of_model_surface() {
        let tools = catalog();
        let find = |name: &str| {
            tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap_or_else(|| panic!("缺少工具 {name}"))
        };
        for name in [
            "kb.read",
            "kb.ask",
            "kb.search",
            "kb.doc.create",
            "kb.doc.update",
            "kb.doc.delete",
            "kb.folder.manage",
            "kb.summary.edit",
            "kb.ingest",
            "kb.space.manage",
            "kb.grant.manage",
        ] {
            assert!(!find(name).super_only, "{name} 应可经角色授权");
        }
        assert_eq!(find("kb.ingest").exposure, "api", "入库不得暴露给模型");
        assert_eq!(find("kb.ask").exposure, "api", "对话检索入口只走接口");
        assert_eq!(find("kb.search").exposure, "both", "检索能力供模型调用");
    }

    #[test]
    fn tier0_common_tools_are_registered_with_output_schema() {
        let tools = catalog();
        for name in ["file.read", "file.text.create", "util.compute"] {
            let tool = tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap_or_else(|| panic!("缺少工具 {name}"));
            assert_eq!(tool.exposure, "both", "{name} 应同时面向接口与大模型");
            assert!(tool.output_schema.is_some(), "{name} 应声明出参 schema");
        }
    }
}
