# lingo-admin-backend

**A permission-aware, AI-native admin backend.** A single role-based authorization chain unifies data permissions, tool calls, and agent permissions: row-level data scopes, tool whitelists, function calling, and role-based agents share the same grants, and unauthorized calls are rejected by the server.

[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Status](https://img.shields.io/badge/status-pre--release-orange)](ROADMAP.md)
[![Rust](https://img.shields.io/badge/Rust-1.97%2B-000000?logo=rust)](https://www.rust-lang.org/)
[![PostgreSQL](https://img.shields.io/badge/PostgreSQL-16-336791?logo=postgresql&logoColor=white)](https://www.postgresql.org/)

Public repositories: this repository (backend) · [PC admin](https://github.com/LingoMash/lingo-admin-pc) · [mobile](https://github.com/LingoMash/lingo-admin-app).

[English](README.md) | [中文](README.zh.md)

> If this project helps you, please consider giving it a star — it helps more teams find it.

A Rust / axum admin backend with authentication, RBAC, data permissions, tool registry, file storage, realtime channels, and an LLM runtime.

## Requirements

- Rust 1.97+
- PostgreSQL 16 (the first initialization requires the pgvector extension)
- Optional: Redis (cache backend), NATS (message bus)

## Full-stack demo (backend + PC)

To try the whole stack without installing Rust, Node, or PostgreSQL, run the demo compose in [`deploy/demo`](deploy/demo):

```bash
cd deploy/demo
docker compose up -d --build
```

Open <http://localhost:9980>. The demo creates two roles and two knowledge spaces that cannot see each other, and does not require a model key. See [`deploy/demo/README.md`](deploy/demo/README.md) for demo accounts, reset commands, and the optional AI chat setup.

## Minimal Quickstart

Unless stated otherwise, run the commands below from the root of this repository. They assume Linux or macOS with bash. On Windows PowerShell, replace `cp` with `Copy-Item`; the `psql` and `cargo` commands stay the same.

1. Install PostgreSQL 16 and pgvector, then create an empty database named `lingo_admin`. The application does not create databases, tables, or seed data. The `vector` extension must be loadable before initialization. On managed databases or with a non-superuser account, enable it first (`CREATE EXTENSION IF NOT EXISTS vector;`), otherwise the initialization script fails.
2. Import the single initialization snapshot:

```bash
psql "postgres://<user>:<password>@localhost:5432/lingo_admin" -f sql/lingomesh_init.sql
```

`lingomesh_init.sql` combines the module schema and configuration seeds (tool registry, prompt and knowledge-base menus, seed prompts, default agents, default storage and upload settings). The latter part is idempotent and does not overwrite manual changes or role grants.

3. Create the local environment file and set `DATABASE_URL` and a long random `JWT_SECRET`:

```bash
cp .env.example .env
```

4. Generate a new SM2 key pair:

```bash
cargo run --bin sm2-keygen
```

Write the printed `SM2_PRIVATE_KEY` into `.env` in this repository, and the matching `VITE_CRYPTO_PUBLIC_KEY` into `.env` in the `lingo-admin-pc` repository. The two values must be paired, and the real private key must never be committed. `crypto.enabled=true` by default; a missing private key prevents startup.

5. Verify the schema against the init snapshot (required for both fresh and existing databases):

```bash
cargo run --bin lingo-admin-migrate
```

6. Start the backend:

```bash
cargo run --features nats-bus,llm-genai
```

The server listens on `0.0.0.0:8080` by default. The health check is `GET /api/health`, which probes the cache and database and returns 503 when the database is unavailable. For containers, run `docker compose up -d --build`; see “Docker Compose” below.

At startup the application only verifies that the required tables and key snapshot columns exist; it does not create tables or write seeds. Missing tables or schema drift fail fast with a repair hint. The initialization snapshot no longer embeds any fixed password. On first startup the initial `admin` password comes from the `INITIAL_ADMIN_PASSWORD` environment variable; when unset, a random password is generated and printed once to the startup log. The first login is still forced to the password change page. Existing databases that still use the legacy default password can set `admin.password_hash` to the placeholder `!initial-password` and restart to trigger re-initialization. New users and users whose password was reset must also change it first. Redis and NATS are optional. A missing LLM or embedding API key degrades at call time or returns an error, without blocking the minimal startup.

## Screenshots

| Sign in | Role authorization tree |
| --- | --- |
| ![Sign in](docs/screenshots/login.png) | ![Role authorization](docs/screenshots/role-authorization.png) |

![Tool registry](docs/screenshots/tools.png)

## Init snapshot and schema check

`sql/lingomesh_init.sql` is the single source of the schema: import it into a fresh database; for existing databases, align the structure with the snapshot manually and confirm it with the read-only check. The repository no longer keeps versioned migration files.

| Scenario | Action |
| --- | --- |
| Fresh install | Import `sql/lingomesh_init.sql` → `cargo run --bin lingo-admin-migrate` to verify |
| Existing database | Back up → replace the binary → align the structure with the new snapshot → `cargo run --bin lingo-admin-migrate` → start |
| Result | `cargo run --bin lingo-admin-migrate -- --status` |
| CI / pre-start check | `cargo run --bin lingo-admin-migrate -- --check` (non-zero exit when the schema differs) |

- Startup only verifies that the required columns exist with matching types (list in `sql/schema_check.sql`); it never runs DDL.
- Alignment SQL for existing databases is kept outside the repository and run manually; it is never wired into startup.
- The legacy `_sqlx_migrations` table is no longer read; remove it with `cargo run --bin lingo-admin-migrate -- --drop-legacy-records`.
- Schema changes must update `sql/lingomesh_init.sql` and `sql/schema_check.sql`; back up before upgrading a deployed instance.

## OpenAPI contract

- Single source: the route table in `src/openapi_spec.rs` declares every API method and path; `src/api/openapi.rs` exposes `GET /api-docs/openapi.json`.
- Artifact: `cargo run --bin openapi-export` generates `openapi.json`; the PC repository's `src/typings/openapi.d.ts` is generated from it with `openapi-typescript`.
- Adding an endpoint: register it in `openapi_spec.rs`, then in `router.rs`; run `cargo run --bin openapi-export` to update `openapi.json`, and run `pnpm gen:api` in the sibling `lingo-admin-pc` repository to regenerate the frontend types. Backend tests verify that the route table and `router.rs` match exactly, and CI verifies that `openapi.json` and the generated types do not drift.
- Core endpoints such as login, refresh, password change, and health checks already have typed schemas; other write endpoints currently use generic objects and will be refined module by module.

## Production build and deployment

Cargo features are empty by default. Production must explicitly enable the NATS and LLM adapters; otherwise startup fails when the corresponding configuration is enabled (the startup log prints the compiled features):

```bash
cargo build --release --locked --features nats-bus,llm-genai
```

### Docker Compose (application + pgvector)

Set at least `POSTGRES_PASSWORD`, `JWT_SECRET`, and `SM2_PRIVATE_KEY` in `.env` in this repository (optionally `LLM_API_KEY` and `NATS_URL`), then run:

```bash
mkdir -p data logs
sudo chown -R 10001:10001 data logs   # the container runs as uid 10001
docker compose up -d --build
```

- The stack uses `pgvector/pgvector:pg16`. The data volume imports `sql/lingomesh_init.sql` on first creation; the one-shot `migrate` service then runs the snapshot schema check, and `app` starts only after it succeeds.
- `./data`, `./logs`, and the `pgdata` volume persist files, logs, and the database. The database port is mapped to `127.0.0.1` only by default; remove that mapping for external deployments.
- The image includes `ca-certificates`, a health check, and graceful shutdown on `SIGTERM`. It also contains `lingo-admin-migrate`, so you can run `docker compose run --rm migrate --status` to inspect the schema check result.

### Linux systemd

For a long-running production service, write a systemd unit yourself: point `ExecStart` to `lingo-admin-backend` and `EnvironmentFile` to the backend `.env`. After upgrading the binary, run `lingo-admin-migrate` from the same directory to confirm the schema matches before restarting; the service refuses to start when the schema check fails.

### Reverse proxy

`deploy/nginx.conf` provides a sample for TLS termination, WebSocket upgrades, and upload size limits. When deploying:

- `/api/v1/ws` must forward `Upgrade` and `Connection`, with a generous read timeout;
- `client_max_body_size` must be at least `[storage].max_upload_mb`;
- when the frontend and backend are on different origins, `[cors].allowed_origins` must include the admin origin; leaving it empty allows same-origin requests only;
- `storage.public_base_url` and the frontend API address must use the same public address (for example `https://admin.example.com`); otherwise presigned download links point to an internal container address.

### Managed PostgreSQL and TLS

sqlx is built with rustls TLS support. Append `?sslmode=require` (or `verify-full` with a configured CA) to `DATABASE_URL` to connect to managed databases that require TLS; container networks on the same host can use `?sslmode=disable`.

### Cross-platform builds and cross-compilation

`ring` and `aws-lc-sys` compile C and assembly code, so they require the target platform's C toolchain and CMake. The priority is: **native build on the target platform > container build > cross-compilation**.

```bash
# Native build on Linux / macOS
cargo build --release --locked --features nats-bus,llm-genai

# To produce a Linux binary on Windows: run the command above inside WSL2 (Ubuntu)
# after installing rustup and cmake.
sudo apt-get install -y cmake
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

- Multi-platform binaries: the `build` job in `.github/workflows/ci.yml` builds natively on ubuntu, macOS (arm64), and windows, and uploads artifacts containing both `lingo-admin-backend` and `lingo-admin-migrate`.
- Multi-architecture images: `docker buildx build --platform linux/amd64,linux/arm64 -t <tag> --push .` (slow under QEMU but reliable).
- True cross-compilation: use `cross` (requires Docker). The repository provides `Cross.toml` and installs CMake in the pre-build stage:

```bash
cargo install cross --git https://github.com/cross-rs/cross
cross build --release --locked --target x86_64-unknown-linux-gnu --features nats-bus,llm-genai
cross build --release --locked --target aarch64-unknown-linux-gnu --features nats-bus,llm-genai
```

Without Docker or the target C toolchain, `cargo build --target` fails while compiling `ring` / `aws-lc-sys`. On macOS, the Intel target can be built with `--target x86_64-apple-darwin` (Xcode CLT provides the SDK).

### CI

`.github/workflows/ci.yml` runs on the GitHub mirror: `cargo fmt --check`, all-target builds and tests with default and production features (pgvector service plus a dedicated test database), and native release builds on three platforms. Pushes to the Gitee mirror do not trigger GitHub Actions; Gitee Go can reuse the same commands.

## Memory snapshot replay

Every model call writes the rendered memory section into `llm_run_step.context_meta.memorySnapshot` and verifies it with a stable SHA-256 fingerprint. After a memory is deleted or replaced, the exact injected content can still be reproduced from the run step.

```bash
cargo run --bin llm-replay -- --run-id 123
```

- `DATABASE_URL` can be provided by `.env` in this repository.
- The command prints the `memoryIds`, the `memoryHash` verification result, and the memory text for each model call.
- It exits with code 1 when any step hash does not match.

## Layering

`api → service → domain ← infra`: business modules do not depend on database drivers or dialects; repository implementations live in `infra/`.

## License

Apache-2.0. See `LICENSE` and `NOTICE`.
