# Deployment

## Docker (LAN)

```sh
docker compose up -d --build
docker logs mcp-todolist        # prints the bootstrap password on first run
```

The container runs as non-root (uid 10001), stores its database in the
`todo-data` volume at `/data/todo.db`, and exposes port 8080.

## LAN-only binding

`docker-compose.yml` publishes `8080:8080` on every host interface. On a host
that also has a public interface, bind the LAN address only:

```sh
LAN_IP=192.168.1.50 MCP_PORT=8090 \
  ALLOWED_HOSTS=192.168.1.50:8090 \
  docker compose -f docker-compose.yml -f docker-compose.lan.yml up -d
```

`LAN_IP` is required — the override has no "bind everything" fallback.
Set `ALLOWED_HOSTS` to the same `address:port` so the Host-header allow-list
matches the `Host` a client sends.

## Behind a reverse proxy

The server speaks plain HTTP; terminate TLS at the proxy.

```sh
PROXY_NETWORK=traefik_default TRUST_PROXY=true \
  ALLOWED_HOSTS=todo.example.com \
  docker compose -f docker-compose.yml -f docker-compose.proxy.yml up -d
```

- `TRUST_PROXY=true` makes the server honour `X-Forwarded-For`. It takes the
  **last** entry (the one appended by the proxy), not the first, so a client
  cannot spoof its IP to bypass the rate limiter.
- `ALLOWED_HOSTS` must list the public hostname(s). It defaults to the bind
  address plus loopback, which will reject a proxied `Host` header.

## Health check

`GET /health` returns `{"status":"ok"}`. The container healthcheck runs
`/app/mcp-todolist health`, which probes the same endpoint.

## Backup and restore

```sh
docker exec mcp-todolist /app/mcp-todolist backup /data/backup.db
```

`backup` uses `VACUUM INTO`, producing a consistent snapshot. Restore by
stopping the container, replacing `/data/todo.db` with the backup, and
starting it again.

## Admin CLI

```sh
mcp-todolist list-agents
mcp-todolist revoke-agent <name>
mcp-todolist rotate-bootstrap
mcp-todolist backup /data/backup.db
mcp-todolist audit-log
mcp-todolist health
```

`audit-log` prints recent entries newest first; filter with `--actor` and
`--since` (any RFC3339) and cap with `--limit` (default 50, max 1000). The
audit log is a table in the same database, so `backup` captures it.

## Security notes

- No built-in TLS. Use a proxy for anything beyond the LAN.
- The bootstrap password is one-shot and stored hashed. Re-arm it with
  `rotate-bootstrap` when onboarding a new agent.
- The rate limiter is in-memory: a restart resets it, and it is per-process.
