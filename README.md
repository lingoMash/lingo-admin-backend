# lingo-admin-backend

Rust / axum 后台管理基座：认证、RBAC、数据权限、工具注册、文件存储、实时通道与 LLM 运行时。

## 依赖

- Rust 1.97+
- PostgreSQL 16（首次初始化需要 pgvector 扩展）
- 可选：Redis（缓存后端）、NATS（消息总线）

## 配置

```powershell
cp .env.example .env
```

数据库连接串与 JWT 密钥只经环境变量注入，其余运行参数在 `config/app.toml`。

## 运行

```powershell
cargo run --features nats-bus,llm-genai
```

默认监听 `0.0.0.0:8080`，健康检查 `GET /api/health`。

首次启动会执行 `sql/lingomesh_full.sql` 完成建库，并创建管理员 `admin / admin123`，登录后请立即修改密码。

## 记忆快照回放

每次模型调用会把渲染后的记忆段写入 `llm_run_step.context_meta.memorySnapshot`，并用稳定 SHA-256 指纹校验。记忆被删除或替代后，仍可从运行步骤复现当轮注入内容。

```powershell
cargo run --bin llm-replay -- --run-id 123
```

- `DATABASE_URL` 可由 `backend/.env` 提供。
- 输出每次模型调用的 `memoryIds`、`memoryHash` 校验结果与记忆段正文。
- 任一步骤哈希不一致时以退出码 1 结束。

## 分层

`api → service → domain ← infra`：业务模块不依赖数据库驱动与方言，仓储实现集中在 `infra/`。

## 许可

Apache-2.0，详见 `LICENSE` 与 `NOTICE`。
