-- 文件管理增强：全局上传设置（单行）与上传去重约束
-- 上传大小上限为全局统一配置，在「文件管理 → 存储配置」中修改，对所有存储连接生效。

-- 1. 全局存储设置：单行表，id 固定为 1
CREATE TABLE IF NOT EXISTS sys_storage_setting (
    id SMALLINT PRIMARY KEY,
    max_upload_mb BIGINT NOT NULL,
    update_by BIGINT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_storage_setting_single CHECK (id = 1),
    CONSTRAINT ck_storage_setting_upload CHECK (max_upload_mb > 0)
);

-- 2. 上传去重：同一上传人同一内容哈希只保留一个文件 id
-- 先合并历史重复元数据（对象按哈希共用，删除多余行不影响存储对象）
DELETE FROM sys_file a
USING sys_file b
WHERE a.create_by = b.create_by
  AND a.content_hash = b.content_hash
  AND a.id > b.id;

CREATE UNIQUE INDEX IF NOT EXISTS ux_file_uploader_hash
    ON sys_file (create_by, content_hash);

-- 3. 能力单元登记：修改全局上传设置（注册不产生授权）
DO $$
DECLARE
    v_tool_id BIGINT;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sys_tool WHERE name = 'storage.settings.update') THEN
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_tool_id FROM sys_tool;
        INSERT INTO sys_tool
            (id, name, description, input_schema, exposure, source, version, status, super_only)
        VALUES
            (v_tool_id, 'storage.settings.update', '修改全局上传设置（单文件上限，单位 MB，全部存储连接共用）',
             '{"type":"object","properties":{"maxUploadMb":{"type":"integer","minimum":1,"maximum":1024}},"required":["maxUploadMb"]}'::jsonb,
             'api', 'macro', '0.1.0', 'registered', FALSE);
    END IF;
END $$;

-- 4. 菜单：文件管理页面新增「上传配置」按钮
DO $$
DECLARE
    v_page_id BIGINT;
    v_tool_id BIGINT;
    v_next_id BIGINT;
BEGIN
    SELECT id INTO v_page_id FROM sys_menu WHERE name = 'fileSetting';
    IF v_page_id IS NULL THEN
        RAISE EXCEPTION '未找到文件管理菜单，无法注册上传配置按钮';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM sys_menu WHERE name = 'storageSettings') THEN
        SELECT id INTO v_tool_id FROM sys_tool WHERE name = 'storage.settings.update';
        SELECT COALESCE(MAX(id), 0) + 1 INTO v_next_id FROM sys_menu;
        INSERT INTO sys_menu (id, pid, type, name, title, sort, tool_id)
        VALUES (v_next_id, v_page_id, 'button', 'storageSettings', '上传配置', 8, v_tool_id);
    END IF;
END $$;
