-- lingo-admin 本地演示种子数据（仅用于 backend/deploy/demo）
--
-- 目标：不依赖任何模型 Key，跑通「同一后台、两个岗位、两套知识空间」的隔离演示。
-- 依赖：backend/sql/lingomesh_init.sql 已先执行（管理员、菜单与工具注册表已存在）。
-- 口令：演示用户与 admin 共用 argon2 哈希，密码均为 admin123；仅限本机演示。
-- 说明：所有 id 使用 930000000000000xxx 段，避免与初始化快照的雪花 id 冲突。

BEGIN;

-- 1. 售后部门（财务部 900101 已由初始化快照创建）
INSERT INTO sys_dept (id, pid, name, sort, status, ancestors, dept_type)
VALUES (930000000000000201, 234599166771331073, '售后部', 40, 1, '0,234599166771331073', 'department')
ON CONFLICT (id) DO NOTHING;

-- 2. 演示角色：售后工程师（仅售后知识空间与只读工具）
INSERT INTO sys_role (id, code, name, data_scope, status, remark)
VALUES (930000000000000101, 'after_sales', '售后工程师', 'dept', 1, '演示角色：仅售后知识空间与只读工具')
ON CONFLICT (id) DO NOTHING;

-- 3. 演示用户（密码均为 admin123，禁止用于真实环境）
INSERT INTO sys_user (id, dept_id, user_name, password_hash, nickname, status, must_change_password, create_by, update_by)
VALUES
  (930000000000000301, 930000000000000201, 'shouhou', '$argon2id$v=19$m=19456,t=2,p=1$Ghs30WMQ4ik86xKWX3oCQw$drgpQpW+bE0Pnml2ON4hRw8l8gVoeG90KKQ0Hkn7hII', '售后工程师', 1, false, 234599166771462145, 234599166771462145),
  (930000000000000302, 900101, 'caiwu', '$argon2id$v=19$m=19456,t=2,p=1$Ghs30WMQ4ik86xKWX3oCQw$drgpQpW+bE0Pnml2ON4hRw8l8gVoeG90KKQ0Hkn7hII', '财务专员', 1, false, 234599166771462145, 234599166771462145)
ON CONFLICT (id) DO NOTHING;

-- 3.1 演示模式把初始管理员口令固定为 admin123（仅限本机演示，真实部署勿执行）
UPDATE sys_user
SET password_hash = '$argon2id$v=19$m=19456,t=2,p=1$Ghs30WMQ4ik86xKWX3oCQw$drgpQpW+bE0Pnml2ON4hRw8l8gVoeG90KKQ0Hkn7hII',
    must_change_password = TRUE,
    token_version = token_version + 1
WHERE user_name = 'admin';

-- 4. 用户与角色：财务用户复用初始化快照中的 finance_director（903001）
INSERT INTO sys_user_role (user_id, role_id)
SELECT v.user_id, v.role_id
FROM (VALUES
  (930000000000000301::bigint, 930000000000000101::bigint),
  (930000000000000302::bigint, 903001::bigint)
) AS v(user_id, role_id)
WHERE NOT EXISTS (
  SELECT 1 FROM sys_user_role ur WHERE ur.user_id = v.user_id AND ur.role_id = v.role_id
);

-- 5. 菜单与工具授权：两个角色都能看到首页与知识库，但知识空间授权不同
--    菜单树需包含祖先节点，否则前端只授子级时父级不会渲染。
INSERT INTO sys_role_menu (role_id, menu_id)
SELECT v.role_id, m.id
FROM (VALUES
  (930000000000000101::bigint),
  (903001::bigint)
) AS v(role_id)
CROSS JOIN sys_menu m
WHERE m.name IN ('home', 'knowledge', 'knowledgeLibrary', 'kbRead', 'kbAsk')
  AND NOT EXISTS (
    SELECT 1 FROM sys_role_menu rm WHERE rm.role_id = v.role_id AND rm.menu_id = m.id
  );

INSERT INTO sys_role_tool (role_id, tool_id)
SELECT v.role_id, t.id
FROM (VALUES
  (930000000000000101::bigint),
  (903001::bigint)
) AS v(role_id)
CROSS JOIN sys_tool t
WHERE t.name IN ('kb.read', 'kb.ask', 'kb.search')
  AND NOT EXISTS (
    SELECT 1 FROM sys_role_tool rt WHERE rt.role_id = v.role_id AND rt.tool_id = t.id
  );

-- 6. 两个部门知识空间：部门归属决定基线可见性，角色授权补充“问”等级
INSERT INTO kb_space (id, name, description, space_type, owner_id, dept_id, status, created_by)
VALUES
  (930000000000000501, '售后知识库', '设备故障处理与售后响应（演示数据）', 2, 234599166771462145, 930000000000000201, 1, 234599166771462145),
  (930000000000000502, '财务知识库', '差旅报销与费用审批（演示数据）', 2, 234599166771462145, 900101, 1, 234599166771462145)
ON CONFLICT (id) DO NOTHING;

INSERT INTO kb_space_grant (id, space_id, role_id, grant_level, created_by)
SELECT v.id, v.space_id, v.role_id, 2, 234599166771462145
FROM (VALUES
  (930000000000000601::bigint, 930000000000000501::bigint, 930000000000000101::bigint),
  (930000000000000602::bigint, 930000000000000502::bigint, 903001::bigint)
) AS v(id, space_id, role_id)
WHERE NOT EXISTS (
  SELECT 1 FROM kb_space_grant g WHERE g.space_id = v.space_id AND g.role_id = v.role_id
);

-- 7. 目录、文档与切片：关键词检索直接读取 kb_chunk，status=2 表示已完成摄取
INSERT INTO kb_folder (id, space_id, parent_id, name, ancestors, doc_count, sort, created_by)
VALUES
  (930000000000000701, 930000000000000501, NULL, '故障与响应', '', 2, 0, 234599166771462145),
  (930000000000000702, 930000000000000502, NULL, '差旅与费用', '', 2, 0, 234599166771462145)
ON CONFLICT (id) DO NOTHING;

INSERT INTO kb_document (id, space_id, folder_id, title, doc_type, source_type, status, chunk_count, created_by)
VALUES
  (930000000000000801, 930000000000000501, 930000000000000701, '设备主板过热故障处理手册', 'markdown', 'upload', 2, 1, 234599166771462145),
  (930000000000000802, 930000000000000501, 930000000000000701, '售后响应时效说明', 'markdown', 'upload', 2, 1, 234599166771462145),
  (930000000000000803, 930000000000000502, 930000000000000702, '差旅报销制度', 'markdown', 'upload', 2, 1, 234599166771462145),
  (930000000000000804, 930000000000000502, 930000000000000702, '费用审批流程', 'markdown', 'upload', 2, 1, 234599166771462145)
ON CONFLICT (id) DO NOTHING;

INSERT INTO kb_chunk (id, space_id, doc_id, seq, content, token_count)
VALUES
  (930000000000000901, 930000000000000501, 930000000000000801, 1,
   '设备主板过热故障处理：断电后先检查散热风扇与风道，清理积尘并更换失效风扇；主板温度持续超过 85 摄氏度时停止使用并返厂检测。保修期内非人为损坏可免费更换主板，需提供设备序列号与购买凭证。',
   96),
  (930000000000000902, 930000000000000501, 930000000000000802, 1,
   '售后响应时效：一线城市 4 小时内响应、48 小时内上门；二线及以下城市 8 小时内响应、72 小时内上门。备件缺货时需在 24 小时内告知客户预计到货时间。',
   82),
  (930000000000000903, 930000000000000502, 930000000000000803, 1,
   '差旅报销制度：一线城市住宿标准每晚不超过 600 元，其他城市不超过 400 元；报销必须提供增值税发票与行程单，超标准部分需部门负责人书面说明。',
   84),
  (930000000000000904, 930000000000000502, 930000000000000804, 1,
   '费用审批流程：单笔费用超过 5000 元需部门负责人与财务总监双签；超过 20000 元需总经理审批。审批通过后由财务在 3 个工作日内付款。',
   76)
ON CONFLICT (id) DO NOTHING;

COMMIT;
