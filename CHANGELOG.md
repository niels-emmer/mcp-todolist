# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Audit log: every MCP tool call and resource read, plus admin CLI commands
  (except `health`), appends one compact row to the new `audit_log` table —
  timestamp, actor, action, target, outcome and a short detail. Item titles,
  notes, tokens and the bootstrap password are never recorded. New
  `audit-log` CLI subcommand (`--limit` max 1000, `--actor`, `--since`)
  reads it newest first. Not exposed over MCP; included in `backup`.

## [0.1.3] — 2026-12-23

### Fixed

- `SIGTERM` now triggers the graceful shutdown (it was Ctrl-C only, so
  `docker stop` killed the process instead of draining connections).

## [0.1.2] — 2026-12-23

### Fixed

- A consumed bootstrap password was silently re-armed on the next restart:
  `consume_bootstrap` deleted the stored hash, and `ensure_bootstrap` treated
  the missing key as first run. A `bootstrap_consumed_at` marker is now
  written on consumption, so only `rotate-bootstrap` re-arms it.

## [0.1.1] — 2026-12-23

### Added

- `docker-compose.lan.yml` — binds the published port to one interface
  (`LAN_IP`, required) instead of every host interface.

### Changed

- Dependency bumps: `rand` 0.9 → 0.10 (source change: `use rand::Rng` →
  `use rand::RngExt`, since `random_range`/`fill` moved to the new trait),
  `sha2` 0.10 → 0.11, `tower-http` 0.6 → 0.7, `base64` 0.22 → 0.23.
- Build image `rust:1.91-slim` → `rust:1.100-slim`; CI action
  `actions/checkout` v4 → v7.

## [0.1.0] — 2026-12-23

### Added

- MCP server over Streamable HTTP at `/mcp` with ten tools: `help`,
  `register_agent`, `list_lists`, `create_list`, `delete_list`, `list_items`,
  `add_item`, `update_item`, `complete_item`, `delete_item`, plus the
  `todo://guide` resource.
- Agent onboarding: first-run bootstrap password (`word-word-word-NN`),
  exchanged once via `register_agent` for a personal `todo_…` token.
- Private and public lists; private lists are invisible to other agents,
  public lists are readable by all authenticated agents and writable only by
  the owner.
- Items with title, notes, `due_at` (RFC3339), priority, status, and tags.
- Admin CLI: `list-agents`, `revoke-agent`, `rotate-bootstrap`, `backup`,
  `health`.
- Docker multi-stage build, non-root container, `docker-compose.yml` and
  `docker-compose.proxy.yml`.
- Integration tests (21) against a real SQLite file — no mocks.
- CI: `cargo test`, `cargo clippy --all-targets -- -D warnings`, release build.

### Security

- Bearer-token auth on every `/mcp` request; tokens and the bootstrap password
  stored as SHA-256 hashes.
- Bootstrap password is one-shot, consumed by the first `register_agent`.
- Per-IP auth-failure rate limiter (`AUTH_FAIL_LIMIT`, default 10/min).
- `X-Forwarded-For` takes the last hop (proxy-appended), not the first.
- `ALLOWED_HOSTS` defaults to the bind address plus loopback.
- Security headers on every response; 1 MiB request body limit.
- Ownership enforced in the store layer; multi-statement writes in a
  transaction.
