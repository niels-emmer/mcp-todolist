// Integration tests for the audit log.
// Real SQLite files and the real CLI binary — no mocks.

use mcp_todolist::audit::{self, AuditEntry};
use mcp_todolist::auth::{self, Auth};
use mcp_todolist::db::Db;
use mcp_todolist::mcp::TodoServer;
use serde_json::{json, Value};
use std::process::Command;

fn rand_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
}

fn remove_db_files(path: &str) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{path}-wal"));
    let _ = std::fs::remove_file(format!("{path}-shm"));
}

fn temp_db_path() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = format!(
        "/tmp/mcp-todolist-audit-test-{}-{}-{}.db",
        std::process::id(),
        rand_suffix(),
        n
    );
    remove_db_files(&path);
    path
}

fn temp_db() -> (Db, String) {
    let path = temp_db_path();
    let db = Db::open(&path).unwrap();
    (db, path)
}

/// Call a tool through the real dispatch path (which audits every call).
fn call(server: &TodoServer, auth: Auth, name: &str, args: Value) -> Value {
    let map = args.as_object().cloned().unwrap_or_default();
    let result = server.dispatch_for_test(name, &map, auth);
    result
        .structured_content
        .unwrap_or_else(|| json!({ "error": "no structured content" }))
}

fn agent(db: &Db, name: &str) -> Auth {
    let (id, _) = auth::register_agent(db, name).unwrap().unwrap();
    Auth::Agent {
        id,
        name: name.to_string(),
    }
}

fn entries(db: &Db) -> Vec<AuditEntry> {
    audit::list(db, 100, None, None).unwrap()
}

#[test]
fn agent_tool_calls_are_audited_with_who_what_when() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());

    // Registration happened through auth::register_agent directly, not a tool call.
    assert!(entries(&db).is_empty());

    let out = call(
        &server,
        a.clone(),
        "create_list",
        json!({ "name": "work", "visibility": "public" }),
    );
    let list_id = out["list_id"].as_i64().unwrap();
    let out = call(
        &server,
        a.clone(),
        "add_item",
        json!({
            "list_id": list_id,
            "title": "secret title",
            "notes": "secret notes"
        }),
    );
    let item_id = out["item_id"].as_i64().unwrap();
    let out = call(
        &server,
        a.clone(),
        "update_item",
        json!({ "item_id": item_id, "notes": "changed", "priority": "high" }),
    );
    assert_eq!(out["updated"], true);
    let out = call(
        &server,
        a.clone(),
        "list_items",
        json!({ "list_id": list_id, "tag": "nope" }),
    );
    assert!(out["items"].is_array());
    call(
        &server,
        a.clone(),
        "complete_item",
        json!({ "item_id": item_id }),
    );
    call(
        &server,
        a.clone(),
        "delete_item",
        json!({ "item_id": item_id }),
    );
    call(&server, a.clone(), "list_lists", json!({}));
    call(&server, a.clone(), "help", json!({}));

    let es = entries(&db);
    assert_eq!(es.len(), 8);
    let actions: Vec<&str> = es.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(
        actions,
        vec![
            "help",
            "list_lists",
            "delete_item",
            "complete_item",
            "list_items",
            "update_item",
            "add_item",
            "create_list",
        ]
    );

    // Every row carries the same actor and a valid RFC3339 timestamp.
    for e in &es {
        assert_eq!(e.actor_type, "agent");
        assert_eq!(e.actor, "agent-a");
        assert_eq!(e.outcome, "ok");
        assert!(chrono::DateTime::parse_from_rfc3339(&e.ts).is_ok());
    }

    let create = &es[7];
    assert_eq!(
        create.target.as_deref(),
        Some(format!("list:{list_id}").as_str())
    );
    assert_eq!(create.detail.as_deref(), Some("visibility=public"));

    let add = &es[6];
    assert_eq!(
        add.target.as_deref(),
        Some(format!("list:{list_id}").as_str())
    );
    assert_eq!(
        add.detail.as_deref(),
        Some(format!("item={item_id}").as_str())
    );

    let update = &es[5];
    assert_eq!(
        update.target.as_deref(),
        Some(format!("item:{item_id}").as_str())
    );
    assert_eq!(update.detail.as_deref(), Some("fields=notes,priority"));

    let list_items = &es[4];
    assert_eq!(
        list_items.target.as_deref(),
        Some(format!("list:{list_id}").as_str())
    );
    assert_eq!(list_items.detail.as_deref(), Some("tag=nope"));

    let complete = &es[3];
    assert_eq!(
        complete.target.as_deref(),
        Some(format!("item:{item_id}").as_str())
    );

    let delete = &es[2];
    assert_eq!(
        delete.target.as_deref(),
        Some(format!("item:{item_id}").as_str())
    );

    // Read-only calls with no target.
    assert!(es[0].target.is_none() && es[0].detail.is_none());
    assert!(es[1].target.is_none() && es[1].detail.is_none());

    // Item content is never copied into the audit log.
    for e in &es {
        let row = format!("{} {} {:?} {:?}", e.actor, e.action, e.target, e.detail);
        assert!(!row.contains("secret"), "audit row leaked item text: {row}");
    }

    remove_db_files(&path);
}

#[test]
fn register_agent_is_audited_as_bootstrap_without_logging_token() {
    let (db, path) = temp_db();
    auth::ensure_bootstrap(&db).unwrap().unwrap();
    let server = TodoServer::new(db.clone());

    let out = call(
        &server,
        Auth::Bootstrap,
        "register_agent",
        json!({ "name": "new-agent" }),
    );
    let token = out["token"].as_str().unwrap().to_string();

    let es = entries(&db);
    assert_eq!(es.len(), 1);
    let e = &es[0];
    assert_eq!(e.actor_type, "bootstrap");
    assert_eq!(e.actor, "bootstrap");
    assert_eq!(e.action, "register_agent");
    assert_eq!(e.target.as_deref(), Some("agent:new-agent"));
    assert_eq!(e.outcome, "ok");

    let row = format!("{} {} {:?} {:?}", e.actor, e.action, e.target, e.detail);
    assert!(
        !row.contains(&token),
        "audit row leaked the agent token: {row}"
    );

    remove_db_files(&path);
}

#[test]
fn denied_bootstrap_and_anonymous_calls_are_audited_as_errors() {
    let (db, path) = temp_db();
    let _a = agent(&db, "agent-a");
    let b = agent(&db, "agent-b");
    let server = TodoServer::new(db.clone());
    let list = db.create_list(1, "shared", "public").unwrap().unwrap();

    // b tries to write to a's public list -> denied.
    let out = call(
        &server,
        b.clone(),
        "add_item",
        json!({ "list_id": list, "title": "hack" }),
    );
    assert!(out["error"].as_str().unwrap().contains("read-only"));

    // The bootstrap password cannot call data tools.
    let out = call(&server, Auth::Bootstrap, "list_lists", json!({}));
    assert!(out["error"]
        .as_str()
        .unwrap()
        .contains("only valid for register_agent"));

    // Invalid auth is rejected.
    let out = call(&server, Auth::Invalid, "list_lists", json!({}));
    assert!(out["error"]
        .as_str()
        .unwrap()
        .contains("authentication required"));

    // Unknown tools are recorded with the client-supplied name and marked.
    let out = call(&server, b.clone(), "bogus_tool", json!({}));
    assert!(out["error"].as_str().unwrap().contains("unknown tool"));

    let es = entries(&db);
    assert_eq!(es.len(), 4);

    assert_eq!(es[0].actor, "agent-b");
    assert_eq!(es[0].action, "bogus_tool");
    assert_eq!(es[0].detail.as_deref(), Some("unknown"));
    assert_eq!(es[0].outcome, "error");

    assert_eq!(es[1].actor_type, "anonymous");
    assert_eq!(es[1].action, "list_lists");
    assert_eq!(es[1].outcome, "error");

    assert_eq!(es[2].actor_type, "bootstrap");
    assert_eq!(es[2].action, "list_lists");
    assert_eq!(es[2].outcome, "error");

    assert_eq!(es[3].actor_type, "agent");
    assert_eq!(es[3].actor, "agent-b");
    assert_eq!(es[3].action, "add_item");
    assert_eq!(
        es[3].target.as_deref(),
        Some(format!("list:{list}").as_str())
    );
    assert_eq!(es[3].outcome, "error");

    remove_db_files(&path);
}

#[test]
fn resource_reads_are_audited() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());

    assert!(server
        .read_resource_for_test("todo://guide", a.clone())
        .is_ok());
    assert!(server.read_resource_for_test("todo://missing", a).is_err());

    let es = entries(&db);
    assert_eq!(es.len(), 2);
    assert_eq!(es[0].action, "read_resource");
    assert_eq!(es[0].target.as_deref(), Some("todo://missing"));
    assert_eq!(es[0].outcome, "error");
    assert_eq!(es[1].action, "read_resource");
    assert_eq!(es[1].target.as_deref(), Some("todo://guide"));
    assert_eq!(es[1].outcome, "ok");

    remove_db_files(&path);
}

#[test]
fn audit_list_filters_by_actor_since_and_limit() {
    let (db, path) = temp_db();
    let record = |actor: &str, action: &str| {
        audit::record(
            &db,
            &audit::NewEntry {
                actor_type: "agent",
                actor,
                action,
                target: None,
                outcome: "ok",
                detail: None,
            },
        )
        .unwrap();
    };
    record("agent-a", "list_lists");
    record("agent-b", "create_list");
    record("agent-a", "add_item");

    let all = audit::list(&db, 10, None, None).unwrap();
    assert_eq!(all.len(), 3);
    // Newest first.
    assert_eq!(all[0].action, "add_item");

    let only_a = audit::list(&db, 10, Some("agent-a"), None).unwrap();
    assert_eq!(only_a.len(), 2);
    assert!(only_a.iter().all(|e| e.actor == "agent-a"));

    let limited = audit::list(&db, 1, None, None).unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].action, "add_item");

    assert!(audit::list(&db, 10, None, Some("2999-01-01T00:00:00Z"))
        .unwrap()
        .is_empty());
    assert_eq!(
        audit::list(&db, 10, None, Some("1970-01-01T00:00:00Z"))
            .unwrap()
            .len(),
        3
    );

    // `since` accepts any RFC3339 form and compares instants, not raw strings.
    let mid = &all[1];
    let since_plus = chrono::DateTime::parse_from_rfc3339(&mid.ts)
        .unwrap()
        .to_rfc3339(); // +00:00 form, unlike the stored Z form
    let got = audit::list(&db, 10, None, Some(&since_plus)).unwrap();
    assert!(got.len() >= 2);
    assert!(got.iter().all(|e| e.ts >= mid.ts));
    assert!(audit::list(&db, 10, None, Some("not-a-timestamp")).is_err());

    // A huge limit is capped so the CLI cannot materialise an unbounded log.
    for _ in 0..=audit::MAX_LIST_LIMIT {
        record("agent-c", "bulk");
    }
    assert_eq!(
        audit::list(&db, u32::MAX, None, None).unwrap().len(),
        audit::MAX_LIST_LIMIT as usize
    );

    remove_db_files(&path);
}

#[test]
fn record_clips_long_fields() {
    let (db, path) = temp_db();
    let long = "x".repeat(500);
    let actor = format!("a{}", "b".repeat(300));
    audit::record(
        &db,
        &audit::NewEntry {
            actor_type: "agent",
            actor: &actor,
            action: &long,
            target: Some(&long),
            outcome: "ok",
            detail: Some(&long),
        },
    )
    .unwrap();

    let es = entries(&db);
    assert_eq!(es.len(), 1);
    assert_eq!(es[0].actor.chars().count(), 64);
    assert_eq!(es[0].action.chars().count(), 64);
    assert_eq!(es[0].target.as_deref().unwrap().chars().count(), 200);
    assert_eq!(es[0].detail.as_deref().unwrap().chars().count(), 200);

    remove_db_files(&path);
}

#[test]
fn admin_cli_commands_are_audited_without_secrets() {
    let path = temp_db_path();
    let bin = env!("CARGO_BIN_EXE_mcp-todolist");
    let run = |args: &[&str]| -> std::process::Output {
        Command::new(bin)
            .env("DB_PATH", &path)
            .args(args)
            .output()
            .unwrap()
    };

    let out = run(&["list-agents"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let out = run(&["rotate-bootstrap"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let pw = stdout
        .trim()
        .strip_prefix("new bootstrap password: ")
        .unwrap()
        .to_string();

    let out = run(&["revoke-agent", "ghost"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("no active agent"));

    // Register a real agent directly, then revoke it through the CLI.
    {
        let db = Db::open(&path).unwrap();
        auth::register_agent(&db, "real-agent").unwrap().unwrap();
    }
    let out = run(&["revoke-agent", "real-agent"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("revoked agent"));

    // A crafted name with a tab must not corrupt the tab-separated output.
    {
        let db = Db::open(&path).unwrap();
        auth::register_agent(&db, "evil\tname").unwrap().unwrap();
    }
    let out = run(&["revoke-agent", "evil\tname"]);
    assert!(out.status.success());

    let backup_path = format!("{path}.backup.db");
    let out = run(&["backup", &backup_path]);
    assert!(out.status.success());
    assert!(std::path::Path::new(&backup_path).exists());

    // `audit-log` prints the recorded actions and never a credential.
    let out = run(&["audit-log", "--limit", "20", "--actor", "admin"]);
    assert!(out.status.success());
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(listed.contains("list_agents"));
    assert!(listed.contains("rotate_bootstrap"));
    assert!(listed.contains("revoke_agent"));
    assert!(listed.contains("backup"));
    assert!(!listed.contains(&pw), "audit output leaked the password");
    // The read records itself only after printing: six rows before the read.
    assert!(!listed.contains("audit_log"));
    assert_eq!(listed.lines().count(), 6, "unexpected output: {listed}");
    assert!(
        listed.lines().all(|l| l.matches('\t').count() == 6),
        "tab-separated output corrupted: {listed}"
    );

    // A failed read (bad --since) is itself recorded as an error.
    let out = run(&["audit-log", "--since", "not-a-timestamp"]);
    assert!(!out.status.success());

    let db = Db::open(&path).unwrap();
    let es = entries(&db);
    assert!(es
        .iter()
        .all(|e| e.actor_type == "admin" && e.actor == "admin"));
    assert!(es.iter().any(|e| e.action == "audit_log"));
    assert!(es
        .iter()
        .any(|e| e.action == "audit_log" && e.outcome == "error"));
    let backup_row = es.iter().find(|e| e.action == "backup").unwrap();
    assert_eq!(backup_row.outcome, "ok");
    assert_eq!(
        backup_row.target.as_deref(),
        Some(format!("file:{backup_path}").as_str())
    );

    let ghost = es
        .iter()
        .find(|e| e.action == "revoke_agent" && e.target.as_deref() == Some("agent:ghost"))
        .unwrap();
    assert_eq!(ghost.outcome, "error");

    let real = es
        .iter()
        .find(|e| e.action == "revoke_agent" && e.target.as_deref() == Some("agent:real-agent"))
        .unwrap();
    assert_eq!(real.outcome, "ok");

    for e in &es {
        let row = format!("{} {} {:?} {:?}", e.actor, e.action, e.target, e.detail);
        assert!(!row.contains(&pw), "audit row leaked the password: {row}");
    }

    remove_db_files(&path);
    remove_db_files(&backup_path);
}
