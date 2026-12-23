# Contributing

Thanks for considering a contribution. This is a small focused project — please
keep that in mind when scoping changes.

## Ground rules

- Be respectful. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- One thing per pull request. Big multi-concern PRs will be asked to split.
- Discuss large changes in an issue before writing code.

## What we welcome

- Bug fixes
- Security hardening
- Improved error messages and troubleshooting guidance
- Documentation improvements
- New MCP tools that fit the todo-list scope

## What we're unlikely to merge

- A web UI (the project is deliberately agent-first, no UI)
- Multi-tenant or cloud-hosted variants
- New dependencies without a clear reason

## Development setup

You need Rust 1.88+ (or Docker + Docker Compose v2).

```sh
git clone https://github.com/niels-emmer/mcp-todolist
cd mcp-todolist
cargo test
cargo clippy --all-targets
```

Run locally:

```sh
DB_PATH=./todo.db BIND_ADDR=127.0.0.1:8080 cargo run -- serve
```

## Checks before a PR

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

CI runs the same three commands plus `cargo audit`.

## Conventions

- **Ownership lives in `store.rs`**, not only in the MCP layer.
- **Argument typing**: use `opt_str` / `opt_nullable_str`. A wrong type is an
  error, never a silent clear.
- **Multi-statement writes** run in a transaction.
- **No mocks in tests** — every test opens a real SQLite file.
- **Docs are part of done**: a change that alters a fact in `README.md` or
  `docs/` updates it in the same change.

## Security issues

Do **not** open a public issue for a security vulnerability. See
[SECURITY.md](SECURITY.md).
