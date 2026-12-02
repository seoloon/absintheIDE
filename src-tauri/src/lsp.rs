//! Language servers (ADR 0007): the core's `absinthe_lsp::Lsp`, the commands windows use to reach it,
//! and the hooks that tell servers about the core's documents (open, change, save, close).
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use absinthe_core::document::{DocSnapshot, Document};
use absinthe_core::events::EventSink;
use absinthe_core::fs::Fs;
use absinthe_core::ids::{DocId, WindowId, WorkspaceId};
use absinthe_lsp::config::Registry;
use absinthe_lsp::process::LocalLauncher;
use absinthe_core::project::is_within;
use absinthe_lsp::uri::uri_to_path;
use absinthe_lsp::{BoxFuture, EditHandler, Lsp, ServerKey};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;

/// Servers of each open document, in priority order (the first one is the editor's channel).
pub type DocServers = HashMap<(WorkspaceId, DocId), Vec<ServerKey>>;

/// Where the user's `languages.toml` lives: `ABSINTHE_CONFIG_DIR` (tests) or the app's config folder.
pub fn config_dir(app_config: PathBuf) -> PathBuf {
    std::env::var_os("ABSINTHE_CONFIG_DIR").map(PathBuf::from).unwrap_or(app_config)
}

/// The defaults plus `<config>/languages.toml`; an invalid file keeps the defaults and returns why.
/// Read once at startup (small file, before any window).
pub fn create(app: AppHandle, config: &Path, fs: Arc<dyn Fs>, sink: Arc<dyn EventSink>) -> (Lsp, Option<String>) {
    let user = std::fs::read_to_string(config.join("languages.toml")).ok();
    let (registry, error) = Registry::load(user.as_deref());
    (Lsp::new(registry, fs, sink, Arc::new(LocalLauncher), Arc::new(ServerEdits(app))), error)
}

/// `workspace/applyEdit` from a server: applied in the project holding its files (the innermost one).
struct ServerEdits(AppHandle);

impl EditHandler for ServerEdits {
    fn apply(&self, edit: Value) -> BoxFuture<'static, bool> {
        let app = self.0.clone();
        Box::pin(async move {
            let core = app.state::<Core>();
            let first = edit
                .pointer("/documentChanges/0/textDocument/uri")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| edit.get("changes")?.as_object()?.keys().next().cloned())
                .and_then(|uri| uri_to_path(&uri));
            let ws = first.and_then(|path| {
                let a = core.app.lock().unwrap();
                a.workspaces().filter(|w| is_within(&w.root, &path)).max_by_key(|w| w.root.as_os_str().len()).map(|w| w.id)
            });
            match ws {
                // The documents changed even if some file could not be written (it is left open, modified).
                Some(ws) => crate::documents::apply_workspace_edit(&core, ws, None, &edit, &[]).await.is_ok(),
                None => false,
            }
        })
    }
}

/// A document was just opened in the core: finds its servers and opens it in each (starting them).
/// Reads marker files, so it runs once per document, not per keystroke.
pub async fn attach(core: &Core, ws: WorkspaceId, doc: DocId) {
    let found = {
        let a = core.app.lock().unwrap();
        a.workspace(ws).and_then(|w| Some((w.root.clone(), w.docs.get(doc)?.path.clone())))
    };
    let Some((root, path)) = found else { return };
    let keys = core.lsp.servers_for(&root, &path).await;
    // Under the lock that accepts edits: no change can slip between the text sent here and the next `change`.
    let a = core.app.lock().unwrap();
    let Some(d) = a.workspace(ws).and_then(|w| w.docs.get(doc)) else { return };
    let mut servers = core.doc_servers.lock().unwrap();
    if servers.contains_key(&(ws, doc)) {
        return; // opened twice concurrently
    }
    for k in &keys {
        core.lsp.open(k, &d.path, d.version(), d.rope().clone());
    }
    servers.insert((ws, doc), keys);
}

/// The document accepted the updates made since version `since`. Call it under the `core.app` lock that
/// accepted them, so servers get changes in the order the document took them (posting never blocks).
pub fn changed(core: &Core, ws: WorkspaceId, d: &Document, since: u64) {
    let servers = core.doc_servers.lock().unwrap();
    let Some(keys) = servers.get(&(ws, d.id)).filter(|k| !k.is_empty()) else { return };
    // No longer in the log (cannot happen right after accepting): no changes = the whole text is resent.
    let changes: Vec<serde_json::Value> = d.pull(since).unwrap_or_default().into_iter().map(|u| u.changes).collect();
    for k in keys {
        core.lsp.change(k, &d.path, d.version(), changes.clone(), d.rope().clone());
    }
}

pub fn saved(core: &Core, ws: WorkspaceId, doc: DocId, path: &Path) {
    for k in core.doc_servers.lock().unwrap().get(&(ws, doc)).into_iter().flatten() {
        core.lsp.save(k, path);
    }
}

/// The core closed the document (its last editor went away).
pub fn closed(core: &Core, ws: WorkspaceId, doc: DocId, path: &Path) {
    for k in core.doc_servers.lock().unwrap().remove(&(ws, doc)).into_iter().flatten() {
        core.lsp.close(&k, path);
    }
}

/// What an editor opens: the document, its channel (`lsp`: the server its LSP client talks to) and the
/// URI servers know it by.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedDoc {
    #[serde(flatten)]
    pub snapshot: DocSnapshot,
    pub lsp: Option<String>,
    pub uri: String,
}

pub fn opened(core: &Core, ws: WorkspaceId, snapshot: DocSnapshot, path: &Path) -> OpenedDoc {
    let lsp = core.doc_servers.lock().unwrap().get(&(ws, snapshot.id)).and_then(|k| k.first()).map(ToString::to_string);
    OpenedDoc { snapshot, lsp, uri: absinthe_lsp::uri::path_to_uri(path) }
}

/// A message from `window`'s LSP client of `server`. Sent one at a time by the window (order matters).
#[tauri::command]
pub async fn lsp_send(core: State<'_, Core>, window: WindowId, server: String, message: String) -> Result<(), String> {
    let key: ServerKey = server.parse().map_err(|_| format!("serveur inconnu : {server}"))?;
    let msg = serde_json::from_str(&message).map_err(|e| format!("message LSP illisible : {e}"))?;
    core.lsp.client_message(&key, &window, msg);
    Ok(())
}

#[derive(Serialize)]
pub struct Diagnostics {
    server: String,
    uri: String,
    diagnostics: serde_json::Value,
}

/// Every server's latest diagnostics (a window's initial state; then `diagnostics` events).
#[tauri::command]
pub async fn lsp_diagnostics(core: State<'_, Core>) -> Result<Vec<Diagnostics>, String> {
    Ok(core.lsp.diagnostics().into_iter().map(|(server, uri, diagnostics)| Diagnostics { server, uri, diagnostics }).collect())
}

/// Lines (0-based) of a project file, for the references list: the core's text when the document is open
/// (servers answer about it), the disk otherwise. A line past the end is empty.
#[tauri::command]
pub async fn lsp_lines(core: State<'_, Core>, window: WindowId, path: PathBuf, lines: Vec<usize>) -> Result<Vec<String>, String> {
    let (root, open) = {
        let a = core.app.lock().unwrap();
        let w = a.workspace_of(&window).and_then(|ws| a.workspace(ws)).ok_or("fenêtre sans projet")?;
        (w.root.clone(), w.docs.id_for(&path).and_then(|id| w.docs.get(id)).map(|d| d.rope().to_string()))
    };
    if !absinthe_core::project::is_within(&root, &path) {
        return Err(format!("{} est hors du projet", path.display()));
    }
    let text = match open {
        Some(text) => text,
        None => String::from_utf8_lossy(&core.fs.read(&path).await.map_err(|e| format!("{} : {e}", path.display()))?).into_owned(),
    };
    let all: Vec<&str> = text.lines().collect();
    Ok(lines.iter().map(|&l| all.get(l).copied().unwrap_or_default().to_string()).collect())
}

/// Rename and code actions: `window`'s project takes the edit, whole or not at all. `local`: URIs of the
/// documents the window has an editor for; their changes come back for the window to apply (undoable).
#[tauri::command]
pub async fn lsp_apply_edit(core: State<'_, Core>, window: WindowId, edit: Value, local: Vec<String>) -> Result<crate::documents::EditOutcome, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or("fenêtre sans projet")?;
    crate::documents::apply_workspace_edit(&core, ws, Some(&window), &edit, &local).await
}
