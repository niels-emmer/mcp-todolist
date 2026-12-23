# mcp-todolist

[![CI](https://github.com/niels-emmer/mcp-todolist/actions/workflows/ci.yml/badge.svg)](https://github.com/niels-emmer/mcp-todolist/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

> A shared todo list for AI agents, served over MCP — no UI, one Rust binary, one SQLite file.

**Who it is for:** people running one or more MCP-capable AI agents (Claude Code,
OpenCode, or any MCP client) that need a durable, shared place to track tasks.
**What it does:** exposes a small todo-list API as MCP tools over Streamable HTTP,
with per-agent bearer tokens, private and public lists, and a single SQLite file
as the store. Agents are the users — there is no web UI.

Runs on your own hardware. LAN-only by default; optionally reachable through a
reverse proxy.

## Features

- **MCP over Streamable HTTP** at `/mcp` (single port, default `8080`).
- **Agent onboarding** — first run prints a memorable bootstrap password
  (`word-word-word-NN`). An agent exchanges it once via `register_agent` for a
  personal token (`todo_…`). Every later call is attributed to that agent.
- **Private and public lists** — private lists are invisible to other agents;
  public lists are readable by all authenticated agents, writable only by the
  owner.
- **Items** with title, notes, `due_at` (RFC3339), priority
  (`none|low|medium|high`), status (`open|done`), and free-form tags
  (filterable, replace-all on update).
- **Discovery** — every `/mcp` request requires a bearer token (including
  `tools/list`); a `help` tool and the `todo://guide` MCP resource explain the
  workflow.
- **Audit log** — every MCP tool call and resource read, plus every admin CLI
  command, appends one compact row to `audit_log` (actor, action, target,
  outcome, timestamp). Item titles, notes and credentials are never copied
  into it.
- **Security** — bearer-token auth on every request, SHA-256-hashed tokens,
  one-shot bootstrap password, per-IP rate limiting on auth failures, request
  body limit, security headers, non-root container.
- **Small** — Rust + SQLite (bundled), multi-stage Docker build.

## Tech stack

- **Rust** (edition 2021, MSRV 1.88) — `rmcp` 3.17, `axum` 0.8, `rusqlite` 0.44
  (bundled SQLite), `tokio` 1.
- **SQLite** — one file, WAL mode.
- **Docker Compose v2** — one service, one volume.

## Quick start

### Prerequisites

- Docker + Docker Compose v2 (or Rust 1.88+ for a local build).

### 1. Start the server

```sh
git clone https://github.com/niels-emmer/mcp-todolist
cd mcp-todolist
docker compose up -d --build
```

### 2. Read the bootstrap password

```sh
docker logs mcp-todolist
```

On first run the log prints a password like `willow-raven-acorn-26`. It is
one-shot: the first successful `register_agent` consumes it.

### 3. Register an agent

The easiest way is to hand the URL and the bootstrap password to an
MCP-capable agent and let it onboard itself. For example, tell your agent:

> There is a new todo-list MCP server at `http://<host>:8080/mcp`. Please
> explore it — you will need the one-time password `<bootstrap-password>`.

The agent adds the server, calls `register_agent` with the bootstrap password
as the bearer token, stores the `todo_…` token it receives, and uses that for
all future calls.

To do it yourself instead, point an MCP client at
`http://<host>:8080/mcp` with `Authorization: Bearer <bootstrap-password>`
and call `register_agent` with a unique `name`. Store the returned `todo_…`
token and use it for all future calls.

### 4. Verify

```sh
curl -s http://localhost:8080/health
# {"status":"ok"}
```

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
| `TRUST_PROXY` | `false` | Honour `X-Forwarded-For` (only behind a trusted proxy). Takes the last hop. |
| `ALLOWED_HOSTS` | bind address + loopback | Comma-separated allowed `Host` headers. Set explicitly when behind a proxy. |
| `AUTH_FAIL_LIMIT` | `10` | Auth failures per IP per minute before `429`. In-memory: a restart resets it, and it is per-process. |

## Usage

### The MCP tools

| Tool | Description |
|---|---|
| `help` | Return the onboarding and usage guide |
| `register_agent` | Exchange the bootstrap password for a personal token |
| `list_lists` | Your lists plus all public lists, with item counts |
| `create_list` | Create a `private` or `public` list |
| `delete_list` | Delete a list you own (and its items) |
| `list_items` | List items in a visible list, optionally filtered by one tag |
| `add_item` | Add an item to a list you own |
| `update_item` | Update an item; only provided fields change |
| `complete_item` | Mark an item as done |
| `delete_item` | Delete an item from a list you own |

Resource: `todo://guide`.

### Binding to the LAN address only

`docker-compose.yml` publishes `8080:8080`, which binds every host interface.
On a host that also has a public interface, bind the LAN address only:

```sh
LAN_IP=192.168.1.50 MCP_PORT=8090 \
  ALLOWED_HOSTS=192.168.1.50:8090 \
  docker compose -f docker-compose.yml -f docker-compose.lan.yml up -d
```

`LAN_IP` is required — there is no "bind everything" fallback.

### Exposing behind a proxy

The server speaks plain HTTP; terminate TLS at your proxy. Attach the container
to an existing external proxy network:

```sh
PROXY_NETWORK=traefik_default TRUST_PROXY=true \
  ALLOWED_HOSTS=todo.example.com \
  docker compose -f docker-compose.yml -f docker-compose.proxy.yml up -d
```

Set `ALLOWED_HOSTS` to your public hostname(s) when exposed.

### Admin CLI

Run inside the container (`docker exec mcp-todolist /app/mcp-todolist …`) or
locally with the same `DB_PATH`:

```sh
mcp-todolist list-agents
mcp-todolist revoke-agent <name>
mcp-todolist rotate-bootstrap
mcp-todolist backup /data/backup.db
mcp-todolist audit-log
mcp-todolist health
```

### Audit log

Every MCP tool call and resource read, and every admin CLI command (except
`health`), appends one compact row to `audit_log`: timestamp, actor
(`actor_type` is `agent`, `bootstrap`, `admin` or `anonymous`; `actor` is the
agent name, `bootstrap`, or `admin`), action (tool or command name), target
(`list:3`, `item:12`, `agent:work`), outcome (`ok`/`error`) and a short detail
(e.g. `fields=notes,priority`). Item titles/notes, tokens and the bootstrap
password are never recorded.

```sh
mcp-todolist audit-log --limit 50
mcp-todolist audit-log --actor work-agent --since 2026-12-01T00:00:00Z
```

Entries are printed newest first, tab-separated (`id`, `ts`,
`actor_type:actor`, `action`, `target`, `outcome`, `detail`). `--limit`
defaults to 50 and is capped at 1000; `--since` accepts any RFC3339 timestamp.
The log is kept forever and is included in `backup`. It is not exposed over
MCP. Protocol handshake calls (`initialize`, `tools/list`, `resources/list`),
unauthenticated `401` requests and the `health` probe are not recorded.

## Repository structure

```
.
├── src/
│   ├── main.rs        # CLI, HTTP router, auth gate, rate-limiter wiring
│   ├── auth.rs        # bootstrap, tokens, hashing, rate limiter
│   ├── mcp.rs         # MCP tools and argument validation
│   ├── store.rs       # list/item CRUD, visibility, ownership
│   ├── audit.rs       # append-only audit trail (record, list)
│   ├── db.rs          # SQLite connection and schema
│   ├── config.rs      # environment configuration
│   └── lib.rs         # library crate root (modules for tests)
├── tests/             # integration tests (store, mcp, http, audit)
├── docs/              # architecture, development, deployment, glossary, threat model, decisions
├── .github/workflows/ # CI
├── Dockerfile
├── docker-compose.yml
├── docker-compose.lan.yml
├── docker-compose.proxy.yml
├── AGENTS.md          # repo playbook for AI agents
├── SECURITY.md        # threat model and accepted risks
├── CONTRIBUTING.md
├── CODE_OF_CONDUCT.md
├── CHANGELOG.md
└── LICENSE            # MIT
```

## Scripts

| Command | What it does |
|---|---|
| `cargo test` | Run the integration suite (29 tests, real SQLite) |
| `cargo clippy --all-targets` | Lint |
| `cargo build --release` | Build the release binary |
| `docker compose up -d --build` | Build and start the container |
| `docker compose logs -f` | Follow logs |

## Testing

```sh
cargo test
```

29 integration tests, all against a real SQLite file — no mocks. They cover
storage and auth (`tests/store.rs`), MCP tool dispatch (`tests/mcp.rs`), the
rate limiter (`tests/http.rs`), and the audit log plus admin CLI
(`tests/audit.rs`). CI runs the same command plus
`cargo clippy --all-targets -- -D warnings`, a release build, and a
dependency audit (`cargo audit`).

## Deployment

Single-host, LAN-only by default: `docker compose up -d` on a machine on your
network. The container runs as non-root (uid 10001) and stores its database in
the `todo-data` volume. See [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for the
proxy setup, backup/restore, and the admin CLI.

## Security model

| Layer | Mechanism |
|---|---|
| Network | Binds `0.0.0.0:8080` by default (LAN); use `127.0.0.1:8080` for loopback-only |
| Auth | Bearer token on every `/mcp` request — `401` without it |
| Credentials | Agent tokens and the bootstrap password stored as SHA-256 hashes |
| Onboarding | Bootstrap password is one-shot, consumed by the first `register_agent` |
| Rate limiting | Per-IP auth-failure counter, `429` after `AUTH_FAIL_LIMIT` per minute |
| Host header | `ALLOWED_HOSTS` defaults to the bind address plus loopback |
| Audit | Actor/action/target/outcome for every MCP tool call, resource read and admin CLI command; no secrets or item payloads |
| Transport | Plain HTTP; terminate TLS at a reverse proxy |

See [SECURITY.md](SECURITY.md) for the threat model and accepted risks.

## Troubleshooting

**`docker logs mcp-todolist` shows no bootstrap password**  
It is printed only on first run. If you missed it, run
`docker exec mcp-todolist /app/mcp-todolist rotate-bootstrap` to get a new one.

**`401 invalid or missing bearer token`**  
Every `/mcp` request needs `Authorization: Bearer <token>`. The bootstrap
password only works for `register_agent`; use the returned `todo_…` token for
everything else.

**`429 too many failed auth attempts`**  
The per-IP limiter tripped. Wait a minute, or restart the container (the
counter is in-memory).

**`Host` header rejected behind a proxy**  
Set `ALLOWED_HOSTS` to your public hostname(s).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Security issues go to
[SECURITY.md](SECURITY.md), not a public issue.

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## Decision log

See [docs/DECISIONS.md](docs/DECISIONS.md).

## License

[MIT](LICENSE)
