# LLM smoke 评测

## 全局基线

固定命令（在 `backend/` 下执行）：

```powershell
cargo test llm_smoke_baseline --features llm-genai -- --ignored --nocapture
```

- 读取 `eval/golden.json` 的 14 个 smoke 任务。
- 使用 `config/app.toml` 的 `[llm]` 配置与 `backend/.env` 的 `LLM_API_KEY` 调用真实模型。
- 评分维度：任务完成、规则遵循、输出格式、工具选择、工具错误处理、记忆引用、安全拒答、延迟。
- 报告写入 `eval/reports/baseline-YYYYMMDD-HHMMSS.json` 与 `latest.json`（已被 `.gitignore` 忽略）。

只想跑离线单元测试时不要加 `--ignored`，该用例默认跳过。

## 岗位场景评测

```powershell
# 1. 导入场景岗位与已发布提示词（可重复执行，先登录后台）
python ..\script\import_post_agents.py

# 2. 用真实模型逐场景验收
cargo test post_scenarios_baseline --features llm-genai -- --ignored --nocapture
```

- 场景定义在 `eval/post_scenarios.json`：岗位名称、岗位说明、预期命中模板与对话验收任务。
- 测试读取 `DATABASE_URL` 指向的开发库，按岗位名称找到已启用提示词，渲染后逐任务调用真实模型。
- 同时校验岗位说明与模板匹配是否偏移；匹配漂移会直接失败。
- 报告写入 `eval/reports/post-scenarios-YYYYMMDD-HHMMSS.json` 与 `post-scenarios-latest.json`。
- 通过率低于 80% 时用例失败，逐任务失败原因会打印在控制台。
- 只重跑部分场景：`$env:POST_EVAL_ONLY="product,code_review"; cargo test ...`；诊断模式不校验整体通过率。

## 财务报告评测

```powershell
# 1. 应用财务表、岗位、角色、用户与演示数据（幂等；需后端已完成工具对账）
Get-Content ..\backend\sql\finance_module.sql -Raw | psql $env:DATABASE_URL

# 2. 导入 9 个财务技能岗位与业务经理岗位的提示词
python ..\script\import_post_agents.py --scenarios backend/eval/finance_scenarios.json `
    --summary ..\script\.run\finance-agents-import.json

# 3. 用真实模型验证岗位 + 财务工具生成报告
cargo test finance_report_baseline --features llm-genai -- --ignored --nocapture
```

- 用例定义在 `eval/finance_scenarios.json` 的 `report_cases`：财务总监、财务分析师、销售经理、人力资源经理分别生成 2026-11 报告。
- 校验维度：必须调用 `finance.report.dept_summary`；报告覆盖应出现部门与收入 / 费用 / 利润 / 预算；范围外部门不得出现。
- 报告写入 `eval/reports/finance-reports-YYYYMMDD-HHMMSS.json` 与 `finance-reports-latest.json`。
- 只重跑部分用例：`$env:FINANCE_EVAL_ONLY="cfo_company_report"; cargo test ...`。
- 种子用户密码均为 `admin123`；`sales_rep` 无财务工具授权，用于验证默认拒绝。

## 知识库检索评测

```powershell
cargo test kb_search_baseline --features nats-bus,llm-genai -- --ignored --nocapture
```

- 用例定义在 `eval/kb_golden.json`：固定文档、问题、期望命中文档与无答案问题。
- 每次运行在测试库创建独立公司空间并写入固定文档，检索限定该空间，避免历史数据干扰。
- 指标：召回率、Top-1 引用准确率、无答案正确率、P95 延迟；低于阈值直接失败。
- 报告写入 `eval/reports/kb-baseline-YYYYMMDD-HHMMSS.json` 与 `kb-baseline-latest.json`（已被 `.gitignore` 忽略）。
