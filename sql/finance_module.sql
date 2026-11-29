-- 财务模块：科目、凭证（单行分录）、部门预算，以及财务岗位 / 角色 / 用户种子数据
--
-- 幂等，可重复执行。执行顺序建议：
--   1. 后端使用包含 finance.* 工具的代码启动过至少一次（reconcile_tools 已补登工具）；
--   2. 应用本脚本（角色-工具授权按工具名关联，工具未登记时该段不产生行，可稍后重跑）。
--
-- 数据范围：fin_voucher.dept_id 表达部门归属，fin_voucher.created_by 表达本人归属；
-- fin_budget 为部门级预算，无本人归属。读取一律经调用者范围条件收窄。

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. 表结构（存量库增量补齐；空库同样可执行）
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.fin_account (
    id          bigint PRIMARY KEY,
    code        text NOT NULL UNIQUE,
    name        text NOT NULL,
    category    text NOT NULL CHECK (category = ANY (ARRAY['revenue'::text, 'expense'::text])),
    status      smallint NOT NULL DEFAULT 1,
    created_at  timestamptz NOT NULL DEFAULT now()
);

COMMENT ON TABLE public.fin_account IS '财务科目：收入 / 费用两类，供凭证引用与报表汇总';
COMMENT ON COLUMN public.fin_account.category IS '科目类别：revenue 收入 / expense 费用';

CREATE TABLE IF NOT EXISTS public.fin_voucher (
    id            bigint PRIMARY KEY,
    voucher_no    text NOT NULL UNIQUE,
    dept_id       bigint NOT NULL REFERENCES public.sys_dept (id),
    period        text NOT NULL,
    voucher_date  date NOT NULL,
    account_id    bigint NOT NULL REFERENCES public.fin_account (id),
    summary       text NOT NULL,
    debit_cents   bigint NOT NULL DEFAULT 0,
    credit_cents  bigint NOT NULL DEFAULT 0,
    created_by    bigint NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now()
);

COMMENT ON TABLE public.fin_voucher IS '财务凭证（单行分录）：按部门归属，受调用者数据范围约束';
COMMENT ON COLUMN public.fin_voucher.period IS '会计期间：YYYY-MM';
COMMENT ON COLUMN public.fin_voucher.debit_cents IS '借方金额，单位：分';
COMMENT ON COLUMN public.fin_voucher.credit_cents IS '贷方金额，单位：分';

CREATE INDEX IF NOT EXISTS idx_fin_voucher_period_dept
    ON public.fin_voucher (period, dept_id);
CREATE INDEX IF NOT EXISTS idx_fin_voucher_created_by
    ON public.fin_voucher (created_by);

CREATE TABLE IF NOT EXISTS public.fin_budget (
    id            bigint PRIMARY KEY,
    dept_id       bigint NOT NULL REFERENCES public.sys_dept (id),
    period        text NOT NULL,
    category      text NOT NULL CHECK (category = ANY (ARRAY['revenue'::text, 'expense'::text])),
    amount_cents  bigint NOT NULL DEFAULT 0,
    created_at    timestamptz NOT NULL DEFAULT now()
);

COMMENT ON TABLE public.fin_budget IS '部门预算：按部门 + 期间 + 收支类别唯一，用于预算执行分析';
COMMENT ON COLUMN public.fin_budget.amount_cents IS '预算金额，单位：分';

CREATE UNIQUE INDEX IF NOT EXISTS uq_fin_budget_dept_period_category
    ON public.fin_budget (dept_id, period, category);

-- ---------------------------------------------------------------------------
-- 2. 组织：财务部与两个销售小组（用于验证部门及子部门数据范围）
-- ---------------------------------------------------------------------------
INSERT INTO public.sys_dept (id, pid, name, sort, leader, status, ancestors, dept_type)
VALUES
    (900101, 234599166771331073, '财务部', 30, '财务总监', 1, '0,234599166771331073', 'department'),
    (900102, 383176080913207296, '华东销售部', 10, '销售经理', 1, '0,234599166771331073,383176080913207296', 'team'),
    (900103, 383176080913207296, '华南销售部', 20, '销售经理', 1, '0,234599166771331073,383176080913207296', 'team')
ON CONFLICT (id) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 3. 岗位：9 个财务技能岗位 + 2 个业务部门管理岗位
-- ---------------------------------------------------------------------------
INSERT INTO public.sys_post (id, name, description, sort, status)
VALUES
    (901001, '簿记与财务总监', '负责总账与明细账维护、月度结账、科目对账和内部控制，确保凭证真实完整、账实相符并满足审计要求。', 201, 1),
    (901002, '财务分析师', '负责财务分析、三表联动建模、差异归因与敏感性分析，为经营决策提供可追溯的财务模型和结论。', 202, 1),
    (901003, '财务预测师', '负责财务预测与滚动预测，维护收入、成本与现金流预测模型，跟踪预测准确率并输出情景预测结论。', 203, 1),
    (901004, 'FP&A 分析师', '负责经营分析、预算编制与管理报表，作为业务伙伴跟踪计划执行，输出经营分析结论与改进建议。', 204, 1),
    (901005, '财务反欺诈检测师', '负责财务反欺诈与舞弊风险监测，识别异常交易与可疑报销，组织调查并完善防控规则。', 205, 1),
    (901006, '港股合规审查员', '负责港股上市公司合规审查，对照联交所上市规则检查信息披露、关联交易与持牌合规要求。', 206, 1),
    (901007, '投资研究员', '负责投资研究与尽职调查，覆盖投资标的的商业模式、估值判断与风险清单，输出研究结论。', 207, 1),
    (901008, '发票管理员', '负责发票与票据全流程管理，处理开票、收票、报销与应收应付核对，保证票据合规与账务一致。', 208, 1),
    (901009, '税务策略师', '负责税务策略与纳税合规，评估税收优惠、转让定价与税务风险，输出可执行的税筹方案。', 209, 1),
    (901010, '销售经理', '负责销售部门经营管理，跟踪销售收入、费用与预算执行，组织部门财务分析与差异改进。', 210, 1),
    (901011, '人力资源经理', '负责人力资源部门管理，跟踪人工成本与费用预算执行，组织部门财务分析并控制成本偏差。', 211, 1)
ON CONFLICT (name) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 4. 角色：财务总监（全部数据）、财务分析师（全部数据）、销售经理（本部门及以下）、
--    人力资源经理（本部门）
-- ---------------------------------------------------------------------------
INSERT INTO public.sys_role (id, code, name, data_scope, status, remark)
VALUES
    (903001, 'finance_director', '财务总监', 'all', 1, '财务模块：全公司财务数据只读'),
    (903002, 'finance_analyst', '财务分析师', 'all', 1, '财务模块：全公司财务数据只读'),
    (903003, 'sales_manager', '销售经理', 'dept_and_children', 1, '财务模块：本部门及下属部门'),
    (903004, 'hr_manager', '人力资源经理', 'dept', 1, '财务模块：本部门')
ON CONFLICT (code) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 5. 用户：密码均为 admin123（复用初始化管理员的 argon2 哈希）
-- ---------------------------------------------------------------------------
INSERT INTO public.sys_user
    (id, dept_id, user_name, password_hash, nickname, status, remark, create_by, post_id)
VALUES
    (902001, 900101, 'cfo',
     '$argon2id$v=19$m=19456,t=2,p=1$Dhj05l6dUYy2jB/f2C223A$25BzgSrfHsCWkyrHxI2G7F2DvQw8ICAKuA8kCsIokrc',
     '财务总监', 1, '财务模块种子用户', 234599166771462145,
     (SELECT id FROM public.sys_post WHERE name = '簿记与财务总监')),
    (902002, 900101, 'fin_analyst',
     '$argon2id$v=19$m=19456,t=2,p=1$Dhj05l6dUYy2jB/f2C223A$25BzgSrfHsCWkyrHxI2G7F2DvQw8ICAKuA8kCsIokrc',
     '财务分析师', 1, '财务模块种子用户', 234599166771462145,
     (SELECT id FROM public.sys_post WHERE name = '财务分析师')),
    (902003, 900101, 'fpna',
     '$argon2id$v=19$m=19456,t=2,p=1$Dhj05l6dUYy2jB/f2C223A$25BzgSrfHsCWkyrHxI2G7F2DvQw8ICAKuA8kCsIokrc',
     'FP&A 分析师', 1, '财务模块种子用户', 234599166771462145,
     (SELECT id FROM public.sys_post WHERE name = 'FP&A 分析师')),
    (902004, 383176080913207296, 'sales_mgr',
     '$argon2id$v=19$m=19456,t=2,p=1$Dhj05l6dUYy2jB/f2C223A$25BzgSrfHsCWkyrHxI2G7F2DvQw8ICAKuA8kCsIokrc',
     '销售经理', 1, '销售部负责人，种子用户', 234599166771462145,
     (SELECT id FROM public.sys_post WHERE name = '销售经理')),
    (902005, 383176145723592704, 'hr_mgr',
     '$argon2id$v=19$m=19456,t=2,p=1$Dhj05l6dUYy2jB/f2C223A$25BzgSrfHsCWkyrHxI2G7F2DvQw8ICAKuA8kCsIokrc',
     '人力资源经理', 1, '人力资源负责人，种子用户', 234599166771462145,
     (SELECT id FROM public.sys_post WHERE name = '人力资源经理')),
    (902006, 900102, 'sales_rep',
     '$argon2id$v=19$m=19456,t=2,p=1$Dhj05l6dUYy2jB/f2C223A$25BzgSrfHsCWkyrHxI2G7F2DvQw8ICAKuA8kCsIokrc',
     '销售专员', 1, '华东销售部专员，无财务工具授权', 234599166771462145,
     (SELECT id FROM public.sys_post WHERE name = '销售经理'))
ON CONFLICT (user_name) DO NOTHING;

-- 用户-角色：按角色编码关联，避免脚本重跑时角色 id 漂移
INSERT INTO public.sys_user_role (user_id, role_id)
SELECT u.id, r.id
FROM public.sys_user u
JOIN public.sys_role r ON r.code = 'finance_director'
WHERE u.user_name = 'cfo'
ON CONFLICT DO NOTHING;

INSERT INTO public.sys_user_role (user_id, role_id)
SELECT u.id, r.id
FROM public.sys_user u
JOIN public.sys_role r ON r.code = 'finance_analyst'
WHERE u.user_name IN ('fin_analyst', 'fpna')
ON CONFLICT DO NOTHING;

INSERT INTO public.sys_user_role (user_id, role_id)
SELECT u.id, r.id
FROM public.sys_user u
JOIN public.sys_role r ON r.code = 'sales_manager'
WHERE u.user_name = 'sales_mgr'
ON CONFLICT DO NOTHING;

INSERT INTO public.sys_user_role (user_id, role_id)
SELECT u.id, r.id
FROM public.sys_user u
JOIN public.sys_role r ON r.code = 'hr_manager'
WHERE u.user_name = 'hr_mgr'
ON CONFLICT DO NOTHING;

-- 销售专员仅保留内置普通用户角色（无财务工具）
INSERT INTO public.sys_user_role (user_id, role_id)
SELECT u.id, r.id
FROM public.sys_user u
JOIN public.sys_role r ON r.code = 'user'
WHERE u.user_name = 'sales_rep'
ON CONFLICT DO NOTHING;

-- ---------------------------------------------------------------------------
-- 6. 角色-工具授权：按工具名关联；工具尚未登记时静默跳过，可稍后重跑
-- ---------------------------------------------------------------------------
INSERT INTO public.sys_role_tool (role_id, tool_id)
SELECT r.id, t.id
FROM public.sys_role r
JOIN public.sys_tool t ON t.name IN (
    'finance.account.list',
    'finance.voucher.list',
    'finance.voucher.get',
    'finance.budget.list',
    'finance.report.dept_summary'
)
WHERE r.code = 'finance_director'
ON CONFLICT DO NOTHING;

INSERT INTO public.sys_role_tool (role_id, tool_id)
SELECT r.id, t.id
FROM public.sys_role r
JOIN public.sys_tool t ON t.name IN (
    'finance.account.list',
    'finance.voucher.list',
    'finance.voucher.get',
    'finance.budget.list',
    'finance.report.dept_summary'
)
WHERE r.code = 'finance_analyst'
ON CONFLICT DO NOTHING;

INSERT INTO public.sys_role_tool (role_id, tool_id)
SELECT r.id, t.id
FROM public.sys_role r
JOIN public.sys_tool t ON t.name IN (
    'finance.voucher.list',
    'finance.report.dept_summary'
)
WHERE r.code IN ('sales_manager', 'hr_manager')
ON CONFLICT DO NOTHING;

-- 会话入口：财务相关角色可用聊天助手（岗位白名单再与授权取交集）
INSERT INTO public.sys_role_tool (role_id, tool_id)
SELECT r.id, t.id
FROM public.sys_role r
JOIN public.sys_tool t ON t.name IN ('llm.chat', 'user.me')
WHERE r.code IN ('finance_director', 'finance_analyst', 'sales_manager', 'hr_manager')
ON CONFLICT DO NOTHING;

-- ---------------------------------------------------------------------------
-- 7. 财务科目
-- ---------------------------------------------------------------------------
INSERT INTO public.fin_account (id, code, name, category, status)
VALUES
    (904001, '4001', '主营业务收入', 'revenue', 1),
    (904002, '6051', '其他业务收入', 'revenue', 1),
    (904003, '6001', '销售费用', 'expense', 1),
    (904004, '6002', '管理费用', 'expense', 1),
    (904005, '6003', '研发费用', 'expense', 1),
    (904006, '6401', '主营业务成本', 'expense', 1)
ON CONFLICT (code) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 8. 2026-11 凭证与预算（金额单位：分）
--    销售部：收入 1,280,000 / 费用 760,000
--    华东销售部：收入 520,000 / 费用 210,000
--    华南销售部：收入 480,000 / 费用 180,000
--    人力资源：费用 320,000
--    财务部：费用 180,000
-- ---------------------------------------------------------------------------
INSERT INTO public.fin_voucher
    (id, voucher_no, dept_id, period, voucher_date, account_id, summary, debit_cents, credit_cents, created_by)
VALUES
    (905001, '202611-XS-001', 383176080913207296, '2026-11', DATE '2026-11-05', 904001, '软件产品销售回款', 0, 100000000, 902004),
    (905002, '202611-XS-002', 383176080913207296, '2026-11', DATE '2026-11-18', 904001, '渠道服务收入', 0, 28000000, 902004),
    (905003, '202611-XS-003', 383176080913207296, '2026-11', DATE '2026-11-12', 904003, '市场推广与差旅费用', 46000000, 0, 902004),
    (905004, '202611-XS-004', 383176080913207296, '2026-11', DATE '2026-11-25', 904006, '项目交付成本', 30000000, 0, 902004),
    (905005, '202611-HD-001', 900102, '2026-11', DATE '2026-11-09', 904001, '华东区软件销售收入', 0, 52000000, 902006),
    (905006, '202611-HD-002', 900102, '2026-11', DATE '2026-11-20', 904003, '华东区市场费用', 21000000, 0, 902006),
    (905007, '202611-HN-001', 900103, '2026-11', DATE '2026-11-15', 904001, '华南区软件销售收入', 0, 48000000, 902004),
    (905008, '202611-HN-002', 900103, '2026-11', DATE '2026-11-22', 904003, '华南区市场费用', 18000000, 0, 902004),
    (905009, '202611-HR-001', 383176145723592704, '2026-11', DATE '2026-11-28', 904004, '人力成本与社保公积金', 32000000, 0, 902005),
    (905010, '202611-CW-001', 900101, '2026-11', DATE '2026-11-26', 904004, '审计与咨询服务费', 18000000, 0, 902001),
    -- 2026-10：销售部历史数据，用于验证期间过滤
    (905011, '202610-XS-001', 383176080913207296, '2026-10', DATE '2026-10-10', 904001, '十月产品销售回款', 0, 110000000, 902004),
    (905012, '202610-XS-002', 383176080913207296, '2026-10', DATE '2026-10-24', 904003, '十月市场与差旅费用', 69000000, 0, 902004)
ON CONFLICT (voucher_no) DO NOTHING;

INSERT INTO public.fin_budget (id, dept_id, period, category, amount_cents)
VALUES
    (906001, 383176080913207296, '2026-11', 'revenue', 150000000),
    (906002, 383176080913207296, '2026-11', 'expense', 70000000),
    (906003, 900102, '2026-11', 'revenue', 50000000),
    (906004, 900102, '2026-11', 'expense', 24000000),
    (906005, 900103, '2026-11', 'revenue', 45000000),
    (906006, 900103, '2026-11', 'expense', 22000000),
    (906007, 383176145723592704, '2026-11', 'expense', 30000000),
    (906008, 900101, '2026-11', 'expense', 20000000),
    (906009, 383176080913207296, '2026-10', 'revenue', 100000000),
    (906010, 383176080913207296, '2026-10', 'expense', 65000000)
ON CONFLICT (dept_id, period, category) DO NOTHING;

COMMIT;
