# Architecture

mcp-todolist is a single Rust binary that serves an MCP (Model Context
Protocol) endpoint over Streamable HTTP, backed by one SQLite file.

## Components

```
HTTP (axum)
  ├── GET  /health          → liveness probe (no auth)
  └── POST /mcp             → auth gate → rmcp StreamableHttpService
                                │
                                ▼
                          TodoServer (rmcp ServerHandler)
                            ├── list_tools / call_tool
                            ├── list_resources / read_resource
                            └── dispatch → tool_* → store::Db
                                                      │
                                                      ▼
                                                 SQLite (WAL)
```

| Module | Responsibility |
|---|---|
| `main.rs` | CLI, HTTP router, auth gate, rate limiter, client-IP resolution |
| `config.rs` | Environment-variable configuration |
| `auth.rs` | Bootstrap password, agent tokens, hashing, rate limiter |
| `mcp.rs` | MCP tool/resource surface and argument validation |
| `store.rs` | List/item CRUD, visibility and ownership rules |
| `db.rs` | SQLite connection, schema, `meta` key/value helpers |

## Request flow

1. `mcp_handler` resolves the client IP (`client_ip`), checks the rate
   limiter, and authenticates the bearer token (`auth::authenticate`).
2. The resulting `Auth` is inserted into the request extensions as
   `RequestAuth`.
3. `rmcp`'s `StreamableHttpService` dispatches to `TodoServer`.
4. `TodoServer::auth_of` reads `RequestAuth` from the request context.
5. `dispatch` routes the tool name to a `tool_*` method, which validates
   arguments and calls into `store`.

## Data model

- `agents` — id, unique name, unique `token_hash`, `created_at`, `revoked_at`.
- `lists` — owner, name (unique per owner), `visibility` (`private|public`).
- `items` — list, title, notes, `due_at`, `priority`, `status`, timestamps.
- `item_tags` — (item_id, tag) primary key.
- `meta` — key/value; holds `bootstrap_password_hash`.

Foreign keys cascade: deleting a list deletes its items and their tags.

## Visibility and ownership

- **Private** lists are visible only to their owner. A non-owner gets
  "list not found" (not "forbidden") so the list's existence is not leaked.
- **Public** lists are readable by every authenticated agent, writable only
  by the owner.
- Ownership is enforced in `store.rs` (not only in the MCP layer), so every
  caller — including future ones — gets the same guarantee.

## Concurrency

SQLite is single-writer. `Db` wraps one `Connection` in a `Mutex`; every
operation takes the lock. Multi-statement writes (`add_item`, `update_item`)
run inside a transaction so a partial failure cannot leave a half-updated
row.

## Auth model

- **Bootstrap password** — generated on first run, printed once, stored as a
  SHA-256 hash. One-shot: consumed by the first successful `register_agent`.
  Re-arm with `rotate-bootstrap`.
- **Agent token** — `todo_` + 32 random bytes (base64url), stored as a
  SHA-256 hash. Revoked via `revoke-agent`.
- Every `/mcp` request requires a bearer token, including `tools/list`.
