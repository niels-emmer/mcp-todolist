// Integration tests for the MCP tool dispatch layer.
// These exercise the real `TodoServer` against a real SQLite database —
// no mocks, no stubs.

use mcp_todolist::auth::{self, Auth};
use mcp_todolist::db::Db;
use mcp_todolist::mcp::TodoServer;
use serde_json::{json, Value};

fn temp_db() -> (Db, String) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = format!(
        "/tmp/mcp-todolist-mcp-test-{}-{}-{}.db",
        std::process::id(),
        rand_suffix(),
        n
    );
    let _ = std::fs::remove_file(&path);
    let db = Db::open(&path).unwrap();
    (db, path)
}

fn rand_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
}

/// Call a tool through the real dispatch path and return the structured JSON.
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

#[test]
fn dispatch_requires_auth_for_data_tools() {
    let (db, path) = temp_db();
    let server = TodoServer::new(db.clone());
    let out = call(&server, Auth::Invalid, "list_lists", json!({}));
    assert!(out["error"]
        .as_str()
        .unwrap()
        .contains("authentication required"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn bootstrap_can_only_register() {
    let (db, path) = temp_db();
    let server = TodoServer::new(db.clone());
    let out = call(&server, Auth::Bootstrap, "list_lists", json!({}));
    assert!(out["error"]
        .as_str()
        .unwrap()
        .contains("only valid for register_agent"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn register_agent_returns_token_and_consumes_bootstrap() {
    let (db, path) = temp_db();
    let pw = auth::ensure_bootstrap(&db).unwrap().unwrap();
    let server = TodoServer::new(db.clone());

    let out = call(
        &server,
        Auth::Bootstrap,
        "register_agent",
        json!({ "name": "agent-a" }),
    );
    assert!(out["token"].as_str().unwrap().starts_with("todo_"));
    assert_eq!(out["name"], "agent-a");

    // Bootstrap is one-shot: the password no longer authenticates.
    assert_eq!(auth::authenticate(&db, &pw).unwrap(), Auth::Invalid);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn update_item_rejects_wrong_typed_notes_instead_of_clearing() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());
    let list = db.create_list(1, "work", "private").unwrap().unwrap();
    let item = db
        .add_item(
            1,
            list,
            mcp_todolist::store::NewItem {
                title: "Write report",
                notes: Some("hello"),
                due_at: None,
                priority: "none",
                tags: &[],
            },
        )
        .unwrap()
        .unwrap();

    // A wrong-typed `notes` must be an error, not a silent clear.
    let out = call(
        &server,
        a.clone(),
        "update_item",
        json!({ "item_id": item, "notes": 123 }),
    );
    assert!(out["error"]
        .as_str()
        .unwrap()
        .contains("notes must be a string"));

    // The stored value is untouched.
    let got = db.get_item(item).unwrap().unwrap();
    assert_eq!(got.notes.as_deref(), Some("hello"));

    // `null` is the explicit clear.
    let out = call(
        &server,
        a,
        "update_item",
        json!({ "item_id": item, "notes": null }),
    );
    assert_eq!(out["updated"], true);
    assert!(db.get_item(item).unwrap().unwrap().notes.is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn update_item_rejects_wrong_typed_due_at() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());
    let list = db.create_list(1, "work", "private").unwrap().unwrap();
    let item = db
        .add_item(
            1,
            list,
            mcp_todolist::store::NewItem {
                title: "x",
                notes: None,
                due_at: Some("2026-12-31T17:00:00Z"),
                priority: "none",
                tags: &[],
            },
        )
        .unwrap()
        .unwrap();

    let out = call(
        &server,
        a,
        "update_item",
        json!({ "item_id": item, "due_at": 42 }),
    );
    assert!(out["error"]
        .as_str()
        .unwrap()
        .contains("due_at must be a string"));
    assert_eq!(
        db.get_item(item).unwrap().unwrap().due_at.as_deref(),
        Some("2026-12-31T17:00:00Z")
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn update_item_rejects_non_string_tags() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());
    let list = db.create_list(1, "work", "private").unwrap().unwrap();
    let item = db
        .add_item(
            1,
            list,
            mcp_todolist::store::NewItem {
                title: "x",
                notes: None,
                due_at: None,
                priority: "none",
                tags: &["keep".into()],
            },
        )
        .unwrap()
        .unwrap();

    let out = call(
        &server,
        a,
        "update_item",
        json!({ "item_id": item, "tags": ["ok", 5] }),
    );
    assert!(out["error"].as_str().unwrap().contains("array of strings"));
    assert_eq!(db.get_item(item).unwrap().unwrap().tags, vec!["keep"]);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn other_agent_cannot_write_to_public_list() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let b = agent(&db, "agent-b");
    let server = TodoServer::new(db.clone());
    let list = db.create_list(1, "shared", "public").unwrap().unwrap();
    let item = db
        .add_item(
            1,
            list,
            mcp_todolist::store::NewItem {
                title: "x",
                notes: None,
                due_at: None,
                priority: "none",
                tags: &[],
            },
        )
        .unwrap()
        .unwrap();

    // b can read the public list...
    let out = call(&server, b.clone(), "list_items", json!({ "list_id": list }));
    assert_eq!(out["items"].as_array().unwrap().len(), 1);

    // ...but cannot add, update, complete or delete.
    let out = call(
        &server,
        b.clone(),
        "add_item",
        json!({ "list_id": list, "title": "hack" }),
    );
    assert!(out["error"].as_str().unwrap().contains("read-only"));

    let out = call(
        &server,
        b.clone(),
        "update_item",
        json!({ "item_id": item, "title": "hack" }),
    );
    assert!(out["error"].as_str().unwrap().contains("read-only"));

    let out = call(
        &server,
        b.clone(),
        "complete_item",
        json!({ "item_id": item }),
    );
    assert!(out["error"].as_str().unwrap().contains("read-only"));

    let out = call(&server, b, "delete_item", json!({ "item_id": item }));
    assert!(out["error"].as_str().unwrap().contains("read-only"));

    // a still owns it.
    let out = call(&server, a, "complete_item", json!({ "item_id": item }));
    assert_eq!(out["completed"], true);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn add_item_to_missing_list_is_rejected() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());
    let out = call(
        &server,
        a,
        "add_item",
        json!({ "list_id": 9999, "title": "x" }),
    );
    assert!(out["error"].as_str().unwrap().contains("list not found"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn delete_list_cascades_items_and_tags() {
    let (db, path) = temp_db();
    let a = agent(&db, "agent-a");
    let server = TodoServer::new(db.clone());
    let list = db.create_list(1, "work", "private").unwrap().unwrap();
    let item = db
        .add_item(
            1,
            list,
            mcp_todolist::store::NewItem {
                title: "x",
                notes: None,
                due_at: None,
                priority: "none",
                tags: &["tag".into()],
            },
        )
        .unwrap()
        .unwrap();

    let out = call(&server, a, "delete_list", json!({ "list_id": list }));
    assert_eq!(out["deleted"], true);
    assert!(db.get_item(item).unwrap().is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn help_tool_returns_guide() {
    let (db, path) = temp_db();
    let server = TodoServer::new(db.clone());
    let out = call(&server, Auth::Invalid, "help", json!({}));
    assert!(out["guide"]
        .as_str()
        .unwrap()
        .contains("mcp-todolist guide"));
    let _ = std::fs::remove_file(&path);
}
