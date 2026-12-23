# Security Policy

## Supported versions

Only the latest release is supported with security fixes.

## Reporting a vulnerability

**Please do not open a public GitHub issue for security vulnerabilities.**

Report security issues privately via [GitHub's private vulnerability reporting](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing/privately-reporting-a-security-vulnerability) on this repository.

Include:
- A description of the vulnerability and its potential impact
- Steps to reproduce
- Any suggested mitigations if you have them

You can expect an acknowledgement within 72 hours and a resolution or status update within 14 days.

## Threat model

This project is designed for **LAN use** by a small number of trusted agents.
The security boundary is your home or office network. It is **not** hardened for
direct internet exposure — if you expose it, put it behind a TLS-terminating
reverse proxy and set `ALLOWED_HOSTS`.

### Assets

- Agent tokens (hashed at rest).
- The bootstrap password (hashed at rest, one-shot).
- Todo data — private lists are confidential to their owner.

### Controls

| Layer | Mechanism |
|---|---|
| Auth | Bearer token on every `/mcp` request; `401` without it |
| Credentials at rest | Agent tokens and the bootstrap password stored as SHA-256 hashes |
| Onboarding | Bootstrap password is one-shot, consumed by the first `register_agent` |
| Rate limiting | Per-IP auth-failure counter, `429` after `AUTH_FAIL_LIMIT` (default 10) per minute |
| Host header | `ALLOWED_HOSTS` defaults to the bind address plus loopback |
| Request size | 1 MiB body limit |
| Headers | `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer` |
| Container | Non-root (uid 10001) |
| Logging | Tokens and the bootstrap password are never logged. The audit log records actor/action/target/outcome for every MCP tool call, resource read and admin CLI command; no item titles/notes or credentials |

### Accepted risks

- **No built-in TLS.** The server speaks plain HTTP. Terminate TLS at a reverse
  proxy; see `docs/DEPLOYMENT.md`.
- **In-memory rate limiter.** A restart resets it, and it is per-process. Fine
  for a single-process LAN deployment.
- **The audit log is not tamper-evident.** It lives in the same SQLite file and
  can be edited by anyone with DB or CLI access. Audit inserts are best-effort:
  a failed insert is visible only in container logs and does not block the
  tool call. Unauthenticated `401` requests, protocol handshake calls and the
  `health` probe are not recorded.
- **Bootstrap password is memorable** (`word-word-word-NN`, ~24 bits). It is
  rate-limited and one-shot; rotate it if exposed.
- **The MCP client is trusted.** Any authenticated agent can call any tool on
  its own lists. Prompt injection in todo content can cause an agent to invoke
  tools; the server does not distinguish human-initiated from model-initiated
  calls.
- **`chrono` is unmaintained** (RUSTSEC-2026-0543, no fixed upgrade). Used only
  for timestamp formatting/parsing. See `THIRD_PARTY.md`.

If any of these trade-offs are unacceptable for your use case, do not use this
project.
