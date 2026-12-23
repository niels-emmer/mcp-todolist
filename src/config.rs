use std::net::SocketAddr;

/// Runtime configuration, all from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    /// Address to bind. Default `0.0.0.0:8080` (LAN-reachable).
    pub bind: SocketAddr,
    /// Path to the SQLite database file.
    pub db_path: String,
    /// Honour `X-Forwarded-For` for client IP (only when behind a trusted proxy).
    pub trust_proxy: bool,
    /// Comma-separated allowed `Host` header values. Empty = accept any host.
    pub allowed_hosts: Vec<String>,
    /// Max auth failures per IP per minute before 429.
    pub auth_fail_limit: u32,
}

impl Config {
    pub fn from_env() -> Self {
        let bind = std::env::var("BIND_ADDR")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| "0.0.0.0:8080".parse().unwrap());
        let db_path = std::env::var("DB_PATH").unwrap_or_else(|_| "/data/todo.db".into());
        let trust_proxy = std::env::var("TRUST_PROXY")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        let allowed_hosts = std::env::var("ALLOWED_HOSTS")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let auth_fail_limit = std::env::var("AUTH_FAIL_LIMIT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        Self {
            bind,
            db_path,
            trust_proxy,
            allowed_hosts,
            auth_fail_limit,
        }
    }
}
