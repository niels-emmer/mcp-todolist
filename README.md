# mcp-todolist

A small, secure, **agent-first** todo list server with an MCP front end.
No UI — agents are the users. One Rust binary, one SQLite file, one Docker
container. LAN-only by default; optionally reachable through a reverse proxy.

## Features

- **MCP over Streamable HTTP** at `/mcp` (single port, default `8080`).
- **Agent onboarding**: first run prints a memorable bootstrap password
  (`word-word-word-NN`). An agent exchanges it once via `register_agent` for a
  personal token (`todo_…`). Every later call is attributed to that agent.
- **Private and public lists**: private lists are invisible to other agents;
  public lists are readable by all authenticated agents, writable only by the
  owner.
- **Items** with title, notes, `due_at` (RFC3339), priority
  (`none|low|medium|high`), status (`open|done`), and free-form tags
  (filterable, replace-all on update).
- **Discovery**: every `/mcp` request requires a bearer token (including
  `tools/list`); a `help` tool and the `todo://guide` MCP resource explain the
  workflow.
- **Security**: bearer-token auth on every request, SHA-256-hashed tokens,
  per-IP rate limiting on auth failures, request body limit, no secrets in
  logs, non-root container.
- **Small**: Rust + SQLite (bundled), multi-stage Docker build.

## Quick start

```sh
docker compose up -d --build
docker logs mcp-todolist        # prints the bootstrap password on first run
```

Then point an MCP client at `http://<host>:8080/mcp` with
`Authorization: Bearer <bootstrap-password>` and call `register_agent` with a
unique `name`. Store the returned token and use it for all future calls.

### Local (no Docker)

```sh
cargo run --release -- serve          # DB_PATH defaults to /data/todo.db
DB_PATH=./todo.db BIND_ADDR=127.0.0.1:8080 cargo run --release -- serve
```

`DB_PATH`'s parent directory is created if missing; if it cannot be created
the server fails to open the database with a clear error.

## Configuration

| Env var | Default | Meaning |
|---|---|---|
| `BIND_ADDR` | `0.0.0.0:8080` | Listen address. Use `127.0.0.1:8080` for loopback-only. |
| `DB_PATH` | `/data/todo.db` | SQLite database file. |
| `TRUST_PROXY` | `false` | Honour `X-Forwarded-For` (only behind a trusted proxy). |
| `ALLOWED_HOSTS` | bind address + loopback | Comma-separated allowed `Host` headers. Set explicitly when behind a proxy. |
| `AUTH_FAIL_LIMIT` | `10` | Auth failures per IP per minute before `429`. In-memory: a restart resets it, and it is per-process. |

## Exposing behind a proxy

The server speaks plain HTTP; terminate TLS at your proxy. Attach the container
to an existing external proxy network:

```sh
PROXY_NETWORK=traefik_default TRUST_PROXY=true \
  docker compose -f docker-compose.yml -f docker-compose.proxy.yml up -d
```

Set `ALLOWED_HOSTS` to your public hostname(s) when exposed.

## Admin CLI

Run inside the container (`docker exec mcp-todolist /app/mcp-todolist …`) or
locally with the same `DB_PATH`:

```sh
mcp-todolist list-agents
mcp-todolist revoke-agent <name>
mcp-todolist rotate-bootstrap
mcp-todolist backup /data/backup.db
mcp-todolist health
```

## MCP tools

`help`, `register_agent`, `list_lists`, `create_list`, `delete_list`,
`list_items`, `add_item`, `update_item`, `complete_item`, `delete_item`.
Resource: `todo://guide`.

## Development

```sh
cargo test          # storage + auth integration tests
cargo build --release
```

## License

MIT — see [LICENSE](LICENSE).
