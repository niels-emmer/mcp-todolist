# Threat model

Lightweight STRIDE analysis for mcp-todolist. Scope: the HTTP/MCP surface,
auth, and the SQLite store.

## Trust boundaries

1. **Client → server** — untrusted network (LAN or proxy). Every request is
   untrusted input.
2. **Server → SQLite** — trusted local file. A read of the DB file is a
   credential compromise (hashes, not plaintext).
3. **Operator → CLI** — trusted local shell.

## Assets

- Agent tokens (hashed at rest).
- Bootstrap password (hashed at rest, one-shot).
- Todo data (private lists are confidential to their owner).

## STRIDE

| Threat | Vector | Mitigation |
|---|---|---|
| **Spoofing** | Forged bearer token | 256-bit random tokens, SHA-256 hashed, `revoked_at` checked. |
| **Spoofing** | Spoofed `X-Forwarded-For` to bypass the rate limiter | `client_ip` takes the **last** XFF entry (proxy-appended), not the first. |
| **Tampering** | Cross-agent write to a public list | Ownership enforced in `store.rs`; non-owner gets "read-only". |
| **Tampering** | Partial update on failure | `add_item` / `update_item` run in a transaction. |
| **Repudiation** | No record of who changed what | Every MCP tool call, resource read and admin CLI command is recorded in `audit_log` (actor, action, target, outcome, timestamp); item titles/notes and credentials are not. |
| **Information disclosure** | Private list existence leaked | Non-owner gets "list not found", not "forbidden". |
| **Information disclosure** | Credentials in the DB file | Tokens and bootstrap password stored as SHA-256 hashes. |
| **Information disclosure** | DNS rebinding | `ALLOWED_HOSTS` defaults to the bind address plus loopback. |
| **Denial of service** | Auth brute force | Per-IP failure limiter (`AUTH_FAIL_LIMIT`, default 10/min). |
| **Denial of service** | Oversized request body | `RequestBodyLimitLayer` at 1 MiB. |
| **Elevation of privilege** | Bootstrap password reused to mint tokens | One-shot: consumed by the first `register_agent`. |
| **Elevation of privilege** | Revoked agent still authenticates | `authenticate` filters `revoked_at IS NULL`. |

## Accepted risks

| Risk | Why accepted |
|---|---|
| No built-in TLS | Terminate at a reverse proxy; documented in `DEPLOYMENT.md`. |
| In-memory rate limiter | Single-process deployment; a restart resets it. Acceptable for LAN. |
| Audit log is not tamper-evident | Stored in the same SQLite file and trust boundary as the data; anyone with DB or CLI access can edit it. |
| Unauthenticated requests are not audited | `401`s and protocol handshake calls are not written to `audit_log` (rate limiter and container logs cover abuse); avoids unauthenticated write amplification. |
| Bootstrap password is memorable (low entropy) | Rate-limited and one-shot; rotate if exposed. |
| `chrono` is unmaintained | RUSTSEC-2026-0543, no fixed upgrade; used only for timestamp formatting/parsing. See `THIRD_PARTY.md`. |
