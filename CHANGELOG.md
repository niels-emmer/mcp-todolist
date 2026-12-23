# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
