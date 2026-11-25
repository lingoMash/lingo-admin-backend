-- 数据表与字段注释：对既有表结构补齐 COMMENT ON，便于库内直接查看语义
-- 1. 历史迁移已被 sqlx 校验 checksum，注释统一放在本迁移，不修改既有脚本
-- 2. COMMENT ON 可重复执行，重复运行只会覆盖为同一文案
-- 3. 文案以 CONTEXT.md 的领域词汇为准（数据范围、调用者、豁免表、受控资源等）

-- ---------------------------------------------------------------------------
-- 组织结构
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_dept IS '部门树：组织归属与数据范围的部门维度来源';
COMMENT ON COLUMN sys_dept.id IS '部门主键（雪花 id）';
COMMENT ON COLUMN sys_dept.pid IS '上级部门 id；为空表示根部门';
COMMENT ON COLUMN sys_dept.name IS '部门名称';
COMMENT ON COLUMN sys_dept.sort IS '同级排序值，越小越靠前';
COMMENT ON COLUMN sys_dept.leader IS '部门负责人姓名';
COMMENT ON COLUMN sys_dept.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_dept.created_at IS '创建时间';
COMMENT ON COLUMN sys_dept.updated_at IS '更新时间';
COMMENT ON COLUMN sys_dept.ancestors IS '祖先路径，形如 0,<父 id>,...；根部门为 0，用于按子树收窄范围';
COMMENT ON COLUMN sys_dept.dept_type IS '部门类型：group 集团 / department 部门 / project 项目 / team 小组；仅分类展示，不约束父子组合';

COMMENT ON TABLE sys_post IS '岗位：全局配置，不归属部门，不参与数据范围';
COMMENT ON COLUMN sys_post.id IS '岗位主键（雪花 id）';
COMMENT ON COLUMN sys_post.name IS '岗位名称，全局唯一';
COMMENT ON COLUMN sys_post.description IS '岗位说明，必填';
COMMENT ON COLUMN sys_post.sort IS '排序值，越小越靠前';
COMMENT ON COLUMN sys_post.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_post.created_at IS '创建时间';
COMMENT ON COLUMN sys_post.updated_at IS '更新时间';

-- ---------------------------------------------------------------------------
-- 用户与角色
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_user IS '用户账号：受控资源，部门与创建人构成数据范围归属';
COMMENT ON COLUMN sys_user.id IS '用户主键（雪花 id）';
COMMENT ON COLUMN sys_user.dept_id IS '所属部门 id，数据范围判定的归属依据';
COMMENT ON COLUMN sys_user.user_name IS '登录名，全局唯一';
COMMENT ON COLUMN sys_user.password_hash IS '登录密码哈希，不保存明文';
COMMENT ON COLUMN sys_user.nickname IS '昵称';
COMMENT ON COLUMN sys_user.avatar IS '头像地址';
COMMENT ON COLUMN sys_user.gender IS '性别：1 男 / 0 女，取值见字典 gender';
COMMENT ON COLUMN sys_user.email IS '邮箱';
COMMENT ON COLUMN sys_user.tel IS '手机号';
COMMENT ON COLUMN sys_user.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_user.remark IS '备注';
COMMENT ON COLUMN sys_user.create_time IS '创建时间';
COMMENT ON COLUMN sys_user.update_time IS '更新时间';
COMMENT ON COLUMN sys_user.create_by IS '创建人用户 id';
COMMENT ON COLUMN sys_user.update_by IS '最后修改人用户 id';
COMMENT ON COLUMN sys_user.deleted_at IS '逻辑删除时间；非空表示已删除，账号不可登录且不出现在列表，审计与日志保留';
COMMENT ON COLUMN sys_user.post_id IS '所属岗位 id，关联 sys_post';
COMMENT ON COLUMN sys_user.token_version IS '令牌版本；改密、启停、删除时递增，使该用户已签发的 access / refresh 令牌立即失效';

COMMENT ON TABLE sys_role IS '角色：授权来源；数据范围为该角色的行级边界';
COMMENT ON COLUMN sys_role.id IS '角色主键（雪花 id）';
COMMENT ON COLUMN sys_role.code IS '角色编码，全局唯一；super 为内置超级管理员';
COMMENT ON COLUMN sys_role.name IS '角色名称';
COMMENT ON COLUMN sys_role.data_scope IS '数据范围：all 全部 / dept 本部门 / dept_and_children 本部门及以下 / self 本人 / custom 自定义部门';
COMMENT ON COLUMN sys_role.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_role.remark IS '备注';
COMMENT ON COLUMN sys_role.created_at IS '创建时间';
COMMENT ON COLUMN sys_role.updated_at IS '更新时间';

COMMENT ON TABLE sys_user_role IS '用户与角色的多对多授权关系';
COMMENT ON COLUMN sys_user_role.user_id IS '用户 id';
COMMENT ON COLUMN sys_user_role.role_id IS '角色 id';

COMMENT ON TABLE sys_role_dept IS '角色自定义数据范围包含的部门；仅 data_scope=custom 时生效';
COMMENT ON COLUMN sys_role_dept.role_id IS '角色 id';
COMMENT ON COLUMN sys_role_dept.dept_id IS '纳入自定义范围的部门 id';

-- ---------------------------------------------------------------------------
-- 菜单与工具（豁免表：写操作由角色授权决定，不受数据范围约束）
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_menu IS '菜单树：目录 / 菜单 / 按钮；按钮通过 tool_id 绑定工具，是工具授权的投影';
COMMENT ON COLUMN sys_menu.id IS '菜单主键（雪花 id）';
COMMENT ON COLUMN sys_menu.pid IS '上级菜单 id；为空表示根节点';
COMMENT ON COLUMN sys_menu.type IS '节点类型：dir 目录 / menu 菜单 / button 按钮';
COMMENT ON COLUMN sys_menu.name IS '菜单名，前端路由与权限标识';
COMMENT ON COLUMN sys_menu.title IS '显示标题';
COMMENT ON COLUMN sys_menu.path IS '路由路径；按钮节点为空';
COMMENT ON COLUMN sys_menu.component_path IS '前端组件相对路径；目录与按钮为空';
COMMENT ON COLUMN sys_menu.icon IS '图标名';
COMMENT ON COLUMN sys_menu.sort IS '同级排序值，越小越靠前';
COMMENT ON COLUMN sys_menu.tool_id IS '按钮绑定的工具 id；一个工具最多绑定一个菜单节点（排他）';
COMMENT ON COLUMN sys_menu.meta IS '扩展元信息 JSON，如 roles、pinTab';
COMMENT ON COLUMN sys_menu.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_menu.created_at IS '创建时间';
COMMENT ON COLUMN sys_menu.updated_at IS '更新时间';

COMMENT ON TABLE sys_tool IS '工具：公共能力单元，不归属部门；注册不产生授权，可用性只由角色授权决定';
COMMENT ON COLUMN sys_tool.id IS '工具主键（雪花 id）';
COMMENT ON COLUMN sys_tool.name IS '工具名，代码注册表与授权的唯一标识';
COMMENT ON COLUMN sys_tool.description IS '工具描述，随启动对账按代码注册表刷新';
COMMENT ON COLUMN sys_tool.input_schema IS '入参 JSON Schema';
COMMENT ON COLUMN sys_tool.output_schema IS '出参 JSON Schema，可为空';
COMMENT ON COLUMN sys_tool.exposure IS '暴露面：llm 仅大模型 / api 仅接口 / both 两者';
COMMENT ON COLUMN sys_tool.route IS 'HTTP 路由；仅 api 暴露时有值';
COMMENT ON COLUMN sys_tool.source IS '来源：macro 代码宏注册 / manual 手工接入';
COMMENT ON COLUMN sys_tool.version IS '工具版本号';
COMMENT ON COLUMN sys_tool.status IS '状态：registered 已注册 / disabled 已停用';
COMMENT ON COLUMN sys_tool.created_at IS '创建时间';
COMMENT ON COLUMN sys_tool.updated_at IS '更新时间';
COMMENT ON COLUMN sys_tool.super_only IS '仅超级管理员可用；为真时不进入角色授权池';

COMMENT ON TABLE sys_role_menu IS '角色可见的菜单与按钮；按钮可见即代表对应工具已授权';
COMMENT ON COLUMN sys_role_menu.role_id IS '角色 id';
COMMENT ON COLUMN sys_role_menu.menu_id IS '菜单或按钮 id';

COMMENT ON TABLE sys_role_tool IS '角色与工具的授权关系；不携带部门归属，部门范围只在工具执行时作用于数据访问';
COMMENT ON COLUMN sys_role_tool.role_id IS '角色 id';
COMMENT ON COLUMN sys_role_tool.tool_id IS '被授权的工具 id';

-- ---------------------------------------------------------------------------
-- 日志（只写快照，不参与后续变更）
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_login_log IS '登录日志：部门与操作人按写入时快照落库，不接受后续变更';
COMMENT ON COLUMN sys_login_log.id IS '日志主键（雪花 id）';
COMMENT ON COLUMN sys_login_log.user_id IS '登录用户 id；登录失败且未匹配用户时可为空';
COMMENT ON COLUMN sys_login_log.user_name IS '登录名快照';
COMMENT ON COLUMN sys_login_log.ip IS '客户端 IP';
COMMENT ON COLUMN sys_login_log.user_agent IS '客户端 User-Agent';
COMMENT ON COLUMN sys_login_log.status IS '结果：success 成功 / fail 失败';
COMMENT ON COLUMN sys_login_log.message IS '结果说明或失败原因';
COMMENT ON COLUMN sys_login_log.login_time IS '登录时间';
COMMENT ON COLUMN sys_login_log.dept_id IS '登录时部门快照';
COMMENT ON COLUMN sys_login_log.create_by IS '操作人快照，与 user_id 一致';

COMMENT ON TABLE sys_oper_log IS '操作日志：部门与操作人按写入时快照落库，不接受后续变更';
COMMENT ON COLUMN sys_oper_log.id IS '日志主键（雪花 id）';
COMMENT ON COLUMN sys_oper_log.user_id IS '调用者用户 id';
COMMENT ON COLUMN sys_oper_log.module IS '业务模块';
COMMENT ON COLUMN sys_oper_log.action IS '动作名';
COMMENT ON COLUMN sys_oper_log.method IS 'HTTP 方法';
COMMENT ON COLUMN sys_oper_log.path IS '请求路径';
COMMENT ON COLUMN sys_oper_log.params IS '请求参数 JSON';
COMMENT ON COLUMN sys_oper_log.result IS '结果摘要；失败时为错误信息';
COMMENT ON COLUMN sys_oper_log.cost_ms IS '耗时，单位毫秒';
COMMENT ON COLUMN sys_oper_log.oper_time IS '操作时间';
COMMENT ON COLUMN sys_oper_log.dept_id IS '写入时部门快照';
COMMENT ON COLUMN sys_oper_log.create_by IS '写入时操作人快照';

-- ---------------------------------------------------------------------------
-- 字典
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_dict_type IS '字典类型：可配置枚举统一收敛到字典管理，前端按 code 拉取启用项渲染';
COMMENT ON COLUMN sys_dict_type.id IS '字典类型主键（雪花 id）';
COMMENT ON COLUMN sys_dict_type.code IS '字典类型编码，全局唯一';
COMMENT ON COLUMN sys_dict_type.name IS '字典类型名称';
COMMENT ON COLUMN sys_dict_type.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_dict_type.remark IS '备注';
COMMENT ON COLUMN sys_dict_type.created_at IS '创建时间';
COMMENT ON COLUMN sys_dict_type.updated_at IS '更新时间';

COMMENT ON TABLE sys_dict_item IS '字典项：同一字典类型下 value 唯一';
COMMENT ON COLUMN sys_dict_item.id IS '字典项主键（雪花 id）';
COMMENT ON COLUMN sys_dict_item.type_id IS '所属字典类型 id';
COMMENT ON COLUMN sys_dict_item.label IS '展示文案';
COMMENT ON COLUMN sys_dict_item.value IS '存储值';
COMMENT ON COLUMN sys_dict_item.sort IS '排序值，越小越靠前';
COMMENT ON COLUMN sys_dict_item.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_dict_item.remark IS '备注';
COMMENT ON COLUMN sys_dict_item.created_at IS '创建时间';
COMMENT ON COLUMN sys_dict_item.updated_at IS '更新时间';

-- ---------------------------------------------------------------------------
-- 配置参数
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_config IS '配置参数：全局运行参数，不参与数据范围；读取按 key 走缓存，写入使缓存失效';
COMMENT ON COLUMN sys_config.id IS '参数主键（雪花 id）';
COMMENT ON COLUMN sys_config.config_key IS '参数键，代码读取的唯一标识，创建后不可修改';
COMMENT ON COLUMN sys_config.config_name IS '参数名称';
COMMENT ON COLUMN sys_config.config_value IS '参数值，统一以字符串存储';
COMMENT ON COLUMN sys_config.remark IS '备注';
COMMENT ON COLUMN sys_config.status IS '状态：0 停用 / 1 启用';
COMMENT ON COLUMN sys_config.created_at IS '创建时间';
COMMENT ON COLUMN sys_config.updated_at IS '更新时间';

-- ---------------------------------------------------------------------------
-- 文件存储
-- ---------------------------------------------------------------------------

COMMENT ON TABLE sys_storage IS '存储连接：本地磁盘与 S3 兼容对象存储；全局配置，豁免数据范围';
COMMENT ON COLUMN sys_storage.id IS '存储连接主键（雪花 id）';
COMMENT ON COLUMN sys_storage.name IS '连接名称，全局唯一';
COMMENT ON COLUMN sys_storage.driver IS '驱动：local 本地磁盘 / s3 对象存储';
COMMENT ON COLUMN sys_storage.root_path IS '本地驱动的根目录';
COMMENT ON COLUMN sys_storage.endpoint IS 'S3 兼容服务地址';
COMMENT ON COLUMN sys_storage.region IS 'S3 区域';
COMMENT ON COLUMN sys_storage.bucket IS 'S3 桶名';
COMMENT ON COLUMN sys_storage.access_key IS '访问密钥 id';
COMMENT ON COLUMN sys_storage.secret_key IS '访问密钥，接口返回时脱敏';
COMMENT ON COLUMN sys_storage.is_default IS '是否为默认连接；全局最多一个为真';
COMMENT ON COLUMN sys_storage.status IS '状态：1 启用 / 0 禁用';
COMMENT ON COLUMN sys_storage.remark IS '备注';
COMMENT ON COLUMN sys_storage.created_at IS '创建时间';
COMMENT ON COLUMN sys_storage.updated_at IS '更新时间';

COMMENT ON TABLE sys_file IS '文件元数据：受控资源，携带部门与上传人归属；只存内容哈希，不存桶名、路径或 URL';
COMMENT ON COLUMN sys_file.id IS '文件主键（雪花 id）';
COMMENT ON COLUMN sys_file.storage_id IS '所属存储连接 id';
COMMENT ON COLUMN sys_file.content_hash IS '内容哈希；对象 key 由哈希派生，不同存储后端共用同一布局';
COMMENT ON COLUMN sys_file.name IS '原始文件名';
COMMENT ON COLUMN sys_file.ext IS '扩展名';
COMMENT ON COLUMN sys_file.mime IS 'MIME 类型';
COMMENT ON COLUMN sys_file.size IS '文件大小，单位字节';
COMMENT ON COLUMN sys_file.dept_id IS '归属部门，数据范围判定依据';
COMMENT ON COLUMN sys_file.create_by IS '上传人用户 id';
COMMENT ON COLUMN sys_file.create_time IS '创建时间';
COMMENT ON COLUMN sys_file.update_by IS '最后修改人用户 id';
COMMENT ON COLUMN sys_file.update_time IS '更新时间';

COMMENT ON TABLE sys_storage_setting IS '全局上传设置：单行表，id 固定为 1，对所有存储连接生效';
COMMENT ON COLUMN sys_storage_setting.id IS '单行主键，固定为 1';
COMMENT ON COLUMN sys_storage_setting.max_upload_mb IS '单文件上传上限，单位 MB，全部存储连接共用';
COMMENT ON COLUMN sys_storage_setting.update_by IS '最后修改人用户 id';
COMMENT ON COLUMN sys_storage_setting.updated_at IS '更新时间';

-- ---------------------------------------------------------------------------
-- 大模型对话
-- ---------------------------------------------------------------------------

COMMENT ON TABLE llm_conversation IS '大模型会话：归属单个用户，读取与写入始终按会话归属校验';
COMMENT ON COLUMN llm_conversation.id IS '会话主键（雪花 id）';
COMMENT ON COLUMN llm_conversation.user_id IS '会话归属用户 id，越权校验的唯一依据';
COMMENT ON COLUMN llm_conversation.title IS '会话标题；初始为「新对话」，首轮回复后由模型总结覆盖';
COMMENT ON COLUMN llm_conversation.next_seq IS '下一条消息序号；在会话行上原子自增，避免并发重号';
COMMENT ON COLUMN llm_conversation.last_message_at IS '最后消息时间，会话列表按其倒序';
COMMENT ON COLUMN llm_conversation.created_at IS '创建时间';
COMMENT ON COLUMN llm_conversation.updated_at IS '更新时间';

COMMENT ON TABLE llm_message IS '大模型会话消息：按 (conversation_id, seq) 唯一递增';
COMMENT ON COLUMN llm_message.id IS '消息主键（雪花 id）';
COMMENT ON COLUMN llm_message.conversation_id IS '所属会话 id';
COMMENT ON COLUMN llm_message.seq IS '会话内递增序号，与 conversation_id 组合唯一';
COMMENT ON COLUMN llm_message.role IS '角色：system / user / assistant / tool';
COMMENT ON COLUMN llm_message.content IS '消息正文，纯文本；附件另行记录';
COMMENT ON COLUMN llm_message.created_at IS '创建时间';

COMMENT ON TABLE llm_message_attachment IS '大模型消息附件：只记文件 id 与展示快照，字节保存在对象存储';
COMMENT ON COLUMN llm_message_attachment.id IS '附件主键（雪花 id）';
COMMENT ON COLUMN llm_message_attachment.conversation_id IS '所属会话 id，便于按会话校验归属';
COMMENT ON COLUMN llm_message_attachment.message_id IS '所属消息 id';
COMMENT ON COLUMN llm_message_attachment.file_id IS '引用 sys_file.id，唯一权威引用';
COMMENT ON COLUMN llm_message_attachment.name IS '展示用文件名快照，文件改名不影响历史展示';
COMMENT ON COLUMN llm_message_attachment.mime IS '展示用 MIME 类型快照';
COMMENT ON COLUMN llm_message_attachment.size IS '展示用文件大小快照，单位字节';
COMMENT ON COLUMN llm_message_attachment.path IS '文件夹内相对路径，仅用于展示，不参与任何路径语义';
COMMENT ON COLUMN llm_message_attachment.sort IS '客户端上传顺序';
COMMENT ON COLUMN llm_message_attachment.batch_id IS '同一次批量或文件夹上传的分组标识';
COMMENT ON COLUMN llm_message_attachment.created_at IS '创建时间';
