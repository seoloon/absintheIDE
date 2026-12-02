mod chrome;
mod documents;
mod lsp;
mod perf;
mod projects;
mod quit;
mod settings;
mod state;
mod status;
mod terminals;
mod watcher;
mod windows;

use std::path::Path;

use absinthe_core::app::{quits_when_no_window, Platform};
use absinthe_core::ids::{TermId, WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use tauri::{AppHandle, Manager};

use state::Core;

/// What closing projects `wss` would lose: (modified documents, terminals with a running process).
/// Names are prefixed with the project when there are several. The process table is read once, in a
/// blocking task, with no Core lock held.
pub(crate) async fn close_check(app: &AppHandle, wss: &[WorkspaceId]) -> (Vec<String>, Vec<String>) {
    let core = app.state::<Core>();
    let (dirty, terms) = {
        let a = core.app.lock().unwrap();
        let (mut dirty, mut terms) = (Vec::new(), Vec::new());
        for w in wss.iter().filter_map(|ws| a.workspace(*ws)) {
            let prefix = if wss.len() > 1 { format!("{} : ", w.name) } else { String::new() };
            dirty.extend(
                w.docs
                    .iter()
                    .filter(|d| d.is_dirty())
                    .map(|d| format!("{prefix}{}", d.path.strip_prefix(&w.root).unwrap_or(&d.path).display())),
            );
            terms.extend(w.registry.panels().filter_map(|(p, _)| match p.kind {
                PanelKind::Terminal { term_id } => Some((term_id, format!("{prefix}{}", p.title))),
                _ => None,
            }));
        }
        (dirty, terms)
    };
    if terms.is_empty() {
        return (dirty, Vec::new());
    }
    let (handle, ids): (AppHandle, Vec<TermId>) = (app.clone(), terms.iter().map(|(id, _)| *id).collect());
    let busy = tauri::async_runtime::spawn_blocking(move || handle.state::<Terminals>().running_children(&ids)).await.unwrap_or_default();
    (dirty, terms.into_iter().filter(|(id, _)| busy.contains(id)).map(|(_, t)| t).collect())
}

/// A panel left the project for good (tab closed or project closed): release what it owns.
pub(crate) fn on_panel_closed(app: &AppHandle, ws: WorkspaceId, panel: PanelInfo) {
    if let PanelKind::Terminal { term_id } = panel.kind {
        // Killing the PTY can block (ClosePseudoConsole): never on the caller's thread.
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || app.state::<absinthe_core::terminal::Terminals>().kill(term_id));
    }
    if let PanelKind::Editor { doc, .. } | PanelKind::MarkdownPreview { doc, .. } = panel.kind {
        let core = app.state::<Core>();
        let mut a = core.app.lock().unwrap();
        if let Some(w) = a.workspace_mut(ws) {
            // The document lives as long as one editor shows it.
            let still_shown = w
                .registry
                .panels()
                .any(|(p, _)| matches!(p.kind, PanelKind::Editor { doc: d, .. } | PanelKind::MarkdownPreview { doc: d, .. } if d == doc));
            if !still_shown && let Some(path) = w.docs.get(doc).map(|d| d.path.clone()) {
                w.docs.close(doc);
                lsp::closed(&core, ws, doc, &path);
            }
        }
    }
}

/// Re-opens a saved editor panel. Documents arrive in Task 7.
pub(crate) async fn restore_editor(app: &AppHandle, ws: WorkspaceId, path: &Path) -> Option<PanelKind> {
    let doc = documents::open_doc(&app.state::<Core>(), ws, path).await.ok()?;
    Some(PanelKind::Editor { doc, path: path.display().to_string() })
}

/// Re-opens a saved Markdown preview.
pub(crate) async fn restore_preview(app: &AppHandle, ws: WorkspaceId, path: &Path) -> Option<PanelKind> {
    let doc = documents::open_doc(&app.state::<Core>(), ws, path).await.ok()?;
    Some(PanelKind::MarkdownPreview { doc, path: path.display().to_string() })
}

/// Re-creates a saved terminal panel with a fresh shell. Terminals arrive in Task 9.
pub(crate) fn restore_terminal(app: &AppHandle, _ws: WorkspaceId, root: &Path) -> Option<PanelKind> {
    let term_id = app.state::<absinthe_core::terminal::Terminals>().spawn(root, 80, 24).ok()?;
    Some(PanelKind::Terminal { term_id })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    perf::START.get_or_init(std::time::Instant::now);
    let builder = tauri::Builder::default()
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
        .plugin(tauri_plugin_opener::init())
        .manage(chrome::TrafficLights::default())
        .manage(watcher::Watchers::default())
        .manage(absinthe_core::terminal::Terminals::default())
        // Fires only for the macOS app menu (no menu elsewhere).
        .on_menu_event(|app, e| {
            if e.id() == quit::QUIT_ID {
                quit::request_quit(app);
            }
        });
    // Replaces Tauri's default macOS menu, whose Quit (`terminate:`) skips every unsaved-work check.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(quit::app_menu);
    let app = builder
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let config_dir = lsp::config_dir(app.path().app_config_dir()?);
            app.manage(Core::new(app.handle().clone(), data_dir, &config_dir));
            let core = app.state::<Core>();
            core.app.lock().unwrap().register_window(WindowId("home".into()), None);
            // shortcut: a dialog until the « Sortie » panel exists (Phase 2, Task 5), which will show it there.
            if let Some(error) = &core.lsp_config_error {
                use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                let text = format!("{} est ignoré (réglages par défaut utilisés) :
{error}", config_dir.join("languages.toml").display());
                app.dialog().message(text).title("Serveurs de langage").kind(MessageDialogKind::Warning).show(|_| {});
            }
            // `absinthe <dossier>` opens that project at startup.
            if let Some(path) = std::env::args().nth(1) {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(w) = projects::open_project(handle.clone(), path, Some(WindowId("home".into())), projects::Target::ThisWindow).await {
                        perf::scenario(handle, w).await;
                    }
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
            windows::open_home_window,
            windows::sibling_windows,
            windows::save_window_dock,
            windows::window_info,
            windows::begin_panel_drag,
            windows::drop_panel_here,
            windows::end_panel_drag_outside,
            projects::recent_projects,
            projects::open_project,
            projects::close_workspace,
            projects::close_project,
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
            lsp::lsp_send,
            lsp::lsp_diagnostics,
            lsp::lsp_lines,
            terminals::open_terminal,
            terminals::attach_terminal,
            terminals::write_terminal,
            terminals::resize_terminal,
            terminals::ack_terminal,
            terminals::terminal_bytes,
            status::window_status,
            status::app_memory,
            status::perf_mode,
            perf::mark_interactive,
            settings::get_settings,
            settings::set_settings,
            quit::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| match event {
        // Closing the last window: Windows quits, macOS keeps running (Dock icon reopens a window).
        tauri::RunEvent::ExitRequested { code: None, api, .. } => {
            api.prevent_exit();
            // Windows: the last window closed. Language servers are stopped first (they would outlive the app).
            if quits_when_no_window(Platform::current()) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    app.state::<Core>().lsp.shutdown_all().await;
                    app.exit(0);
                });
            }
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { has_visible_windows: false, .. } => {
            let _ = windows::create_window(app, windows::NewWindow { workspace: None, bounds: None, maximized: false, at: None });
        }
        _ => {
            let _ = app;
        }
    });
}
