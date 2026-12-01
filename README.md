# lingo-admin-backend

Rust / axum 后台管理基座：认证、RBAC、数据权限、工具注册、文件存储、实时通道与 LLM 运行时。

## 依赖

- Rust 1.97+
- PostgreSQL 16（首次初始化需要 pgvector 扩展）
- 可选：Redis（缓存后端）、NATS（消息总线）

## 最小 Quickstart

以下命令除特别说明外均在 `backend/` 目录执行。

1. 安装 PostgreSQL 16 与 pgvector，并手工创建空数据库 `lingo_admin`。程序只自动建表和写入种子数据，不会创建数据库；空库初始化前必须能从 PostgreSQL 加载 `vector` 扩展。
2. 创建本地环境文件，并设置 `DATABASE_URL` 与随机长串 `JWT_SECRET`：

```powershell
Copy-Item .env.example .env
```

3. 生成一对新的 SM2 密钥：

```powershell
cargo run --bin sm2-keygen
```

将输出的 `SM2_PRIVATE_KEY` 写入 `backend/.env`，并将同次输出的 `VITE_CRYPTO_PUBLIC_KEY` 写入 `pc/.env`。两者必须配对，真实私钥不得提交。默认 `crypto.enabled=true`，缺少私钥会阻止启动。
4. 启动后端：

```powershell
cargo run --features nats-bus,llm-genai
```

也可从主仓根目录执行 `.\script\backend.ps1 start`。默认监听 `0.0.0.0:8080`，健康检查 `GET /api/health`。

空库首次启动会执行 `sql/lingomesh_init.sql` 完成建表，并创建管理员 `admin / admin123`，登录后请立即修改密码。Redis 与 NATS 均为可选依赖；LLM 或嵌入 API Key 缺失时会在调用阶段降级或返回错误，不影响最小启动。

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
