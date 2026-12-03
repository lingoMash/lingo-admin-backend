# Full-stack demo（PostgreSQL + backend + PC）

One command starts the whole stack: PostgreSQL with pgvector, the backend, and the PC admin. No model key is required. The demo data contains two roles and two knowledge spaces that cannot see each other.

## Start

```bash
git clone https://github.com/LingoMash/lingo-admin-backend.git
cd lingo-admin-backend/deploy/demo
docker compose up -d --build
```

Open <http://localhost:9980>. Requires Docker 24+ and Compose v2.17+ (the compose file uses `dockerfile_inline`). The first build compiles the Rust backend and fetches the PC source from GitHub; later starts are usually under a minute. The demo binds to `127.0.0.1` only.

For users in mainland China, clone the backend from Gitee and build the PC from the Gitee mirror:

```bash
git clone https://gitee.com/lingo_mash/lingo-admin-backend.git
cd lingo-admin-backend/deploy/demo
PC_REPO=https://gitee.com/lingo_mash/lingo-admin-pc.git docker compose up -d --build
```

## Docker registry access

Docker Hub may be unreachable from mainland China. Configure a registry mirror for the Docker daemon before the first build, for example in `/etc/docker/daemon.json`:

```json
{
  "registry-mirrors": [
    "https://docker.1panel.live",
    "https://docker.m.daocloud.io"
  ]
}
```

Then restart Docker (`sudo service docker restart`). The `rust:1-bookworm` build stage is large; if a layer stalls, retry or switch to a faster mirror.

## Demo accounts

| Account | Password | Role | Visible content |
| --- | --- | --- | --- |
| `shouhou` | `admin123` | After-sales engineer | Home and the after-sales knowledge space only |
| `caiwu` | `admin123` | Finance director | Home and the finance knowledge space only |
| `admin` | `admin123` | Super admin | Everything; forced password change on first login |

> These accounts exist only in `seed.sql` and are for local demos only. Never use them in a real deployment.

## Try this first (no model key required)

1. Sign in as `shouhou`, open **Knowledge**, and search for `报销` (reimbursement): there are no results because the after-sales role cannot see the finance space.
2. Sign in as `caiwu` and search for the same term: the travel reimbursement policy appears.
3. Sign in as `admin` (change the password first), open **Role Management**, and compare the menu, tool, and knowledge-space grants of the two roles.

## Stop and reset

```bash
docker compose down        # stop, keep data
docker compose down -v     # stop and delete demo data
```

## Enable AI chat (optional)

Model calls are disabled in this demo. To try AI chat:

1. Uncomment the `[llm]` section in [`app.toml`](app.toml).
2. Put `LLM_API_KEY` into `deploy/demo/.env` (copy `.env.example` first).
3. Restart with `docker compose up -d`.
4. Sign in as `admin` and grant the **Chat Assistant** button to the demo roles in Role Management.

Never commit real keys.

## Configuration

- [`compose.yml`](compose.yml): stack definition. `PC_REPO` / `PC_REF` select the PC source; `POSTGRES_PASSWORD` and `JWT_SECRET` have demo defaults.
- [`app.toml`](app.toml): backend config for the demo; payload encryption and model calls are off by default.
- [`seed.sql`](seed.sql): the two roles, two users, two knowledge spaces, and their documents.
- [`nginx.conf`](nginx.conf): serves the PC and proxies `/api/` and WebSocket to the backend.
