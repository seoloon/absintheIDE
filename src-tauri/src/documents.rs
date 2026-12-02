//! Editor documents: opening files, collab push/pull, saving, conflicts with the disk.
use std::path::PathBuf;

use absinthe_core::document::{DiskChange, Update};
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{DocId, WindowId, WorkspaceId};
use absinthe_core::project::is_within;
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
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
pub async fn open_doc(core: &Core, ws: WorkspaceId, path: &std::path::Path) -> Result<DocId, String> {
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
            crate::lsp::changed(&core, workspace, d, since);
        }
        prepared
    };
    let snap = match prepared {
        Ok(snap) => snap,
        // The document was clean: it now shows the disk version, nothing to write.
        Err((DiskChange::Reloaded, version)) => {
            emit_ws(&core, workspace, CoreEvent::DocChanged { doc, version });
            status(&core, workspace, doc);
            return Ok(());
        }
        Err(_) => {
            status(&core, workspace, doc);
            return Err("Le fichier a été modifié sur le disque : choisissez une version avant d'enregistrer.".into());
        }
    };
    core.fs.write_atomic(&path, &snap.bytes).await.map_err(|e| format!("{} : {e}", path.display()))?;
    if let Some(d) = core.app.lock().unwrap().workspace_mut(workspace).and_then(|w| w.docs.get_mut(doc)) {
        d.mark_saved(&snap);
    }
    crate::lsp::saved(&core, workspace, doc, &path);
    status(&core, workspace, doc);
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
