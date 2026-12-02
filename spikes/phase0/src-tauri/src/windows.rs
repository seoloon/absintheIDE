//! Tauri side of the panel registry: commands, per-window events, window lifecycle.
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalPosition, Manager, PhysicalPosition, Position, State, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent};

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
    create_window(&app, x.zip(y).map(|(x, y)| Position::Physical(PhysicalPosition::new(x as i32, y as i32))))
}

/// `at`: screen position of the window's top-left corner.
pub fn create_window(app: &AppHandle, at: Option<Position>) -> Result<String, String> {
    let label = {
        let core = app.state::<Core>();
        let mut s = core.seq.lock().unwrap();
        s.1 += 1;
        format!("w{}", s.1)
    };
    let b = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
        .title(format!("Absinthe Spike — {label}"))
        .inner_size(900.0, 640.0)
        .visible(at.is_none())
        .disable_drag_drop_handler();
    #[cfg(target_os = "macos")]
    let b = b.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let b = b.decorations(false);
    let w = b.build().map_err(|e| e.to_string())?;
    if let Some(at) = at {
        // Built hidden, placed, then shown: no flash at the default spot.
        let _ = w.set_position(at);
        let _ = w.show();
    }
    Ok(label)
}

/// Window that receives the panels of a closing window: the last focused one, else any other open window.
pub fn pick_fallback(focus: &[String], open: &[String], closing: &str) -> Option<String> {
    focus
        .iter()
        .find(|l| *l != closing && open.contains(l))
        .or_else(|| open.iter().find(|l| *l != closing))
        .cloned()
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
            let open: Vec<String> = app.webview_windows().keys().cloned().collect();
            let fallback = pick_fallback(&core.focus.lock().unwrap(), &open, w.label());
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

// ---- Cross-window drag and drop (approach A) -------------------------------------------------

#[tauri::command]
pub fn begin_panel_drag(core: State<'_, Core>, id: String) {
    core.registry.lock().unwrap().begin_drag(&id);
}

/// Target window accepted a drop of the panel currently being dragged.
#[tauri::command]
pub fn drop_panel_here(app: AppHandle, window: String, drop: DropTarget) -> Result<(), String> {
    let Some(id) = app.state::<Core>().registry.lock().unwrap().end_drag() else {
        return Ok(());
    };
    do_move(&app, &id, &window, Some(drop))
}

/// A window's outer rectangle in physical pixels, with that window's own scale factor.
#[derive(Clone, Copy, Debug)]
pub struct WinRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
}

/// Is the cursor over one of the windows? On macOS, tao converts the cursor with the PRIMARY
/// monitor's scale but window rects with each window's OWN scale (`per_window_scale`), so both are
/// brought back to global logical points; on Windows both are already in the same physical space.
pub fn cursor_over(cursor: (f64, f64), primary_scale: f64, wins: &[WinRect], per_window_scale: bool) -> bool {
    let (cx, cy) = if per_window_scale { (cursor.0 / primary_scale, cursor.1 / primary_scale) } else { cursor };
    wins.iter().any(|r| {
        let s = if per_window_scale { r.scale } else { 1.0 };
        let (l, t, w, h) = (r.x / s, r.y / s, r.w / s, r.h / s);
        cx >= l && cy >= t && cx < l + w && cy < t + h
    })
}

#[derive(Debug, PartialEq)]
pub enum DragEnd {
    /// The drag was already consumed by a drop (or never started here).
    Ignore,
    /// Released over a window: its `drop_panel_here` may still be in flight.
    LeaveForDrop,
    /// Esc pressed (the mouse button is still held): nothing moves.
    Cancel,
    /// Released over the desktop: new window under the cursor.
    Detach,
}

pub fn drag_end(drag_is_ours: bool, over_window: bool, button_down: bool) -> DragEnd {
    match (drag_is_ours, over_window, button_down) {
        (false, _, _) => DragEnd::Ignore,
        (true, _, true) => DragEnd::Cancel,
        (true, true, false) => DragEnd::LeaveForDrop,
        (true, false, false) => DragEnd::Detach,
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
    false // shortcut: Linux not validated in Phase 0.
}

/// Source window's `dragend` (fires for a drop, a drop on the desktop and Esc alike).
#[tauri::command]
pub async fn end_panel_drag_outside(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let cursor = app.cursor_position().map_err(|e| e.to_string())?;
    let primary_scale = app.primary_monitor().ok().flatten().map(|m| m.scale_factor()).unwrap_or(1.0);
    let wins: Vec<WinRect> = app
        .webview_windows()
        .values()
        .filter_map(|w| {
            let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
            Some(WinRect { x: p.x as f64, y: p.y as f64, w: s.width as f64, h: s.height as f64, scale: w.scale_factor().ok()? })
        })
        .collect();
    let per_window_scale = cfg!(target_os = "macos");
    let over = cursor_over((cursor.x, cursor.y), primary_scale, &wins, per_window_scale);

    let core = app.state::<Core>();
    {
        // Decide and consume under one lock, so a concurrent drop_panel_here can't move it twice.
        let mut reg = core.registry.lock().unwrap();
        match drag_end(reg.drag() == Some(id.as_str()), over, left_button_down()) {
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
    let at = if per_window_scale {
        Position::Logical(LogicalPosition::new(cursor.x / primary_scale - 120.0, cursor.y / primary_scale - 20.0))
    } else {
        Position::Physical(PhysicalPosition::new(cursor.x as i32 - 120, cursor.y as i32 - 20))
    };
    let label = create_window(&app, Some(at))?;
    do_move(&app, &id, &label, None)?;
    Ok(Some(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, w: f64, scale: f64) -> WinRect {
        WinRect { x, y: 0.0, w, h: 800.0, scale }
    }

    // Retina laptop (primary, 2x) + 1x external screen to its right at logical x 1440..
    #[test]
    fn mixed_dpi_cursor_on_external_screen_is_over_its_window() {
        // Window on the 1x screen at logical 2000..2900 → physical (own scale 1) 2000..2900.
        // Cursor at logical x 2100 → tao reports physical with the PRIMARY scale: 4200.
        assert!(cursor_over((4200.0, 100.0), 2.0, &[rect(2000.0, 900.0, 1.0)], true));
    }

    #[test]
    fn mixed_dpi_cursor_on_laptop_is_not_over_external_window() {
        // Cursor at logical x 1200 on the laptop → physical 2400 (primary scale).
        assert!(!cursor_over((2400.0, 100.0), 2.0, &[rect(2000.0, 900.0, 1.0)], true));
    }

    #[test]
    fn same_space_on_windows() {
        assert!(cursor_over((2100.0, 100.0), 1.5, &[rect(2000.0, 900.0, 1.0)], false));
        assert!(!cursor_over((1900.0, 100.0), 1.5, &[rect(2000.0, 900.0, 1.0)], false));
    }

    #[test]
    fn esc_with_cursor_over_desktop_cancels() {
        assert_eq!(drag_end(true, false, true), DragEnd::Cancel);
    }

    #[test]
    fn release_over_desktop_detaches() {
        assert_eq!(drag_end(true, false, false), DragEnd::Detach);
    }

    #[test]
    fn release_over_a_window_leaves_drag_for_its_drop() {
        assert_eq!(drag_end(true, true, false), DragEnd::LeaveForDrop);
    }

    #[test]
    fn drag_already_consumed_is_ignored() {
        assert_eq!(drag_end(false, false, false), DragEnd::Ignore);
    }

    #[test]
    fn fallback_prefers_last_focused() {
        let open = ["main".to_string(), "w1".into(), "w2".into()];
        assert_eq!(pick_fallback(&["w2".into(), "w1".into()], &open, "w1").as_deref(), Some("w2"));
    }

    #[test]
    fn fallback_without_focus_history_uses_any_other_open_window() {
        let open = ["main".to_string(), "w1".into()];
        assert_eq!(pick_fallback(&[], &open, "w1").as_deref(), Some("main"));
    }

    #[test]
    fn no_fallback_for_last_window() {
        assert_eq!(pick_fallback(&[], &["main".to_string()], "main"), None);
    }
}
