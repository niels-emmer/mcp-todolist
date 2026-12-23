# Glossary

| Term | Meaning |
|---|---|
| **Agent** | A registered MCP client with a unique name and a personal bearer token. |
| **Bootstrap password** | The one-shot `word-word-word-NN` credential printed on first run. Valid only for `register_agent`; consumed on first use. |
| **Agent token** | The `todo_…` bearer token returned by `register_agent`. Stored as a SHA-256 hash. |
| **List** | A named container of items, owned by one agent, with `private` or `public` visibility. |
| **Item** | A todo entry: title, optional notes, optional `due_at`, priority, status, tags. |
| **Visibility** | `private` = owner only; `public` = readable by all authenticated agents, writable only by the owner. |
| **Priority** | `none`, `low`, `medium`, `high`. |
| **Status** | `open` or `done`. |
| **Tag** | A lowercase string (max 32 chars, max 10 per item), replace-all on update. |
| **MCP** | Model Context Protocol — the JSON-RPC surface at `/mcp`. |
| **Streamable HTTP** | The MCP transport used here: a single HTTP endpoint, JSON responses. |
| **Audit log** | One row in `audit_log` per MCP tool call, resource read and admin CLI command: timestamp, actor, action, target, outcome, short detail. Never contains item titles, notes or credentials. |
| **Rate limiter** | In-memory per-IP counter of auth failures; `429` after `AUTH_FAIL_LIMIT` per minute. |
| **`TRUST_PROXY`** | When true, the server honours `X-Forwarded-For` (last hop) for the client IP. |
| **`ALLOWED_HOSTS`** | Comma-separated `Host` header allow-list. Defaults to the bind address plus loopback. |
