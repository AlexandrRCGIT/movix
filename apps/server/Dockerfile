FROM rust:1.85-slim-bookworm AS builder

WORKDIR /app

RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml ./
COPY crates/shared ./crates/shared
COPY apps/server ./apps/server
COPY migrations ./migrations

# Remove desktop member from workspace Cargo.toml inside container build
RUN sed -i '/apps\/desktop\/src-tauri/d' Cargo.toml

RUN cargo build --release --package movex-server

FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y ca-certificates libssl3 && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/movex-server /usr/local/bin/movex-server

ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=8080
EXPOSE 8080

CMD ["movex-server"]
