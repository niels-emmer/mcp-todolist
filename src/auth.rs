use crate::db::Db;
use anyhow::Result;
use base64::Engine;
use rand::RngExt;
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A memorable bootstrap password: `word-word-word-NN` (e.g. `amber-otter-lantern-42`).
pub fn generate_bootstrap_password() -> String {
    const WORDS: &[&str] = &[
        "amber", "otter", "lantern", "cobalt", "meadow", "quartz", "harbor", "willow", "ember",
        "falcon", "garnet", "hollow", "ivory", "juniper", "kestrel", "linden", "marble", "nectar",
        "opal", "pebble", "quill", "raven", "saffron", "thistle", "umber", "violet", "walnut",
        "yarrow", "zephyr", "acorn", "basalt", "cedar", "dune", "elm", "flint", "grove", "heron",
        "inlet", "jasper", "kelp", "larch", "moss", "nimbus", "ochre", "pine", "quince", "reed",
        "spruce", "tundra", "urchin", "verge", "wren", "yew", "zinc",
    ];
    let mut rng = rand::rng();
    let pick = |rng: &mut rand::rngs::ThreadRng| WORDS[rng.random_range(0..WORDS.len())];
    let n: u32 = rng.random_range(10..100);
    format!(
        "{}-{}-{}-{}",
        pick(&mut rng),
        pick(&mut rng),
        pick(&mut rng),
        n
    )
}

/// A personal agent token: `todo_` + 32 random bytes base64url (no padding).
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes);
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    format!("todo_{b64}")
}

/// SHA-256 of a credential, hex-encoded.
///
/// Used for both agent tokens and the bootstrap password. This is safe for
/// high-entropy random secrets (256-bit tokens); it is **not** a password
/// hash and must not be reused for user-chosen passwords.
pub fn hash_token(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    hex(&h.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Result of authenticating a bearer token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    /// A valid agent token.
    Agent { id: i64, name: String },
    /// The bootstrap password (only valid for `register_agent`).
    Bootstrap,
    /// No or invalid credentials.
    Invalid,
}

/// In-memory per-IP failure counter for auth attempts.
pub struct RateLimiter {
    limit: u32,
    window: Duration,
    failures: Mutex<HashMap<String, (u32, Instant)>>,
}

impl RateLimiter {
    pub fn new(limit: u32) -> Self {
        Self::with_window(limit, Duration::from_secs(60))
    }

    /// Construct a limiter with an explicit window (used by tests).
    pub fn with_window(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            failures: Mutex::new(HashMap::new()),
        }
    }

    /// Returns true if the IP is currently blocked.
    pub fn is_blocked(&self, ip: &str) -> bool {
        let mut map = self.failures.lock().unwrap();
        if let Some((count, since)) = map.get(ip) {
            if since.elapsed() > self.window {
                map.remove(ip);
                return false;
            }
            return *count >= self.limit;
        }
        false
    }

    pub fn record_failure(&self, ip: &str) {
        let mut map = self.failures.lock().unwrap();
        let entry = map.entry(ip.to_string()).or_insert((0, Instant::now()));
        if entry.1.elapsed() > self.window {
            *entry = (0, Instant::now());
        }
        entry.0 += 1;
    }

    pub fn record_success(&self, ip: &str) {
        self.failures.lock().unwrap().remove(ip);
    }
}

/// Authenticate a bearer token against the DB and bootstrap password.
pub fn authenticate(db: &Db, token: &str) -> Result<Auth> {
    if token.is_empty() {
        return Ok(Auth::Invalid);
    }
    // Bootstrap password is stored as a SHA-256 hash, like agent tokens.
    if let Some(bootstrap_hash) = db.get_meta("bootstrap_password_hash")? {
        if constant_time_eq(hash_token(token).as_bytes(), bootstrap_hash.as_bytes()) {
            return Ok(Auth::Bootstrap);
        }
    }
    let hash = hash_token(token);
    let row: Option<(i64, String)> = db.with(|c| {
        Ok(c.query_row(
            "SELECT id, name FROM agents WHERE token_hash = ?1 AND revoked_at IS NULL",
            params![hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
    })?;
    Ok(match row {
        Some((id, name)) => Auth::Agent { id, name },
        None => Auth::Invalid,
    })
}

/// Compare two byte strings without short-circuiting on the first mismatch.
///
/// Length is compared first (a length mismatch is not secret here: both
/// sides are fixed-shape hashes), then every byte is folded into `diff`.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Register a new agent. Returns (agent_id, token). Fails if name is taken.
pub fn register_agent(db: &Db, name: &str) -> Result<Result<(i64, String), String>> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 {
        return Ok(Err("agent name must be 1-64 characters".into()));
    }
    let token = generate_token();
    let hash = hash_token(&token);
    let now = chrono::Utc::now().to_rfc3339();
    let res = db.with(|c| {
        let exists: Option<i64> = c
            .query_row(
                "SELECT id FROM agents WHERE name = ?1",
                params![name],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Ok(Err("agent name already taken; choose another".to_string()));
        }
        c.execute(
            "INSERT INTO agents(name, token_hash, created_at) VALUES (?1, ?2, ?3)",
            params![name, hash, now],
        )?;
        Ok(Ok((c.last_insert_rowid(), token)))
    })?;
    Ok(res)
}

/// Ensure a bootstrap password exists; generate and return it on first run.
///
/// Only the SHA-256 hash is persisted; the plaintext is returned once so the
/// operator can hand it to an agent.
pub fn ensure_bootstrap(db: &Db) -> Result<Option<String>> {
    if db.get_meta("bootstrap_password_hash")?.is_some() {
        return Ok(None);
    }
    // Consumed: a restart must not silently re-arm the bootstrap. Only
    // `rotate-bootstrap` re-arms it.
    if db.get_meta("bootstrap_consumed_at")?.is_some() {
        return Ok(None);
    }
    let pw = generate_bootstrap_password();
    db.set_meta("bootstrap_password_hash", &hash_token(&pw))?;
    Ok(Some(pw))
}

/// Rotate the bootstrap password, returning the new one.
pub fn rotate_bootstrap(db: &Db) -> Result<String> {
    let pw = generate_bootstrap_password();
    db.set_meta("bootstrap_password_hash", &hash_token(&pw))?;
    db.with(|c| {
        c.execute("DELETE FROM meta WHERE key = 'bootstrap_consumed_at'", [])?;
        Ok(())
    })?;
    Ok(pw)
}

/// Consume the bootstrap password after a successful `register_agent`.
///
/// The bootstrap credential is one-shot: once an agent has registered, the
/// password is cleared and a `bootstrap_consumed_at` marker is written so a
/// restart does not silently re-arm it. The operator can re-arm it with
/// `rotate-bootstrap`.
pub fn consume_bootstrap(db: &Db) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    db.set_meta("bootstrap_consumed_at", &now)?;
    db.with(|c| {
        c.execute("DELETE FROM meta WHERE key = 'bootstrap_password_hash'", [])?;
        Ok(())
    })
}

/// A registered agent row.
pub struct AgentRow {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub revoked_at: Option<String>,
}

/// List agents.
pub fn list_agents(db: &Db) -> Result<Vec<AgentRow>> {
    db.with(|c| {
        let mut stmt =
            c.prepare("SELECT id, name, created_at, revoked_at FROM agents ORDER BY id")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(AgentRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                    revoked_at: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

/// Revoke an agent by name. Returns true if an active agent was revoked.
pub fn revoke_agent(db: &Db, name: &str) -> Result<bool> {
    let now = chrono::Utc::now().to_rfc3339();
    db.with(|c| {
        let n = c.execute(
            "UPDATE agents SET revoked_at = ?1 WHERE name = ?2 AND revoked_at IS NULL",
            params![now, name],
        )?;
        Ok(n > 0)
    })
}
