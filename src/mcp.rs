use crate::audit;
use crate::auth::{self, Auth};
use crate::db::Db;
use rmcp::model::*;
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler};
use serde_json::{json, Value};
use std::sync::Arc;

/// Per-request auth context injected by the HTTP layer.
#[derive(Clone)]
pub struct RequestAuth(pub Auth);

#[derive(Clone)]
pub struct TodoServer {
    pub db: Db,
}

const GUIDE: &str = r#"# mcp-todolist guide

This server is a shared todo list for agents. All data is private to the
authenticated agent unless a list is marked `public`.

## Onboarding (first connection)

1. Connect with `Authorization: Bearer <bootstrap-password>` (the operator
   prints it on first run).
2. Call `register_agent` with a unique `name`. You receive a personal token
   (`todo_...`). Store it — it is shown only once.
3. Reconnect using `Authorization: Bearer <your-token>`. Every subsequent call
   is attributed to your agent name.

## Lists

- `create_list(name, visibility)` — `private` (only you) or `public` (readable
  by all agents, writable only by you).
- `list_lists()` — your lists plus all public lists, with item counts.
- `delete_list(list_id)` — owner only.

## Items

- `add_item(list_id, title, notes?, due_at?, priority?, tags?)`
- `list_items(list_id, tag?)` — filter by a single tag.
- `update_item(item_id, title?, notes?, due_at?, priority?, status?, tags?)`
  — `tags` replaces the whole tag set; `[]` clears it.
- `complete_item(item_id)` — convenience for `status = done`.
- `delete_item(item_id)`

`due_at` is RFC3339 (e.g. `2026-01-31T17:00:00Z`). `priority` is
`none|low|medium|high`. Tags are lowercase, max 10 per item, max 32 chars.

## Visibility

Private lists are invisible to other agents (not listed, not readable, not
writable). Public lists are readable by every authenticated agent but only the
owner can modify them.

## Audit

Every tool call and resource read is recorded in the server audit log (actor,
action, target, outcome, timestamp). Item and list content is not copied into
the log. The log is read by the operator, not exposed as a tool.
"#;

impl TodoServer {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    fn auth_of(&self, ctx: &RequestContext<RoleServer>) -> Auth {
        // rmcp injects the HTTP request `Parts` into the request extensions;
        // our auth context lives in `Parts.extensions`.
        if let Some(parts) = ctx.extensions.get::<http::request::Parts>() {
            if let Some(a) = parts.extensions.get::<RequestAuth>() {
                return a.0.clone();
            }
        }
        ctx.extensions
            .get::<RequestAuth>()
            .map(|a| a.0.clone())
            .unwrap_or(Auth::Invalid)
    }
}

fn ok_json(v: Value) -> CallToolResult {
    CallToolResult::structured(v)
}

fn err_json(msg: impl Into<String>) -> CallToolResult {
    CallToolResult::structured_error(json!({ "error": msg.into() }))
}

fn tool(name: &'static str, desc: &'static str, schema: Value) -> Tool {
    let obj = schema.as_object().cloned().unwrap_or_default();
    Tool::new(name, desc, Arc::new(obj))
}

/// Optional string argument: absent -> `None`; present must be a string.
fn opt_str(
    args: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<String>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

/// Optional nullable string argument: absent -> `None` (unchanged);
/// `null` -> `Some(None)` (clear); a string -> `Some(Some(s))`;
/// any other type is an error.
fn opt_nullable_str(
    args: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<Option<String>>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(s.clone()))),
        Some(_) => Err(format!("{key} must be a string or null")),
    }
}

fn schema(props: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false
    })
}

impl ServerHandler for TodoServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new("mcp-todolist", env!("CARGO_PKG_VERSION")))
        .with_instructions(
            "Agent-first todo list. Authenticate with a personal token (or the bootstrap \
             password to call register_agent once). Read the todo://guide resource for the \
             full workflow.",
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = vec![
            tool(
                "help",
                "Return the onboarding and usage guide for this server.",
                schema(json!({}), &[]),
            ),
            tool(
                "register_agent",
                "Exchange the bootstrap password for a personal agent token. Call this once \
                 with the bootstrap password as the bearer token. Returns your token — store it.",
                schema(
                    json!({
                        "name": { "type": "string", "description": "Unique agent name, 1-64 chars" }
                    }),
                    &["name"],
                ),
            ),
            tool(
                "list_lists",
                "List todo lists visible to you: your own lists plus all public lists, with item counts.",
                schema(json!({}), &[]),
            ),
            tool(
                "create_list",
                "Create a todo list. visibility 'private' = only you; 'public' = readable by all agents, writable only by you.",
                schema(
                    json!({
                        "name": { "type": "string", "description": "List name, 1-100 chars" },
                        "visibility": { "type": "string", "enum": ["private", "public"], "description": "Default private" }
                    }),
                    &["name"],
                ),
            ),
            tool(
                "delete_list",
                "Delete a list you own (and all its items).",
                schema(
                    json!({ "list_id": { "type": "integer" } }),
                    &["list_id"],
                ),
            ),
            tool(
                "list_items",
                "List items in a visible list, optionally filtered by one tag.",
                schema(
                    json!({
                        "list_id": { "type": "integer" },
                        "tag": { "type": "string", "description": "Optional single tag filter" }
                    }),
                    &["list_id"],
                ),
            ),
            tool(
                "add_item",
                "Add an item to a list you own.",
                schema(
                    json!({
                        "list_id": { "type": "integer" },
                        "title": { "type": "string" },
                        "notes": { "type": "string" },
                        "due_at": { "type": "string", "description": "RFC3339 timestamp" },
                        "priority": { "type": "string", "enum": ["none", "low", "medium", "high"] },
                        "tags": { "type": "array", "items": { "type": "string" } }
                    }),
                    &["list_id", "title"],
                ),
            ),
            tool(
                "update_item",
                "Update an item. Only provided fields change. `tags` replaces the whole tag set ([] clears).",
                schema(
                    json!({
                        "item_id": { "type": "integer" },
                        "title": { "type": "string" },
                        "notes": { "type": "string" },
                        "due_at": { "type": "string", "description": "RFC3339 timestamp" },
                        "priority": { "type": "string", "enum": ["none", "low", "medium", "high"] },
                        "status": { "type": "string", "enum": ["open", "done"] },
                        "tags": { "type": "array", "items": { "type": "string" } }
                    }),
                    &["item_id"],
                ),
            ),
            tool(
                "complete_item",
                "Mark an item as done.",
                schema(json!({ "item_id": { "type": "integer" } }), &["item_id"]),
            ),
            tool(
                "delete_item",
                "Delete an item from a list you own.",
                schema(json!({ "item_id": { "type": "integer" } }), &["item_id"]),
            ),
        ];
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = request.arguments.unwrap_or_default();
        let auth = self.auth_of(&context);
        let result = self.dispatch(&request.name, &args, auth);
        Ok(result.into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let res = Resource::new("todo://guide", "guide")
            .with_title("mcp-todolist guide")
            .with_description("Onboarding and usage guide for the todo list server")
            .with_mime_type("text/markdown");
        Ok(ListResourcesResult::with_all_items(vec![res]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let auth = self.auth_of(&context);
        self.read_resource_inner(&request.uri, &auth)
    }
}

fn actor_of(auth: &Auth) -> (&'static str, &str) {
    match auth {
        Auth::Agent { name, .. } => (audit::ACTOR_AGENT, name.as_str()),
        Auth::Bootstrap => (audit::ACTOR_BOOTSTRAP, audit::ACTOR_BOOTSTRAP),
        Auth::Invalid => (audit::ACTOR_ANONYMOUS, audit::ACTOR_ANONYMOUS),
    }
}

/// Compact `(target, detail)` for an audited tool call: identifiers and field
/// names only — never item text, notes, or credentials.
fn tool_target_detail(
    name: &str,
    args: &serde_json::Map<String, Value>,
    result: &CallToolResult,
    ok: bool,
) -> (Option<String>, Option<String>) {
    let arg_i64 = |key: &str| args.get(key).and_then(|v| v.as_i64());
    let result_i64 = |key: &str| {
        result
            .structured_content
            .as_ref()
            .and_then(|v| v.get(key))
            .and_then(|v| v.as_i64())
    };
    match name {
        "register_agent" => {
            // On success use the name the server actually stored.
            let stored = if ok {
                result
                    .structured_content
                    .as_ref()
                    .and_then(|v| v.get("name"))
                    .and_then(|v| v.as_str())
            } else {
                None
            };
            let name = stored.or_else(|| args.get("name").and_then(|v| v.as_str()));
            (name.map(|n| format!("agent:{}", n.trim())), None)
        }
        "create_list" => {
            let target = if ok {
                result_i64("list_id").map(|id| format!("list:{id}"))
            } else {
                args.get("name")
                    .and_then(|v| v.as_str())
                    .map(|n| format!("list-name:{}", n.trim()))
            };
            let detail = args
                .get("visibility")
                .and_then(|v| v.as_str())
                .map(|v| format!("visibility={v}"));
            (target, detail)
        }
        "delete_list" | "list_items" | "add_item" => {
            let target = arg_i64("list_id").map(|id| format!("list:{id}"));
            let detail = match name {
                "list_items" => args
                    .get("tag")
                    .and_then(|v| v.as_str())
                    .map(|t| format!("tag={t}")),
                "add_item" => result_i64("item_id").map(|id| format!("item={id}")),
                _ => None,
            };
            (target, detail)
        }
        "update_item" | "complete_item" | "delete_item" => {
            let target = arg_i64("item_id").map(|id| format!("item:{id}"));
            let detail = if name == "update_item" {
                let fields: Vec<&str> = ["title", "notes", "due_at", "priority", "status", "tags"]
                    .into_iter()
                    .filter(|k| args.contains_key(*k))
                    .collect();
                if fields.is_empty() {
                    None
                } else {
                    Some(format!("fields={}", fields.join(",")))
                }
            } else {
                None
            };
            (target, detail)
        }
        "list_lists" | "help" => (None, None),
        // Unknown tool name: keep it as `action` (clipped) and mark it so
        // probing is easy to filter in the log.
        _ => (None, Some("unknown".to_string())),
    }
}

impl TodoServer {
    /// Test-only entry point for the tool dispatch path.
    #[doc(hidden)]
    pub fn dispatch_for_test(
        &self,
        name: &str,
        args: &serde_json::Map<String, Value>,
        auth: Auth,
    ) -> CallToolResult {
        self.dispatch(name, args, auth)
    }

    fn record_audit(
        &self,
        auth: &Auth,
        action: &str,
        target: Option<&str>,
        ok: bool,
        detail: Option<&str>,
    ) {
        let (actor_type, actor) = actor_of(auth);
        let entry = audit::NewEntry {
            actor_type,
            actor,
            action,
            target,
            outcome: if ok {
                audit::OUTCOME_OK
            } else {
                audit::OUTCOME_ERROR
            },
            detail,
        };
        if let Err(e) = audit::record(&self.db, &entry) {
            tracing::error!("failed to record audit entry: {e}");
        }
    }

    fn audit_tool_call(
        &self,
        name: &str,
        args: &serde_json::Map<String, Value>,
        auth: &Auth,
        result: &CallToolResult,
    ) {
        let ok = !result.is_error.unwrap_or(false);
        let (target, detail) = tool_target_detail(name, args, result, ok);
        self.record_audit(auth, name, target.as_deref(), ok, detail.as_deref());
    }

    fn read_resource_inner(
        &self,
        uri: &str,
        auth: &Auth,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let known = uri == "todo://guide";
        self.record_audit(auth, "read_resource", Some(uri), known, None);
        if known {
            Ok(ReadResourceResult::new(vec![ResourceContents::text(
                GUIDE,
                "todo://guide",
            )
            .with_mime_type("text/markdown")])
            .into())
        } else {
            Err(ErrorData::resource_not_found(
                format!("unknown resource: {uri}"),
                None,
            ))
        }
    }

    /// Test-only entry point for the resource read path.
    #[doc(hidden)]
    pub fn read_resource_for_test(
        &self,
        uri: &str,
        auth: Auth,
    ) -> Result<ReadResourceResponse, ErrorData> {
        self.read_resource_inner(uri, &auth)
    }

    fn dispatch(&self, name: &str, args: &serde_json::Map<String, Value>, auth: Auth) -> CallToolResult {
        let result = self.dispatch_tool(name, args, auth.clone());
        self.audit_tool_call(name, args, &auth, &result);
        result
    }

    fn dispatch_tool(&self, name: &str, args: &serde_json::Map<String, Value>, auth: Auth) -> CallToolResult {
        match name {
            "help" => ok_json(json!({ "guide": GUIDE })),
            "register_agent" => self.tool_register(args, auth),
            _ => match auth {
                Auth::Agent { id, name: _agent_name } => match name {
                    "list_lists" => self.tool_list_lists(id),
                    "create_list" => self.tool_create_list(id, args),
                    "delete_list" => self.tool_delete_list(id, args),
                    "list_items" => self.tool_list_items(id, args),
                    "add_item" => self.tool_add_item(id, args),
                    "update_item" => self.tool_update_item(id, args),
                    "complete_item" => self.tool_complete_item(id, args),
                    "delete_item" => self.tool_delete_item(id, args),
                    _ => err_json(format!("unknown tool: {name}")),
                },
                Auth::Bootstrap => err_json(
                    "bootstrap password is only valid for register_agent; register first, then use your personal token",
                ),
                Auth::Invalid => err_json("authentication required: send Authorization: Bearer <token>"),
            },
        }
    }

    fn tool_register(&self, args: &serde_json::Map<String, Value>, auth: Auth) -> CallToolResult {
        if auth != Auth::Bootstrap {
            return err_json("register_agent requires the bootstrap password as the bearer token");
        }
        let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
            return err_json("missing required argument: name");
        };
        match auth::register_agent(&self.db, name) {
            Ok(Ok((id, token))) => {
                // One-shot bootstrap: clear it so it cannot mint more tokens.
                if let Err(e) = auth::consume_bootstrap(&self.db) {
                    return err_json(format!("internal error: {e}"));
                }
                ok_json(json!({
                    "agent_id": id,
                    "name": name.trim(),
                    "token": token,
                    "note": "Store this token now — it is shown only once. Use it as Authorization: Bearer <token> for all future calls."
                }))
            }
            Ok(Err(e)) => err_json(e),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_list_lists(&self, agent_id: i64) -> CallToolResult {
        match self.db.list_lists(agent_id) {
            Ok(lists) => ok_json(json!({ "lists": lists })),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_create_list(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
            return err_json("missing required argument: name");
        };
        let visibility = args
            .get("visibility")
            .and_then(|v| v.as_str())
            .unwrap_or("private");
        match self.db.create_list(agent_id, name, visibility) {
            Ok(Ok(id)) => ok_json(json!({ "list_id": id, "name": name.trim(), "visibility": visibility })),
            Ok(Err(e)) => err_json(e),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_delete_list(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(list_id) = args.get("list_id").and_then(|v| v.as_i64()) else {
            return err_json("missing required argument: list_id");
        };
        match self.db.delete_list(agent_id, list_id) {
            Ok(true) => ok_json(json!({ "deleted": true, "list_id": list_id })),
            Ok(false) => err_json("list not found or not owned by you"),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_list_items(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(list_id) = args.get("list_id").and_then(|v| v.as_i64()) else {
            return err_json("missing required argument: list_id");
        };
        match self.db.get_list_visible(agent_id, list_id) {
            Ok(None) => return err_json("list not found"),
            Ok(Some(_)) => {}
            Err(e) => return err_json(format!("internal error: {e}")),
        }
        let tag = args.get("tag").and_then(|v| v.as_str());
        match self.db.list_items(list_id, tag) {
            Ok(items) => ok_json(json!({ "list_id": list_id, "items": items })),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_add_item(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(list_id) = args.get("list_id").and_then(|v| v.as_i64()) else {
            return err_json("missing required argument: list_id");
        };
        let Some(title) = args.get("title").and_then(|v| v.as_str()) else {
            return err_json("missing required argument: title");
        };
        let notes = args.get("notes").and_then(|v| v.as_str());
        let due_at = args.get("due_at").and_then(|v| v.as_str());
        let priority = args.get("priority").and_then(|v| v.as_str()).unwrap_or("none");
        let tags: Vec<String> = match args.get("tags") {
            None => Vec::new(),
            Some(Value::Array(a)) => {
                if a.len() > 10 {
                    return err_json("tags: at most 10 per item");
                }
                let mut out = Vec::with_capacity(a.len());
                for v in a {
                    match v.as_str() {
                        Some(s) => out.push(s.to_string()),
                        None => return err_json("tags must be an array of strings"),
                    }
                }
                out
            }
            Some(_) => return err_json("tags must be an array of strings"),
        };
        match self.db.add_item(
            agent_id,
            list_id,
            crate::store::NewItem {
                title,
                notes,
                due_at,
                priority,
                tags: &tags,
            },
        ) {
            Ok(Ok(id)) => ok_json(json!({ "item_id": id, "list_id": list_id })),
            Ok(Err(e)) => err_json(e),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_update_item(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(item_id) = args.get("item_id").and_then(|v| v.as_i64()) else {
            return err_json("missing required argument: item_id");
        };
        // Optional fields: absent = leave unchanged. A present field must have
        // the right JSON type — a wrong type is an error, never a silent clear.
        let title = match opt_str(args, "title") {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let notes = match opt_nullable_str(args, "notes") {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let due_at = match opt_nullable_str(args, "due_at") {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let priority = match opt_str(args, "priority") {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let status = match opt_str(args, "status") {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let tags: Option<Vec<String>> = match args.get("tags") {
            None => None,
            Some(Value::Array(a)) => {
                let mut out = Vec::with_capacity(a.len());
                for v in a {
                    match v.as_str() {
                        Some(s) => out.push(s.to_string()),
                        None => return err_json("tags must be an array of strings"),
                    }
                }
                Some(out)
            }
            Some(_) => return err_json("tags must be an array of strings"),
        };
        match self.db.update_item(
            agent_id,
            item_id,
            crate::store::ItemPatch {
                title: title.as_deref(),
                notes: notes.as_ref().map(|o| o.as_deref()),
                due_at: due_at.as_ref().map(|o| o.as_deref()),
                priority: priority.as_deref(),
                status: status.as_deref(),
                tags: tags.as_deref(),
            },
        ) {
            Ok(Ok(())) => ok_json(json!({ "updated": true, "item_id": item_id })),
            Ok(Err(e)) => err_json(e),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_complete_item(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(item_id) = args.get("item_id").and_then(|v| v.as_i64()) else {
            return err_json("missing required argument: item_id");
        };
        match self.db.update_item(
            agent_id,
            item_id,
            crate::store::ItemPatch {
                status: Some("done"),
                ..Default::default()
            },
        ) {
            Ok(Ok(())) => ok_json(json!({ "completed": true, "item_id": item_id })),
            Ok(Err(e)) => err_json(e),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }

    fn tool_delete_item(&self, agent_id: i64, args: &serde_json::Map<String, Value>) -> CallToolResult {
        let Some(item_id) = args.get("item_id").and_then(|v| v.as_i64()) else {
            return err_json("missing required argument: item_id");
        };
        match self.db.delete_item(agent_id, item_id) {
            Ok(Ok(true)) => ok_json(json!({ "deleted": true, "item_id": item_id })),
            Ok(Ok(false)) => err_json("item not found"),
            Ok(Err(e)) => err_json(e),
            Err(e) => err_json(format!("internal error: {e}")),
        }
    }
}
