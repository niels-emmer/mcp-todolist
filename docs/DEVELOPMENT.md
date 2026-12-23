# Development

## Prerequisites

- Rust 1.88+ (edition 2021)
- SQLite is bundled via `rusqlite` — no system package needed.

## Build and test

```sh
cargo build
cargo test          # 29 integration tests, real SQLite, no mocks
cargo clippy --all-targets
```

## Run locally

```sh
DB_PATH=./todo.db BIND_ADDR=127.0.0.1:8080 cargo run -- serve
```

The first run prints a bootstrap password. Use it as the bearer token for
`register_agent`, then use the returned `todo_…` token for everything else.

## Test layout

| File | Covers |
|---|---|
| `tests/store.rs` | Storage + auth: bootstrap, registration, revocation, visibility, item CRUD, validation |
| `tests/mcp.rs` | Tool dispatch: auth gating, bootstrap one-shot, argument typing, ownership, cascade |
| `tests/http.rs` | Rate limiter: blocking, reset, window expiry, per-IP isolation |
| `tests/audit.rs` | Audit log + admin CLI: who/what/when rows, denied calls, resource reads, filters, credential non-leakage |

All tests open a real SQLite file in `/tmp` and clean it up; the admin CLI
test runs the built binary. There are no mocks or stubs.

## Adding a tool

1. Add the tool definition in `TodoServer::list_tools` (`src/mcp.rs`).
2. Add a `tool_*` method and a match arm in `dispatch`.
3. Validate arguments with `opt_str` / `opt_nullable_str` — a wrong type is
   an error, never a silent clear.
4. Enforce ownership in `store.rs`, not only in the MCP layer.
5. Add a target/detail mapping in `tool_target_detail` (`src/mcp.rs`) so the
   new tool audits with useful identifiers (logging itself is automatic in
   `dispatch`).
6. Add a test in `tests/mcp.rs` (and `tests/audit.rs` if the audit shape changes).

## Configuration

See the table in `README.md`. `ALLOWED_HOSTS` defaults to the bind address
plus loopback; set it explicitly when exposing the service behind a proxy.
