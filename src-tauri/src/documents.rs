//! Editor documents: opening files, collab push/pull, saving, conflicts with the disk.
use absinthe_i18n::tr;
use std::path::{Path, PathBuf};

use absinthe_core::app::Workspace;
use absinthe_core::changeset::{apply, Rope};
use absinthe_core::document::{DiskChange, Update};
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{DocId, WindowId, WorkspaceId};
use absinthe_core::project::is_within;
use absinthe_core::registry::{DiffSide, PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_lsp::edit::{plan_workspace_edit, text_edits_to_changeset};
use absinthe_lsp::uri::uri_to_path;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;
use crate::windows::{add_panel_to, schedule_save};

/// Sends an event to every window of the project.
pub fn emit_ws(core: &Core, ws: WorkspaceId, ev: CoreEvent) {
    let windows = core.app.lock().unwrap().windows_of(ws);
    for w in windows {
        core.sink.to_window(&w, ev.clone());
    }
}

fn status(core: &Core, ws: WorkspaceId, doc: DocId) {
    let st = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.get(doc)).map(|d| (d.is_dirty(), d.has_conflict()));
    if let Some((dirty, conflict)) = st {
        emit_ws(core, ws, CoreEvent::DocStatus { doc, dirty, conflict });
    }
}

/// Opens (or reuses) the document for `path` in project `ws`; refuses binary / non-UTF-8 files.
pub async fn open_doc(core: &Core, ws: WorkspaceId, path: &Path) -> Result<DocId, String> {
    let root = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.documents.project_closed"))?;
    if !is_within(&root, path) {
        return Err(tr!("rs.app.documents.is_outside_the_project", a0 = path.display()));
    }
    let existing = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(path));
    if let Some(id) = existing {
        return Ok(id);
    }
    let bytes = core.fs.read(path).await.map_err(|e| format!("{} : {e}", path.display()))?;
    let id = {
        let mut a = core.app.lock().unwrap();
        let w = a.workspace_mut(ws).ok_or(tr!("rs.app.documents.project_closed"))?;
        w.docs.open(path.to_path_buf(), &bytes).map_err(|_| tr!("rs.app.documents.is_not_a_utf_8", a0 = path.display()))?
    };
    crate::lsp::attach(core, ws, id).await;
    Ok(id)
}

/// Opens `path` in an editor panel of `window`, or returns the editor already showing it there.
#[tauri::command]
pub async fn open_file(app: AppHandle, core: State<'_, Core>, window: WindowId, path: String) -> Result<PanelInfo, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or(tr!("rs.app.documents.window_without_a_project"))?;
    let path = PathBuf::from(path);
    let doc = open_doc(&core, ws, &path).await?;
    let existing = core.app.lock().unwrap().workspace(ws).and_then(|w| {
        w.registry
            .panels_in(&window)
            .into_iter()
            .find(|p| matches!(p.kind, PanelKind::Editor { doc: d, .. } if d == doc))
    });
    if let Some(p) = existing {
        return Ok(p);
    }
    let info = add_panel_to(&core, ws, &window, None, PanelKind::Editor { doc, path: path.display().to_string() })?;
    schedule_save(&app, ws);
    Ok(info)
}

/// A diff panel's kind: each working-copy side gets its core document (paths relative to `root` are resolved). A side
/// the core cannot open as a document (outside the project, not UTF-8 text) is shown read-only as a file.
pub async fn diff_kind(core: &Core, ws: WorkspaceId, root: &Path, left: DiffSide, right: DiffSide) -> PanelKind {
    async fn side(core: &Core, ws: WorkspaceId, root: &Path, side: DiffSide) -> DiffSide {
        match side {
            DiffSide::Worktree { path, .. } => {
                let path = root.join(path).display().to_string();
                match open_doc(core, ws, Path::new(&path)).await {
                    Ok(doc) => DiffSide::Worktree { path, doc: Some(doc) },
                    // Deleted from the working copy (a branch compared lists it): an empty side, not an error.
                    Err(_) if !tokio::fs::try_exists(&path).await.unwrap_or(true) => DiffSide::Text { label: tr!("rs.app.documents.absent_from_the_working_tree").into(), text: String::new() },
                    Err(_) => DiffSide::File { path },
                }
            }
            DiffSide::File { path } => DiffSide::File { path: root.join(path).display().to_string() },
            other => other,
        }
    }
    PanelKind::Diff { left: side(core, ws, root, left).await, right: side(core, ws, root, right).await }
}

/// Opens a diff panel in `window` (« Ouvrir le diff », « Comparer avec… »).
#[tauri::command]
pub async fn open_diff(app: AppHandle, core: State<'_, Core>, window: WindowId, left: DiffSide, right: DiffSide) -> Result<PanelInfo, String> {
    let (ws, root) = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or(tr!("rs.app.documents.window_without_a_project"))?;
        (ws, a.workspace(ws).ok_or(tr!("rs.app.documents.project_closed"))?.root.clone())
    };
    let kind = diff_kind(&core, ws, &root, left, right).await;
    let info = add_panel_to(&core, ws, &window, None, kind.clone());
    if info.is_err() {
        // The project closed meanwhile: nothing holds the documents opened for it.
        for doc in kind.docs() {
            release_doc(&core, ws, doc);
        }
    }
    schedule_save(&app, ws);
    info
}

#[tauri::command]
pub async fn open_document(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId) -> Result<crate::lsp::OpenedDoc, String> {
    let (snap, path) = core.app.lock().unwrap().workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| (d.snapshot(), d.path.clone())).ok_or(tr!("rs.app.documents.document_closed"))?;
    Ok(crate::lsp::opened(&core, workspace, snap, &path))
}

/// `false` = refused (not on the current version): the view pulls, rebases and pushes again.
#[tauri::command]
pub async fn push_updates(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId, version: u64, updates: Vec<Update>) -> Result<bool, String> {
    let (mut moved, mut stale) = (None, None);
    let result = {
        let mut a = core.app.lock().unwrap();
        let d = a.workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)).ok_or(tr!("rs.app.documents.document_closed"))?;
        let was_dirty = d.is_dirty();
        let before = crate::debug::before(&core, workspace, d);
        let result = d.push(version, updates).map(|v| (v, was_dirty != d.is_dirty()));
        if result.is_ok() {
            stale = Some(crate::lsp::changed(&core, workspace, d, version));
            moved = crate::debug::changed(&core, workspace, d, before, version);
        }
        result
    };
    crate::lsp::forget_cargo(&core, stale);
    crate::debug::notify(&core, workspace, moved);
    match result {
        Ok((version, dirty_changed)) => {
            emit_ws(&core, workspace, CoreEvent::DocChanged { doc, version });
            if dirty_changed {
                status(&core, workspace, doc);
            }
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// `None`: the view is too far behind and reopens the snapshot.
#[tauri::command]
pub async fn pull_updates(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId, version: u64) -> Result<Option<Vec<Update>>, String> {
    let a = core.app.lock().unwrap();
    a.workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| d.pull(version)).ok_or_else(|| tr!("rs.app.documents.document_closed").into())
}

#[tauri::command]
pub async fn save_document(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId) -> Result<(), String> {
    save_doc(&core, workspace, doc).await
}

pub async fn save_doc(core: &Core, workspace: WorkspaceId, doc: DocId) -> Result<(), String> {
    let path = {
        let a = core.app.lock().unwrap();
        a.workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or(tr!("rs.app.documents.document_closed"))?
    };
    // Read back just before writing: an external change the watcher has not reported yet is not overwritten.
    let disk = core.fs.read(&path).await.ok();
    let (mut moved, mut stale) = (None, None);
    let prepared = {
        let mut a = core.app.lock().unwrap();
        let d = a.workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)).ok_or(tr!("rs.app.documents.document_closed"))?;
        let since = d.version();
        let before = crate::debug::before(core, workspace, d);
        let prepared = d.prepare_save(disk.as_deref()).map_err(|change| (change, d.version()));
        if matches!(prepared, Err((DiskChange::Reloaded, _))) {
            stale = Some(crate::lsp::changed(core, workspace, d, since));
            moved = crate::debug::changed(core, workspace, d, before, since);
        }
        prepared
    };
    crate::lsp::forget_cargo(core, stale);
    crate::debug::notify(core, workspace, moved);
    let snap = match prepared {
        Ok(snap) => snap,
        // The document was clean: it now shows the disk version, nothing to write.
        Err((DiskChange::Reloaded, version)) => {
            emit_ws(core, workspace, CoreEvent::DocChanged { doc, version });
            status(core, workspace, doc);
            return Ok(());
        }
        Err(_) => {
            status(core, workspace, doc);
            return Err(tr!("rs.app.documents.the_file_was_changed_on").into());
        }
    };
    core.fs.write_atomic(&path, &snap.bytes).await.map_err(|e| format!("{} : {e}", path.display()))?;
    if let Some(d) = core.app.lock().unwrap().workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)) {
        d.mark_saved(&snap);
    }
    crate::lsp::saved(core, workspace, doc, &path);
    status(core, workspace, doc);
    Ok(())
}

#[tauri::command]
pub async fn resolve_conflict(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId, keep_mine: bool) -> Result<(), String> {
    let path = {
        let a = core.app.lock().unwrap();
        a.workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or(tr!("rs.app.documents.document_closed"))?
    };
    let disk = core.fs.read(&path).await.map_err(|e| format!("{} : {e}", path.display()))?;
    let (moved, stale);
    let version = {
        let mut a = core.app.lock().unwrap();
        let d = a.workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)).ok_or(tr!("rs.app.documents.document_closed"))?;
        let since = d.version();
        let before = crate::debug::before(&core, workspace, d);
        d.resolve_conflict(keep_mine, &disk).map_err(|_| tr!("rs.app.documents.is_no_longer_a_utf", a0 = path.display()))?;
        // « Garder ma version » leaves the text as it is: no `didChange` (servers want a newer version each time).
        let changed = d.version() != since;
        stale = changed.then(|| crate::lsp::changed(&core, workspace, d, since));
        moved = if changed { crate::debug::changed(&core, workspace, d, before, since) } else { None };
        d.version()
    };
    crate::lsp::forget_cargo(&core, stale);
    crate::debug::notify(&core, workspace, moved);
    emit_ws(&core, workspace, CoreEvent::DocChanged { doc, version });
    status(&core, workspace, doc);
    Ok(())
}

/// What closing this tab would lose: `"unsaved"` (last editor of a modified document) or `"running"`
/// (terminal whose shell runs a command, which would be stopped).
#[tauri::command]
pub async fn panel_close_risk(app: AppHandle, core: State<'_, Core>, window: WindowId, id: absinthe_core::ids::PanelId) -> Result<Option<&'static str>, String> {
    let term_id = {
        let a = core.app.lock().unwrap();
        let Some(ws) = a.workspace_of(&window).and_then(|ws| a.workspace(ws)) else { return Ok(None) };
        match ws.registry.info(&id).map(|p| p.kind.clone()) {
            Some(kind @ (PanelKind::Editor { .. } | PanelKind::Diff { .. })) => {
                // The last panel that edits a modified document.
                let lost = kind.docs().into_iter().filter(|&doc| kind.edits(doc)).any(|doc| {
                    !ws.registry.panels().any(|(p, _)| p.id != id && p.kind.edits(doc)) && ws.docs.get(doc).is_some_and(|d| d.is_dirty())
                });
                return Ok(lost.then_some("unsaved"));
            }
            Some(PanelKind::Terminal { term_id }) => term_id,
            _ => return Ok(None),
        }
    };
    let running = tauri::async_runtime::spawn_blocking(move || app.state::<Terminals>().running_children(&[term_id])).await.map_err(|e| e.to_string())?;
    Ok((!running.is_empty()).then_some("running"))
}

/// Disk changes reported by the watcher for paths of project `ws`.
pub async fn on_disk_changes(app: &AppHandle, ws: WorkspaceId, paths: Vec<PathBuf>) {
    let core = app.state::<Core>();
    let open: Vec<(DocId, PathBuf)> = {
        let a = core.app.lock().unwrap();
        let Some(w) = a.workspace(ws) else { return };
        paths.iter().filter_map(|p| w.docs.id_for(p).map(|id| (id, p.clone()))).collect()
    };
    for (doc, path) in open {
        // A deleted file keeps its document (the user can save it again).
        let Ok(bytes) = core.fs.read(&path).await else { continue };
        let (mut moved, mut stale) = (None, None);
        let change = {
            let mut a = core.app.lock().unwrap();
            let Some(d) = a.workspace_mut(ws).and_then(|w| w.docs.get_mut(doc)) else { continue };
            let since = d.version();
            let before = crate::debug::before(&core, ws, d);
            let change = d.on_disk(&bytes);
            if change == DiskChange::Reloaded {
                stale = Some(crate::lsp::changed(&core, ws, d, since));
                moved = crate::debug::changed(&core, ws, d, before, since);
            }
            (change, d.version())
        };
        crate::lsp::forget_cargo(&core, stale);
        crate::debug::notify(&core, ws, moved);
        match change {
            (DiskChange::Unchanged, _) => {}
            (DiskChange::Reloaded, version) => {
                emit_ws(&core, ws, CoreEvent::DocChanged { doc, version });
                status(&core, ws, doc);
            }
            (DiskChange::Conflict, _) => status(&core, ws, doc),
        }
    }
    let paths = paths.iter().map(|p| p.display().to_string()).collect();
    emit_ws(&core, ws, CoreEvent::FsChanged { workspace: ws, paths });
}

fn shown(w: &Workspace, doc: DocId) -> bool {
    w.registry.panels().any(|(p, _)| p.kind.docs().contains(&doc))
}

/// Closes the document unless an editor (or preview) still shows it.
pub fn release_doc(core: &Core, ws: WorkspaceId, doc: DocId) {
    release_unless(core, ws, doc, shown);
}

/// Closes a document opened for an edit, unless it is shown or holds unsaved changes (its save failed).
pub fn release_opened(core: &Core, ws: WorkspaceId, doc: DocId) {
    release_unless(core, ws, doc, keep_open);
}

/// Closes the document unless `keep` says otherwise, checked under the lock that closes it (a document that became
/// modified just before is never closed).
fn release_unless(core: &Core, ws: WorkspaceId, doc: DocId, keep: fn(&Workspace, DocId) -> bool) {
    let mut a = core.app.lock().unwrap();
    let Some(w) = a.workspace_mut(ws) else { return };
    if let Some(path) = close_unless(w, doc, keep) {
        crate::lsp::closed(core, ws, doc, &path);
    }
}

/// The closed document's path (`None`: kept, or already closed).
fn close_unless(w: &mut Workspace, doc: DocId, keep: fn(&Workspace, DocId) -> bool) -> Option<PathBuf> {
    if keep(w, doc) {
        return None;
    }
    let path = w.docs.get(doc)?.path.clone();
    w.docs.close(doc);
    Some(path)
}

/// A document opened for an edit stays open while it is shown or holds unsaved changes (never lost silently).
fn keep_open(w: &Workspace, doc: DocId) -> bool {
    shown(w, doc) || w.docs.get(doc).is_some_and(|d| d.is_dirty())
}

fn doc_of(w: &Workspace, uri: &str) -> Option<DocId> {
    uri_to_path(uri).and_then(|p| w.docs.id_for(&p))
}

/// Changes for a document the requesting window shows: applied there, so that Ctrl+Z undoes them.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalEdit {
    pub workspace: WorkspaceId,
    pub doc: DocId,
    pub uri: String,
    /// The document version the change sets apply to.
    pub version: u64,
    /// Change sets (JSON), in order.
    pub changes: Vec<Value>,
}

#[derive(Serialize, Debug)]
pub struct EditOutcome {
    pub files: usize,
    pub edits: usize,
    pub local: Vec<LocalEdit>,
    /// Files changed but not written (« chemin : raison »): left open, modified, in an editor.
    pub unsaved: Vec<String>,
}

/// What `apply_edit_in` did: documents changed (with their version before), changes left to the window.
#[derive(Debug)]
pub struct Applied {
    pub pushed: Vec<(DocId, u64)>,
    pub local: Vec<LocalEdit>,
    pub edits: usize,
}

/// Validates the whole edit against the documents (versions, ranges, overlaps) on copies; only if every
/// file is valid, applies it: documents whose URI is in `local` are returned instead (their window applies
/// them), the others take the changes from the "lsp" client. Call it under the lock that accepts edits.
pub fn apply_edit_in(w: &mut Workspace, edit: &Value, local: &[String]) -> Result<Applied, String> {
    let plan = plan_workspace_edit(edit, |uri| doc_of(w, uri).and_then(|id| w.docs.get(id)).map(|d| d.version())).map_err(|e| e.to_string())?;
    let mut texts: Vec<(DocId, Rope, Vec<Value>)> = Vec::new();
    let mut edits = 0;
    for (uri, list) in plan {
        let id = doc_of(w, &uri).ok_or_else(|| tr!("rs.app.documents.is_not_open", uri = uri))?;
        let i = texts.iter().position(|(d, ..)| *d == id).unwrap_or_else(|| {
            texts.push((id, w.docs.get(id).map(|d| d.rope().clone()).unwrap_or_default(), Vec::new()));
            texts.len() - 1
        });
        let name = || uri_to_path(&uri).map(|p| p.display().to_string()).unwrap_or_else(|| uri.clone());
        let changes = text_edits_to_changeset(&texts[i].1, &list).map_err(|e| format!("{} : {e}", name()))?;
        apply(&mut texts[i].1, &changes).map_err(|_| tr!("rs.app.documents.unreadable_change", a0 = name()))?;
        texts[i].2.push(changes);
        edits += list.len();
    }
    let local: Vec<String> = local.iter().map(|u| absinthe_lsp::uri::normalize_uri(u)).collect();
    let mut applied = Applied { pushed: Vec::new(), local: Vec::new(), edits };
    for (id, _, sets) in texts {
        let Some(d) = w.docs.get_mut(id) else { continue };
        let uri = absinthe_lsp::uri::path_to_uri(&d.path);
        if local.contains(&uri) {
            applied.local.push(LocalEdit { workspace: w.id, doc: id, uri, version: d.version(), changes: sets });
            continue;
        }
        let since = d.version();
        let updates = sets.into_iter().map(|changes| Update { client_id: "lsp".into(), changes }).collect();
        // Cannot fail: the same changes applied to the same text above.
        d.push(since, updates).map_err(|_| tr!("rs.app.documents.change_refused").to_string())?;
        applied.pushed.push((id, since));
    }
    Ok(applied)
}

/// Applies a `WorkspaceEdit` (rename, code action, server request) to project `ws`, whole or not at all.
/// Documents `window` shows (URIs in `local`) are returned for the window to apply (undoable there); other
/// open documents change as if typed (client "lsp"; the user saves them); files no editor shows are
/// opened for the time of the edit, then saved (the user confirmed the preview) and closed. A file that
/// cannot be written stays open, modified, in an editor of `window` (or of the project).
pub async fn apply_workspace_edit(core: &Core, ws: WorkspaceId, window: Option<&WindowId>, edit: &Value, local: &[String]) -> Result<EditOutcome, String> {
    let root = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.documents.project_closed"))?;
    // A first reading: which files, all in the project (a server writes nowhere else).
    let plan = {
        let a = core.app.lock().unwrap();
        let w = a.workspace(ws).ok_or(tr!("rs.app.documents.project_closed"))?;
        plan_workspace_edit(edit, |uri| doc_of(w, uri).and_then(|id| w.docs.get(id)).map(|d| d.version())).map_err(|e| e.to_string())?
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for (uri, _) in plan {
        let path = uri_to_path(&uri).ok_or_else(|| tr!("rs.app.documents.is_not_a_file", uri = uri))?;
        if !is_within(&root, &path) {
            return Err(tr!("rs.app.documents.is_outside_the_project", a0 = path.display()));
        }
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let mut opened = Vec::new();
    let mut result = Ok(());
    for p in &paths {
        if core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(p)).is_none() {
            match open_doc(core, ws, p).await {
                Ok(id) => opened.push(id),
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
    }
    let result = match result {
        Ok(()) => apply_to_documents(core, ws, window, edit, local).await,
        Err(e) => Err(e),
    };
    for doc in opened {
        release_unless(core, ws, doc, keep_open);
    }
    result
}

async fn apply_to_documents(core: &Core, ws: WorkspaceId, window: Option<&WindowId>, edit: &Value, local: &[String]) -> Result<EditOutcome, String> {
    let (mut moved, mut stale) = (Vec::new(), Vec::new());
    let (applied, to_save) = {
        let mut a = core.app.lock().unwrap();
        let w = a.workspace_mut(ws).ok_or(tr!("rs.app.documents.project_closed"))?;
        // The texts before the edit, of the documents with breakpoints (they follow it).
        let befores: Vec<(DocId, Rope)> = w.docs.iter().filter_map(|d| Some((d.id, crate::debug::before(core, ws, d)?))).collect();
        let applied = apply_edit_in(w, edit, local)?;
        for &(id, since) in &applied.pushed {
            if let Some(d) = w.docs.get(id) {
                stale.push(crate::lsp::changed(core, ws, d, since));
                moved.push(crate::debug::changed(core, ws, d, befores.iter().find(|(b, _)| *b == id).map(|(_, r)| r.clone()), since));
            }
        }
        // No editor shows them (opened for this edit, or by another edit meanwhile): written now.
        let to_save: Vec<DocId> = applied.pushed.iter().map(|&(id, _)| id).filter(|&id| !shown(w, id)).collect();
        (applied, to_save)
    };
    crate::lsp::forget_cargo(core, stale);
    for m in moved {
        crate::debug::notify(core, ws, m);
    }
    for &(doc, _) in &applied.pushed {
        let version = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.get(doc)).map(|d| d.version());
        if let Some(version) = version {
            emit_ws(core, ws, CoreEvent::DocChanged { doc, version });
        }
        status(core, ws, doc);
    }
    // Every file is tried; one that cannot be written is shown, modified, rather than closed.
    let mut unsaved = Vec::new();
    for doc in to_save {
        if let Err(e) = save_doc(core, ws, doc).await {
            let path = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone());
            let Some(path) = path else { continue };
            let target = window.cloned().or_else(|| core.app.lock().unwrap().windows_of(ws).into_iter().next());
            if let Some(target) = target {
                let _ = add_panel_to(core, ws, &target, None, PanelKind::Editor { doc, path: path.display().to_string() });
            }
            unsaved.push(format!("{} : {e}", path.display()));
        }
    }
    Ok(EditOutcome { files: applied.pushed.len() + applied.local.len(), edits: applied.edits, local: applied.local, unsaved })
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::app::App;
    use serde_json::json;

    fn edit(line: u64, from: u64, to: u64, text: &str) -> Value {
        json!({ "range": { "start": { "line": line, "character": from }, "end": { "line": line, "character": to } }, "newText": text })
    }

    /// A project with two open documents, `a.rs` and `b.rs`.
    fn project() -> (App, WorkspaceId, String, String) {
        let root = std::env::temp_dir().join("absinthe-edit-test");
        let mut app = App::new();
        let ws = app.open_workspace(root.clone());
        let w = app.workspace_mut(ws).unwrap();
        w.docs.open(root.join("a.rs"), b"fn ancien() {}\n").unwrap();
        w.docs.open(root.join("b.rs"), b"ancien();\n").unwrap();
        let uri = |n: &str| absinthe_lsp::uri::path_to_uri(&root.join(n));
        (app, ws, uri("a.rs"), uri("b.rs"))
    }

    fn text(app: &App, ws: WorkspaceId, uri: &str) -> String {
        let w = app.workspace(ws).unwrap();
        w.docs.get(doc_of(w, uri).unwrap()).unwrap().rope().to_string()
    }

    #[test]
    fn invalid_file_leaves_every_document_untouched() {
        let (mut app, ws, a, b) = project();
        // File 1 is fine, file 2 has overlapping edits: nothing changes anywhere.
        let bad = json!({ "changes": { a.clone(): [edit(0, 3, 9, "nouveau")], b.clone(): [edit(0, 0, 4, "x"), edit(0, 2, 6, "y")] } });
        assert!(apply_edit_in(app.workspace_mut(ws).unwrap(), &bad, &[]).is_err());
        assert_eq!(text(&app, ws, &a), "fn ancien() {}\n");
        assert_eq!(text(&app, ws, &b), "ancien();\n");
        // Valid: applied to both.
        let good = json!({ "changes": { a.clone(): [edit(0, 3, 9, "nouveau")], b.clone(): [edit(0, 0, 6, "nouveau")] } });
        let applied = apply_edit_in(app.workspace_mut(ws).unwrap(), &good, &[]).unwrap();
        assert_eq!((applied.pushed.len(), applied.edits), (2, 2));
        assert_eq!(text(&app, ws, &a), "fn nouveau() {}\n");
        assert_eq!(text(&app, ws, &b), "nouveau();\n");
    }

    #[test]
    fn documents_of_the_requesting_window_are_returned_not_applied() {
        let (mut app, ws, a, b) = project();
        let e = json!({ "changes": { a.clone(): [edit(0, 3, 9, "nouveau")], b.clone(): [edit(0, 0, 6, "nouveau")] } });
        let applied = apply_edit_in(app.workspace_mut(ws).unwrap(), &e, std::slice::from_ref(&a)).unwrap();
        let id = doc_of(app.workspace(ws).unwrap(), &a).unwrap();
        assert_eq!(applied.local, vec![LocalEdit { workspace: ws, doc: id, uri: a.clone(), version: 0, changes: vec![json!([3, [6, "nouveau"], 6])] }]);
        assert_eq!(text(&app, ws, &a), "fn ancien() {}\n", "the window applies it (undoable there)");
        assert_eq!(text(&app, ws, &b), "nouveau();\n");
    }

    #[test]
    fn unsaved_document_opened_for_an_edit_stays_open() {
        let (mut app, ws, a, _) = project();
        let e = json!({ "changes": { a.clone(): [edit(0, 3, 9, "nouveau")] } });
        let w = app.workspace_mut(ws).unwrap();
        let id = doc_of(w, &a).unwrap();
        assert!(!keep_open(w, id), "clean and shown nowhere: closed after the edit");
        apply_edit_in(w, &e, &[]).unwrap();
        // Its save failed (or has not happened): closing it would lose the edit.
        assert!(keep_open(w, id));
        assert_eq!(close_unless(w, id, keep_open), None, "checked and closed in one step: never closed modified");
        assert!(w.docs.get(id).is_some());
        let b = w.docs.iter().map(|d| d.id).find(|&d| d != id).unwrap();
        assert!(close_unless(w, b, keep_open).is_some(), "clean and shown nowhere: closed");
        assert!(w.docs.get(b).is_none());
    }
}
