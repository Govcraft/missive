# Build assets with the pnpm version specified in package.json.
FROM node:22-bookworm-slim AS assets
WORKDIR /app
COPY package.json pnpm-lock.yaml ./
RUN corepack enable && pnpm install --frozen-lockfile
COPY scripts/vendor.mjs scripts/vendor.mjs
COPY static/ static/
COPY templates/ templates/
COPY src/routes/ src/routes/
RUN pnpm run build

FROM rust:1-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY --from=assets /app/static/ static/
COPY templates/ templates/
COPY src/ src/
# Cache dependencies without ever compiling a placeholder application.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    touch src/main.rs && cargo build --locked --release \
    && target/release/missive --version | grep -E '^missive [0-9]' \
    && cp target/release/missive /app/missive

# Minimal runtime
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

RUN useradd --system --create-home missive

COPY --from=builder /app/missive /usr/local/bin/missive

COPY LICENSE-APACHE LICENSE-MIT /usr/share/doc/missive/

USER missive
WORKDIR /home/missive

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -f http://localhost:8080/health || exit 1

CMD ["missive", "serve"]
