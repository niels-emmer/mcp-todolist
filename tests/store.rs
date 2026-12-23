// Integration tests for the storage + auth layer.
// Run with: cargo test

use mcp_todolist::auth;
use mcp_todolist::db::Db;

fn temp_db() -> (Db, String) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = format!(
        "/tmp/mcp-todolist-test-{}-{}-{}.db",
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

#[test]
fn bootstrap_password_generated_once() {
    let (db, path) = temp_db();
    let first = auth::ensure_bootstrap(&db).unwrap();
    assert!(first.is_some());
    let pw = first.unwrap();
    // word-word-word-NN shape
    let parts: Vec<&str> = pw.split('-').collect();
    assert_eq!(parts.len(), 4, "password shape: {pw}");
    assert!(parts[3].parse::<u32>().is_ok());
    // second call returns None (already exists)
    assert!(auth::ensure_bootstrap(&db).unwrap().is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn register_and_authenticate() {
    let (db, path) = temp_db();
    let pw = auth::ensure_bootstrap(&db).unwrap().unwrap();
    assert_eq!(auth::authenticate(&db, &pw).unwrap(), auth::Auth::Bootstrap);

    let (id, token) = auth::register_agent(&db, "agent-a").unwrap().unwrap();
    assert!(token.starts_with("todo_"));
    match auth::authenticate(&db, &token).unwrap() {
        auth::Auth::Agent { id: got, name } => {
            assert_eq!(got, id);
            assert_eq!(name, "agent-a");
        }
        other => panic!("expected agent auth, got {other:?}"),
    }
    // duplicate name rejected
    assert!(auth::register_agent(&db, "agent-a").unwrap().is_err());
    // unknown token invalid
    assert_eq!(
        auth::authenticate(&db, "nope").unwrap(),
        auth::Auth::Invalid
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn revoke_agent_invalidates_token() {
    let (db, path) = temp_db();
    auth::ensure_bootstrap(&db).unwrap();
    let (_, token) = auth::register_agent(&db, "agent-a").unwrap().unwrap();
    assert!(auth::revoke_agent(&db, "agent-a").unwrap());
    assert_eq!(
        auth::authenticate(&db, &token).unwrap(),
        auth::Auth::Invalid
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn private_list_invisible_to_other_agent() {
    let (db, path) = temp_db();
    auth::ensure_bootstrap(&db).unwrap();
    let (a, _) = auth::register_agent(&db, "agent-a").unwrap().unwrap();
    let (b, _) = auth::register_agent(&db, "agent-b").unwrap().unwrap();

    let list = db.create_list(a, "secret", "private").unwrap().unwrap();
    assert!(db.get_list_visible(a, list).unwrap().is_some());
    assert!(db.get_list_visible(b, list).unwrap().is_none());
    assert!(db.list_lists(b).unwrap().is_empty());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn public_list_readable_not_writable_by_others() {
    let (db, path) = temp_db();
    auth::ensure_bootstrap(&db).unwrap();
    let (a, _) = auth::register_agent(&db, "agent-a").unwrap().unwrap();
    let (b, _) = auth::register_agent(&db, "agent-b").unwrap().unwrap();

    let list = db.create_list(a, "shared", "public").unwrap().unwrap();
    assert!(db.get_list_visible(b, list).unwrap().is_some());
    // b cannot delete a's list
    assert!(!db.delete_list(b, list).unwrap());
    // a can
    assert!(db.delete_list(a, list).unwrap());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn item_crud_and_tags() {
    let (db, path) = temp_db();
    auth::ensure_bootstrap(&db).unwrap();
    let (a, _) = auth::register_agent(&db, "agent-a").unwrap().unwrap();
    let list = db.create_list(a, "work", "private").unwrap().unwrap();

    let item = db
        .add_item(
            a,
            list,
            mcp_todolist::store::NewItem {
                title: "Write report",
                notes: Some("notes"),
                due_at: Some("2026-12-31T17:00:00Z"),
                priority: "high",
                tags: &["Work".into(), "urgent".into()],
            },
        )
        .unwrap()
        .unwrap();
    let got = db.get_item(item).unwrap().unwrap();
    assert_eq!(got.title, "Write report");
    assert_eq!(got.priority, "high");
    assert_eq!(got.tags, vec!["urgent", "work"]);

    // tag filter
    assert_eq!(db.list_items(list, Some("urgent")).unwrap().len(), 1);
    assert_eq!(db.list_items(list, Some("nope")).unwrap().len(), 0);

    // replace tags
    db.update_item(
        a,
        item,
        mcp_todolist::store::ItemPatch {
            priority: Some("low"),
            tags: Some(&["done".into()]),
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    let got = db.get_item(item).unwrap().unwrap();
    assert_eq!(got.tags, vec!["done"]);
    assert_eq!(got.priority, "low");

    // complete
    db.update_item(
        a,
        item,
        mcp_todolist::store::ItemPatch {
            status: Some("done"),
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    let got = db.get_item(item).unwrap().unwrap();
    assert_eq!(got.status, "done");
    assert!(got.completed_at.is_some());

    // delete
    assert!(db.delete_item(a, item).unwrap().unwrap());
    assert!(db.get_item(item).unwrap().is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn validation_rejects_bad_input() {
    let (db, path) = temp_db();
    auth::ensure_bootstrap(&db).unwrap();
    let (a, _) = auth::register_agent(&db, "agent-a").unwrap().unwrap();
    let list = db.create_list(a, "work", "private").unwrap().unwrap();

    assert!(db
        .add_item(
            a,
            list,
            mcp_todolist::store::NewItem {
                title: "",
                notes: None,
                due_at: None,
                priority: "none",
                tags: &[],
            },
        )
        .unwrap()
        .is_err());
    assert!(db
        .add_item(
            a,
            list,
            mcp_todolist::store::NewItem {
                title: "x",
                notes: None,
                due_at: None,
                priority: "bogus",
                tags: &[],
            },
        )
        .unwrap()
        .is_err());
    assert!(db
        .add_item(
            a,
            list,
            mcp_todolist::store::NewItem {
                title: "x",
                notes: None,
                due_at: Some("not-a-date"),
                priority: "none",
                tags: &[],
            },
        )
        .unwrap()
        .is_err());
    assert!(db.create_list(a, "work", "private").unwrap().is_err());
    assert!(db.create_list(a, "x", "bogus").unwrap().is_err());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn consumed_bootstrap_is_not_rearmed_by_restart() {
    let (db, path) = temp_db();
    let pw = auth::ensure_bootstrap(&db).unwrap().unwrap();
    auth::consume_bootstrap(&db).unwrap();
    // A restart (new process, same DB) must not hand out a fresh password.
    assert!(auth::ensure_bootstrap(&db).unwrap().is_none());
    assert_eq!(auth::authenticate(&db, &pw).unwrap(), auth::Auth::Invalid);

    // rotate-bootstrap is the only way to re-arm it.
    let pw2 = auth::rotate_bootstrap(&db).unwrap();
    assert_eq!(auth::authenticate(&db, &pw2).unwrap(), auth::Auth::Bootstrap);
    let _ = std::fs::remove_file(&path);
}
