# Third-party dependencies

Direct dependencies from `Cargo.toml`. All are OSI-approved (MIT / Apache-2.0 /
BSD) and actively maintained. Run `cargo audit` before a release to check for
advisories.

| Crate | Version | License | Purpose |
|---|---|---|---|
| `rmcp` | 3.17 | MIT | MCP server framework (Streamable HTTP transport) |
| `axum` | 0.8 | MIT | HTTP router |
| `http` | 1 | MIT/Apache-2.0 | HTTP types |
| `tokio` | 1 | MIT | Async runtime |
| `rusqlite` | 0.44 | MIT | SQLite bindings (bundled SQLite) |
| `serde` | 1 | MIT/Apache-2.0 | Serialization |
| `serde_json` | 1 | MIT/Apache-2.0 | JSON |
| `sha2` | 0.10 | MIT/Apache-2.0 | SHA-256 token hashing |
| `rand` | 0.9 | MIT/Apache-2.0 | Token and password generation |
| `base64` | 0.22 | MIT/Apache-2.0 | Token encoding |
| `chrono` | 0.4 | MIT/Apache-2.0 | Timestamps |
| `tower` | 0.5 | MIT | Middleware |
| `tower-http` | 0.6 | MIT | Body limit, tracing |
| `tracing` | 0.1 | MIT | Structured logging |
| `tracing-subscriber` | 0.3 | MIT | Log formatting |
| `anyhow` | 1 | MIT/Apache-2.0 | Error handling |
| `thiserror` | 2 | MIT/Apache-2.0 | Error derive |
| `clap` | 4 | MIT/Apache-2.0 | CLI parsing |

## Notes

- `rusqlite` bundles SQLite, so no system SQLite is required.
- No dependency is AGPL or unlicensed.
- `cargo audit` is not wired into CI (there is no CI workflow yet); run it
  manually before tagging a release.

## Audit status

`cargo audit` (advisory DB 2026-12-23, 189 crates): **0 vulnerabilities**.

One unmaintained warning: `chrono 0.4.46` — RUSTSEC-2026-0543, "chrono is
unmaintained", no fixed upgrade available. `chrono` is used only for
`Utc::now().to_rfc3339()` and `DateTime::parse_from_rfc3339`. Accepted for
v0.1; revisit if a maintained replacement is adopted.
