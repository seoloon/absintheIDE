mod chrome;
mod documents;
mod projects;
mod state;
mod watcher;
mod windows;

use std::path::Path;

use absinthe_core::app::{quits_when_no_window, Platform};
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use tauri::{AppHandle, Manager};

use state::Core;

/// What closing a project would lose: (modified documents, terminals with a running process).
pub(crate) fn close_check(app: &AppHandle, ws: WorkspaceId) -> (Vec<String>, Vec<String>) {
    let core = app.state::<Core>();
    let a = core.app.lock().unwrap();
    let Some(w) = a.workspace(ws) else { return (Vec::new(), Vec::new()) };
    let dirty = w
        .docs
        .iter()
        .filter(|d| d.is_dirty())
        .map(|d| d.path.strip_prefix(&w.root).unwrap_or(&d.path).display().to_string())
        .collect();
    // shortcut: terminals (Task 9) extend this.
    (dirty, Vec::new())
}

/// A panel left the project for good (tab closed or project closed): release what it owns.
pub(crate) fn on_panel_closed(app: &AppHandle, ws: WorkspaceId, panel: PanelInfo) {
    if let PanelKind::Editor { doc, .. } = panel.kind {
        let core = app.state::<Core>();
        let mut a = core.app.lock().unwrap();
        if let Some(w) = a.workspace_mut(ws) {
            // The document lives as long as one editor shows it.
            let still_shown = w.registry.panels().any(|(p, _)| matches!(p.kind, PanelKind::Editor { doc: d, .. } if d == doc));
            if !still_shown {
                w.docs.close(doc);
            }
        }
    }
}

/// Re-opens a saved editor panel. Documents arrive in Task 7.
pub(crate) async fn restore_editor(app: &AppHandle, ws: WorkspaceId, path: &Path) -> Option<PanelKind> {
    let doc = documents::open_doc(&app.state::<Core>(), ws, path).await.ok()?;
    Some(PanelKind::Editor { doc, path: path.display().to_string() })
}

/// Re-creates a saved terminal panel with a fresh shell. Terminals arrive in Task 9.
pub(crate) fn restore_terminal(_app: &AppHandle, _ws: WorkspaceId, _root: &Path) -> Option<PanelKind> {
    None
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Must be registered first: a second launch forwards its arguments here, then exits.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(path) = argv.get(1).cloned() {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = projects::open_project(app, path, None, projects::Target::NewWindow).await {
                        eprintln!("open from second instance failed: {e}");
                    }
                });
            } else if let Some(w) = app.webview_windows().values().next() {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(chrome::TrafficLights::default())
        .manage(watcher::Watchers::default())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(Core::new(app.handle().clone(), data_dir));
            let core = app.state::<Core>();
            core.app.lock().unwrap().register_window(WindowId("home".into()), None);
            // `absinthe <dossier>` opens that project at startup.
            if let Some(path) = std::env::args().nth(1) {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = projects::open_project(handle, path, Some(WindowId("home".into())), projects::Target::ThisWindow).await;
                });
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            windows::on_window_event(w, e);
            match e {
                tauri::WindowEvent::Resized(_)
                | tauri::WindowEvent::ScaleFactorChanged { .. }
                | tauri::WindowEvent::Focused(_)
                | tauri::WindowEvent::ThemeChanged(_) => chrome::reapply(w, &w.state::<chrome::TrafficLights>()),
                tauri::WindowEvent::Destroyed => chrome::forget(w.label(), &w.state::<chrome::TrafficLights>()),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            chrome::position_traffic_lights,
            windows::list_panels,
            windows::add_panel,
            windows::close_panel,
            windows::move_panel,
            windows::new_window,
            windows::sibling_windows,
            windows::save_window_dock,
            windows::window_info,
            windows::begin_panel_drag,
            windows::drop_panel_here,
            windows::end_panel_drag_outside,
            projects::recent_projects,
            projects::open_project,
            projects::close_workspace,
            projects::list_dir,
            projects::create_file,
            projects::create_dir,
            projects::rename_path,
            projects::delete_path,
            documents::open_file,
            documents::open_document,
            documents::push_updates,
            documents::pull_updates,
            documents::save_document,
            documents::resolve_conflict,
            documents::panel_close_risk,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| match event {
        // Closing the last window: Windows quits, macOS keeps running (Dock icon reopens a window).
        tauri::RunEvent::ExitRequested { code: None, api, .. } if !quits_when_no_window(Platform::current()) => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { has_visible_windows: false, .. } => {
            let _ = windows::create_window(app, windows::NewWindow { workspace: None, bounds: None, maximized: false, at: None });
        }
        _ => {
            let _ = app;
        }
    });
}
