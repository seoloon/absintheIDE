//! The core is the only client of a language server; every window's `@codemirror/lsp-client` talks to it
//! through the core (ADR 0007). `Mux` is the pure routing state of one server process: no I/O, every
//! method returns the messages to deliver.
//!
//! - Windows' requests get a fresh server id; the response goes back to that window with its own id.
//! - Windows' `initialize` is answered with the capabilities the server gave the core.
//! - Windows' document notifications are ignored: the core sends them from its own documents.
//! - A response about a document that changed while the server worked becomes `ContentModified`.
//! - Server requests are answered by the core (`workspace/applyEdit` once the core applied the edit);
//!   notifications go to every window.

use absinthe_i18n::tr;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use absinthe_core::changeset::{ChangeError, Rope};
use absinthe_core::ids::WindowId;
use serde_json::{json, Value};

use crate::text::content_changes;
use crate::uri::{normalize_uri, path_to_uri};

pub type ClientId = WindowId;

const CONTENT_MODIFIED: i64 = -32801;
const REQUEST_FAILED: i64 = -32803;
const SERVER_NOT_INITIALIZED: i64 = -32002;
const METHOD_NOT_FOUND: i64 = -32601;

#[derive(Debug, PartialEq)]
pub enum Route {
    Server(Value),
    Client(ClientId, Value),
    AllClients(Value),
    /// For the server's log (« Sortie »).
    Log(String),
    /// `workspace/applyEdit`: the core applies `edit` to its documents, then answers `{ applied }` to `id`.
    ApplyEdit { id: Value, edit: Value },
    /// The answer to the core's own request `id` (`Mux::core_request`): never a window's.
    CoreReply { id: String, result: Result<Value, String> },
    /// `vscode/content` (every schema of the JSON server, `handledSchemaProtocols = []`): the core answers `id` with
    /// a shipped schema or a local file of the project (`supervisor::schema_text`), never from the network or a share.
    Schema { id: Value, uri: String },
}

pub struct MuxConfig {
    pub root: PathBuf,
    pub init_options: Value,
    /// Answers `workspace/configuration`: the item's `section` is a dotted path in this object.
    pub settings: Value,
}

struct Doc {
    language_id: String,
    version: u64,
    text: Rope,
}

struct Pending {
    client: ClientId,
    id: Value,
    /// Document the request is about, and its version when it was sent.
    doc: Option<(String, u64)>,
}

pub struct Mux {
    cfg: MuxConfig,
    next_id: i64,
    /// Id of the core's `initialize` while it is in flight.
    init_id: Option<i64>,
    /// The server's `InitializeResult` once initialized.
    init_result: Option<Value>,
    waiting_init: Vec<(ClientId, Value)>,
    pending: HashMap<i64, Pending>,
    docs: HashMap<String, Doc>,
    /// `textDocument/diagnostic` asked by the core (servers that do not publish: ESLint): our id → (URI, version).
    pulls: HashMap<String, (String, u64)>,
    /// Files changed while their diagnostics were being asked: asked again once answered.
    pull_again: HashSet<String>,
    /// The core's own requests in flight (`workspace/symbol` for the palette).
    core: HashSet<String>,
}

fn reply(id: &Value, result: Value) -> Value {
    let mut m = json!({ "jsonrpc": "2.0", "id": id });
    m["result"] = result; // moved: `json!` would copy it through the serializer
    m
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// Go-to answers as `Location`s: we do not declare `linkSupport` (the library reads `uri` and `range`), yet slint-lsp
/// answers with `LocationLink`s.
fn links_to_locations(result: &mut Value) {
    let Some(list) = result.as_array_mut() else { return };
    for item in list {
        if let (Some(uri), Some(range)) = (item.get("targetUri"), item.get("targetSelectionRange").or(item.get("targetRange"))) {
            *item = json!({ "uri": uri, "range": range });
        }
    }
}

/// What the core supports: `@codemirror/lsp-client`'s capabilities plus what the core itself handles.
fn client_capabilities() -> Value {
    json!({
        "general": { "positionEncodings": ["utf-16"], "markdown": { "parser": "marked" } },
        "textDocument": {
            "synchronization": { "didSave": true, "dynamicRegistration": false },
            "completion": {
                // Resolved by the editor on selection and insertion (ui/src/lsp/completion.ts): servers send lighter lists.
                "completionItem": {
                    "snippetSupport": true,
                    "documentationFormat": ["markdown", "plaintext"],
                    "insertReplaceSupport": false,
                    "labelDetailsSupport": true,
                    "resolveSupport": { "properties": ["documentation", "detail", "additionalTextEdits"] }
                },
                "completionList": { "itemDefaults": ["commitCharacters", "editRange", "insertTextFormat"] },
                "contextSupport": true
            },
            "hover": { "contentFormat": ["markdown", "plaintext"] },
            "signatureHelp": {
                "contextSupport": true,
                "signatureInformation": {
                    "documentationFormat": ["markdown", "plaintext"],
                    "parameterInformation": { "labelOffsetSupport": true },
                    "activeParameterSupport": true
                }
            },
            "definition": {}, "declaration": {}, "implementation": {}, "typeDefinition": {}, "references": {},
            "formatting": {}, "rangeFormatting": {},
            "rename": { "prepareSupport": true },
            "codeAction": {
                "codeActionLiteralSupport": { "codeActionKind": { "valueSet": ["", "quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"] } },
                "resolveSupport": { "properties": ["edit"] },
                "dataSupport": true
            },
            "inlayHint": {},
            // Colouring of `.slint` (ui/src/lsp/semanticTokens.ts): whole file, relative positions. Declared to every
            // server on purpose (one capability set for all); only `.slint` editors ask, nothing else changes.
            "semanticTokens": {
                "requests": { "full": true },
                "tokenTypes": ["type", "parameter", "variable", "property", "function", "macro", "keyword", "comment", "string", "number", "operator", "enum", "enumMember"],
                "tokenModifiers": [],
                "formats": ["relative"]
            },
            "publishDiagnostics": { "versionSupport": true, "relatedInformation": true }
        },
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "applyEdit": true,
            "workspaceEdit": { "documentChanges": true }
        },
        "window": { "workDoneProgress": true, "showMessage": {} },
        "experimental": { "serverStatusNotification": true }
    })
}

/// `section` ("a.b.c") inside `settings`; no section = everything.
fn setting(settings: &Value, section: Option<&str>) -> Value {
    let Some(section) = section.filter(|s| !s.is_empty()) else { return settings.clone() };
    section.split('.').try_fold(settings, |v, key| v.get(key)).cloned().unwrap_or(Value::Null)
}

impl Mux {
    pub fn new(cfg: MuxConfig) -> Self {
        Self { cfg, next_id: 0, init_id: None, init_result: None, waiting_init: Vec::new(), pending: HashMap::new(), docs: HashMap::new(), pulls: HashMap::new(), pull_again: HashSet::new(), core: HashSet::new() }
    }

    pub fn is_initialized(&self) -> bool {
        self.init_result.is_some()
    }

    /// The core's `initialize` is in flight.
    pub fn is_initializing(&self) -> bool {
        self.init_id.is_some()
    }

    /// The answers to `workspace/configuration` from now on.
    pub fn set_settings(&mut self, settings: Value) {
        self.cfg.settings = settings;
    }

    /// `initializationOptions` of the next `start`.
    pub fn set_init_options(&mut self, init_options: Value) {
        self.cfg.init_options = init_options;
    }

    pub fn open_documents(&self) -> usize {
        self.docs.len()
    }

    fn id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }

    fn root_uri(&self) -> String {
        path_to_uri(&self.cfg.root)
    }

    fn workspace_folders(&self) -> Value {
        let name = self.cfg.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        json!([{ "uri": self.root_uri(), "name": name }])
    }

    /// 0 none, 1 full text, 2 incremental (`TextDocumentSyncKind`).
    fn sync_kind(&self) -> u64 {
        let sync = self.init_result.as_ref().and_then(|r| r.pointer("/capabilities/textDocumentSync"));
        match sync {
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
            Some(o) => o.get("change").and_then(Value::as_u64).unwrap_or(0),
            None => 0,
        }
    }

    fn wants_save(&self) -> bool {
        self.init_result.as_ref().and_then(|r| r.pointer("/capabilities/textDocumentSync/save")).is_some_and(|s| s != &Value::Bool(false))
    }

    /// The server answers `textDocument/diagnostic` instead of publishing (ESLint's server does only that).
    fn pulls_diagnostics(&self) -> bool {
        self.init_result.as_ref().and_then(|r| r.pointer("/capabilities/diagnosticProvider")).is_some_and(|p| !p.is_null() && p != &Value::Bool(false))
    }

    /// Asks the server for `uri`'s diagnostics (answered in `server_response`). One question per file at a time: while
    /// one is in flight, the next is asked when it is answered (ESLint lints the whole file per question, and a
    /// cancellation does not stop a lint already running), never after a fixed wait.
    fn pull(&mut self, uri: &str) -> Vec<Route> {
        let Some(version) = self.docs.get(uri).map(|d| d.version).filter(|_| self.is_initialized() && self.pulls_diagnostics()) else { return Vec::new() };
        if self.pulls.values().any(|(u, _)| u == uri) {
            self.pull_again.insert(uri.to_string());
            return Vec::new();
        }
        let id = format!("absinthe-pull:{}", self.id());
        self.pulls.insert(id.clone(), (uri.to_string(), version));
        vec![Route::Server(json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/diagnostic", "params": { "textDocument": { "uri": uri } } }))]
    }

    fn did_open_msg(uri: &str, d: &Doc) -> Value {
        notification("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": d.language_id, "version": d.version, "text": d.text.to_string() } }))
    }

    /// Errors for every request in flight, the windows' and the core's (the process they were sent to is gone).
    fn fail_pending(&mut self, message: &str) -> Vec<Route> {
        let core = self.core.drain().map(|id| Route::CoreReply { id, result: Err(message.to_string()) });
        let mut routes: Vec<Route> = self.pending.drain().map(|(_, p)| Route::Client(p.client, error(&p.id, REQUEST_FAILED, message))).collect();
        routes.extend(core);
        routes
    }

    /// A request of the core itself (the palette's `workspace/symbol`), under `id` (a string: window requests get
    /// numbers, the two never meet). Its answer comes back as `Route::CoreReply`. `None` while the server is not
    /// initialized.
    pub fn core_request(&mut self, id: String, method: &str, params: Value) -> Option<Vec<Route>> {
        if !self.is_initialized() {
            return None;
        }
        self.core.insert(id.clone());
        Some(vec![Route::Server(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))])
    }

    /// The core no longer waits for `id` (timed out): the server is told to stop, its late answer is dropped.
    pub fn cancel_core(&mut self, id: &str) -> Vec<Route> {
        if !self.core.remove(id) {
            return Vec::new();
        }
        vec![Route::Server(notification("$/cancelRequest", json!({ "id": id })))]
    }

    /// A (re)launched process: fails what the previous one left unanswered, then the core's `initialize`.
    pub fn start(&mut self) -> Vec<Route> {
        let mut routes = self.fail_pending(tr!("rs.lsp.mux.the_server_restarted"));
        self.pulls.clear();
        self.pull_again.clear();
        self.init_result = None;
        let id = self.id();
        self.init_id = Some(id);
        let params = json!({
            "processId": std::process::id(),
            "clientInfo": { "name": "AbsintheIDE", "version": absinthe_core::VERSION },
            "rootUri": self.root_uri(),
            "rootPath": self.cfg.root.display().to_string(),
            "workspaceFolders": self.workspace_folders(),
            "initializationOptions": self.cfg.init_options,
            "capabilities": client_capabilities(),
        });
        routes.push(Route::Server(json!({ "jsonrpc": "2.0", "id": id, "method": "initialize", "params": params })));
        routes
    }

    /// The server will not come back: everything waiting gets an error.
    pub fn abort(&mut self) -> Vec<Route> {
        let mut routes = self.fail_pending(tr!("rs.lsp.mux.the_server_is_stopped"));
        self.pulls.clear();
        self.pull_again.clear();
        routes.extend(self.waiting_init.drain(..).map(|(c, id)| Route::Client(c, error(&id, REQUEST_FAILED, tr!("rs.lsp.mux.the_server_is_stopped")))));
        self.init_id = None;
        self.init_result = None;
        routes
    }

    pub fn client_message(&mut self, client: &ClientId, msg: Value) -> Vec<Route> {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or_default().to_string();
        let Some(id) = msg.get("id").cloned() else {
            return self.client_notification(client, &method, msg);
        };
        if method.is_empty() {
            return Vec::new(); // a window answering a server request: the core answers those itself
        }
        match method.as_str() {
            "initialize" => match &self.init_result {
                Some(result) => vec![Route::Client(client.clone(), reply(&id, result.clone()))],
                None => {
                    self.waiting_init.push((client.clone(), id));
                    Vec::new()
                }
            },
            // The server's life is the core's business.
            "shutdown" => vec![Route::Client(client.clone(), reply(&id, Value::Null))],
            _ if !self.is_initialized() => vec![Route::Client(client.clone(), error(&id, SERVER_NOT_INITIALIZED, tr!("rs.lsp.mux.the_server_is_starting")))],
            _ => {
                let doc = msg.pointer("/params/textDocument/uri").and_then(Value::as_str).map(normalize_uri).and_then(|uri| {
                    let v = self.docs.get(&uri)?.version;
                    Some((uri, v))
                });
                let sid = self.id();
                self.pending.insert(sid, Pending { client: client.clone(), id, doc });
                let mut msg = msg;
                msg["id"] = json!(sid);
                vec![Route::Server(msg)]
            }
        }
    }

    fn client_notification(&mut self, client: &ClientId, method: &str, msg: Value) -> Vec<Route> {
        match method {
            "initialized" | "exit" | "textDocument/willSave" => Vec::new(),
            m if m.starts_with("textDocument/did") => Vec::new(),
            "$/cancelRequest" => {
                let theirs = msg.pointer("/params/id");
                let sid = self.pending.iter().find(|(_, p)| &p.client == client && Some(&p.id) == theirs).map(|(s, _)| *s);
                sid.map(|sid| vec![Route::Server(notification("$/cancelRequest", json!({ "id": sid })))]).unwrap_or_default()
            }
            _ if self.is_initialized() => vec![Route::Server(msg)],
            _ => Vec::new(),
        }
    }

    pub fn server_message(&mut self, msg: Value) -> Vec<Route> {
        let method = msg.get("method").and_then(Value::as_str).map(str::to_string);
        match (msg.get("id").cloned(), method) {
            (Some(id), None) => self.server_response(&id, msg),
            (Some(id), Some(method)) => self.server_request(id, &method, msg),
            (None, Some(method)) => self.server_notification(&method, msg),
            (None, None) => Vec::new(),
        }
    }

    fn server_response(&mut self, id: &Value, msg: Value) -> Vec<Route> {
        if let Some((uri, version)) = id.as_str().and_then(|id| self.pulls.remove(id)) {
            // Changed while the server worked: asked again now.
            let mut routes = if self.pull_again.remove(&uri) { self.pull(&uri) } else { Vec::new() };
            // Older text, an error or `unchanged` (we never send a previous result id): nothing to publish. A failure
            // other than the text changing (ESLint's configuration, its library) goes to « Sortie ».
            if let Some(e) = msg.get("error").filter(|e| e.get("code").and_then(Value::as_i64) != Some(CONTENT_MODIFIED)) {
                routes.push(Route::Log(tr!("rs.lsp.mux.diagnostics_of_unavailable", uri = uri, e = e)));
            } else if let Some(items) = msg.pointer("/result/items").filter(|_| self.docs.get(&uri).is_some_and(|d| d.version == version)) {
                routes.push(Route::AllClients(notification("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": items }))));
            }
            return routes;
        }
        if let Some(id) = id.as_str().filter(|id| self.core.remove(*id)) {
            let result = match msg.get("error") {
                Some(e) => Err(e.get("message").and_then(Value::as_str).map_or_else(|| e.to_string(), str::to_string)),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            };
            return vec![Route::CoreReply { id: id.to_string(), result }];
        }
        let Some(sid) = id.as_i64() else { return Vec::new() };
        if self.init_id == Some(sid) {
            self.init_id = None;
            let Some(result) = msg.get("result").cloned() else {
                let mut routes = vec![Route::Log(tr!("rs.lsp.mux.initialize_failed", a0 = msg.get("error").unwrap_or(&Value::Null)))];
                routes.extend(self.abort());
                return routes;
            };
            self.init_result = Some(result.clone());
            let mut routes = vec![Route::Server(notification("initialized", json!({})))];
            // rust-analyzer reads only initializationOptions at startup: told now, it asks workspace/configuration.
            if self.cfg.settings.as_object().is_some_and(|o| !o.is_empty()) {
                routes.push(Route::Server(notification("workspace/didChangeConfiguration", json!({ "settings": self.cfg.settings }))));
            }
            routes.extend(self.docs.iter().map(|(uri, d)| Route::Server(Self::did_open_msg(uri, d))));
            routes.extend(self.waiting_init.drain(..).map(|(c, id)| Route::Client(c, reply(&id, result.clone()))));
            let uris: Vec<String> = self.docs.keys().cloned().collect();
            routes.extend(uris.iter().flat_map(|u| self.pull(u)));
            return routes;
        }
        let Some(p) = self.pending.remove(&sid) else { return Vec::new() };
        let changed = p.doc.is_some_and(|(uri, v)| self.docs.get(&uri).map(|d| d.version) != Some(v));
        let out = if changed {
            error(&p.id, CONTENT_MODIFIED, tr!("rs.lsp.mux.the_document_changed_during_the"))
        } else {
            let mut msg = msg;
            msg["id"] = p.id;
            if let Some(result) = msg.get_mut("result") {
                links_to_locations(result);
            }
            msg
        };
        vec![Route::Client(p.client, out)]
    }

    fn server_request(&mut self, id: Value, method: &str, mut msg: Value) -> Vec<Route> {
        match method {
            "workspace/applyEdit" => {
                let edit = msg.pointer_mut("/params/edit").map(Value::take).unwrap_or(Value::Null);
                vec![Route::ApplyEdit { id, edit }]
            }
            // The URI as the only parameter: by position (`[uri]`, vscode-jsonrpc's choice for a string) or bare.
            "vscode/content" => {
                let uri = msg.pointer("/params/0").or(msg.get("params")).and_then(Value::as_str).unwrap_or_default().to_string();
                vec![Route::Schema { id, uri }]
            }
            // Windows ask their visible lines again.
            "workspace/inlayHint/refresh" => vec![Route::Server(reply(&id, Value::Null)), Route::AllClients(notification(method, Value::Null))],
            "workspace/diagnostic/refresh" => {
                let uris: Vec<String> = self.docs.keys().cloned().collect();
                std::iter::once(Route::Server(reply(&id, Value::Null))).chain(uris.iter().flat_map(|u| self.pull(u))).collect()
            }
            _ => vec![Route::Server(self.answer_server_request(&id, method, &msg))],
        }
    }

    fn answer_server_request(&self, id: &Value, method: &str, msg: &Value) -> Value {
        match method {
            "workspace/configuration" => {
                let items = msg.pointer("/params/items").and_then(Value::as_array).cloned().unwrap_or_default();
                reply(id, items.iter().map(|i| setting(&self.cfg.settings, i.get("section").and_then(Value::as_str))).collect())
            }
            "workspace/workspaceFolders" => reply(id, self.workspace_folders()),
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability"
            | "window/showMessageRequest"
            | "workspace/semanticTokens/refresh"
            | "workspace/codeLens/refresh" => reply(id, Value::Null),
            // ESLint's own requests (no library, no configuration, probe failed, open the docs): nothing to show,
            // and an error would go unhandled in the server.
            m if m.starts_with("eslint/") => reply(id, Value::Null),
            _ => error(id, METHOD_NOT_FOUND, tr!("rs.lsp.mux.unsupported_method")),
        }
    }

    fn server_notification(&mut self, method: &str, mut msg: Value) -> Vec<Route> {
        match method {
            "window/logMessage" => vec![Route::Log(msg.pointer("/params/message").and_then(Value::as_str).unwrap_or_default().to_string())],
            // Also in « Sortie »: a window with no editor of the server, or a type 4 (log), shows nothing.
            "window/showMessage" => vec![Route::Log(msg.pointer("/params/message").and_then(Value::as_str).unwrap_or_default().to_string()), Route::AllClients(msg)],
            "textDocument/publishDiagnostics" => {
                let Some(params) = msg.get_mut("params").and_then(Value::as_object_mut) else { return Vec::new() };
                let uri = normalize_uri(params.get("uri").and_then(Value::as_str).unwrap_or_default());
                let version = params.remove("version").and_then(|v| v.as_u64());
                // Older than the text: the server publishes again for the newer version.
                if version.zip(self.docs.get(&uri)).is_some_and(|(v, d)| v < d.version) {
                    return Vec::new();
                }
                params.insert("uri".into(), json!(uri));
                vec![Route::AllClients(msg)]
            }
            _ => vec![Route::AllClients(msg)],
        }
    }

    /// A document of this server's language was opened in the core (any window).
    pub fn did_open(&mut self, uri: &str, language_id: &str, version: u64, text: Rope) -> Vec<Route> {
        if self.docs.contains_key(uri) {
            return Vec::new();
        }
        let d = Doc { language_id: language_id.to_string(), version, text };
        let mut routes = if self.is_initialized() { vec![Route::Server(Self::did_open_msg(uri, &d))] } else { Vec::new() };
        self.docs.insert(uri.to_string(), d);
        routes.extend(self.pull(uri));
        routes
    }

    /// The core accepted `changes` (collab change sets, in order) and the document is now `after`.
    pub fn did_change(&mut self, uri: &str, version: u64, changes: &[Value], after: &Rope) -> Vec<Route> {
        let kind = self.sync_kind();
        let initialized = self.is_initialized();
        let Some(d) = self.docs.get_mut(uri) else { return Vec::new() };
        let events = if !initialized || kind == 0 {
            None
        } else if kind == 1 {
            Some(vec![json!({ "text": after.to_string() })])
        } else {
            let mut text = d.text.clone();
            let incremental: Result<Vec<Value>, ChangeError> = changes.iter().try_fold(Vec::new(), |mut acc, c| {
                acc.extend(content_changes(&mut text, c)?);
                Ok(acc)
            });
            // Our copy disagreeing with the document would be a bug: resend the whole text rather than corrupt the server's.
            Some(incremental.ok().filter(|_| text == *after).unwrap_or_else(|| vec![json!({ "text": after.to_string() })]))
        };
        d.version = version;
        d.text = after.clone();
        let mut routes: Vec<Route> = events
            .map(|e| vec![Route::Server(notification("textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": e })))])
            .unwrap_or_default();
        routes.extend(self.pull(uri));
        routes
    }

    pub fn did_save(&mut self, uri: &str) -> Vec<Route> {
        if !self.is_initialized() || !self.wants_save() || !self.docs.contains_key(uri) {
            return Vec::new();
        }
        vec![Route::Server(notification("textDocument/didSave", json!({ "textDocument": { "uri": uri } })))]
    }

    pub fn did_close(&mut self, uri: &str) -> Vec<Route> {
        if self.docs.remove(uri).is_none() || !self.is_initialized() {
            return Vec::new();
        }
        let mut routes = vec![Route::Server(notification("textDocument/didClose", json!({ "textDocument": { "uri": uri } })))];
        // Pulled diagnostics are the core's to clear: nobody publishes for a closed file.
        if self.pulls_diagnostics() {
            self.pulls.retain(|_, (u, _)| u != uri);
            self.pull_again.remove(uri);
            routes.push(Route::AllClients(notification("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": [] }))));
        }
        routes
    }

    /// A window closed (or reloaded): its requests are cancelled, their answers dropped.
    pub fn client_gone(&mut self, client: &ClientId) -> Vec<Route> {
        self.waiting_init.retain(|(c, _)| c != client);
        let gone: Vec<i64> = self.pending.iter().filter(|(_, p)| &p.client == client).map(|(s, _)| *s).collect();
        gone.into_iter()
            .map(|sid| {
                self.pending.remove(&sid);
                Route::Server(notification("$/cancelRequest", json!({ "id": sid })))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> ClientId {
        s.into()
    }

    fn uri() -> String {
        path_to_uri(&std::env::temp_dir().join("p").join("a.rs"))
    }

    fn mux() -> Mux {
        Mux::new(MuxConfig {
            root: std::env::temp_dir().join("p"),
            init_options: Value::Null,
            settings: json!({ "rust-analyzer": { "check": { "command": "clippy" } } }),
        })
    }

    fn sent(routes: &[Route]) -> Vec<&Value> {
        routes.iter().filter_map(|r| if let Route::Server(v) = r { Some(v) } else { None }).collect()
    }

    /// Starts the mux and answers its `initialize` with `sync` as `textDocumentSync`.
    fn initialized(sync: Value) -> (Mux, Vec<Route>) {
        let mut m = mux();
        let start = m.start();
        let init = sent(&start)[0].clone();
        assert_eq!(init["method"], "initialize");
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": init["id"], "result": { "capabilities": { "textDocumentSync": sync, "hoverProvider": true } } }));
        assert!(m.is_initialized());
        (m, routes)
    }

    fn hover(id: i64) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": { "textDocument": { "uri": uri() }, "position": { "line": 0, "character": 1 } } })
    }

    #[test]
    fn pull_diagnostics_are_asked_and_published() {
        // ESLint only answers `textDocument/diagnostic`: the core asks after each change, and publishes the answer.
        let mut m = mux();
        let init = sent(&m.start())[0].clone();
        m.did_open(&uri(), "typescript", 1, Rope::from_str("var a"));
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": init["id"], "result": { "capabilities": { "textDocumentSync": 2, "diagnosticProvider": { "interFileDependencies": false } } } }));
        let pull = sent(&routes).into_iter().find(|m| m["method"] == "textDocument/diagnostic").cloned().expect("asked once open");
        assert_eq!(pull["params"]["textDocument"]["uri"], json!(uri()));
        let items = json!([{ "message": "no-var", "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 3 } } }]);
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": pull["id"], "result": { "kind": "full", "items": items } }));
        assert_eq!(routes, [Route::AllClients(notification("textDocument/publishDiagnostics", json!({ "uri": uri(), "diagnostics": items })))]);

        // A change asks again; changes while it is in flight are asked once it is answered, the older answer dropped.
        let routes = m.did_change(&uri(), 2, &[json!([5, [0, "b"]])], &Rope::from_str("var ab"));
        let second = sent(&routes).into_iter().find(|m| m["method"] == "textDocument/diagnostic").cloned().unwrap();
        for (v, text) in [(3, "var abc"), (4, "var abcd")] {
            let routes = m.did_change(&uri(), v, &[json!([v as usize + 2, [0, "x"]])], &Rope::from_str(text));
            assert!(!sent(&routes).iter().any(|m| m["method"] == "textDocument/diagnostic" || m["method"] == "$/cancelRequest"), "one at a time");
        }
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": second["id"], "result": { "kind": "full", "items": [] } }));
        assert!(!routes.iter().any(|r| matches!(r, Route::AllClients(_))), "older text: dropped");
        let asked: Vec<&Value> = sent(&routes).into_iter().filter(|m| m["method"] == "textDocument/diagnostic").collect();
        assert_eq!(asked.len(), 1, "the latest text asked once");
        let third = asked[0].clone();
        let failed = m.server_message(json!({ "jsonrpc": "2.0", "id": third["id"], "error": { "code": -32603, "message": "no eslint" } }));
        assert!(matches!(&failed[..], [Route::Log(text)] if text.contains("no eslint")), "a failure is shown in « Sortie »");
        // Closing clears what was pulled (nobody publishes for a closed file).
        let routes = m.did_close(&uri());
        assert!(routes.contains(&Route::AllClients(notification("textDocument/publishDiagnostics", json!({ "uri": uri(), "diagnostics": [] })))));
    }

    #[test]
    fn push_servers_are_not_asked() {
        let (mut m, _) = initialized(json!(2));
        let routes = m.did_open(&uri(), "rust", 1, Rope::from_str("x"));
        assert!(!sent(&routes).iter().any(|m| m["method"] == "textDocument/diagnostic"));
    }

    #[test]
    fn ids_are_remapped_per_client() {
        let (mut m, _) = initialized(json!(2));
        let a = m.client_message(&w("w1"), hover(1));
        let b = m.client_message(&w("w2"), hover(1));
        let (sa, sb) = (sent(&a)[0]["id"].clone(), sent(&b)[0]["id"].clone());
        assert_ne!(sa, sb, "two windows' request 1 are two server requests");
        // Answered in the other order: each window gets its own answer under its own id.
        let rb = m.server_message(json!({ "jsonrpc": "2.0", "id": sb, "result": "pour w2" }));
        let ra = m.server_message(json!({ "jsonrpc": "2.0", "id": sa, "result": "pour w1" }));
        assert_eq!(rb, vec![Route::Client(w("w2"), json!({ "jsonrpc": "2.0", "id": 1, "result": "pour w2" }))]);
        assert_eq!(ra, vec![Route::Client(w("w1"), json!({ "jsonrpc": "2.0", "id": 1, "result": "pour w1" }))]);
        // A window's cancellation targets its own request.
        let c = m.client_message(&w("w2"), hover(7));
        let sc = sent(&c)[0]["id"].clone();
        let cancel = m.client_message(&w("w2"), json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": 7 } }));
        assert_eq!(sent(&cancel), vec![&json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": sc } })]);
        assert!(m.client_message(&w("w1"), json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": 7 } })).is_empty());
    }

    #[test]
    fn client_didopen_is_swallowed() {
        let (mut m, _) = initialized(json!(2));
        for method in ["textDocument/didOpen", "textDocument/didChange", "textDocument/didClose", "textDocument/didSave", "initialized", "exit"] {
            let msg = json!({ "jsonrpc": "2.0", "method": method, "params": { "textDocument": { "uri": uri(), "version": 9, "text": "x" } } });
            assert!(m.client_message(&w("w1"), msg).is_empty(), "{method}");
        }
        let shutdown = m.client_message(&w("w1"), json!({ "jsonrpc": "2.0", "id": 3, "method": "shutdown" }));
        assert_eq!(shutdown, vec![Route::Client(w("w1"), json!({ "jsonrpc": "2.0", "id": 3, "result": null }))]);
        // Other notifications reach the server.
        let other = m.client_message(&w("w1"), json!({ "jsonrpc": "2.0", "method": "workspace/didChangeConfiguration", "params": {} }));
        assert_eq!(sent(&other).len(), 1);
    }

    #[test]
    fn diagnostics_broadcast_to_all_clients() {
        let (mut m, _) = initialized(json!(2));
        m.did_open(&uri(), "rust", 3, Rope::from_str("x"));
        // Servers spell Windows URIs their own way (`file:///d%3A/…`).
        let ours = uri();
        let theirs = if cfg!(windows) { format!("file:///{}%3A{}", ours[8..9].to_lowercase(), &ours[10..]) } else { ours };
        let publish = |v: u64| json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": theirs, "version": v, "diagnostics": [{ "message": "E0412" }] } });
        let routes = m.server_message(publish(3));
        let expected = json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri(), "diagnostics": [{ "message": "E0412" }] } });
        assert_eq!(routes, vec![Route::AllClients(expected)], "version removed, URI in the core's spelling");
        assert!(m.server_message(publish(2)).is_empty(), "diagnostics of an older version are dropped");
        let log = m.server_message(json!({ "jsonrpc": "2.0", "method": "window/logMessage", "params": { "type": 3, "message": "indexation" } }));
        assert_eq!(log, vec![Route::Log("indexation".into())]);
        let show = json!({ "jsonrpc": "2.0", "method": "window/showMessage", "params": { "type": 1, "message": "échec" } });
        assert_eq!(m.server_message(show.clone()), vec![Route::Log("échec".into()), Route::AllClients(show)], "shown, and kept in « Sortie »");
    }

    #[test]
    fn location_links_become_locations() {
        let range = json!({ "start": { "line": 2, "character": 17 }, "end": { "line": 2, "character": 26 } });
        let mut result = json!([{ "targetUri": "file:///D:/p/ui/app.slint", "targetRange": {}, "targetSelectionRange": range }]);
        links_to_locations(&mut result);
        assert_eq!(result, json!([{ "uri": "file:///D:/p/ui/app.slint", "range": range }]));
        let mut hover = json!({ "contents": "x" });
        links_to_locations(&mut hover);
        assert_eq!(hover, json!({ "contents": "x" }), "anything else as is");
    }

    #[test]
    fn stale_response_is_dropped() {
        let (mut m, _) = initialized(json!(2));
        m.did_open(&uri(), "rust", 1, Rope::from_str("ab"));
        let r = m.client_message(&w("w1"), hover(5));
        let sid = sent(&r)[0]["id"].clone();
        // The user types while the server computes.
        let changes = m.did_change(&uri(), 2, &[json!([2, [0, "c"]])], &Rope::from_str("abc"));
        assert_eq!(sent(&changes)[0]["method"], "textDocument/didChange");
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": sid, "result": { "contents": "périmé" } }));
        assert_eq!(routes, vec![Route::Client(w("w1"), error(&json!(5), CONTENT_MODIFIED, "le document a changé pendant la requête"))]);
    }

    #[test]
    fn initialize_answered_from_cache_for_second_client() {
        let mut m = mux();
        let start = m.start();
        let init_id = sent(&start)[0]["id"].clone();
        let ask = |id: i64| json!({ "jsonrpc": "2.0", "id": id, "method": "initialize", "params": { "capabilities": {} } });
        assert!(m.client_message(&w("w1"), ask(0)).is_empty(), "waits for the server");
        let result = json!({ "capabilities": { "hoverProvider": true } });
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": init_id, "result": result }));
        assert!(routes.contains(&Route::Server(notification("initialized", json!({})))));
        let settings = json!({ "settings": { "rust-analyzer": { "check": { "command": "clippy" } } } });
        assert!(routes.contains(&Route::Server(notification("workspace/didChangeConfiguration", settings))), "settings told at startup");
        assert!(routes.contains(&Route::Client(w("w1"), reply(&json!(0), result.clone()))));
        // A second window (or a reloaded one) never reaches the server.
        assert_eq!(m.client_message(&w("w2"), ask(0)), vec![Route::Client(w("w2"), reply(&json!(0), result))]);
    }

    #[test]
    fn documents_are_replayed_after_initialize() {
        let mut m = mux();
        assert!(m.did_open(&uri(), "rust", 4, Rope::from_str("fn main() {}")).is_empty(), "nothing before initialize");
        assert!(m.did_change(&uri(), 5, &[json!([12, [0, "\n"]])], &Rope::from_str("fn main() {}\n")).is_empty());
        let start = m.start();
        let init_id = sent(&start)[0]["id"].clone();
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": init_id, "result": { "capabilities": {} } }));
        let open = sent(&routes).into_iter().find(|v| v["method"] == "textDocument/didOpen").unwrap().clone();
        assert_eq!(open["params"]["textDocument"], json!({ "uri": uri(), "languageId": "rust", "version": 5, "text": "fn main() {}\n" }));
    }

    #[test]
    fn full_sync_server_gets_whole_text() {
        let (mut m, _) = initialized(json!({ "openClose": true, "change": 1 }));
        m.did_open(&uri(), "toml", 1, Rope::from_str("a = 1"));
        let routes = m.did_change(&uri(), 2, &[json!([5, [0, "0"]])], &Rope::from_str("a = 10"));
        assert_eq!(sent(&routes)[0]["params"], json!({ "textDocument": { "uri": uri(), "version": 2 }, "contentChanges": [{ "text": "a = 10" }] }));
        assert!(m.did_save(&uri()).is_empty(), "the server did not ask for didSave");
        assert_eq!(sent(&m.did_close(&uri()))[0]["method"], "textDocument/didClose");
        assert_eq!(m.open_documents(), 0);
    }

    #[test]
    fn server_requests_are_answered_by_core() {
        let (mut m, _) = initialized(json!(2));
        let config = json!({ "jsonrpc": "2.0", "id": 40, "method": "workspace/configuration", "params": { "items": [{ "section": "rust-analyzer" }, { "section": "rust-analyzer.check.command" }, { "section": "autre" }] } });
        assert_eq!(m.server_message(config), vec![Route::Server(reply(&json!(40), json!([{ "check": { "command": "clippy" } }, "clippy", null])))]);
        let progress = json!({ "jsonrpc": "2.0", "id": "p1", "method": "window/workDoneProgress/create", "params": { "token": "t" } });
        assert_eq!(m.server_message(progress), vec![Route::Server(reply(&json!("p1"), Value::Null))]);
        // The JSON server's schemas: the core answers from the shipped ones.
        let schema = json!({ "jsonrpc": "2.0", "id": 42, "method": "vscode/content", "params": ["https://json.schemastore.org/package.json"] });
        assert_eq!(m.server_message(schema), vec![Route::Schema { id: json!(42), uri: "https://json.schemastore.org/package.json".into() }]);
        let unknown = json!({ "jsonrpc": "2.0", "id": 41, "method": "custom/thing" });
        assert_eq!(m.server_message(unknown), vec![Route::Server(error(&json!(41), METHOD_NOT_FOUND, "méthode non prise en charge"))]);
    }

    #[test]
    fn apply_edit_request_is_routed_to_core() {
        let (mut m, _) = initialized(json!(2));
        let edit = json!({ "changes": { uri(): [{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }, "newText": "x" }] } });
        let request = json!({ "jsonrpc": "2.0", "id": 12, "method": "workspace/applyEdit", "params": { "label": "Importer", "edit": edit } });
        assert_eq!(m.server_message(request), vec![Route::ApplyEdit { id: json!(12), edit }], "the core answers once applied");
        // Inlay hints to recompute: the server is answered, every window is told.
        let refresh = m.server_message(json!({ "jsonrpc": "2.0", "id": 13, "method": "workspace/inlayHint/refresh" }));
        assert_eq!(refresh, vec![Route::Server(reply(&json!(13), Value::Null)), Route::AllClients(notification("workspace/inlayHint/refresh", Value::Null))]);
    }

    #[test]
    fn client_gone_cancels_its_requests() {
        let (mut m, _) = initialized(json!(2));
        let r = m.client_message(&w("w1"), hover(1));
        let sid = sent(&r)[0]["id"].clone();
        m.client_message(&w("w2"), hover(1));
        assert_eq!(m.client_gone(&w("w1")), vec![Route::Server(notification("$/cancelRequest", json!({ "id": sid })))]);
        assert!(m.server_message(json!({ "jsonrpc": "2.0", "id": sid, "result": null })).is_empty(), "nobody to answer");
    }

    #[test]
    fn pending_requests_fail_when_server_restarts() {
        let (mut m, _) = initialized(json!(2));
        m.did_open(&uri(), "rust", 1, Rope::from_str("x"));
        m.client_message(&w("w1"), hover(9));
        let restart = m.start();
        assert!(restart.contains(&Route::Client(w("w1"), error(&json!(9), REQUEST_FAILED, "le serveur a redémarré"))));
        assert!(!m.is_initialized());
        assert_eq!(sent(&restart)[0]["method"], "initialize");
        assert_eq!(m.client_message(&w("w1"), hover(10)), vec![Route::Client(w("w1"), error(&json!(10), SERVER_NOT_INITIALIZED, "le serveur démarre"))]);
        // Everything waiting fails when the server is given up.
        m.client_message(&w("w2"), json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {} }));
        assert_eq!(m.abort(), vec![Route::Client(w("w2"), error(&json!(0), REQUEST_FAILED, "le serveur est arrêté"))]);
    }

    #[test]
    fn core_request_is_not_routed_to_clients() {
        let mut m = mux();
        assert!(m.core_request("absinthe-core:1".into(), "workspace/symbol", json!({ "query": "Mux" })).is_none(), "not before initialize");
        let (mut m, _) = initialized(json!(2));
        let window = m.client_message(&w("w1"), hover(1));
        let window_sid = sent(&window)[0]["id"].clone();
        let id = "absinthe-core:1".to_string();
        let routes = m.core_request(id.clone(), "workspace/symbol", json!({ "query": "Mux" })).expect("initialized");
        let request = sent(&routes)[0];
        assert_eq!((request["method"].clone(), request["id"].clone(), request["params"]["query"].clone()), (json!("workspace/symbol"), json!(id), json!("Mux")));
        // A window's request may use the same number: the core's id is its own.
        let symbols = json!([{ "name": "Mux", "kind": 23, "location": { "uri": uri(), "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 3 } } } }]);
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": id, "result": symbols }));
        assert_eq!(routes, [Route::CoreReply { id: id.clone(), result: Ok(symbols) }], "to the core, never to a window");
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": id, "result": [] }));
        assert!(routes.is_empty(), "answered once");
        // The window's request, in flight meanwhile, still reaches its window under its own id.
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": window_sid, "result": { "contents": "doc" } }));
        assert_eq!(routes, [Route::Client(w("w1"), json!({ "jsonrpc": "2.0", "id": 1, "result": { "contents": "doc" } }))]);
        // An error, and a restart, reach the core too.
        m.core_request("absinthe-core:2".into(), "workspace/symbol", json!({ "query": "x" })).unwrap();
        let routes = m.server_message(json!({ "jsonrpc": "2.0", "id": "absinthe-core:2", "error": { "code": -32601, "message": "unsupported" } }));
        assert!(matches!(&routes[..], [Route::CoreReply { result: Err(e), .. }] if e.contains("unsupported")));
        // Given up by the core: the server is told, and its late answer goes nowhere.
        m.core_request("absinthe-core:3".into(), "workspace/symbol", json!({ "query": "z" })).unwrap();
        assert_eq!(m.cancel_core("absinthe-core:3"), [Route::Server(notification("$/cancelRequest", json!({ "id": "absinthe-core:3" })))]);
        assert!(m.cancel_core("absinthe-core:3").is_empty(), "once");
        assert!(m.server_message(json!({ "jsonrpc": "2.0", "id": "absinthe-core:3", "result": [] })).is_empty());
        m.core_request("absinthe-core:4".into(), "workspace/symbol", json!({ "query": "y" })).unwrap();
        assert!(m.start().contains(&Route::CoreReply { id: "absinthe-core:4".into(), result: Err("le serveur a redémarré".into()) }));
    }
}
