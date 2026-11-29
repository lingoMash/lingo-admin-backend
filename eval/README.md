# LLM smoke 评测

固定命令（在 `backend/` 下执行）：

```powershell
cargo test llm_smoke_baseline --features llm-genai -- --ignored --nocapture
```

- 读取 `eval/golden.json` 的 14 个 smoke 任务。
- 使用 `config/app.toml` 的 `[llm]` 配置与 `backend/.env` 的 `LLM_API_KEY` 调用真实模型。
- 评分维度：任务完成、规则遵循、输出格式、工具选择、工具错误处理、记忆引用、安全拒答、延迟。
- 报告写入 `eval/reports/baseline-YYYYMMDD-HHMMSS.json` 与 `latest.json`（已被 `.gitignore` 忽略）。

只想跑离线单元测试时不要加 `--ignored`，该用例默认跳过。
