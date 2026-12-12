# Build assets with the pnpm version specified in package.json.
FROM node:22-bookworm-slim AS assets
WORKDIR /app
COPY package.json pnpm-lock.yaml ./
RUN corepack enable && pnpm install --frozen-lockfile
COPY static/ static/
COPY templates/ templates/
RUN pnpm run build

FROM rust:1-bookworm AS builder
WORKDIR /app
# Cache Rust dependencies (layer cache)
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --locked --release \
    && rm -rf src target/release/missive target/release/deps/missive-*

# Build the actual binary (embeds static/ via rust-embed)
COPY --from=assets /app/static/ static/
COPY templates/ templates/
COPY src/ src/
RUN cargo build --locked --release

# Minimal runtime
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

RUN useradd --system --create-home missive

COPY --from=builder /app/target/release/missive /usr/local/bin/missive

USER missive
WORKDIR /home/missive

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -f http://localhost:8080/health || exit 1

CMD ["missive", "serve"]
