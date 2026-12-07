//! Native windows: creation and placement, panels, cross-window moves, lifecycle, layout saving.
use absinthe_i18n::tr;
use std::path::Path;
use std::time::Duration;

use absinthe_core::app::CloseOutcome;
use absinthe_core::events::CoreEvent;
use absinthe_core::geometry::{clamp_to_monitors, cursor_over, drag_end, Bounds, DragEnd, WinRect};
use absinthe_core::ids::{PanelId, WindowId, WorkspaceId};
use absinthe_core::persist::{SavedPanel, SavedPanelKind, WindowLayout, WorkspaceLayout, LAYOUT_VERSION};
use absinthe_core::registry::{DiffSide, DropTarget, PanelInfo, PanelKind};
use serde::Serialize;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Position, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};

use crate::state::Core;

/// macOS compares and places windows in global logical points, Windows in physical pixels (ADR 0004).
const LOGICAL_SPACE: bool = cfg!(target_os = "macos");

pub fn window_bounds(w: &WebviewWindow) -> Option<Bounds> {
    let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
    if LOGICAL_SPACE {
        let scale = w.scale_factor().ok()?;
        let (p, s) = (p.to_logical::<f64>(scale), s.to_logical::<f64>(scale));
        Some(Bounds { x: p.x, y: p.y, w: s.width, h: s.height })
    } else {
        Some(Bounds { x: p.x as f64, y: p.y as f64, w: s.width as f64, h: s.height as f64 })
    }
}

fn monitors(app: &AppHandle) -> (Vec<Bounds>, usize) {
    let all = app.available_monitors().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten();
    let to_bounds = |m: &tauri::Monitor| {
        let (p, s) = (m.position(), m.size());
        if LOGICAL_SPACE {
            let (p, s) = (p.to_logical::<f64>(m.scale_factor()), s.to_logical::<f64>(m.scale_factor()));
            Bounds { x: p.x, y: p.y, w: s.width, h: s.height }
        } else {
            Bounds { x: p.x as f64, y: p.y as f64, w: s.width as f64, h: s.height as f64 }
        }
    };
    let idx = primary.and_then(|pm| all.iter().position(|m| m.position() == pm.position())).unwrap_or(0);
    (all.iter().map(to_bounds).collect(), idx)
}

/// Position first: the window then sits on its target monitor, so the size is taken at that monitor's scale
/// (sizing first on another monitor's DPI distorts it).
fn apply_bounds(w: &WebviewWindow, b: Bounds) {
    if LOGICAL_SPACE {
        let _ = w.set_position(LogicalPosition::new(b.x, b.y));
        let _ = w.set_size(LogicalSize::new(b.w, b.h));
    } else {
        let _ = w.set_position(PhysicalPosition::new(b.x as i32, b.y as i32));
        let _ = w.set_size(PhysicalSize::new(b.w as u32, b.h as u32));
    }
}

/// Smallest usable window (logical px); keep in sync with `minWidth`/`minHeight` of `home` in tauri.conf.json.
pub const MIN_SIZE: (f64, f64) = (720.0, 480.0);

pub struct NewWindow {
    pub workspace: Option<WorkspaceId>,
    pub bounds: Option<Bounds>,
    pub maximized: bool,
    pub at: Option<Position>,
}

/// Creates a window hidden, places it (restored bounds clamped to present monitors, or `at`), then shows it.
pub fn create_window(app: &AppHandle, opts: NewWindow) -> Result<WindowId, String> {
    let core = app.state::<Core>();
    let (label, title) = {
        let mut a = core.app.lock().unwrap();
        let label = a.new_window_id();
        a.register_window(label.clone(), opts.workspace);
        let name = opts.workspace.and_then(|ws| a.workspace(ws).map(|w| w.name.clone()));
        (label, name.map_or("Absinthe".to_string(), |n| format!("{n} — Absinthe")))
    };
    let b = WebviewWindowBuilder::new(app, &label.0, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(1280.0, 720.0)
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        .visible(false)
        // WebView2's browser keys (F5/Ctrl+R reload, Ctrl+P print, find bar…) would otherwise act where the
        // page does not take the key, e.g. reloading the whole UI. Editing keys (copy, paste…) stay.
        .browser_accelerator_keys(false)
        .disable_drag_drop_handler()
        // « Coller » in the menus reads the clipboard (no permission prompt).
        .enable_clipboard_access();
    #[cfg(target_os = "macos")]
    let b = b.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let b = b.decorations(false);
    let w = match b.build() {
        Ok(w) => w,
        Err(e) => {
            core.app.lock().unwrap().forget_window(&label);
            return Err(e.to_string());
        }
    };
    if let Some(bounds) = opts.bounds {
        let (mons, primary) = monitors(app);
        apply_bounds(&w, clamp_to_monitors(bounds, &mons, primary));
    }
    if let Some(at) = opts.at {
        let _ = w.set_position(at);
    }
    if opts.maximized {
        let _ = w.maximize();
    }
    let _ = w.show();
    let _ = w.set_focus();
    Ok(label)
}

pub fn switch_language(core: &Core, setting: &str) {
    let mut a = core.app.lock().unwrap();
    // Only the titles `panel_title` gave: a task's terminal keeps its name.
    let default: std::collections::HashSet<_> =
        a.workspaces().flat_map(|w| w.registry.panels()).filter(|(i, _)| i.title == panel_title(&i.kind)).map(|(i, _)| i.id.clone()).collect();
    absinthe_i18n::set_language(setting);
    for registry in a.registries_mut() {
        registry.retitle(|i| default.contains(&i.id).then(|| panel_title(&i.kind)));
    }
}

pub fn panel_title(kind: &PanelKind) -> String {
    match kind {
        PanelKind::Editor { path, .. } => Path::new(path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned()),
        PanelKind::Terminal { .. } => absinthe_core::terminal::default_shell_name(),
        PanelKind::Files => tr!("rs.panel.explorer").into(),
        PanelKind::Welcome => tr!("rs.panel.welcome").into(),
        PanelKind::Settings => tr!("rs.app.windows.settings").into(),
        PanelKind::Problems => tr!("rs.app.windows.problems").into(),
        PanelKind::Output => tr!("rs.panel.output").into(),
        PanelKind::Plugin { title, .. } => title.clone(),
        PanelKind::Cargo => "Cargo".into(),
        PanelKind::Routes => "Routes".into(),
        PanelKind::Debug => tr!("rs.app.windows.debug").into(),
        PanelKind::DebugConsole => tr!("rs.app.windows.debug_console").into(),
        PanelKind::Git => "Git".into(),
        PanelKind::History => tr!("rs.panel.history").into(),
        PanelKind::Search => tr!("rs.panel.search").into(),
        PanelKind::Dependencies => tr!("rs.app.windows.dependencies").into(),
        PanelKind::Docker => "Docker".into(),
        PanelKind::DbExplorer => tr!("rs.app.windows.databases").into(),
        PanelKind::SqlConsole { .. } => tr!("rs.panel.sql_console").into(),
        PanelKind::AgentConversation => "Agents".into(),
        PanelKind::AgentSessions => "Sessions".into(),
        PanelKind::AgentSettings => tr!("rs.app.windows.session_settings").into(),
        PanelKind::MarkdownPreview { path, .. } => {
            tr!("rs.app.windows.preview", a0 = Path::new(path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned()))
        }
        PanelKind::Diff { right, .. } => {
            let path = match right {
                DiffSide::Rev { path, .. } | DiffSide::Worktree { path, .. } | DiffSide::File { path } | DiffSide::Agent { path, .. } => path.as_str(),
                DiffSide::Text { label, .. } => label.as_str(),
            };
            format!("Diff · {}", path.rsplit(['/', '\\']).next().unwrap_or(path))
        }
    }
}

/// Registers a panel in `window` (of `ws`) and tells that window to show it.
pub fn add_panel_to(core: &Core, ws: WorkspaceId, window: &WindowId, id: Option<PanelId>, kind: PanelKind) -> Result<PanelInfo, String> {
    add_panel_at(core, ws, window, id, kind, None)
}

/// Same, with a placement hint (`group_id: None` = relative to the whole window).
pub fn add_panel_at(core: &Core, ws: WorkspaceId, window: &WindowId, id: Option<PanelId>, kind: PanelKind, drop: Option<DropTarget>) -> Result<PanelInfo, String> {
    let title = panel_title(&kind);
    add_titled_panel(core, ws, window, id, kind, drop, title)
}

/// Same, with its own tab title (a task's terminal: the task's name).
pub fn add_titled_panel(core: &Core, ws: WorkspaceId, window: &WindowId, id: Option<PanelId>, kind: PanelKind, drop: Option<DropTarget>, title: String) -> Result<PanelInfo, String> {
    let info = {
        let mut a = core.app.lock().unwrap();
        let id = id.unwrap_or_else(|| a.new_panel_id());
        let info = PanelInfo { id, title, kind };
        let shown = a.workspace_mut(ws).ok_or(tr!("rs.app.windows.project_closed"))?.registry.add(info.clone(), window);
        if shown != info {
            return Ok(shown); // the window already has this one-per-window panel
        }
        info
    };
    core.sink.to_window(window, CoreEvent::PanelAdded { panel: info.clone(), drop });
    Ok(info)
}

fn ws_of(core: &Core, window: &WindowId) -> Result<WorkspaceId, String> {
    core.app.lock().unwrap().workspace_of(window).ok_or_else(|| tr!("rs.app.windows.window_has_no_project", window = window))
}

// ---- Layout saving -----------------------------------------------------------------------------

/// In-memory snapshot of a project's windows (cheap: no disk I/O).
/// Native window getters run only after the Core locks are released: off the main thread they wait for
/// the event loop, whose window events take `core.app` (deadlock otherwise).
pub fn snapshot_layout(app: &AppHandle, ws: WorkspaceId) -> Option<(std::path::PathBuf, WorkspaceLayout)> {
    let core = app.state::<Core>();
    let (root, windows) = {
        let a = core.app.lock().unwrap();
        let w = a.workspace(ws)?;
        let docks = core.docks.lock().unwrap();
        let windows: Vec<(WindowId, Vec<SavedPanel>, serde_json::Value)> = a
            .windows_of(ws)
            .into_iter()
            .map(|label| {
                let panels = w
                    .registry
                    .panels_in(&label)
                    .into_iter()
                    .filter_map(|p| {
                        let kind = match p.kind {
                            PanelKind::Editor { path, .. } => {
                                let rel = Path::new(&path).strip_prefix(&w.root).ok()?.to_string_lossy().replace('\\', "/");
                                SavedPanelKind::Editor { path: rel }
                            }
                            PanelKind::Terminal { .. } => SavedPanelKind::Terminal,
                            PanelKind::Files => SavedPanelKind::Files,
                            PanelKind::Welcome => SavedPanelKind::Welcome,
                            PanelKind::Settings => SavedPanelKind::Settings,
                            PanelKind::Problems => SavedPanelKind::Problems,
                            PanelKind::Output => SavedPanelKind::Output,
                            PanelKind::Plugin { plugin, panel, title } => SavedPanelKind::Plugin { plugin: plugin.clone(), panel: panel.clone(), title: title.clone() },
                            PanelKind::Cargo => SavedPanelKind::Cargo,
                            PanelKind::Routes => SavedPanelKind::Routes,
                            PanelKind::Debug => SavedPanelKind::Debug,
                            PanelKind::DebugConsole => SavedPanelKind::DebugConsole,
                            PanelKind::Git => SavedPanelKind::Git,
                            PanelKind::History => SavedPanelKind::History,
                            PanelKind::Search => SavedPanelKind::Search,
                            PanelKind::Dependencies => SavedPanelKind::Dependencies,
                            PanelKind::Docker => SavedPanelKind::Docker,
                            PanelKind::DbExplorer => SavedPanelKind::DbExplorer,
                            PanelKind::SqlConsole { console } => SavedPanelKind::SqlConsole { console: console.clone() },
                            PanelKind::AgentConversation => SavedPanelKind::AgentConversation,
                            PanelKind::AgentSessions => SavedPanelKind::AgentSessions,
                            PanelKind::AgentSettings => SavedPanelKind::AgentSettings,
                            PanelKind::MarkdownPreview { path, .. } => {
                                let rel = Path::new(&path).strip_prefix(&w.root).ok()?.to_string_lossy().replace('\\', "/");
                                SavedPanelKind::MarkdownPreview { path: rel }
                            }
                            PanelKind::Diff { left, right } => SavedPanelKind::Diff { left: saved_side(left, &w.root)?, right: saved_side(right, &w.root)? },
                        };
                        Some(SavedPanel { id: p.id.0, kind })
                    })
                    .collect();
                let dock = docks.get(&label).cloned().unwrap_or(serde_json::Value::Null);
                (label, panels, dock)
            })
            .collect();
        (w.root.clone(), windows)
    };
    let windows = windows
        .into_iter()
        .map(|(label, panels, dock)| {
            let native = app.get_webview_window(&label.0);
            WindowLayout {
                bounds: native.as_ref().and_then(window_bounds),
                maximized: native.as_ref().and_then(|n| n.is_maximized().ok()).unwrap_or(false),
                dock,
                panels,
            }
        })
        .collect();
    Some((root, WorkspaceLayout { version: LAYOUT_VERSION, windows }))
}

/// A diff side as saved: no document id, paths inside the project relative to it; a text side is not saved.
fn saved_side(side: DiffSide, root: &Path) -> Option<DiffSide> {
    let rel = |path: String| Path::new(&path).strip_prefix(root).map_or(path.clone(), |r| r.to_string_lossy().replace('\\', "/"));
    match side {
        DiffSide::Worktree { path, .. } => Some(DiffSide::Worktree { path: rel(path), doc: None }),
        DiffSide::File { path } => Some(DiffSide::File { path: rel(path) }),
        DiffSide::Text { .. } | DiffSide::Agent { .. } => None,
        rev @ DiffSide::Rev { .. } => Some(rev),
    }
}

fn write_layout(app: &AppHandle, ws: WorkspaceId) {
    let Some((root, layout)) = snapshot_layout(app, ws) else { return };
    let store = app.state::<Core>().store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = store.save_layout(&root, &layout) {
            tracing::warn!("layout not saved for {}: {e}", root.display());
        }
    });
}

/// Saves the project's layout ~0.8 s after the last change.
pub fn schedule_save(app: &AppHandle, ws: WorkspaceId) {
    let core = app.state::<Core>();
    if !core.save_pending.lock().unwrap().insert(ws) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(800)).await;
        app.state::<Core>().save_pending.lock().unwrap().remove(&ws);
        write_layout(&app, ws);
    });
}

// ---- Commands ------------------------------------------------------------------------------------

#[tauri::command]
pub async fn list_panels(core: State<'_, Core>, window: WindowId) -> Result<Vec<PanelInfo>, String> {
    let ws = ws_of(&core, &window)?;
    let a = core.app.lock().unwrap();
    Ok(a.workspace(ws).map(|w| w.registry.panels_in(&window)).unwrap_or_default())
}

#[tauri::command]
pub async fn add_panel(app: AppHandle, core: State<'_, Core>, window: WindowId, kind: PanelKind, drop: Option<DropTarget>) -> Result<PanelInfo, String> {
    let ws = ws_of(&core, &window)?;
    let info = add_panel_at(&core, ws, &window, None, kind, drop)?;
    schedule_save(&app, ws);
    Ok(info)
}

/// The user closed the tab. Resources owned by the panel are released by `on_panel_closed`.
#[tauri::command]
pub async fn close_panel(app: AppHandle, core: State<'_, Core>, window: WindowId, id: PanelId) -> Result<(), String> {
    let ws = ws_of(&core, &window)?;
    let removed = core.app.lock().unwrap().workspace_mut(ws).and_then(|w| w.registry.remove(&id));
    if let Some(p) = removed {
        crate::on_panel_closed(&app, ws, p);
    }
    schedule_save(&app, ws);
    Ok(())
}

pub fn do_move(app: &AppHandle, ws: WorkspaceId, id: &PanelId, to: &WindowId, drop: Option<DropTarget>) -> Result<(), String> {
    let core = app.state::<Core>();
    let (moved, info, siblings) = {
        let mut a = core.app.lock().unwrap();
        if a.workspace_of(to) != Some(ws) {
            return Err(tr!("rs.app.windows.this_panel_belongs_to_another").into());
        }
        let siblings = a.windows_of(ws).len();
        let w = a.workspace_mut(ws).ok_or(tr!("rs.app.windows.project_closed"))?;
        let moved = w.registry.move_to(id, to)?;
        // `to` already had a panel of this one-per-window kind: the moved one was closed, that one is shown instead.
        let shown = moved.kept.clone().unwrap_or_else(|| id.clone());
        let info = w.registry.info(&shown).cloned().ok_or("panneau disparu")?;
        (moved, info, siblings)
    };
    if moved.from == *to {
        return Ok(());
    }
    core.sink.to_window(&moved.from, CoreEvent::PanelRemoved { id: id.clone() });
    // The window activates the panel it receives (or the one it already had).
    core.sink.to_window(to, CoreEvent::PanelAdded { panel: info, drop });
    if moved.kept.is_some()
        && let Some(w) = app.get_webview_window(&to.0)
    {
        let _ = w.set_focus();
    }
    if moved.source_now_empty
        && siblings > 1
        && let Some(w) = app.get_webview_window(&moved.from.0)
    {
        let _ = w.destroy();
    }
    schedule_save(app, ws);
    Ok(())
}

#[tauri::command]
pub async fn move_panel(app: AppHandle, core: State<'_, Core>, id: PanelId, from: WindowId, to: WindowId, drop: Option<DropTarget>) -> Result<(), String> {
    let ws = ws_of(&core, &from)?;
    do_move(&app, ws, &id, &to, drop)
}

/// New window of the same project; with a welcome panel unless `welcome` is false (a panel is about to move in).
#[tauri::command]
pub async fn new_window(app: AppHandle, core: State<'_, Core>, window: WindowId, welcome: Option<bool>) -> Result<WindowId, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window);
    let label = create_window(&app, NewWindow { workspace: ws, bounds: None, maximized: false, at: None })?;
    if let Some(ws) = ws
        && welcome.unwrap_or(true)
    {
        add_panel_to(&core, ws, &label, None, PanelKind::Welcome)?;
        schedule_save(&app, ws);
    }
    Ok(label)
}

/// The home window (project picker, as at launch): focuses an open window without project, else creates one.
#[tauri::command]
pub async fn open_home_window(app: AppHandle, core: State<'_, Core>) -> Result<WindowId, String> {
    let existing = {
        let a = core.app.lock().unwrap();
        a.windows().into_iter().find(|w| a.workspace_of(w).is_none())
    };
    if let Some(w) = existing.as_ref().and_then(|w| app.get_webview_window(&w.0)) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(existing.unwrap());
    }
    create_window(&app, NewWindow { workspace: None, bounds: None, maximized: false, at: None })
}

/// Other windows of the same project (targets of "Envoyer vers la fenêtre…").
#[tauri::command]
pub async fn sibling_windows(core: State<'_, Core>, window: WindowId) -> Result<Vec<WindowId>, String> {
    let ws = ws_of(&core, &window)?;
    Ok(core.app.lock().unwrap().windows_of(ws).into_iter().filter(|w| *w != window).collect())
}

#[tauri::command]
pub async fn save_window_dock(app: AppHandle, core: State<'_, Core>, window: WindowId, dock: serde_json::Value) -> Result<(), String> {
    core.docks.lock().unwrap().insert(window.clone(), dock);
    let ws = core.app.lock().unwrap().workspace_of(&window);
    if let Some(ws) = ws {
        schedule_save(&app, ws);
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    id: WorkspaceId,
    name: String,
    root: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    label: WindowId,
    workspace: Option<WorkspaceInfo>,
    /// Saved dockview layout to restore, when its panels still exist.
    dock: Option<serde_json::Value>,
}

#[tauri::command]
pub async fn window_info(core: State<'_, Core>, window: WindowId) -> Result<WindowInfo, String> {
    let a = core.app.lock().unwrap();
    let workspace = a.workspace_of(&window).and_then(|id| a.workspace(id)).map(|w| WorkspaceInfo {
        id: w.id,
        name: w.name.clone(),
        root: w.root.display().to_string(),
    });
    let dock = core.docks.lock().unwrap().get(&window).cloned().filter(|d| !d.is_null());
    Ok(WindowInfo { label: window, workspace, dock })
}

// ---- Cross-window drag and drop (approach A, ADR 0004) -----------------------------------------

#[tauri::command]
pub async fn begin_panel_drag(core: State<'_, Core>, window: WindowId, id: PanelId) -> Result<(), String> {
    let ws = ws_of(&core, &window)?;
    if let Some(w) = core.app.lock().unwrap().workspace_mut(ws) {
        w.registry.begin_drag(&id);
    }
    Ok(())
}

/// Target window accepted a drop. A panel of another project is never taken (its drag is left alone).
#[tauri::command]
pub async fn drop_panel_here(app: AppHandle, core: State<'_, Core>, window: WindowId, drop: DropTarget) -> Result<(), String> {
    let ws = ws_of(&core, &window)?;
    let id = core.app.lock().unwrap().workspace_mut(ws).and_then(|w| w.registry.end_drag());
    match id {
        Some(id) => do_move(&app, ws, &id, &window, Some(drop)),
        None => Ok(()),
    }
}

#[cfg(windows)]
fn left_button_down() -> bool {
    // SAFETY: plain Win32 query, no pointers.
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01) as u16 & 0x8000 != 0 }
}

#[cfg(target_os = "macos")]
fn left_button_down() -> bool {
    objc2_app_kit::NSEvent::pressedMouseButtons() & 1 != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
fn left_button_down() -> bool {
    false // shortcut: Linux not validated yet.
}

/// Source window's `dragend` (fires alike for a drop, a drop on the desktop and Esc).
#[tauri::command]
pub async fn end_panel_drag_outside(app: AppHandle, core: State<'_, Core>, window: WindowId, id: PanelId) -> Result<Option<WindowId>, String> {
    let ws = ws_of(&core, &window)?;
    let cursor = app.cursor_position().map_err(|e| e.to_string())?;
    let primary_scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    let wins: Vec<WinRect> = app
        .webview_windows()
        .values()
        .filter_map(|w| {
            let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
            Some(WinRect { x: p.x as f64, y: p.y as f64, w: s.width as f64, h: s.height as f64, scale: w.scale_factor().ok()? })
        })
        .collect();
    let over = cursor_over((cursor.x, cursor.y), primary_scale, &wins, LOGICAL_SPACE);
    {
        // Decide and consume under one lock, so a concurrent drop_panel_here can't move it twice.
        let mut a = core.app.lock().unwrap();
        let Some(reg) = a.workspace_mut(ws).map(|w| &mut w.registry) else { return Ok(None) };
        match drag_end(reg.drag() == Some(&id), over, left_button_down()) {
            DragEnd::Ignore | DragEnd::LeaveForDrop => return Ok(None),
            DragEnd::Cancel => {
                reg.end_drag();
                return Ok(None);
            }
            DragEnd::Detach => {
                reg.end_drag();
            }
        }
    }
    let at = if LOGICAL_SPACE {
        Position::Logical(LogicalPosition::new(cursor.x / primary_scale - 120.0, cursor.y / primary_scale - 20.0))
    } else {
        Position::Physical(PhysicalPosition::new(cursor.x as i32 - 120, cursor.y as i32 - 20))
    };
    let label = create_window(&app, NewWindow { workspace: Some(ws), bounds: None, maximized: false, at: Some(at) })?;
    do_move(&app, ws, &id, &label, None)?;
    Ok(Some(label))
}

// ---- Lifecycle -------------------------------------------------------------------------------------

pub fn on_window_event(w: &Window, e: &WindowEvent) {
    let app = w.app_handle();
    let core = app.state::<Core>();
    let label = WindowId(w.label().to_string());
    match e {
        WindowEvent::Focused(true) => core.app.lock().unwrap().focus(&label),
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            let ws = core.app.lock().unwrap().workspace_of(&label);
            if let Some(ws) = ws {
                schedule_save(app, ws);
            }
        }
        WindowEvent::CloseRequested { api, .. } => {
            let outcome = core.app.lock().unwrap().on_window_close(&label);
            match outcome {
                CloseOutcome::MovePanelsTo(to) => {
                    let ws = core.app.lock().unwrap().workspace_of(&label);
                    if let Some(ws) = ws {
                        let moved = core.app.lock().unwrap().workspace_mut(ws).map(|x| x.registry.close_window(&label, &to)).unwrap_or_default();
                        for p in moved {
                            core.sink.to_window(&to, CoreEvent::PanelAdded { panel: p, drop: None });
                        }
                        core.docks.lock().unwrap().remove(&label);
                        schedule_save(app, ws);
                    }
                }
                CloseOutcome::CloseWorkspace(ws) => {
                    // The check reads the process table: never on the main thread. The window closes
                    // (with the project) once it is known to lose nothing, or after the user confirms.
                    api.prevent_close();
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let (dirty, running) = crate::close_check(&app, &[ws]).await;
                        if dirty.is_empty() && running.is_empty() {
                            crate::projects::close_workspace_now(&app, ws, None);
                        } else {
                            app.state::<Core>().sink.to_window(&label, CoreEvent::ConfirmClose { workspace: Some(ws), dirty, running });
                        }
                    });
                }
                CloseOutcome::CloseWindowOnly => {}
            }
        }
        WindowEvent::Destroyed => {
            core.lsp.client_gone(&label);
            app.state::<crate::plugins::Plugins>().window_gone(&label.0);
            core.app.lock().unwrap().forget_window(&label);
            core.docks.lock().unwrap().remove(&label);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_is_saved_without_documents_or_clipboard() {
        let root = Path::new("/p");
        let worktree = DiffSide::Worktree { path: "/p/src/a.rs".into(), doc: Some(absinthe_core::ids::DocId(3)) };
        assert_eq!(saved_side(worktree, root), Some(DiffSide::Worktree { path: "src/a.rs".into(), doc: None }));
        assert_eq!(saved_side(DiffSide::File { path: "/elsewhere/b.rs".into() }, root), Some(DiffSide::File { path: "/elsewhere/b.rs".into() }));
        let rev = DiffSide::Rev { rev: ":2".into(), path: "src/a.rs".into() };
        assert_eq!(saved_side(rev.clone(), root), Some(rev));
        // The clipboard is never written to disk: the panel is not saved.
        assert_eq!(saved_side(DiffSide::Text { label: "Presse-papiers".into(), text: "secret".into() }, root), None);
    }
}
