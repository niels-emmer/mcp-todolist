# Decisions

> Format: each entry is a decision with its rationale. Entries are append-only;
> supersede rather than delete. Dates are omitted for v0.1 — add them when a
> decision is revisited.

- **Transport**: MCP Streamable HTTP only (`/mcp`), stateless JSON responses.
  Stdio is local-only and useless for a cross-device server.
- **Auth**: `Authorization: Bearer <token>` on every request. The bootstrap
  password is accepted only by `register_agent`; all data tools require a
  personal agent token. Tokens are opaque 256-bit random values, stored as
  SHA-256 hashes, prefixed `todo_`.
- **Onboarding**: first run generates a memorable `word-word-word-NN`
  bootstrap password and prints it to stdout. It stays valid for onboarding
  more agents and can be rotated with `rotate-bootstrap`.
- **Admin surface**: CLI subcommands via `docker exec` (no admin MCP tools) to
  keep the attack surface minimal.
- **Storage**: SQLite (bundled `rusqlite`), WAL mode, single file at
  `/data/todo.db`. Backup via `VACUUM INTO`.
- **Visibility**: private lists are owner-only and invisible to others (the
  MCP layer returns `{"error":"list not found"}` with `isError:true`, not a
  "forbidden" message); public lists are readable by all authenticated agents,
  writable only by the owner.
- **Items**: title, notes, `due_at` (RFC3339), priority
  (`none|low|medium|high`), status (`open|done`), tags (lowercase, max 10 per
  item, max 32 chars, replace-all on update, single-tag filter on list).
- **Exposure**: binds `0.0.0.0:8080` by default (LAN). Optional
  `docker-compose.proxy.yml` joins an existing external `PROXY_NETWORK`;
  `TRUST_PROXY=true` honours `X-Forwarded-For`. No built-in TLS.
- **Rate limiting**: in-memory per-IP auth-failure counter, `429` after
  `AUTH_FAIL_LIMIT` (default 10) failures per minute.
- **Discovery**: every `/mcp` request requires a bearer token, including
  `tools/list`; `help` tool and `todo://guide` resource document the workflow.
- **Container**: multi-stage build, Debian slim runtime, non-root user,
  `/data` volume.
