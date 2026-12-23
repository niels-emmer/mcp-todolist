use crate::db::Db;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct List {
    pub id: i64,
    pub name: String,
    pub visibility: String,
    pub owner_id: i64,
    pub owner_name: String,
    pub created_at: String,
    pub updated_at: String,
    pub open_items: i64,
    pub total_items: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: i64,
    pub list_id: i64,
    pub title: String,
    pub notes: Option<String>,
    pub due_at: Option<String>,
    pub priority: String,
    pub status: String,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = tags
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty() && t.len() <= 32)
        .collect();
    out.sort();
    out.dedup();
    out.truncate(10);
    out
}

fn valid_priority(p: &str) -> bool {
    matches!(p, "none" | "low" | "medium" | "high")
}

fn valid_visibility(v: &str) -> bool {
    matches!(v, "private" | "public")
}

impl Db {
    // ---- lists ----

    pub fn create_list(
        &self,
        owner_id: i64,
        name: &str,
        visibility: &str,
    ) -> Result<Result<i64, String>> {
        let name = name.trim();
        if name.is_empty() || name.len() > 100 {
            return Ok(Err("list name must be 1-100 characters".into()));
        }
        if !valid_visibility(visibility) {
            return Ok(Err("visibility must be 'private' or 'public'".into()));
        }
        let ts = now();
        let res = self.with(|c| {
            let exists: Option<i64> = c
                .query_row(
                    "SELECT id FROM lists WHERE owner_id = ?1 AND name = ?2",
                    params![owner_id, name],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_some() {
                return Ok(Err("you already have a list with that name".to_string()));
            }
            c.execute(
                "INSERT INTO lists(owner_id, name, visibility, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![owner_id, name, visibility, ts],
            )?;
            Ok(Ok(c.last_insert_rowid()))
        })?;
        Ok(res)
    }

    /// Lists visible to an agent: own lists + all public lists.
    pub fn list_lists(&self, agent_id: i64) -> Result<Vec<List>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT l.id, l.name, l.visibility, l.owner_id, a.name, l.created_at, l.updated_at,
                        (SELECT COUNT(*) FROM items i WHERE i.list_id = l.id AND i.status = 'open'),
                        (SELECT COUNT(*) FROM items i WHERE i.list_id = l.id)
                 FROM lists l JOIN agents a ON a.id = l.owner_id
                 WHERE l.owner_id = ?1 OR l.visibility = 'public'
                 ORDER BY l.visibility DESC, l.name",
            )?;
            let rows = stmt
                .query_map(params![agent_id], |r| {
                    Ok(List {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        visibility: r.get(2)?,
                        owner_id: r.get(3)?,
                        owner_name: r.get(4)?,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        open_items: r.get(7)?,
                        total_items: r.get(8)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    /// Fetch a list if visible to the agent (own or public).
    pub fn get_list_visible(&self, agent_id: i64, list_id: i64) -> Result<Option<List>> {
        self.with(|c| {
            Ok(c.query_row(
                "SELECT l.id, l.name, l.visibility, l.owner_id, a.name, l.created_at, l.updated_at,
                        (SELECT COUNT(*) FROM items i WHERE i.list_id = l.id AND i.status = 'open'),
                        (SELECT COUNT(*) FROM items i WHERE i.list_id = l.id)
                 FROM lists l JOIN agents a ON a.id = l.owner_id
                 WHERE l.id = ?1 AND (l.owner_id = ?2 OR l.visibility = 'public')",
                params![list_id, agent_id],
                |r| {
                    Ok(List {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        visibility: r.get(2)?,
                        owner_id: r.get(3)?,
                        owner_name: r.get(4)?,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        open_items: r.get(7)?,
                        total_items: r.get(8)?,
                    })
                },
            )
            .optional()?)
        })
    }

    /// Delete a list if owned by the agent.
    pub fn delete_list(&self, agent_id: i64, list_id: i64) -> Result<bool> {
        self.with(|c| {
            let n = c.execute(
                "DELETE FROM lists WHERE id = ?1 AND owner_id = ?2",
                params![list_id, agent_id],
            )?;
            Ok(n > 0)
        })
    }

    // ---- items ----

    pub fn add_item(
        &self,
        list_id: i64,
        title: &str,
        notes: Option<&str>,
        due_at: Option<&str>,
        priority: &str,
        tags: &[String],
    ) -> Result<Result<i64, String>> {
        let title = title.trim();
        if title.is_empty() || title.len() > 500 {
            return Ok(Err("title must be 1-500 characters".into()));
        }
        if !valid_priority(priority) {
            return Ok(Err("priority must be none|low|medium|high".into()));
        }
        if let Some(d) = due_at {
            if chrono::DateTime::parse_from_rfc3339(d).is_err() {
                return Ok(Err(
                    "due_at must be RFC3339, e.g. 2026-01-31T17:00:00Z".into()
                ));
            }
        }
        let ts = now();
        let tags = normalize_tags(tags);
        let res = self.with(|c| {
            c.execute(
                "INSERT INTO items(list_id, title, notes, due_at, priority, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?6)",
                params![list_id, title, notes, due_at, priority, ts],
            )?;
            let id = c.last_insert_rowid();
            for t in &tags {
                c.execute(
                    "INSERT OR IGNORE INTO item_tags(item_id, tag) VALUES (?1, ?2)",
                    params![id, t],
                )?;
            }
            c.execute(
                "UPDATE lists SET updated_at = ?1 WHERE id = ?2",
                params![ts, list_id],
            )?;
            Ok(Ok(id))
        })?;
        Ok(res)
    }

    pub fn get_item(&self, item_id: i64) -> Result<Option<Item>> {
        self.with(|c| {
            let item = c
                .query_row(
                    "SELECT id, list_id, title, notes, due_at, priority, status, created_at, updated_at, completed_at
                     FROM items WHERE id = ?1",
                    params![item_id],
                    |r| {
                        Ok(Item {
                            id: r.get(0)?,
                            list_id: r.get(1)?,
                            title: r.get(2)?,
                            notes: r.get(3)?,
                            due_at: r.get(4)?,
                            priority: r.get(5)?,
                            status: r.get(6)?,
                            tags: Vec::new(),
                            created_at: r.get(7)?,
                            updated_at: r.get(8)?,
                            completed_at: r.get(9)?,
                        })
                    },
                )
                .optional()?;
            match item {
                Some(mut it) => {
                    it.tags = tags_for(c, it.id)?;
                    Ok(Some(it))
                }
                None => Ok(None),
            }
        })
    }

    pub fn list_items(&self, list_id: i64, tag: Option<&str>) -> Result<Vec<Item>> {
        self.with(|c| {
            let mut items: Vec<Item> = if let Some(tag) = tag {
                let tag = tag.trim().to_ascii_lowercase();
                let mut stmt = c.prepare(
                    "SELECT i.id, i.list_id, i.title, i.notes, i.due_at, i.priority, i.status,
                            i.created_at, i.updated_at, i.completed_at
                     FROM items i JOIN item_tags t ON t.item_id = i.id
                     WHERE i.list_id = ?1 AND t.tag = ?2
                     ORDER BY i.status, i.priority DESC, i.due_at IS NULL, i.due_at, i.id",
                )?;
                let rows = stmt
                    .query_map(params![list_id, tag], map_item)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                rows
            } else {
                let mut stmt = c.prepare(
                    "SELECT id, list_id, title, notes, due_at, priority, status,
                            created_at, updated_at, completed_at
                     FROM items WHERE list_id = ?1
                     ORDER BY status, priority DESC, due_at IS NULL, due_at, id",
                )?;
                let rows = stmt
                    .query_map(params![list_id], map_item)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                rows
            };
            for it in &mut items {
                it.tags = tags_for(c, it.id)?;
            }
            Ok(items)
        })
    }

    /// Update an item. `tags` replaces all tags when `Some`.
    pub fn update_item(
        &self,
        item_id: i64,
        title: Option<&str>,
        notes: Option<Option<&str>>,
        due_at: Option<Option<&str>>,
        priority: Option<&str>,
        status: Option<&str>,
        tags: Option<&[String]>,
    ) -> Result<Result<(), String>> {
        if let Some(t) = title {
            if t.trim().is_empty() || t.len() > 500 {
                return Ok(Err("title must be 1-500 characters".into()));
            }
        }
        if let Some(p) = priority {
            if !valid_priority(p) {
                return Ok(Err("priority must be none|low|medium|high".into()));
            }
        }
        if let Some(s) = status {
            if !matches!(s, "open" | "done") {
                return Ok(Err("status must be open|done".into()));
            }
        }
        if let Some(Some(d)) = due_at {
            if chrono::DateTime::parse_from_rfc3339(d).is_err() {
                return Ok(Err("due_at must be RFC3339".into()));
            }
        }
        let ts = now();
        let res = self.with(|c| {
            let exists: Option<i64> = c
                .query_row("SELECT id FROM items WHERE id = ?1", params![item_id], |r| {
                    r.get(0)
                })
                .optional()?;
            if exists.is_none() {
                return Ok(Err("item not found".to_string()));
            }
            if let Some(t) = title {
                c.execute(
                    "UPDATE items SET title = ?1, updated_at = ?2 WHERE id = ?3",
                    params![t.trim(), ts, item_id],
                )?;
            }
            if let Some(n) = notes {
                c.execute(
                    "UPDATE items SET notes = ?1, updated_at = ?2 WHERE id = ?3",
                    params![n, ts, item_id],
                )?;
            }
            if let Some(d) = due_at {
                c.execute(
                    "UPDATE items SET due_at = ?1, updated_at = ?2 WHERE id = ?3",
                    params![d, ts, item_id],
                )?;
            }
            if let Some(p) = priority {
                c.execute(
                    "UPDATE items SET priority = ?1, updated_at = ?2 WHERE id = ?3",
                    params![p, ts, item_id],
                )?;
            }
            if let Some(s) = status {
                let completed = if s == "done" { Some(ts.clone()) } else { None };
                c.execute(
                    "UPDATE items SET status = ?1, completed_at = ?2, updated_at = ?3 WHERE id = ?4",
                    params![s, completed, ts, item_id],
                )?;
            }
            if let Some(tags) = tags {
                c.execute("DELETE FROM item_tags WHERE item_id = ?1", params![item_id])?;
                for t in normalize_tags(tags) {
                    c.execute(
                        "INSERT OR IGNORE INTO item_tags(item_id, tag) VALUES (?1, ?2)",
                        params![item_id, t],
                    )?;
                }
                c.execute(
                    "UPDATE items SET updated_at = ?1 WHERE id = ?2",
                    params![ts, item_id],
                )?;
            }
            Ok(Ok(()))
        })?;
        Ok(res)
    }

    pub fn delete_item(&self, item_id: i64) -> Result<bool> {
        self.with(|c| {
            let n = c.execute("DELETE FROM items WHERE id = ?1", params![item_id])?;
            Ok(n > 0)
        })
    }
}

fn map_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        list_id: r.get(1)?,
        title: r.get(2)?,
        notes: r.get(3)?,
        due_at: r.get(4)?,
        priority: r.get(5)?,
        status: r.get(6)?,
        tags: Vec::new(),
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
        completed_at: r.get(9)?,
    })
}

fn tags_for(c: &rusqlite::Connection, item_id: i64) -> Result<Vec<String>> {
    let mut stmt = c.prepare("SELECT tag FROM item_tags WHERE item_id = ?1 ORDER BY tag")?;
    let rows = stmt
        .query_map(params![item_id], |r| r.get(0))?
        .collect::<std::result::Result<Vec<String>, _>>()?;
    Ok(rows)
}
