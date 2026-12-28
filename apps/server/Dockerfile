FROM rust:1-slim-bookworm AS builder
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
# Cargo resolves every workspace member, even when building just the server.
COPY apps/desktop/src-tauri/Cargo.toml apps/desktop/src-tauri/
COPY apps/native/Cargo.toml apps/native/
RUN mkdir -p apps/native/src && touch apps/native/src/main.rs
RUN mkdir -p apps/desktop/src-tauri/src && touch apps/desktop/src-tauri/src/lib.rs
COPY crates ./crates
COPY apps/server/Cargo.toml apps/server/
COPY apps/server/src apps/server/src
COPY migrations ./migrations

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --locked --release --package movex-server && \
    cp target/release/movex-server /usr/local/bin/movex-server

FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 curl && rm -rf /var/lib/apt/lists/*

WORKDIR /app
RUN install -d -o 10001 -g 10001 -m 0700 /app/.movex
COPY --from=builder /usr/local/bin/movex-server /usr/local/bin/movex-server

USER 10001:10001
ENV SERVER_HOST=0.0.0.0 SERVER_PORT=8080 MOVEX_CATALOG_DIR=/app/.movex
EXPOSE 8080
CMD ["movex-server"]
