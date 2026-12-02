//! Tauri side of the panel registry: commands, per-window events, window lifecycle.
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent};

use crate::registry::{PanelInfo, PanelKind, Registry};
use crate::terminal::Terminals;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DropTarget {
    pub group_id: Option<String>,
    pub position: String, // "left" | "right" | "top" | "bottom" | "center"
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PanelAdded {
    panel: PanelInfo,
    drop: Option<DropTarget>,
}

#[derive(Clone, Serialize)]
struct PanelRemoved {
    id: String,
}

#[derive(Default)]
pub struct Core {
    pub registry: Mutex<Registry>,
    seq: Mutex<(u32, u32)>, // (next panel, next window)
    /// Most recently focused first.
    focus: Mutex<Vec<String>>,
}

fn emit_added(app: &AppHandle, window: &str, panel: PanelInfo, drop: Option<DropTarget>) {
    let _ = app.emit_to(window, "panel-added", PanelAdded { panel, drop });
}

#[tauri::command]
pub fn list_panels(core: State<'_, Core>, window: String) -> Vec<PanelInfo> {
    core.registry.lock().unwrap().panels_in(&window)
}

#[tauri::command]
pub fn add_panel(app: AppHandle, core: State<'_, Core>, window: String, kind: PanelKind) -> PanelInfo {
    let n = {
        let mut s = core.seq.lock().unwrap();
        s.0 += 1;
        s.0
    };
    let title = match &kind {
        PanelKind::Editor { path } => path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
        PanelKind::Terminal { term_id } => format!("Terminal {term_id}"),
        PanelKind::Welcome => "Bienvenue".to_string(),
    };
    let info = PanelInfo { id: format!("p{n}"), title, kind };
    core.registry.lock().unwrap().add(info.clone(), &window);
    emit_added(&app, &window, info.clone(), None);
    info
}

/// The user closed the tab: forget the panel and kill its terminal, if any.
#[tauri::command]
pub fn close_panel(core: State<'_, Core>, terms: State<'_, Terminals>, id: String) {
    if let Some(PanelInfo { kind: PanelKind::Terminal { term_id }, .. }) = core.registry.lock().unwrap().remove(&id) {
        terms.kill(term_id);
    }
}

pub fn do_move(app: &AppHandle, id: &str, to: &str, drop: Option<DropTarget>) -> Result<(), String> {
    let core = app.state::<Core>();
    let (moved, info, windows_left) = {
        let mut reg = core.registry.lock().unwrap();
        let moved = reg.move_to(id, to)?;
        (moved, reg.info(id).cloned().unwrap(), app.webview_windows().len())
    };
    if moved.from == to {
        return Ok(());
    }
    let _ = app.emit_to(moved.from.as_str(), "panel-removed", PanelRemoved { id: id.to_string() });
    emit_added(app, to, info, drop);
    if moved.source_now_empty && windows_left > 1 {
        if let Some(w) = app.get_webview_window(&moved.from) {
            let _ = w.destroy();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn move_panel(app: AppHandle, id: String, to: String, drop: Option<DropTarget>) -> Result<(), String> {
    do_move(&app, &id, &to, drop)
}

/// Must stay async: creating a window from a sync command deadlocks on Windows.
#[tauri::command]
pub async fn new_window(app: AppHandle, x: Option<f64>, y: Option<f64>) -> Result<String, String> {
    create_window(&app, x.zip(y))
}

/// `at`: physical screen position of the window's top-left corner.
pub fn create_window(app: &AppHandle, at: Option<(f64, f64)>) -> Result<String, String> {
    let label = {
        let core = app.state::<Core>();
        let mut s = core.seq.lock().unwrap();
        s.1 += 1;
        format!("w{}", s.1)
    };
    let b = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
        .title(format!("Absinthe Spike — {label}"))
        .inner_size(900.0, 640.0)
        .disable_drag_drop_handler();
    #[cfg(target_os = "macos")]
    let b = b.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let b = b.decorations(false);
    let w = b.build().map_err(|e| e.to_string())?;
    if let Some((x, y)) = at {
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    Ok(label)
}

pub fn on_window_event(w: &Window, e: &WindowEvent) {
    let app = w.app_handle();
    let core = app.state::<Core>();
    match e {
        WindowEvent::Focused(true) => {
            let mut f = core.focus.lock().unwrap();
            f.retain(|l| l != w.label());
            f.insert(0, w.label().to_string());
        }
        WindowEvent::CloseRequested { .. } => {
            // Panels (and their running terminals) go to the last focused remaining window.
            let fallback = core.focus.lock().unwrap().iter().find(|l| *l != w.label() && app.get_webview_window(l).is_some()).cloned();
            if let Some(fallback) = fallback {
                let moved = core.registry.lock().unwrap().close_window(w.label(), &fallback);
                for p in moved {
                    emit_added(app, &fallback, p, None);
                }
            }
        }
        WindowEvent::Destroyed => core.focus.lock().unwrap().retain(|l| l != w.label()),
        _ => {}
    }
}
