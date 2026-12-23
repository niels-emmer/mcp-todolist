# syntax=docker/dockerfile:1

# ---- build stage ----
FROM rust:1.100-slim AS builder
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY tests ./tests
RUN cargo build --release --locked 2>/dev/null || cargo build --release

# ---- runtime stage ----
FROM debian:bookworm-slim
RUN useradd -r -u 10001 -m app && mkdir -p /data && chown app:app /data
WORKDIR /app
COPY --from=builder /src/target/release/mcp-todolist /app/mcp-todolist
ENV BIND_ADDR=0.0.0.0:8080 \
    DB_PATH=/data/todo.db
VOLUME ["/data"]
EXPOSE 8080
USER app
ENTRYPOINT ["/app/mcp-todolist"]
CMD ["serve"]
