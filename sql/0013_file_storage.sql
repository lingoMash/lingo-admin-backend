-- 文件管理：存储连接配置（全局配置，豁免数据范围）与文件元数据（受控资源）
-- 对象 key 由内容哈希派生（files/<前两位>/<完整哈希>），不同后端共用同一 key 布局；
-- 业务表只存内容哈希，不存桶名、路径或 URL（规范 04「存储」）。

-- 1. 存储连接：本地磁盘与 S3 兼容对象存储
CREATE TABLE IF NOT EXISTS sys_storage (
    id BIGINT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    driver TEXT NOT NULL,
    root_path TEXT,
    endpoint TEXT,
    region TEXT,
    bucket TEXT,
    access_key TEXT,
    secret_key TEXT,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    status SMALLINT NOT NULL DEFAULT 1,
    remark TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_storage_driver CHECK (driver IN ('local', 's3'))
);

-- 仅允许一个默认连接
CREATE UNIQUE INDEX IF NOT EXISTS ux_storage_default
    ON sys_storage (is_default) WHERE is_default;

-- 2. 文件元数据：受控资源，携带部门与上传人归属（规范 02 / ADR 0002）
CREATE TABLE IF NOT EXISTS sys_file (
    id BIGINT PRIMARY KEY,
    storage_id BIGINT NOT NULL REFERENCES sys_storage (id),
    content_hash TEXT NOT NULL,
    name TEXT NOT NULL,
    ext TEXT,
    mime TEXT,
    size BIGINT NOT NULL,
    dept_id BIGINT NOT NULL,
    create_by BIGINT NOT NULL,
    create_time TIMESTAMPTZ NOT NULL DEFAULT now(),
    update_by BIGINT,
    update_time TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_file_storage_hash ON sys_file (storage_id, content_hash);
CREATE INDEX IF NOT EXISTS idx_file_dept ON sys_file (dept_id);
CREATE INDEX IF NOT EXISTS idx_file_create_by ON sys_file (create_by);

-- 3. 能力单元登记（注册不产生授权）
DO $$
DECLARE
    v_tool_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'file.upload') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'file.upload', '上传文件（使用 multipart 上传接口，网关仅登记能力）',
             '{"type":"object","properties":{"storageId":{"oneOf":[{"type":"integer"},{"type":"string"}]}}}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'file.list') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'file.list', '分页查询文件（按调用者数据范围收窄）',
             '{"type":"object","properties":{"page":{"type":"integer","minimum":1},"pageSize":{"type":"integer","minimum":1,"maximum":100},"keyword":{"type":"string"},"storageId":{"oneOf":[{"type":"integer"},{"type":"string"}]},"mime":{"type":"string"}}}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'file.get') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'file.get', '按 id 查询文件详情',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'file.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'file.delete', '删除文件（无其它引用时同时删除存储对象）',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.list') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.list', '查询存储连接清单',
             '{"type":"object","properties":{}}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.get') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.get', '按 id 查询存储连接详情',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.create') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.create', '新增存储连接',
             '{"type":"object","properties":{"name":{"type":"string"},"driver":{"type":"string","enum":["local","s3"]},"rootPath":{"type":"string"},"endpoint":{"type":"string"},"region":{"type":"string"},"bucket":{"type":"string"},"accessKey":{"type":"string"},"secretKey":{"type":"string"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["name","driver"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.update') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.update', '编辑存储连接（secretKey 留空表示保持原值）',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]},"name":{"type":"string"},"driver":{"type":"string","enum":["local","s3"]},"rootPath":{"type":"string"},"endpoint":{"type":"string"},"region":{"type":"string"},"bucket":{"type":"string"},"accessKey":{"type":"string"},"secretKey":{"type":"string"},"status":{"type":"integer"},"remark":{"type":"string"}},"required":["id","name","driver"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.delete') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.delete', '删除存储连接（默认连接或仍有文件引用时拒绝）',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.set_default') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.set_default', '设为默认存储连接',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.test') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.test', '测试存储连接连通性',
             '{"type":"object","properties":{"id":{"oneOf":[{"type":"integer"},{"type":"string"}]}},"required":["id"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;
END $$;

-- 4. 菜单：系统设置下的文件管理页面与操作按钮
DO $$
DECLARE
    v_setting_id BIGINT;
    v_page_id BIGINT;
    v_next_id BIGINT;
    v_tool_id BIGINT;
BEGIN
    SELECT id INTO v_setting_id FROM sys_menu WHERE name = 'setting';
    IF v_setting_id IS NULL THEN
        RAISE EXCEPTION '未找到系统设置目录，无法注册文件管理菜单';
    END IF;

    SELECT id INTO v_page_id FROM sys_menu WHERE name = 'fileSetting';
    IF v_page_id IS NULL THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_page_id FROM sys_menu;
        INSERT INTO sys_menu
            (id, pid, type, name, title, path, component_path, icon, sort, meta, status)
        VALUES
            (v_page_id, v_setting_id, 'menu', 'fileSetting', '文件管理',
             '/setting/file', '/setting/file/index.vue', 'icon-park-outline:file-text', 7, '{}'::jsonb, 1);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'fileUpload') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'file.upload';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'fileUpload', '上传文件', 1, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'fileDelete') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'file.delete';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'fileDelete', '删除文件', 2, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'storageCreate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'storage.create';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'storageCreate', '新增存储连接', 3, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'storageUpdate') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'storage.update';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'storageUpdate', '编辑存储连接', 4, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'storageDelete') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'storage.delete';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'storageDelete', '删除存储连接', 5, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'storageDefault') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'storage.set_default';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'storageDefault', '设为默认连接', 6, v_tool_id);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'storageTest') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'storage.test';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'storageTest', '测试连接', 7, v_tool_id);
    END IF;
END $$;
