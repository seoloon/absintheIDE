//! Opening and closing projects, recent projects, and file operations inside a project.
use absinthe_i18n::tr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use absinthe_core::fs::DirEntry;
use absinthe_core::ids::{PanelId, WindowId, WorkspaceId};
use absinthe_core::persist::{RecentProject, SavedPanelKind};
use absinthe_core::project::{confine, sort_entries};
use absinthe_core::registry::PanelKind;
use serde::{Deserialize, Serialize};
use tauri::{Emitter, AppHandle, Manager, State};

use crate::state::Core;
use absinthe_core::registry::{DropPosition, DropTarget};

use crate::windows::{add_panel_at, add_panel_to, create_window, snapshot_layout, NewWindow};

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    ThisWindow,
    NewWindow,
}

#[tauri::command]
pub async fn recent_projects(core: State<'_, Core>) -> Result<Vec<RecentProject>, String> {
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.load_recent()).await.map_err(|e| e.to_string())
}

/// « Retirer des projets récents » (accueil): the list only, never the folder.
#[tauri::command]
pub async fn forget_recent_project(core: State<'_, Core>, path: String) -> Result<(), String> {
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.forget_recent(&path)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Files a recent project under a folder of the home screen (`None`: out of any).
#[tauri::command]
pub async fn set_recent_folder(core: State<'_, Core>, paths: Vec<String>, folder: Option<String>) -> Result<(), String> {
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.set_recent_folder(&paths, folder)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// How long opening a project waits for the trusted folders to resolve (an offline share: opened in restricted mode,
/// trusted once it answers).
const RESOLVE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Opens `path` as a project. Already open → focuses it. `ThisWindow` replaces the window's project
/// (the UI asked for confirmation first); a window without project is reused.
#[tauri::command]
pub async fn open_project(app: AppHandle, path: String, window: Option<WindowId>, target: Target) -> Result<WindowId, String> {
    let core = app.state::<Core>();
    let remote = path.starts_with("ssh://");
    let root = if remote {
        let root = absinthe_core::host::ProjectUri::parse(&path)?.to_path()?;
        // The host must be connected, and the folder readable there.
        core.fs.read_dir(&root).await.map_err(|e| format!("{path} : {e}"))?;
        root
    } else {
        let root = dunce::canonicalize(&path).map_err(|e| format!("{path} : {e}"))?;
        if !root.is_dir() {
            return Err(tr!("rs.app.projects.is_not_a_folder", a0 = root.display()));
        }
        root
    };
    let existing = core.app.lock().unwrap().workspace_by_root(&root);
    if let Some(ws) = existing {
        let first = core.app.lock().unwrap().windows_of(ws).into_iter().next();
        if let Some(w) = first.as_ref().and_then(|w| app.get_webview_window(&w.0)) {
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        return first.ok_or_else(|| tr!("rs.app.projects.project_without_a_window").to_string());
    }

    let reuse = match (target, &window) {
        (Target::ThisWindow, Some(w)) => {
            let old = core.app.lock().unwrap().workspace_of(w);
            if let Some(old) = old {
                close_workspace_now(&app, old, Some(w.clone()));
            }
            Some(w.clone())
        }
        _ => None,
    };

    // Its trust is read as it opens (Git, servers, the banner): the trusted folders not resolved yet first, briefly.
    crate::project::resolve_trust(&app, RESOLVE_WAIT).await;
    let ws = core.app.lock().unwrap().open_workspace(root.clone());
    // shortcut: a remote project has no file watcher, Git, detection or tasks yet (they read the local disk).
    if let Some((alias, posix)) = absinthe_core::host::split_virtual(&root) {
        if let Some(conn) = absinthe_remote::host::connection(&alias) {
            crate::watcher::watch_remote(&app, ws, alias, posix, conn);
        }
        tauri::async_runtime::spawn(crate::git::open(app.clone(), ws));
        crate::project::refresh(&app, ws);
    } else {
        crate::watcher::watch(&app, ws, root.clone());
        tauri::async_runtime::spawn(crate::git::open(app.clone(), ws));
        crate::project::refresh(&app, ws);
    }
    let name = core.app.lock().unwrap().workspace(ws).map(|w| w.name.clone()).unwrap_or_default();
    let store = core.store.clone();
    let (recent_root, recent_name) = (if remote { path.clone() } else { root.display().to_string() }, name.clone());
    let layout_root = root.clone();
    let breakpoints = core.breakpoints.clone();
    let layout = tauri::async_runtime::spawn_blocking(move || {
        let opened_at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = store.push_recent(RecentProject { path: recent_root, name: recent_name, opened_at, folder: None });
        breakpoints.load(ws, &layout_root);
        store.load_layout(&layout_root)
    })
    .await
    .map_err(|e| e.to_string())?;

    let saved_windows = layout.map(|l| l.windows).filter(|w| !w.is_empty());
    let mut first: Option<WindowId> = None;
    match saved_windows {
        Some(windows) => {
            for (i, wl) in windows.into_iter().enumerate() {
                let label = match (i, &reuse) {
                    (0, Some(w)) => {
                        core.app.lock().unwrap().register_window(w.clone(), Some(ws));
                        w.clone()
                    }
                    _ => create_window(&app, NewWindow { workspace: Some(ws), bounds: wl.bounds, maximized: wl.maximized, at: None })?,
                };
                let mut restored = 0;
                for p in wl.panels {
                    // A terminal's title: its shell's name.
                    let mut title = None;
                    let kind = match p.kind {
                        SavedPanelKind::Files => Some(PanelKind::Files),
                        SavedPanelKind::Welcome => Some(PanelKind::Welcome),
                        SavedPanelKind::Settings => Some(PanelKind::Settings),
                        SavedPanelKind::Problems => Some(PanelKind::Problems),
                        SavedPanelKind::Output => Some(PanelKind::Output),
                        SavedPanelKind::Plugin { plugin, panel, title } => Some(PanelKind::Plugin { plugin: plugin.clone(), panel: panel.clone(), title: title.clone() }),
                        SavedPanelKind::Cargo => Some(PanelKind::Cargo),
                        SavedPanelKind::Routes => Some(PanelKind::Routes),
                        SavedPanelKind::Debug => Some(PanelKind::Debug),
                        SavedPanelKind::DebugConsole => Some(PanelKind::DebugConsole),
                        SavedPanelKind::Git => Some(PanelKind::Git),
                        SavedPanelKind::History => Some(PanelKind::History),
                        SavedPanelKind::Search => Some(PanelKind::Search),
                        SavedPanelKind::Dependencies => Some(PanelKind::Dependencies),
                        SavedPanelKind::Docker => Some(PanelKind::Docker),
                        SavedPanelKind::DbExplorer => Some(PanelKind::DbExplorer),
                        SavedPanelKind::SqlConsole { console } => Some(PanelKind::SqlConsole { console }),
                        SavedPanelKind::AgentConversation => Some(PanelKind::AgentConversation),
                        SavedPanelKind::AgentSessions => Some(PanelKind::AgentSessions),
                        SavedPanelKind::AgentSettings => Some(PanelKind::AgentSettings),
                        SavedPanelKind::MarkdownPreview { path } => crate::restore_preview(&app, ws, &root.join(path)).await,
                        SavedPanelKind::Editor { path } => crate::restore_editor(&app, ws, &root.join(path)).await,
                        SavedPanelKind::Terminal => crate::restore_terminal(&app, ws, &root).map(|(kind, t)| {
                            title = Some(t);
                            kind
                        }),
                        SavedPanelKind::Diff { left, right } => Some(crate::documents::diff_kind(&core, ws, &root, left, right).await),
                    };
                    if let Some(kind) = kind {
                        match title.take() {
                            Some(t) => crate::windows::add_titled_panel(&core, ws, &label, Some(PanelId(p.id)), kind, None, t)?,
                            None => add_panel_to(&core, ws, &label, Some(PanelId(p.id)), kind)?,
                        };
                        restored += 1;
                    }
                }
                if restored == 0 {
                    add_panel_to(&core, ws, &label, None, PanelKind::Files)?;
                } else if !wl.dock.is_null() {
                    core.docks.lock().unwrap().insert(label.clone(), wl.dock);
                }
                first.get_or_insert(label);
            }
        }
        None => {
            let label = match &reuse {
                Some(w) => {
                    core.app.lock().unwrap().register_window(w.clone(), Some(ws));
                    w.clone()
                }
                None => create_window(&app, NewWindow { workspace: Some(ws), bounds: None, maximized: false, at: None })?,
            };
            // Default layout: project tree on the left, welcome on the right.
            add_panel_to(&core, ws, &label, None, PanelKind::Files)?;
            let right = DropTarget { group_id: None, position: DropPosition::Right };
            add_panel_at(&core, ws, &label, None, PanelKind::Welcome, Some(right))?;
            first = Some(label);
        }
    }
    if let Some(w) = reuse.and_then(|w| app.get_webview_window(&w.0)) {
        let _ = w.set_title(&format!("{name} — Absinthe"));
        // The window switches from home (or another project) to this project: rebuild its UI.
        let _ = w.eval("location.reload()");
    }
    first.ok_or_else(|| tr!("rs.app.projects.no_window").to_string())
}

/// Saves the layout, releases the project's resources and closes its windows (except `keep`).
pub fn close_workspace_now(app: &AppHandle, ws: WorkspaceId, keep: Option<WindowId>) {
    let core = app.state::<Core>();
    if let Some((root, layout)) = snapshot_layout(app, ws) {
        let store = core.store.clone();
        tauri::async_runtime::spawn_blocking(move || store.save_layout(&root, &layout));
    }
    crate::watcher::unwatch(app, ws);
    let windows = core.app.lock().unwrap().windows_of(ws);
    let closed = core.app.lock().unwrap().close_workspace(ws);
    // After the workspace is gone: a Git still opening then finds it closed (`git::open`).
    crate::git::close(&core, ws);
    core.project.close(ws);
    app.state::<absinthe_core::terminal::Terminals>().forget_history(ws);
    core.deps.close(ws);
    core.palette.close(ws);
    if let Some(closed) = closed {
        // The documents left with the workspace: their servers are told here.
        for d in closed.docs.iter() {
            crate::lsp::closed(&core, ws, d.id, &d.path);
        }
        for (p, _) in closed.registry.panels() {
            crate::on_panel_closed(app, ws, p.clone());
        }
        core.lsp.stop_under(&closed.root);
        crate::agents::project_closed(app, closed.root.clone());
        let (app, root) = (app.clone(), closed.root.clone());
        tauri::async_runtime::spawn(async move { crate::db::remove_temporary(&app, Some(root)).await });
    }
    tauri::async_runtime::spawn(crate::cargo::stop_project(app.clone(), ws));
    core.dap.stop_project(ws);
    // Forgotten now (a quick reopen reads this state, not the file being written), written in the background.
    core.breakpoints.close(ws);
    let breakpoints = core.breakpoints.clone();
    tauri::async_runtime::spawn_blocking(move || breakpoints.save_closed());
    for w in windows {
        core.docks.lock().unwrap().remove(&w);
        if Some(&w) == keep.as_ref() {
            core.app.lock().unwrap().register_window(w, None);
        } else if let Some(native) = app.get_webview_window(&w.0) {
            let _ = native.destroy();
        }
    }
}

/// « Fermer le projet » from a window: the project closes (all its windows but this one), and this
/// window goes back to the home screen. `force: false` first reports what would be lost.
#[tauri::command]
pub async fn close_project(app: AppHandle, window: WindowId, force: bool) -> Result<CloseCheck, String> {
    let ws = app.state::<Core>().app.lock().unwrap().workspace_of(&window).ok_or(tr!("rs.app.projects.window_without_a_project"))?;
    let (dirty, running) = crate::close_check(&app, &[ws]).await;
    if !force && !(dirty.is_empty() && running.is_empty()) {
        return Ok(CloseCheck { dirty, running });
    }
    close_workspace_now(&app, ws, Some(window.clone()));
    if let Some(w) = app.get_webview_window(&window.0) {
        let _ = w.set_title("Absinthe");
        let _ = w.eval("location.reload()");
    }
    Ok(CloseCheck::default())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CloseCheck {
    dirty: Vec<String>,
    running: Vec<String>,
}

/// What closing the project would lose; nothing closes (« Dans cette fenêtre »: `open_project` then closes it, keeping
/// the window).
#[tauri::command]
pub async fn workspace_losses(app: AppHandle, workspace: WorkspaceId) -> CloseCheck {
    let (dirty, running) = crate::close_check(&app, &[workspace]).await;
    CloseCheck { dirty, running }
}

/// `force: false` → returns what would be lost (nothing closes if non-empty); `force: true` closes.
#[tauri::command]
pub async fn close_workspace(app: AppHandle, workspace: WorkspaceId, force: bool) -> Result<CloseCheck, String> {
    let (dirty, running) = crate::close_check(&app, &[workspace]).await;
    if !force && !(dirty.is_empty() && running.is_empty()) {
        return Ok(CloseCheck { dirty, running });
    }
    close_workspace_now(&app, workspace, None);
    Ok(CloseCheck::default())
}

/// Resolves a path sent by the UI (`.` and `..` included) and refuses anything outside the project root.
pub(crate) fn confined(core: &Core, ws: WorkspaceId, path: &str) -> Result<PathBuf, String> {
    let root = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.projects.project_closed"))?;
    confine(&root, Path::new(path)).ok_or_else(|| tr!("rs.app.projects.is_outside_the_project", path = path))
}

/// For rename and delete: never the project root, nor a file or folder with open documents (they would
/// keep the old path, and their next save would re-create the old file).
fn movable(core: &Core, ws: WorkspaceId, path: &str) -> Result<PathBuf, String> {
    let p = confined(core, ws, path)?;
    let a = core.app.lock().unwrap();
    let w = a.workspace(ws).ok_or(tr!("rs.app.projects.project_closed"))?;
    if p == w.root {
        return Err(tr!("rs.app.projects.cannot_rename_or_delete_the").into());
    }
    if w.docs.iter().any(|d| d.path.starts_with(&p)) {
        let name = p.file_name().map_or(path.into(), |n| n.to_string_lossy().into_owned());
        return Err(tr!("rs.app.projects.first_close_the_open_files", name = name));
    }
    Ok(p)
}

/// « Routes »: the pages of the window's project's Next.js apps (folders with a `next.config.*`).
#[tauri::command]
pub async fn next_routes(core: State<'_, Core>, window: WindowId) -> Result<Vec<absinthe_project::next_routes::App>, String> {
    let root = {
        let a = core.app.lock().unwrap();
        a.workspace_of(&window).and_then(|ws| a.workspace(ws)).map(|w| w.root.clone()).ok_or(tr!("rs.app.projects.window_without_a_project"))?
    };
    tauri::async_runtime::spawn_blocking(move || absinthe_project::next_routes::scan(&root)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_dir(core: State<'_, Core>, workspace: WorkspaceId, path: String) -> Result<Vec<DirEntry>, String> {
    let p = confined(&core, workspace, &path)?;
    let mut v = core.fs.read_dir(&p).await.map_err(|e| format!("{path} : {e}"))?;
    sort_entries(&mut v);
    Ok(v)
}

#[tauri::command]
pub async fn create_file(core: State<'_, Core>, workspace: WorkspaceId, path: String) -> Result<(), String> {
    let p = confined(&core, workspace, &path)?;
    core.fs.create_file(&p).await.map_err(|e| format!("{path} : {e}"))
}

#[tauri::command]
pub async fn create_dir(core: State<'_, Core>, workspace: WorkspaceId, path: String) -> Result<(), String> {
    let p = confined(&core, workspace, &path)?;
    core.fs.create_dir(&p).await.map_err(|e| format!("{path} : {e}"))
}

#[tauri::command]
pub async fn rename_path(core: State<'_, Core>, workspace: WorkspaceId, from: String, to: String) -> Result<(), String> {
    let (a, b) = (movable(&core, workspace, &from)?, movable(&core, workspace, &to)?);
    core.fs.rename(&a, &b).await.map_err(|e| format!("{to} : {e}"))?;
    crate::debug::renamed(&core, workspace, &a, &b);
    Ok(())
}

/// Moves to the system trash (recoverable); the UI confirms first.
#[tauri::command]
pub async fn delete_path(core: State<'_, Core>, workspace: WorkspaceId, path: String) -> Result<(), String> {
    let p = movable(&core, workspace, &path)?;
    core.fs.remove_to_trash(&p).await.map_err(|e| format!("{path} : {e}"))
}

/// « Afficher dans l'Explorateur Windows / le Finder »: a path of the project only (a window's input is untrusted).
#[tauri::command]
pub async fn reveal_path(core: State<'_, Core>, workspace: WorkspaceId, path: String) -> Result<(), String> {
    let p = confined(&core, workspace, &path)?;
    tauri::async_runtime::spawn_blocking(move || tauri_plugin_opener::reveal_item_in_dir(p))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{path} : {e}"))
}

// ---- Home screen: what each project is, what was found in one, cloning ----------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    path: String,
    /// « Rust · Tauri »: the technologies the detection named (at most two).
    stack: Vec<String>,
    /// Windows this project is open in right now.
    windows: usize,
}

/// The stack and open windows of each recent project, for the home list. Reads manifests only (no process).
#[tauri::command]
pub async fn home_overview(core: State<'_, Core>, paths: Vec<String>) -> Result<Vec<Overview>, String> {
    let mut out = Vec::new();
    for path in paths {
        let root = PathBuf::from(&path);
        let windows = {
            let a = core.app.lock().unwrap();
            a.workspace_by_root(&root).map_or(0, |ws| a.windows_of(ws).len())
        };
        let stack = if root.is_dir() { absinthe_project::detect(core.fs.as_ref(), &root).await.technologies.into_iter().filter(|t| t.id != "compose").take(2).map(|t| t.label).collect() } else { Vec::new() };
        out.push(Overview { path, stack, windows });
    }
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    profile: absinthe_project::ProjectProfile,
    ms: u64,
    /// `None`: the project has no Docker service, so it was not asked.
    docker_running: Option<bool>,
}

/// « Ce que j'ai détecté dans … »: the detection of a project that is not open, and nothing is written in it.
#[tauri::command]
pub async fn home_detect(core: State<'_, Core>, path: String) -> Result<Found, String> {
    let root = PathBuf::from(path);
    if !root.is_dir() {
        return Err(tr!("rs.app.projects.the_folder_no_longer_exists").into());
    }
    let t = std::time::Instant::now();
    let profile = absinthe_project::detect(core.fs.as_ref(), &root).await;
    let ms = t.elapsed().as_millis() as u64;
    let docker_running = if profile.services.is_empty() { None } else { Some(crate::docker::is_running().await) };
    Ok(Found { profile, ms, docker_running })
}

static CLONES: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, tokio_util::sync::CancellationToken>>> = std::sync::LazyLock::new(Default::default);

/// Clones `url` into `parent` (progress as `cloneProgress` events for `id`); the new folder's path.
#[tauri::command]
pub async fn git_clone(core: State<'_, Core>, window: WindowId, id: String, url: String, parent: String) -> Result<String, String> {
    let token = tokio_util::sync::CancellationToken::new();
    CLONES.lock().unwrap().insert(id.clone(), token.clone());
    let (sink, w, i) = (core.sink.clone(), window, id.clone());
    let progress = move |line: String| sink.to_window(&w, absinthe_core::events::CoreEvent::CloneProgress { id: i.clone(), line });
    let out = absinthe_git::clone::clone(&url, Path::new(&parent), None, &token, &progress).await;
    CLONES.lock().unwrap().remove(&id);
    out.map(|p| p.display().to_string())
}

#[tauri::command]
pub fn git_clone_cancel(id: String) {
    if let Some(t) = CLONES.lock().unwrap().get(&id) {
        t.cancel();
    }
}

/// Files asked to be opened (« Ouvrir avec Absinthe », a second launch), waiting for their window's interface.
#[derive(Default)]
pub struct PendingFiles(std::sync::Mutex<std::collections::HashMap<WindowId, Vec<String>>>);

/// The window already showing the project that holds `file`, the closest one first.
fn window_holding(app: &AppHandle, file: &std::path::Path) -> Option<WindowId> {
    let core = app.state::<Core>();
    let a = core.app.lock().unwrap();
    file.ancestors().skip(1).find_map(|dir| a.workspace_by_root(dir)).and_then(|ws| a.windows_of(ws).into_iter().next())
}

/// What the system asks to open: a folder is a project; a file opens in the project that holds it, else its folder
/// becomes the project.
pub async fn open_path(app: AppHandle, path: PathBuf, window: Option<WindowId>, target: Target) -> Result<WindowId, String> {
    let path = dunce::canonicalize(&path).map_err(|e| format!("{} : {e}", path.display()))?;
    if path.is_dir() {
        return open_project(app, path.display().to_string(), window, target).await;
    }
    let holder = match window_holding(&app, &path) {
        Some(w) => w,
        None => {
            let parent = match folder_of(&path) {
                Ok(parent) => parent.display().to_string(),
                Err(why) => {
                    use tauri_plugin_dialog::DialogExt;
                    app.dialog().message(why.clone()).title("Absinthe").show(|_| {});
                    return Err(why);
                }
            };
            open_project(app.clone(), parent, window, target).await?
        }
    };
    app.state::<PendingFiles>().0.lock().unwrap().entry(holder.clone()).or_default().push(path.display().to_string());
    if let Some(w) = app.get_webview_window(&holder.0) {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    let _ = app.emit_to(holder.0.as_str(), "open-files", ());
    Ok(holder)
}

/// The folder that becomes the project of a file opened outside any.
fn folder_of(file: &std::path::Path) -> Result<PathBuf, String> {
    file.parent()
        .filter(|p| p.parent().is_some())
        .map(PathBuf::from)
        .ok_or_else(|| tr!("rs.app.projects.is_at_the_root_of", a0 = file.display()))
}

#[tauri::command]
pub fn take_pending_files(files: tauri::State<'_, PendingFiles>, window: WindowId) -> Vec<String> {
    files.0.lock().unwrap().remove(&window).unwrap_or_default()
}

#[cfg(test)]
mod open_path_tests {
    use std::path::Path;

    #[test]
    fn a_whole_drive_never_becomes_a_project() {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        assert!(super::folder_of(&Path::new(root).join("a.txt")).is_err());
        assert_eq!(super::folder_of(&Path::new(root).join("p").join("a.txt")).unwrap(), Path::new(root).join("p"));
    }
}
