//! « Rechercher » (conception phase 3 §4): a window's search runs in the core, its results reach that window in
//! batches every 50 ms; a new search of the window cancels the one before. « Remplacer » goes through the edit path of
//! renames (`apply_workspace_edit`): whole or not at all, undoable in the window that replaces.
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::document::decode;
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::project::is_within;
use absinthe_search::{plan_replace, FileMatches, Query, ReplaceError, TextEdit};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;

use crate::documents::EditOutcome;
use crate::state::Core;

/// The searches under way, one per window.
#[derive(Default)]
pub struct Searches {
    next: AtomicU64,
    running: Mutex<HashMap<String, (u64, CancellationToken)>>,
}

impl Searches {
    /// A new search for `window`: the one it had is cancelled.
    fn begin(&self, window: &str) -> (u64, CancellationToken) {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let token = CancellationToken::new();
        if let Some((_, old)) = self.running.lock().unwrap().insert(window.to_string(), (id, token.clone())) {
            old.cancel();
        }
        (id, token)
    }

    fn end(&self, window: &str, id: u64) {
        let mut running = self.running.lock().unwrap();
        if running.get(window).is_some_and(|(i, _)| *i == id) {
            running.remove(window);
        }
    }

    fn cancel(&self, id: u64) {
        self.running.lock().unwrap().retain(|_, (i, token)| {
            if *i == id {
                token.cancel();
            }
            *i != id
        });
    }

    /// The window closed: its search stops.
    pub fn forget_window(&self, window: &str) {
        if let Some((_, token)) = self.running.lock().unwrap().remove(window) {
            token.cancel();
        }
    }
}

fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or(tr!("rs.app.search.window_without_a_project"))?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.search.project_closed"))?))
}

/// Starts a search in `window`'s project; its results come as `searchResults` events with the returned id. An empty
/// pattern searches nothing: it only cancels the window's search (and ends at once). A bad pattern or glob is refused.
#[tauri::command]
pub async fn search_start(app: AppHandle, core: State<'_, Core>, window: WindowId, query: Query) -> Result<u64, String> {
    let (ws, root) = project(&core, &window)?;
    if !query.pattern.is_empty() {
        absinthe_search::check(&root, &query).map_err(|e| e.to_string())?; // the patterns are checked here, whatever the host
    }
    let (id, cancel) = core.search.begin(&window.0);
    // The open documents modified since saved are searched as the editor shows them.
    let overlay: HashMap<PathBuf, String> = {
        let a = core.app.lock().unwrap();
        a.workspace(ws).map(|w| w.docs.iter().filter(|d| d.is_dirty()).map(|d| (d.path.clone(), d.rope().to_string())).collect()).unwrap_or_default()
    };
    let found: Arc<Mutex<Vec<FileMatches>>> = Arc::default();
    let send = {
        let (app, window, found) = (app.clone(), window.clone(), found.clone());
        move |done: bool, truncated: bool, error: Option<String>| {
            let files = std::mem::take(&mut *found.lock().unwrap());
            if files.is_empty() && !done {
                return;
            }
            let files = serde_json::to_value(files).unwrap_or_default();
            app.state::<Core>().sink.to_window(&window, CoreEvent::SearchResults { search: id, files, done, truncated, error });
        }
    };
    if let Some((alias, posix)) = absinthe_core::host::split_virtual(&root) {
        let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.search.the_host_is_not_connected", alias = alias))?;
        tauri::async_runtime::spawn(async move {
            let run = async { if query.pattern.is_empty() { Ok(Default::default()) } else { absinthe_remote::search::search(&conn, &alias, &posix, &query).await } };
            let result = tokio::select! { r = run => Some(r), () = cancel.cancelled() => None };
            if let Some(result) = result {
                match result {
                    Ok((files, summary)) => {
                        found.lock().unwrap().extend(files);
                        send(true, summary.truncated, None);
                    }
                    Err(e) => send(true, false, Some(e)),
                }
            }
            app.state::<Core>().search.end(&window.0, id);
        });
        return Ok(id);
    }
    let search = {
        let (cancel, found) = (cancel.clone(), found.clone());
        tauri::async_runtime::spawn_blocking(move || {
            if query.pattern.is_empty() {
                return Ok(Default::default());
            }
            let overlay = |p: &std::path::Path| overlay.get(p).cloned();
            absinthe_search::search(&root, &query, &overlay, cancel, |f| found.lock().unwrap().push(f)).map_err(|e| e.to_string())
        })
    };
    tauri::async_runtime::spawn(async move {
        let mut search = search;
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let result = loop {
            tokio::select! {
                s = &mut search => break s.unwrap_or_else(|e| Err(tr!("rs.app.search.the_search_stopped_on_an", e = e))),
                _ = tick.tick() => send(false, false, None),
            }
        };
        // Cancelled: replaced by a newer search (or stopped); its last results are of no use.
        if !cancel.is_cancelled() {
            match result {
                Ok(summary) => send(true, summary.truncated, None),
                Err(e) => {
                    tracing::warn!("search {id}: {e}");
                    send(true, false, Some(e));
                }
            }
        }
        app.state::<Core>().search.end(&window.0, id);
    });
    Ok(id)
}

/// « Arrêter » the search `id` (what it found stays shown).
#[tauri::command]
pub async fn search_cancel(core: State<'_, Core>, id: u64) -> Result<(), String> {
    core.search.cancel(id);
    Ok(())
}

/// A file's chosen matches: 0-based line and UTF-16 column of their start (`LineMatch`).
#[derive(Deserialize)]
pub struct FileChoice {
    path: String,
    selected: Vec<(u32, u32)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePlan {
    path: String,
    /// The open document's version the edits were made on (`None`: the file on disk).
    #[serde(skip)]
    version: Option<u64>,
    edits: Vec<TextEdit>,
}

/// What a replacement would do: the edits per file, and the files left out because they changed since the search
/// (or cannot be read as text).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    files: Vec<FilePlan>,
    skipped: Vec<String>,
}

/// A file's current text: the open document's (with its version), else the disk's decoded as a document would be
/// (BOM dropped, CRLF → LF); `None`: not readable as text.
type Current = Option<(String, Option<u64>)>;

/// Each chosen match checked again on the file's current text (the open document's, else the disk's).
async fn plan(core: &Core, window: &WindowId, query: &Query, files: Vec<FileChoice>, replacement: &str) -> Result<(WorkspaceId, Plan), String> {
    let (ws, root) = project(core, window)?;
    let mut texts: Vec<(FileChoice, Current)> = Vec::new();
    for f in files {
        let path = PathBuf::from(&f.path);
        if !is_within(&root, &path) {
            return Err(tr!("rs.app.search.is_outside_the_project", a0 = path.display()));
        }
        let open = {
            let a = core.app.lock().unwrap();
            a.workspace(ws).and_then(|w| w.docs.get(w.docs.id_for(&path)?)).map(|d| (d.rope().to_string(), Some(d.version())))
        };
        let current = match open {
            Some(open) => Some(open),
            None => core.fs.read(&path).await.ok().and_then(|b| decode(&b).ok()).map(|(text, ..)| (text, None)),
        };
        texts.push((f, current));
    }
    Ok((ws, plan_files(texts, query, replacement)?))
}

/// The plan of files whose current text is known: a file whose chosen matches are no longer all there (or that
/// cannot be read) is left out and listed; the others are planned all the same.
fn plan_files(texts: Vec<(FileChoice, Current)>, query: &Query, replacement: &str) -> Result<Plan, String> {
    let mut plan = Plan { files: Vec::new(), skipped: Vec::new() };
    for (f, current) in texts {
        let Some((text, version)) = current else {
            plan.skipped.push(f.path);
            continue;
        };
        match plan_replace(&text, query, &f.selected, replacement) {
            Ok(edits) => plan.files.push(FilePlan { path: f.path, version, edits }),
            Err(ReplaceError::Changed) => plan.skipped.push(f.path),
            Err(ReplaceError::Query(e)) => return Err(e.to_string()),
        }
    }
    Ok(plan)
}

/// The aperçu of « Remplacer » (`ReplacePreview`): nothing changes.
#[tauri::command]
pub async fn search_preview(core: State<'_, Core>, window: WindowId, query: Query, files: Vec<FileChoice>, replacement: String) -> Result<Plan, String> {
    Ok(plan(&core, &window, &query, files, &replacement).await?.1)
}

/// The LSP `WorkspaceEdit` of a plan (UTF-16 positions); open documents carry their version, so that a document
/// typed in since the plan refuses the whole edit.
fn workspace_edit(plan: &Plan) -> Value {
    let changes: Vec<Value> = plan
        .files
        .iter()
        .map(|f| {
            let edits: Vec<Value> = f
                .edits
                .iter()
                .map(|e| json!({ "range": { "start": { "line": e.line, "character": e.start }, "end": { "line": e.line, "character": e.end } }, "newText": e.new_text }))
                .collect();
            json!({ "textDocument": { "uri": absinthe_lsp::uri::path_to_uri(std::path::Path::new(&f.path)), "version": f.version }, "edits": edits })
        })
        .collect();
    json!({ "documentChanges": changes })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    #[serde(flatten)]
    outcome: EditOutcome,
    /// Changed since the search: not replaced.
    skipped: Vec<String>,
}

/// « Remplacer »: the chosen matches, checked again, replaced in every file at once (or none). `local`: URIs of the
/// documents `window` has an editor for; their changes come back for the window to apply (Ctrl+Z there).
#[tauri::command]
pub async fn search_replace(
    core: State<'_, Core>,
    window: WindowId,
    query: Query,
    files: Vec<FileChoice>,
    replacement: String,
    local: Vec<String>,
) -> Result<Replaced, String> {
    let (ws, plan) = plan(&core, &window, &query, files, &replacement).await?;
    let outcome = crate::documents::apply_workspace_edit(&core, ws, Some(&window), &workspace_edit(&plan), &local).await?;
    Ok(Replaced { outcome, skipped: plan.skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_search_cancels_the_windows_previous_one() {
        let s = Searches::default();
        let (a, first) = s.begin("main");
        let (b, second) = s.begin("main");
        assert!(b > a);
        assert!(first.is_cancelled() && !second.is_cancelled());
        let (_, other) = s.begin("other");
        s.end("main", a); // the old one ending does not forget the new one
        s.cancel(b);
        assert!(second.is_cancelled() && !other.is_cancelled());
        s.forget_window("other");
        assert!(other.is_cancelled());
    }

    #[test]
    fn plan_becomes_a_versioned_workspace_edit() {
        let path = std::env::temp_dir().join("a.rs").display().to_string();
        let plan = Plan { files: vec![FilePlan { path: path.clone(), version: Some(3), edits: vec![TextEdit { line: 1, start: 4, end: 10, new_text: "pin".into() }] }], skipped: vec![] };
        let edit = workspace_edit(&plan);
        let change = &edit["documentChanges"][0];
        assert_eq!(change["textDocument"]["version"], 3);
        assert_eq!(change["edits"][0], json!({ "range": { "start": { "line": 1, "character": 4 }, "end": { "line": 1, "character": 10 } }, "newText": "pin" }));
        assert_eq!(absinthe_lsp::uri::uri_to_path(change["textDocument"]["uri"].as_str().unwrap()).unwrap().display().to_string(), path);
    }

    #[test]
    fn changed_file_is_skipped_and_listed_the_others_replaced() {
        let root = std::env::temp_dir().join("absinthe-search-replace-test");
        let mut app = absinthe_core::app::App::new();
        let ws = app.open_workspace(root.clone());
        let w = app.workspace_mut(ws).unwrap();
        let a = w.docs.open(root.join("a.rs"), b"let needle = 1;\n").unwrap();
        let b = w.docs.open(root.join("b.rs"), b"needle();\n").unwrap();
        let text = |w: &absinthe_core::app::Workspace, d| w.docs.get(d).unwrap().rope().to_string();
        let path = |n: &str| root.join(n).display().to_string();
        // `a.rs` was typed in since the search: its match moved from column 4.
        let typed = (text(w, a).replace("let ", "let mut "), Some(w.docs.get(a).unwrap().version()));
        let fresh = (text(w, b), Some(w.docs.get(b).unwrap().version()));
        let choice = |n: &str, at: (u32, u32)| FileChoice { path: path(n), selected: vec![at] };
        let plan = plan_files(vec![(choice("a.rs", (0, 4)), Some(typed)), (choice("b.rs", (0, 0)), Some(fresh)), (choice("c.rs", (0, 0)), None)], &Query { pattern: "needle".into(), ..Query::default() }, "pin").unwrap();
        assert_eq!(plan.skipped, [path("a.rs"), path("c.rs")], "changed, and unreadable");
        assert_eq!(plan.files.len(), 1);
        crate::documents::apply_edit_in(w, &workspace_edit(&plan), &[]).unwrap();
        assert_eq!(text(w, b), "pin();\n", "the other file is replaced");
        assert_eq!(text(w, a), "let needle = 1;\n");
    }

    #[test]
    fn bom_file_matches_on_its_first_line() {
        // The search reads past the BOM (grep-searcher); the plan must read the file the same way.
        let bytes = b"\xEF\xBB\xBFneedle\r\nneedle\r\n";
        let q = Query { pattern: "needle".into(), ..Query::default() };
        let raw = std::str::from_utf8(bytes).unwrap();
        assert_eq!(plan_replace(raw, &q, &[(0, 0)], "pin"), Err(ReplaceError::Changed), "read raw, the BOM shifts line 0");
        let (text, ..) = decode(bytes).unwrap();
        let plan = plan_files(vec![(FileChoice { path: "x".into(), selected: vec![(0, 0), (1, 0)] }, Some((text, None)))], &q, "pin").unwrap();
        assert!(plan.skipped.is_empty());
        assert_eq!(plan.files[0].edits.len(), 2);
    }
}
