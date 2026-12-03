# 后端生产镜像：多阶段构建，运行期只保留二进制、配置与静态资源。
# 构建固定启用 nats-bus 与 llm-genai，NATS / LLM 是否启用只由 config/app.toml 决定；
# 默认 features 为空会导致 llm.enabled=true 时启动失败，故必须显式传入。

FROM rust:1-bookworm AS builder

# aws-lc-sys（reqwest 的 rustls 加密后端）经 CMake 编译 C 代码，必须显式安装
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

# 先单独拷贝依赖清单触发依赖层缓存：源码改动时不必重新下载 crate
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src/bin \
    && printf 'fn main() {}\n' > src/main.rs \
    && printf 'fn main() {}\n' > src/bin/migrate.rs \
    && cargo build --release --locked --features nats-bus,llm-genai || true \
    && rm -rf src

COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --release --locked --features nats-bus,llm-genai \
        --bin lingo-admin-backend --bin lingo-admin-migrate

FROM debian:bookworm-slim

# ca-certificates：出站 HTTPS 与 PostgreSQL TLS；curl：容器健康检查
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin app

WORKDIR /app

COPY --from=builder /src/target/release/lingo-admin-backend /usr/local/bin/lingo-admin-backend
COPY --from=builder /src/target/release/lingo-admin-migrate /usr/local/bin/lingo-admin-migrate
COPY config ./config
COPY assets ./assets
COPY sql ./sql

# 本地文件存储与日志目录：compose 以卷挂载覆盖
RUN mkdir -p /app/data/files /app/logs && chown -R app:app /app

USER app

ENV APP_CONFIG=config/app.toml

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=3s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

STOPSIGNAL SIGTERM

ENTRYPOINT ["/usr/local/bin/lingo-admin-backend"]
