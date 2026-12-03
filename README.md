# lingo-admin-backend

**权限感知的 AI 原生管理基座后端。** 角色是唯一授权源：菜单、工具调用、知识空间与行级数据范围共用同一条授权链；一个工具同时服务前端按钮、REST 接口与大模型 function calling。

[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Status](https://img.shields.io/badge/status-pre--release-orange)](ROADMAP.md)
[![Rust](https://img.shields.io/badge/Rust-1.97%2B-000000?logo=rust)](https://www.rust-lang.org/)
[![PostgreSQL](https://img.shields.io/badge/PostgreSQL-16-336791?logo=postgresql&logoColor=white)](https://www.postgresql.org/)

公开代码仓：本仓（后端） · [PC 管理端](https://gitee.com/lingo_mash/lingo-admin-pc) · [移动端](https://gitee.com/lingo_mash/lingo-admin-app)。产品主仓为私有仓，不对外发布。

Rust / axum 后台管理基座：认证、RBAC、数据权限、工具注册、文件存储、实时通道与 LLM 运行时。

## 依赖

- Rust 1.97+
- PostgreSQL 16（首次初始化需要 pgvector 扩展）
- 可选：Redis（缓存后端）、NATS（消息总线）

## 最小 Quickstart

以下命令除特别说明外均在 `backend/` 目录执行，默认使用 Linux / macOS 的 bash。Windows PowerShell 只需把 `cp` 换成 `Copy-Item`，其余 `psql` 与 `cargo` 命令相同。

1. 安装 PostgreSQL 16 与 pgvector，并手工创建空数据库 `lingo_admin`。程序不会创建数据库、建表或写入种子数据；初始化前必须能从 PostgreSQL 加载 `vector` 扩展。
2. 手工导入单一初始化脚本：

```bash
psql "postgres://<user>:<password>@localhost:5432/lingo_admin" -f sql/lingomesh_init.sql
```

`lingomesh_init.sql` 已合并模块增量建表与可配置项种子（工具注册表、提示词 / 知识库菜单、种子提示词、默认 Agent、默认存储与上传设置）；后半段幂等，不会覆盖人工修改或角色授权。
3. 创建本地环境文件，并设置 `DATABASE_URL` 与随机长串 `JWT_SECRET`：

```bash
cp .env.example .env
```

4. 生成一对新的 SM2 密钥：

```bash
cargo run --bin sm2-keygen
```

将输出的 `SM2_PRIVATE_KEY` 写入 `backend/.env`，并将同次输出的 `VITE_CRYPTO_PUBLIC_KEY` 写入 `pc/.env`。两者必须配对，真实私钥不得提交。默认 `crypto.enabled=true`，缺少私钥会阻止启动。
5. 执行版本化迁移（全新库与存量库都执行）：

```bash
cargo run --bin lingo-admin-migrate
```

6. 启动后端：

```bash
cargo run --features nats-bus,llm-genai
```

默认监听 `0.0.0.0:8080`，健康检查 `GET /api/health`（含缓存与数据库探活，数据库不可用返回 503）。使用容器时可直接 `docker compose up -d --build`，见下文「Docker Compose」。

启动时只校验必需表与迁移版本是否存在，不执行建表或种子写入；缺表或迁移未追平会直接失败并提示修复命令。首次启动会创建管理员 `admin / admin123`，首次登录会被强制跳转到改密页；新用户与管理员重置密码后的用户同样需要先修改初始密码。Redis 与 NATS 均为可选依赖；LLM 或嵌入 API Key 缺失时会在调用阶段降级或返回错误，不影响最小启动。

## 版本化迁移

`sql/lingomesh_init.sql` 只负责全新空库；存量库升级统一走 `migrations/`，禁止重新导入快照。

| 场景 | 操作 |
| --- | --- |
| 全新安装 | 导入 `sql/lingomesh_init.sql` → `cargo run --bin lingo-admin-migrate` |
| 存量升级 | 先备份 → 替换二进制 → `cargo run --bin lingo-admin-migrate` → 启动 |
| 查看状态 | `cargo run --bin lingo-admin-migrate -- --status` |
| CI / 启动前检查 | `cargo run --bin lingo-admin-migrate -- --check`（未追平以非零码退出） |
| 旧库首次接入 | 直接执行迁移；低于基线版本的历史记录会自动接管 |

- 启动阶段会校验迁移是否追平；存在待执行版本时直接失败，避免代码先于 schema 启动。
- 迁移只向前，不支持自动降级；升级前必须备份，回滚以恢复备份为准。
- 迁移文件一经发布不得修改（sqlx 校验 checksum）；新增模块必须新增迁移文件，并同步更新 `lingomesh_init.sql` 供全新安装使用。
- `--baseline` 仅用于当前迁移目录缺失了数据库已记录版本时的人工接管，正常升级不需要。

## OpenAPI 契约

- 单一源：`src/openapi_spec.rs` 的路由表声明全部 API 方法与路径；`src/api/openapi.rs` 暴露 `GET /api-docs/openapi.json`。
- 产物：`cargo run --bin openapi-export` 生成 `openapi.json`；前端 `pc/src/typings/openapi.d.ts` 由 `openapi-typescript` 从该文件生成。
- 新增接口：先在 `openapi_spec.rs` 登记，再在 `router.rs` 注册；执行 `cargo run --bin openapi-export` 更新 `openapi.json`，在相邻的 `lingo-admin-pc` 仓执行 `pnpm gen:api` 生成前端类型。后端测试会校验路由表与 `router.rs` 完全一致，CI 会校验 `openapi.json` 与生成类型无漂移。
- 当前登录、刷新、改密、健康检查等核心接口已给出类型化 schema；其余写接口先以通用对象占位，后续按模块逐步细化。

## 生产构建与部署

默认 cargo features 为空；生产必须显式启用 NATS 与 LLM 适配器，否则配置开启对应能力时启动即失败（启动日志会打印实际编译特性）：

```bash
cargo build --release --locked --features nats-bus,llm-genai
```

### Docker Compose（应用 + pgvector）

在 `backend/.env` 中至少设置 `POSTGRES_PASSWORD`、`JWT_SECRET`、`SM2_PRIVATE_KEY`（可选 `LLM_API_KEY`、`NATS_URL`），然后：

```bash
mkdir -p data logs
sudo chown -R 10001:10001 data logs   # 容器以 uid 10001 运行
docker compose up -d --build
```

- 使用 `pgvector/pgvector:pg16`，数据卷首次创建时自动导入 `sql/lingomesh_init.sql`；`migrate` 一次性服务随后执行版本化迁移，成功后 `app` 才启动。
- `./data`、`./logs` 与 `pgdata` 卷分别持久化文件、日志与数据库；数据库端口默认只映射到 `127.0.0.1`，对外部署请删除该映射。
- 镜像内已内置 `ca-certificates`、健康检查与 `SIGTERM` 优雅退出；同时包含 `lingo-admin-migrate`，可单独执行 `docker compose run --rm migrate --status` 查看迁移状态。

### Linux systemd

生产常驻建议用 systemd 自行编写单元文件：`ExecStart` 指向 `lingo-admin-backend`，`EnvironmentFile` 指向后端 `.env`。升级二进制后先执行同目录的 `lingo-admin-migrate`，再重启服务；迁移失败时服务会因版本校验不通过而拒绝启动。

### 反向代理

`deploy/nginx.conf` 提供 TLS 终止、WebSocket 升级与上传体积样例。部署时注意：

- `/api/v1/ws` 必须透传 `Upgrade` / `Connection`，并放宽读超时；
- `client_max_body_size` 不小于 `[storage].max_upload_mb`；
- 前后端分域部署时，`[cors].allowed_origins` 必须包含管理端地址；留空只允许同源；
- `storage.public_base_url` 与前端 API 地址使用同一对外地址（如 `https://admin.example.com`），否则预签名下载链接会指向容器内地址。

### 托管 PostgreSQL 与 TLS

已启用 sqlx 的 rustls TLS 支持，`DATABASE_URL` 追加 `?sslmode=require`（或 `verify-full` 并配置 CA）即可连接要求 TLS 的托管数据库；同机容器网络可用 `?sslmode=disable`。

### 跨平台构建与交叉编译

`ring` 与 `aws-lc-sys` 会编译 C / 汇编代码，必须由目标平台的 C 工具链与 CMake 完成。因此优先级是：**目标平台原生构建 > 容器构建 > 交叉编译**。

```bash
# Linux / macOS 原生构建
cargo build --release --locked --features nats-bus,llm-genai

# Windows 上要 Linux 产物：在 WSL2（Ubuntu）内执行上面的命令，先安装 rustup 与 cmake
sudo apt-get install -y cmake
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

- 多平台二进制：`.github/workflows/ci.yml` 的 `build` 任务在 ubuntu / macOS(arm64) / windows 上原生构建并上传 Artifact，产物同时包含 `lingo-admin-backend` 与 `lingo-admin-migrate`。
- 多架构镜像：`docker buildx build --platform linux/amd64,linux/arm64 -t <tag> --push .`（QEMU 下原生编译依赖，较慢但可靠）。
- 真交叉编译：使用 `cross`（依赖 Docker），仓库已提供 `Cross.toml`，在 pre-build 阶段安装 CMake：

```bash
cargo install cross --git https://github.com/cross-rs/cross
cross build --release --locked --target x86_64-unknown-linux-gnu --features nats-bus,llm-genai
cross build --release --locked --target aarch64-unknown-linux-gnu --features nats-bus,llm-genai
```

没有 Docker 或未配置目标 C 工具链时，直接 `cargo build --target` 会在 `ring` / `aws-lc-sys` 的原生编译阶段失败；macOS 上编译 Intel 目标可用 `--target x86_64-apple-darwin`（Xcode CLT 自带 SDK）。

### CI

`backend/.github/workflows/ci.yml` 在 GitHub 镜像仓执行 `cargo fmt --check`、默认与生产 features 的全目标编译和测试（pgvector 服务 + 独立测试库），并在三平台原生构建发布产物。Gitee 镜像推送不会自动触发 GitHub Actions；如需 Gitee Go，可复用同一组命令。


## 记忆快照回放

每次模型调用会把渲染后的记忆段写入 `llm_run_step.context_meta.memorySnapshot`，并用稳定 SHA-256 指纹校验。记忆被删除或替代后，仍可从运行步骤复现当轮注入内容。

```bash
cargo run --bin llm-replay -- --run-id 123
```

- `DATABASE_URL` 可由 `backend/.env` 提供。
- 输出每次模型调用的 `memoryIds`、`memoryHash` 校验结果与记忆段正文。
- 任一步骤哈希不一致时以退出码 1 结束。

## 分层

`api → service → domain ← infra`：业务模块不依赖数据库驱动与方言，仓储实现集中在 `infra/`。

## English

**A permission-aware, AI-native admin backend.** Roles are the single source of authorization for menus, tool calls, knowledge spaces, and row-level data scopes. One tool definition serves the UI, REST APIs, and LLM function calling.

Requires Rust 1.97+ and PostgreSQL 16 with pgvector. Initialize an empty database with `sql/lingomesh_init.sql`, run `cargo run --bin lingo-admin-migrate`, then start with:

```bash
cargo run --features nats-bus,llm-genai
```

See the Chinese Quickstart above and [CONTRIBUTING.md](CONTRIBUTING.md) for the full setup.

## 参与贡献

- [CONTRIBUTING.md](CONTRIBUTING.md)：开发环境、提交规范与门禁。
- [SECURITY.md](SECURITY.md)：私密报告安全漏洞。
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)：社区行为准则。
- [ROADMAP.md](ROADMAP.md) · [CHANGELOG.md](CHANGELOG.md)

## 许可

Apache-2.0，详见 `LICENSE` 与 `NOTICE`。
