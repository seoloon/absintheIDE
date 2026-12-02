//! Editor documents: opening files, collab push/pull, saving, conflicts with the disk.
use std::path::{Path, PathBuf};

use absinthe_core::app::Workspace;
use absinthe_core::changeset::{apply, Rope};
use absinthe_core::document::{DiskChange, Update};
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{DocId, WindowId, WorkspaceId};
use absinthe_core::project::is_within;
use absinthe_core::registry::{PanelInfo, PanelKind};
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
    let root = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or("projet fermé")?;
    if !is_within(&root, path) {
        return Err(format!("{} est hors du projet", path.display()));
    }
    let existing = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(path));
    if let Some(id) = existing {
        return Ok(id);
    }
    let bytes = core.fs.read(path).await.map_err(|e| format!("{} : {e}", path.display()))?;
    let id = {
        let mut a = core.app.lock().unwrap();
        let w = a.workspace_mut(ws).ok_or("projet fermé")?;
        w.docs.open(path.to_path_buf(), &bytes).map_err(|_| format!("{} n'est pas un fichier texte UTF-8", path.display()))?
    };
    crate::lsp::attach(core, ws, id).await;
    Ok(id)
}

/// Opens `path` in an editor panel of `window`, or returns the editor already showing it there.
#[tauri::command]
pub async fn open_file(app: AppHandle, core: State<'_, Core>, window: WindowId, path: String) -> Result<PanelInfo, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or("fenêtre sans projet")?;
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

#[tauri::command]
pub async fn open_document(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId) -> Result<crate::lsp::OpenedDoc, String> {
    let (snap, path) = core.app.lock().unwrap().workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| (d.snapshot(), d.path.clone())).ok_or("document fermé")?;
    Ok(crate::lsp::opened(&core, workspace, snap, &path))
}

/// `false` = refused (not on the current version): the view pulls, rebases and pushes again.
#[tauri::command]
pub async fn push_updates(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId, version: u64, updates: Vec<Update>) -> Result<bool, String> {
    let result = {
        let mut a = core.app.lock().unwrap();
        let d = a.workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)).ok_or("document fermé")?;
        let was_dirty = d.is_dirty();
        let result = d.push(version, updates).map(|v| (v, was_dirty != d.is_dirty()));
        if result.is_ok() {
            crate::lsp::changed(&core, workspace, d, version);
        }
        result
    };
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
    a.workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| d.pull(version)).ok_or_else(|| "document fermé".into())
}

#[tauri::command]
pub async fn save_document(core: State<'_, Core>, workspace: WorkspaceId, doc: DocId) -> Result<(), String> {
    save_doc(&core, workspace, doc).await
}

pub async fn save_doc(core: &Core, workspace: WorkspaceId, doc: DocId) -> Result<(), String> {
    let path = {
        let a = core.app.lock().unwrap();
        a.workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or("document fermé")?
    };
    // Read back just before writing: an external change the watcher has not reported yet is not overwritten.
    let disk = core.fs.read(&path).await.ok();
    let prepared = {
        let mut a = core.app.lock().unwrap();
        let d = a.workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)).ok_or("document fermé")?;
        let since = d.version();
        let prepared = d.prepare_save(disk.as_deref()).map_err(|change| (change, d.version()));
        if matches!(prepared, Err((DiskChange::Reloaded, _))) {
            crate::lsp::changed(core, workspace, d, since);
        }
        prepared
    };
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
            return Err("Le fichier a été modifié sur le disque : choisissez une version avant d'enregistrer.".into());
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
        a.workspace(workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or("document fermé")?
    };
    let disk = core.fs.read(&path).await.map_err(|e| format!("{} : {e}", path.display()))?;
    let version = {
        let mut a = core.app.lock().unwrap();
        let d = a.workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)).ok_or("document fermé")?;
        let since = d.version();
        d.resolve_conflict(keep_mine, &disk).map_err(|_| format!("{} n'est plus un fichier texte UTF-8 : rechargement impossible", path.display()))?;
        crate::lsp::changed(&core, workspace, d, since);
        d.version()
    };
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
            Some(PanelKind::Editor { doc, .. }) => {
                let others = ws.registry.panels().filter(|(p, _)| p.id != id && matches!(p.kind, PanelKind::Editor { doc: d, .. } if d == doc)).count();
                return Ok((others == 0 && ws.docs.get(doc).is_some_and(|d| d.is_dirty())).then_some("unsaved"));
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
        let change = {
            let mut a = core.app.lock().unwrap();
            let Some(d) = a.workspace_mut(ws).and_then(|w| w.docs.get_mut(doc)) else { continue };
            let since = d.version();
            let change = d.on_disk(&bytes);
            if change == DiskChange::Reloaded {
                crate::lsp::changed(&core, ws, d, since);
            }
            (change, d.version())
        };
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

/// Closes the document unless an editor (or preview) still shows it.
pub fn release_doc(core: &Core, ws: WorkspaceId, doc: DocId) {
    let mut a = core.app.lock().unwrap();
    let Some(w) = a.workspace_mut(ws) else { return };
    let shown = w.registry.panels().any(|(p, _)| matches!(p.kind, PanelKind::Editor { doc: d, .. } | PanelKind::MarkdownPreview { doc: d, .. } if d == doc));
    if !shown && let Some(path) = w.docs.get(doc).map(|d| d.path.clone()) {
        w.docs.close(doc);
        crate::lsp::closed(core, ws, doc, &path);
    }
}

fn doc_of(w: &Workspace, uri: &str) -> Option<DocId> {
    uri_to_path(uri).and_then(|p| w.docs.id_for(&p))
}

#[derive(Serialize, Debug)]
pub struct EditSummary {
    pub files: usize,
    pub edits: usize,
}

/// Applies a `WorkspaceEdit` (rename, code action, server request) to project `ws`, whole or not at all.
/// Open documents change as if typed (client "lsp"; the user saves them); files no editor has open are
/// opened for the time of the edit, then saved (the user confirmed the preview) and closed.
pub async fn apply_workspace_edit(core: &Core, ws: WorkspaceId, edit: &Value) -> Result<EditSummary, String> {
    let root = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or("projet fermé")?;
    // A first reading: which files, all in the project (a server writes nowhere else).
    let plan = {
        let a = core.app.lock().unwrap();
        let w = a.workspace(ws).ok_or("projet fermé")?;
        plan_workspace_edit(edit, |uri| doc_of(w, uri).and_then(|id| w.docs.get(id)).map(|d| d.version())).map_err(|e| e.to_string())?
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for (uri, _) in plan {
        let path = uri_to_path(&uri).ok_or_else(|| format!("{uri} n'est pas un fichier"))?;
        if !is_within(&root, &path) {
            return Err(format!("{} est hors du projet", path.display()));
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
        Ok(()) => apply_to_documents(core, ws, edit, &opened).await,
        Err(e) => Err(e),
    };
    for &doc in &opened {
        release_doc(core, ws, doc);
    }
    result
}

async fn apply_to_documents(core: &Core, ws: WorkspaceId, edit: &Value, opened: &[DocId]) -> Result<EditSummary, String> {
    let mut changed: Vec<(DocId, Vec<Value>)> = Vec::new();
    let mut edits = 0;
    let versions = {
        let mut a = core.app.lock().unwrap();
        let w = a.workspace_mut(ws).ok_or("projet fermé")?;
        // Checked again under the lock that accepts edits: nothing can change in between.
        let plan = plan_workspace_edit(edit, |uri| doc_of(w, uri).and_then(|id| w.docs.get(id)).map(|d| d.version())).map_err(|e| e.to_string())?;
        // Every change set is computed on a copy of its text before any document changes.
        let mut texts: Vec<(DocId, Rope)> = Vec::new();
        for (uri, list) in plan {
            let id = doc_of(w, &uri).ok_or_else(|| format!("{uri} n'est pas ouvert"))?;
            let i = texts.iter().position(|(d, _)| *d == id).unwrap_or_else(|| {
                texts.push((id, w.docs.get(id).map(|d| d.rope().clone()).unwrap_or_default()));
                texts.len() - 1
            });
            let name = || uri_to_path(&uri).map(|p| p.display().to_string()).unwrap_or_else(|| uri.clone());
            let changes = text_edits_to_changeset(&texts[i].1, &list).map_err(|e| format!("{} : {e}", name()))?;
            apply(&mut texts[i].1, &changes).map_err(|_| format!("{} : modification illisible", name()))?;
            match changed.iter_mut().find(|(d, _)| *d == id) {
                Some((_, sets)) => sets.push(changes),
                None => changed.push((id, vec![changes])),
            }
            edits += list.len();
        }
        // All valid: each document takes its changes like keystrokes of the "lsp" client.
        let mut versions = Vec::new();
        for (id, sets) in &changed {
            let Some(d) = w.docs.get_mut(*id) else { continue };
            let since = d.version();
            let updates = sets.iter().map(|changes| Update { client_id: "lsp".into(), changes: changes.clone() }).collect();
            // Cannot fail: the same changes applied to the same text above.
            let version = d.push(since, updates).map_err(|_| "modification refusée".to_string())?;
            crate::lsp::changed(core, ws, d, since);
            versions.push((*id, version));
        }
        versions
    };
    for &(doc, version) in &versions {
        emit_ws(core, ws, CoreEvent::DocChanged { doc, version });
        status(core, ws, doc);
    }
    for &doc in opened {
        save_doc(core, ws, doc).await?;
    }
    Ok(EditSummary { files: versions.len(), edits })
}
