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
| `main.rs` | CLI, HTTP router, auth gate, rate-limiter wiring, client-IP resolution |
| `config.rs` | Environment-variable configuration |
| `auth.rs` | Bootstrap password, agent tokens, hashing, rate limiter |
| `mcp.rs` | MCP tool/resource surface, argument validation, audit hooks |
| `store.rs` | List/item CRUD, visibility and ownership rules |
| `audit.rs` | Append-only audit trail — `record` and filtered `list` |
| `db.rs` | SQLite connection, schema, `meta` key/value helpers |

## Request flow

1. `mcp_handler` resolves the client IP (`client_ip`), checks the rate
   limiter, and authenticates the bearer token (`auth::authenticate`).
2. The resulting `Auth` is inserted into the request extensions as
   `RequestAuth`.
3. `rmcp`'s `StreamableHttpService` dispatches to `TodoServer`.
4. `TodoServer::auth_of` reads `RequestAuth` from the request context.
5. `dispatch` routes the tool name to a `tool_*` method, which validates
   arguments and calls into `store`; the result is appended to the audit log.
6. Resource reads (`todo://guide`) and admin CLI commands are audited too.

## Data model

- `agents` — id, unique name, unique `token_hash`, `created_at`, `revoked_at`.
- `lists` — owner, name (unique per owner), `visibility` (`private|public`),
  timestamps.
- `items` — list, title, notes, `due_at`, `priority`, `status`, timestamps,
  `completed_at`.
- `item_tags` — (item_id, tag) primary key.
- `meta` — key/value; holds `bootstrap_password_hash` and
  `bootstrap_consumed_at`.
- `audit_log` — append-only: `ts`, `actor_type` (`agent|bootstrap|admin|anonymous`),
  `actor`, `action`, `target`, `outcome` (`ok|error`), `detail`.

Foreign keys cascade: deleting a list deletes its items and their tags.
`audit_log` is deliberately not linked by foreign key: rows survive deletion
of the agents or items they describe.

## Audit log

Every tool call (`dispatch`) and resource read appends one row: who
(`actor_type` = `agent`/`bootstrap`/`admin`/`anonymous`, `actor` = agent name
or the credential/actor label), what (tool or CLI command name; unknown tool
names are kept as-is and marked `detail = unknown`), target (`list:3`,
`item:12`, `agent:work`, `todo://guide`), when (`ts`, fixed-width UTC RFC3339
with microseconds and a `Z` suffix so it sorts chronologically), outcome
(`ok`/`error`) and a short `detail` (e.g. `fields=notes,priority`,
`visibility=public`). Item titles/notes, tokens and the bootstrap password
are never recorded; stored strings are clipped by character count
(actor_type/outcome 16, actor 64, action 64, target/detail 200).

Admin CLI commands (`list-agents`, `revoke-agent`, `rotate-bootstrap`,
`backup`, `audit-log` — including a failed read) are recorded from `main.rs`
with `actor_type = admin`. Audit inserts are best-effort: a failed insert is
logged to tracing and does not change the tool result.

Not recorded: protocol handshake calls (`initialize`, `tools/list`,
`resources/list`), unauthenticated `401` requests, and the `health` probe.
The log is not exposed over MCP — only the `audit-log` CLI reads it, newest
first, with optional `--limit` (capped at 1000), `--actor`, and `--since`
(any RFC3339 form, parsed and normalized to UTC before comparison). There is
no pruning; the table lives in the same SQLite file and is included in
`backup`.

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
