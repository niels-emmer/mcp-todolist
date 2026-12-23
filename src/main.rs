pub mod audit;
pub mod auth;
pub mod config;
pub mod db;
pub mod mcp;
pub mod store;

use anyhow::Result;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use clap::{Parser, Subcommand};
use config::Config;
use db::Db;
use mcp::{RequestAuth, TodoServer};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::limit::RequestBodyLimitLayer;

#[derive(Parser)]
#[command(name = "mcp-todolist", version, about = "Agent-first todo list MCP server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the HTTP MCP server (default).
    Serve,
    /// List registered agents.
    ListAgents,
    /// Revoke an agent by name.
    RevokeAgent { name: String },
    /// Rotate the bootstrap password and print the new one.
    RotateBootstrap,
    /// Back up the database to a file using VACUUM INTO.
    Backup { path: String },
    /// Probe the local health endpoint (used by the container healthcheck).
    Health,
    /// Show recent audit log entries (newest first).
    AuditLog {
        /// Maximum number of entries to show.
        #[arg(long, default_value_t = 50)]
        limit: u32,
        /// Filter by actor (agent name, bootstrap, or admin).
        #[arg(long)]
        actor: Option<String>,
        /// Only entries at or after this RFC3339 timestamp.
        #[arg(long)]
        since: Option<String>,
    },
}

#[derive(Clone)]
struct AppState {
    db: Db,
    limiter: Arc<auth::RateLimiter>,
    trust_proxy: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mcp_todolist=info,tower_http=warn".into()),
        )
        .init();

    let cli = Cli::parse();
    let cfg = Config::from_env();
    let db = Db::open(&cfg.db_path)?;

    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => serve(cfg, db).await,
        Command::ListAgents => {
            let agents = auth::list_agents(&db)?;
            record_admin(&db, "list_agents", None, true, None);
            for a in agents {
                println!(
                    "{}\t{}\tcreated={}\t{}",
                    a.id,
                    a.name,
                    a.created_at,
                    match a.revoked_at {
                        Some(r) => format!("revoked={r}"),
                        None => "active".into(),
                    }
                );
            }
            Ok(())
        }
        Command::RevokeAgent { name } => {
            let target = format!("agent:{name}");
            if auth::revoke_agent(&db, &name)? {
                record_admin(&db, "revoke_agent", Some(&target), true, None);
                println!("revoked agent '{name}'");
            } else {
                record_admin(
                    &db,
                    "revoke_agent",
                    Some(&target),
                    false,
                    Some("no active agent"),
                );
                println!("no active agent named '{name}'");
            }
            Ok(())
        }
        Command::RotateBootstrap => {
            let pw = auth::rotate_bootstrap(&db)?;
            // Never record the password itself.
            record_admin(&db, "rotate_bootstrap", None, true, None);
            println!("new bootstrap password: {pw}");
            Ok(())
        }
        Command::Backup { path } => {
            let target = format!("file:{path}");
            let res = db.with(|c| {
                c.execute("VACUUM INTO ?1", rusqlite::params![path])?;
                Ok(())
            });
            match res {
                Ok(()) => {
                    record_admin(&db, "backup", Some(&target), true, None);
                    println!("backup written to {path}");
                    Ok(())
                }
                Err(e) => {
                    record_admin(&db, "backup", Some(&target), false, None);
                    Err(e)
                }
            }
        }
        Command::AuditLog {
            limit,
            actor,
            since,
        } => {
            let rows = match audit::list(&db, limit, actor.as_deref(), since.as_deref()) {
                Ok(rows) => rows,
                Err(e) => {
                    record_admin(&db, "audit_log", None, false, Some("read failed"));
                    return Err(e);
                }
            };
            for r in &rows {
                println!(
                    "{}\t{}\t{}:{}\t{}\t{}\t{}\t{}",
                    r.id,
                    cell(&r.ts),
                    cell(&r.actor_type),
                    cell(&r.actor),
                    cell(&r.action),
                    cell(r.target.as_deref().unwrap_or("-")),
                    cell(&r.outcome),
                    cell(r.detail.as_deref().unwrap_or("-")),
                );
            }
            // Recorded after the read so the output does not include itself.
            record_admin(&db, "audit_log", None, true, None);
            Ok(())
        }
        Command::Health => {
            let addr = cfg.bind;
            let host_header = cfg
                .allowed_hosts
                .first()
                .cloned()
                .unwrap_or_else(|| addr.to_string());
            let ok = tokio::task::spawn_blocking(move || {
                use std::io::{Read, Write};
                let host = addr.ip().to_string();
                let port = addr.port();
                let mut stream = match std::net::TcpStream::connect((host.as_str(), port)) {
                    Ok(s) => s,
                    Err(_) => return false,
                };
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let req = format!(
                    "GET /health HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n"
                );
                if stream.write_all(req.as_bytes()).is_err() {
                    return false;
                }
                let mut buf = String::new();
                let _ = stream.read_to_string(&mut buf);
                buf.starts_with("HTTP/1.1 200") || buf.starts_with("HTTP/1.0 200")
            })
            .await
            .unwrap_or(false);
            if ok {
                Ok(())
            } else {
                anyhow::bail!("health check failed")
            }
        }
    }
}

/// Keep one audit row on one tab-separated line: control characters in stored
/// fields (e.g. a crafted agent name or resource URI) become spaces.
fn cell(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Record an admin CLI action. Best-effort: a failed audit write warns on
/// stderr but does not hide the command's own result.
fn record_admin(db: &Db, action: &str, target: Option<&str>, ok: bool, detail: Option<&str>) {
    let entry = audit::NewEntry {
        actor_type: audit::ACTOR_ADMIN,
        actor: audit::ACTOR_ADMIN,
        action,
        target,
        outcome: if ok {
            audit::OUTCOME_OK
        } else {
            audit::OUTCOME_ERROR
        },
        detail,
    };
    if let Err(e) = audit::record(db, &entry) {
        eprintln!("warning: failed to record audit entry: {e}");
    }
}

async fn serve(cfg: Config, db: Db) -> Result<()> {
    // First-run bootstrap password.
    if let Some(pw) = auth::ensure_bootstrap(&db)? {
        println!("============================================================");
        println!("  mcp-todolist first run — bootstrap password:");
        println!("  {pw}");
        println!("  Give this to an agent to call register_agent once.");
        println!("  Rotate later with: mcp-todolist rotate-bootstrap");
        println!("============================================================");
    }

    let limiter = Arc::new(auth::RateLimiter::new(cfg.auth_fail_limit));
    let state = AppState {
        db: db.clone(),
        limiter: limiter.clone(),
        trust_proxy: cfg.trust_proxy,
    };

    let mut http_cfg = StreamableHttpServerConfig::default()
        .with_json_response(true)
        .with_legacy_session_mode(false);
    if !cfg.allowed_hosts.is_empty() {
        http_cfg = http_cfg.with_allowed_hosts(cfg.allowed_hosts.clone());
    } else {
        http_cfg = http_cfg.disable_allowed_hosts();
    }

    let session_manager = Arc::new(LocalSessionManager::default());
    let db_for_service = db.clone();
    let service = StreamableHttpService::new(
        move || Ok(TodoServer::new(db_for_service.clone())),
        session_manager,
        http_cfg,
    );

    let app = Router::new()
        .route("/health", get(health))
        .route("/mcp", axum::routing::any(mcp_handler))
        .layer(RequestBodyLimitLayer::new(1024 * 1024))
        .layer(axum::middleware::from_fn(security_headers))
        .with_state((state, service));

    let listener = tokio::net::TcpListener::bind(cfg.bind).await?;
    tracing::info!("mcp-todolist listening on {}", cfg.bind);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok" }))
}

/// Baseline security headers for every response.
async fn security_headers(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::X_FRAME_OPTIONS,
        axum::http::HeaderValue::from_static("DENY"),
    );
    headers.insert(
        axum::http::header::REFERRER_POLICY,
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    resp
}

/// Resolve on Ctrl-C or (on Unix) SIGTERM, so `docker stop` / `systemctl stop`
/// triggers the graceful shutdown instead of killing the process.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

type AppStatePair = (
    AppState,
    StreamableHttpService<TodoServer, LocalSessionManager>,
);

async fn mcp_handler(
    State((state, service)): State<AppStatePair>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    req: axum::extract::Request,
) -> Response {
    let ip = client_ip(&headers, addr, state.trust_proxy);
    if state.limiter.is_blocked(&ip) {
        return (StatusCode::TOO_MANY_REQUESTS, "too many failed auth attempts").into_response();
    }

    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let auth = match auth::authenticate(&state.db, &token) {
        Ok(a) => a,
        Err(e) => {
            // Client-triggerable path: log at warn, not error, and do not
            // echo the internal error to the caller.
            tracing::warn!("auth lookup failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "auth error").into_response();
        }
    };
    match &auth {
        auth::Auth::Invalid => {
            state.limiter.record_failure(&ip);
            return (StatusCode::UNAUTHORIZED, "invalid or missing bearer token").into_response();
        }
        _ => state.limiter.record_success(&ip),
    }

    // Inject the auth context into the request extensions so the MCP handler
    // can read it from RequestContext::extensions.
    let mut req = req;
    req.extensions_mut().insert(RequestAuth(auth.clone()));

    // Forward to the rmcp StreamableHttpService.
    use tower::Service;
    let mut svc = service;
    match svc.call(req).await {
        Ok(resp) => resp.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("mcp error: {e}")).into_response(),
    }
}

/// Resolve the client IP for rate limiting.
///
/// `X-Forwarded-For` is client-controlled: a client can send any value it
/// likes, and a proxy appends the real peer to the *end* of the list. Taking
/// the first entry (the old behaviour) let an attacker rotate the header to
/// bypass the per-IP limiter. We take the **last** entry instead — the one
/// appended by the trusted proxy — and fall back to the socket peer when the
/// header is absent or malformed.
fn client_ip(headers: &HeaderMap, addr: SocketAddr, trust_proxy: bool) -> String {
    if trust_proxy {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(last) = xff.rsplit(',').next() {
                let last = last.trim();
                if !last.is_empty() {
                    return last.to_string();
                }
            }
        }
    }
    addr.ip().to_string()
}
