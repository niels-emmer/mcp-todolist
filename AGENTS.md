# mcp-todolist — repo playbook

Agent-first todo list MCP server. Rust + SQLite, one binary, one container.

## Read first

- `README.md` — what it is, how to run it.
- `docs/ARCHITECTURE.md` — components, request flow, data model.
- `docs/DECISIONS.md` — why things are the way they are.
- `docs/threat-model.md` — trust boundaries and accepted risks.

## Commands

```sh
cargo test                    # 29 integration tests, real SQLite
cargo clippy --all-targets
cargo build --release
```

## Conventions

- **Ownership lives in `store.rs`**, not only in the MCP layer. Every write
  path checks the list owner.
- **Argument typing**: use `opt_str` / `opt_nullable_str`. A wrong type is an
  error, never a silent clear.
- **Multi-statement writes** run in a transaction.
- **No mocks in tests** — every test opens a real SQLite file.
- **Docs are part of done**: a change that alters a fact in `README.md` or
  `docs/` updates it in the same change.

## Security rules

- Never log tokens or the bootstrap password.
- Never accept a client-controlled `X-Forwarded-For` as the client IP — take
  the last hop.
- `ALLOWED_HOSTS` defaults to the bind address plus loopback; do not widen it
  without a reason.
- The bootstrap password is one-shot and stored hashed.

## Where things live

| Path | What |
|---|---|
| `src/main.rs` | CLI, router, auth gate, rate-limiter wiring |
| `src/auth.rs` | Bootstrap, tokens, hashing, rate limiter |
| `src/mcp.rs` | MCP tools and argument validation |
| `src/store.rs` | List/item CRUD, visibility, ownership |
| `src/audit.rs` | Audit trail: record and list entries |
| `src/lib.rs` | Library crate root (re-exports modules for tests) |
| `src/db.rs` | SQLite connection and schema |
| `tests/` | Integration tests (store, mcp, http, audit) |
| `docs/` | Architecture, development, deployment, glossary, threat model, decisions |
