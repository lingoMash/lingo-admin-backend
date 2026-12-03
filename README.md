# lingo-admin-backend

Rust / axum 后台管理基座：认证、RBAC、数据权限、工具注册、文件存储、实时通道与 LLM 运行时。

## 依赖

- Rust 1.97+
- PostgreSQL 16（首次初始化需要 pgvector 扩展）
- 可选：Redis（缓存后端）、NATS（消息总线）

## 最小 Quickstart

以下命令除特别说明外均在 `backend/` 目录执行。

1. 安装 PostgreSQL 16 与 pgvector，并手工创建空数据库 `lingo_admin`。程序不会创建数据库、建表或写入种子数据；初始化前必须能从 PostgreSQL 加载 `vector` 扩展。
2. 手工导入单一初始化脚本：

```powershell
psql "postgres://<user>:<password>@localhost:5432/lingo_admin" -f sql/lingomesh_init.sql
```

`lingomesh_init.sql` 已合并模块增量建表与可配置项种子（工具注册表、提示词 / 知识库菜单、种子提示词、默认 Agent、默认存储与上传设置）；后半段幂等，不会覆盖人工修改或角色授权。
3. 创建本地环境文件，并设置 `DATABASE_URL` 与随机长串 `JWT_SECRET`：

```powershell
Copy-Item .env.example .env
```

4. 生成一对新的 SM2 密钥：

```powershell
cargo run --bin sm2-keygen
```

将输出的 `SM2_PRIVATE_KEY` 写入 `backend/.env`，并将同次输出的 `VITE_CRYPTO_PUBLIC_KEY` 写入 `pc/.env`。两者必须配对，真实私钥不得提交。默认 `crypto.enabled=true`，缺少私钥会阻止启动。
5. 启动后端：

```powershell
cargo run --features nats-bus,llm-genai
```

也可从主仓根目录执行 `.\script\backend.ps1 start`（Windows）或 `./script/backend.sh start`（Linux / macOS）。默认监听 `0.0.0.0:8080`，健康检查 `GET /api/health`（含缓存与数据库探活，数据库不可用返回 503）。

启动时只校验必需表是否存在，不执行建表或种子写入；缺少表会直接失败并提示导入顺序。首次启动会创建管理员 `admin / admin123`，登录后请立即修改密码。Redis 与 NATS 均为可选依赖；LLM 或嵌入 API Key 缺失时会在调用阶段降级或返回错误，不影响最小启动。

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

- 使用 `pgvector/pgvector:pg16`，数据卷首次创建时自动导入 `sql/lingomesh_init.sql`；需要重新初始化时执行 `docker compose down -v`，或手工 psql 导入。
- `./data`、`./logs` 与 `pgdata` 卷分别持久化文件、日志与数据库；数据库端口默认只映射到 `127.0.0.1`，对外部署请删除该映射。
- 镜像内已内置 `ca-certificates`、健康检查与 `SIGTERM` 优雅退出。

### Linux 启停脚本与 systemd

```bash
chmod +x script/backend.sh
./script/backend.sh start|status|stop|restart
```

生产常驻建议用 systemd：参考 `script/lingo-admin-backend.service`，修改安装路径、`User` 与 `EnvironmentFile` 后放入 `/etc/systemd/system/`。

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

- 多平台二进制：`.github/workflows/ci.yml` 的 `build` 任务在 ubuntu / macOS(arm64) / windows 上原生构建并上传 Artifact。
- 多架构镜像：`docker buildx build --platform linux/amd64,linux/arm64 -t <tag> --push .`（QEMU 下原生编译依赖，较慢但可靠）。
- 真交叉编译：使用 `cross`（依赖 Docker），仓库已提供 `Cross.toml`，在 pre-build 阶段安装 CMake：

```bash
cargo install cross --git https://github.com/cross-rs/cross
cross build --release --locked --target x86_64-unknown-linux-gnu --features nats-bus,llm-genai
cross build --release --locked --target aarch64-unknown-linux-gnu --features nats-bus,llm-genai
```

没有 Docker 或未配置目标 C 工具链时，直接 `cargo build --target` 会在 `ring` / `aws-lc-sys` 的原生编译阶段失败；macOS 上编译 Intel 目标可用 `--target x86_64-apple-darwin`（Xcode CLT 自带 SDK）。

### CI

`backend/.github/workflows/ci.yml` 在 GitHub 镜像仓执行 `cargo fmt --check`、默认与生产 features 的全目标编译和测试（pgvector 服务 + 独立测试库），并在三平台原生构建发布产物。主仓推送到 Gitee 不会自动触发；如需 Gitee Go，可复用同一组命令。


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
