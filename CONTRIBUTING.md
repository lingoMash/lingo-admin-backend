# 贡献指南

感谢参与 lingo-admin-backend。提交前请阅读[行为准则](CODE_OF_CONDUCT.md)；安全问题按[安全政策](SECURITY.md)私密报告，不要开公开 issue。

## 先讨论，再动手

- 缺陷修复、测试补充、文档改进：直接开 issue 或 PR。
- 权限模型、数据库结构、工具网关、OpenAPI 契约等破坏性变更：先开 issue 说明场景与方案。
- 以下方向当前明确不做：多租户、可视化工作流编排、代码执行 / 浏览器自动化、独立向量库。

## 开发环境

依赖：Rust 1.97+、PostgreSQL 16 + pgvector，可选 Redis 与 NATS。

```bash
# 1. 创建空数据库 lingo_admin，并确保可加载 vector 扩展
# 2. 导入初始化快照（仅全新空库）
psql "postgres://<user>:<password>@localhost:5432/lingo_admin" -f sql/lingomesh_init.sql

# 3. 配置环境变量
cp .env.example .env
# 设置 DATABASE_URL、JWT_SECRET、SM2_PRIVATE_KEY（cargo run --bin sm2-keygen）

# 4. 快照结构校验
cargo run --bin lingo-admin-migrate

# 5. 启动
cargo run --features nats-bus,llm-genai
```

默认监听 `0.0.0.0:8080`，健康检查 `GET /api/health`。容器方式见 README 的 Docker Compose 一节。

## 分支与提交

- 从 `dev` 切出功能分支，PR 目标为 `dev`；`main` 仅用于发布。
- 提交信息使用 Conventional Commits，例如 `fix(knowledge): 修正检索范围过滤`。
- 所有提交必须签署 DCO：

```bash
git commit -s -m "fix(knowledge): 修正检索范围过滤"
```

DCO 表示你确认有权提交该代码并同意以 Apache-2.0 分发；本项目不使用 CLA，贡献者保留版权。

## 提交前门禁

```bash
cargo fmt --check
cargo clippy --all-targets --features nats-bus,llm-genai -- -D warnings
cargo check --all-targets
cargo check --all-targets --features nats-bus,llm-genai
cargo test
cargo deny check
```

涉及接口契约时，重新生成并确认无漂移：

```bash
cargo run --bin openapi-export
# 在相邻的 lingo-admin-pc 仓执行 pnpm gen:api，生成 src/typings/openapi.d.ts
```

确认 `openapi.json` 与 PC 仓的类型文件变化符合预期。

## PR 要求

- 一个 PR 只做一件事；描述写清背景、改动范围、验证方式、影响面与回滚方式。
- 修复缺陷附复现步骤；涉及权限、数据范围、工具网关、加密或数据库迁移时说明安全影响。
- 不提交密钥、真实客户数据、内部地址或未公开的模型端点。
- 新增依赖说明用途与许可证，禁止引入 GPL / AGPL 依赖。
- 不维护版本化迁移：结构变更同时更新 `sql/lingomesh_init.sql`、`sql/schema_check.sql`（列与类型清单），并在 `sql/upgrade/` 留存人工对齐脚本（`YYYYMMDD_描述.sql`）；已部署实例升级前必须备份。

## 许可

提交即表示你同意以 [Apache-2.0](LICENSE) 分发该贡献，详见 [NOTICE](NOTICE)。
