//! Quitting the whole app (macOS Cmd+Q) with the same safeguards as closing a project: nothing modified
//! or running is lost without the user's consent, and every project's layout is saved.
use absinthe_i18n::tr;
use absinthe_core::events::CoreEvent;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder, WINDOW_SUBMENU_ID};
use tauri::{AppHandle, Manager, Runtime};

use crate::state::Core;
use crate::windows::snapshot_layout;

pub const QUIT_ID: &str = "absinthe-quit";

/// macOS application menu. Quit is an ordinary item: the predefined one sends `terminate:`, which exits
/// without any event the app could stop. The Edit menu keeps copy/paste/undo working in text fields.
/// There is no "Close Window" item: Cmd+W reaches the page, where it closes the active tab.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn app_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let name = app.package_info().name.clone();
    let quit = MenuItemBuilder::with_id(QUIT_ID, tr!("rs.menu.quit", name = name)).accelerator("CmdOrCtrl+Q").build(app)?;
    let app_menu = SubmenuBuilder::new(app, &name)
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, tr!("rs.app.quit.edit")).undo().redo().separator().cut().copy().paste().select_all().build()?;
    let view = SubmenuBuilder::new(app, tr!("rs.app.quit.view")).fullscreen().build()?;
    let window = SubmenuBuilder::new(app, tr!("rs.app.quit.window")).id(WINDOW_SUBMENU_ID).minimize().maximize().build()?;
    MenuBuilder::new(app).items(&[&app_menu, &edit, &view, &window]).build()
}

/// The user asked to quit: quits at once when nothing would be lost, otherwise asks in the last focused
/// project window (`ConfirmClose` without project); its answer calls `quit_app`.
pub fn request_quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (wss, ask_in) = {
            let core = app.state::<Core>();
            let a = core.app.lock().unwrap();
            (a.workspaces().map(|w| w.id).collect::<Vec<_>>(), a.last_focused_project_window())
        };
        let (dirty, running) = crate::close_check(&app, &wss).await;
        match ask_in {
            Some(w) if !(dirty.is_empty() && running.is_empty()) => {
                if let Some(native) = app.get_webview_window(&w.0) {
                    let _ = native.unminimize();
                    let _ = native.set_focus();
                }
                app.state::<Core>().sink.to_window(&w, CoreEvent::ConfirmClose { workspace: None, dirty, running });
            }
            _ => quit_now(&app).await,
        }
    });
}

/// Saves every project's layout, then exits (the user confirmed, or nothing would be lost).
async fn quit_now(app: &AppHandle) {
    wind_down(app).await;
    app.exit(0);
}

/// Everything before the exit, also what an update does before its installer starts: layouts saved, every child process stopped.
pub async fn wind_down(app: &AppHandle) {
    let wss: Vec<_> = app.state::<Core>().app.lock().unwrap().workspaces().map(|w| w.id).collect();
    let layouts: Vec<_> = wss.iter().filter_map(|ws| snapshot_layout(app, *ws)).collect();
    let store = app.state::<Core>().store.clone();
    let breakpoints = app.state::<Core>().breakpoints.clone();
    for ws in &wss {
        breakpoints.close(*ws);
    }
    let _ = tauri::async_runtime::spawn_blocking(move || {
        breakpoints.save_closed();
        for (root, layout) in layouts {
            if let Err(e) = store.save_layout(&root, &layout) {
                tracing::warn!("layout not saved for {}: {e}", root.display());
            }
        }
    })
    .await;
    app.state::<Core>().git.cancel_all();
    crate::cargo::stop_all(app).await;
    app.state::<Core>().dap.stop_all().await;
    app.state::<Core>().lsp.shutdown_all().await;
    crate::agents::shutdown(app).await;
    crate::db::remove_temporary(app, None).await;
}

/// The user confirmed quitting despite unsaved documents or running processes.
#[tauri::command]
pub async fn quit_app(app: AppHandle) -> Result<(), String> {
    quit_now(&app).await;
    Ok(())
}
