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

## 分层

`api → service → domain ← infra`：业务模块不依赖数据库驱动与方言，仓储实现集中在 `infra/`。

## 许可

Apache-2.0，详见 `LICENSE` 与 `NOTICE`。
