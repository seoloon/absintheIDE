//! Pure screen-geometry and drag decisions (no windowing system here, so they are unit-testable).
//! Coordinates: physical pixels on Windows, global logical points on macOS (see ADR 0004).

use crate::ids::WindowId;
pub use crate::persist::Bounds;

/// Height of the strip at the top of a window that must stay reachable (title bar).
const GRAB_H: f64 = 50.0;
const GRAB_W: f64 = 100.0;

fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

/// Restored window bounds made usable on the monitors present now: kept where they are if the
/// title bar is reachable on some monitor (shrunk to fit it), otherwise centred on `primary`.
pub fn clamp_to_monitors(b: Bounds, monitors: &[Bounds], primary: usize) -> Bounds {
    let reachable = monitors.iter().find(|m| {
        overlap(b.x, b.x + b.w, m.x, m.x + m.w) >= GRAB_W.min(b.w) && overlap(b.y, b.y + GRAB_H, m.y, m.y + m.h) >= GRAB_H
    });
    let Some(m) = reachable.or(monitors.get(primary)).or(monitors.first()) else { return b };
    let (w, h) = (b.w.min(m.w), b.h.min(m.h));
    if reachable.is_some() {
        Bounds { x: b.x.clamp(m.x, m.x + m.w - w), y: b.y.clamp(m.y, m.y + m.h - h), w, h }
    } else {
        Bounds { x: m.x + (m.w - w) / 2.0, y: m.y + (m.h - h) / 2.0, w, h }
    }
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
    /// The drag was already consumed by a drop (or is not this panel's).
    Ignore,
    /// Released over a window: its drop may still be in flight.
    LeaveForDrop,
    /// Esc pressed (the mouse button is still held): nothing moves.
    Cancel,
    /// Released over the desktop: new window under the cursor.
    Detach,
}

/// Decision on the source window's `dragend`, which fires alike for a drop, a drop on the desktop and Esc.
pub fn drag_end(drag_is_ours: bool, over_window: bool, button_down: bool) -> DragEnd {
    match (drag_is_ours, over_window, button_down) {
        (false, _, _) => DragEnd::Ignore,
        (true, _, true) => DragEnd::Cancel,
        (true, true, false) => DragEnd::LeaveForDrop,
        (true, false, false) => DragEnd::Detach,
    }
}

/// Window receiving the panels of a closing window: the most recently focused candidate,
/// else any other candidate (candidates = open windows of the same project).
pub fn pick_fallback(focus: &[WindowId], candidates: &[WindowId], closing: &WindowId) -> Option<WindowId> {
    focus
        .iter()
        .find(|l| *l != closing && candidates.contains(l))
        .or_else(|| candidates.iter().find(|l| *l != closing))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Bounds = Bounds { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };
    const RIGHT: Bounds = Bounds { x: 1920.0, y: 0.0, w: 2560.0, h: 1440.0 };

    #[test]
    fn clamp_keeps_visible_window() {
        let b = Bounds { x: 100.0, y: 100.0, w: 800.0, h: 600.0 };
        assert_eq!(clamp_to_monitors(b, &[SCREEN], 0), b);
    }

    #[test]
    fn clamp_moves_window_from_missing_monitor_to_primary() {
        let b = Bounds { x: 3000.0, y: 200.0, w: 800.0, h: 600.0 };
        assert_eq!(clamp_to_monitors(b, &[SCREEN], 0), Bounds { x: 560.0, y: 240.0, w: 800.0, h: 600.0 });
    }

    #[test]
    fn clamp_shrinks_window_larger_than_monitor() {
        let b = Bounds { x: 0.0, y: 0.0, w: 4000.0, h: 3000.0 };
        assert_eq!(clamp_to_monitors(b, &[SCREEN], 0), SCREEN);
    }

    #[test]
    fn clamp_keeps_window_on_secondary_monitor() {
        let b = Bounds { x: 2500.0, y: 300.0, w: 900.0, h: 700.0 };
        assert_eq!(clamp_to_monitors(b, &[SCREEN, RIGHT], 0), b);
    }

    #[test]
    fn clamp_rescues_window_whose_title_bar_is_above_the_screen() {
        let b = Bounds { x: 100.0, y: -500.0, w: 800.0, h: 600.0 };
        let c = clamp_to_monitors(b, &[SCREEN], 0);
        assert!(c.y >= 0.0);
    }

    fn rect(x: f64, w: f64, scale: f64) -> WinRect {
        WinRect { x, y: 0.0, w, h: 800.0, scale }
    }

    #[test]
    fn mixed_dpi_cursor_on_external_screen_is_over_its_window() {
        assert!(cursor_over((4200.0, 100.0), 2.0, &[rect(2000.0, 900.0, 1.0)], true));
    }

    #[test]
    fn mixed_dpi_cursor_on_laptop_is_not_over_external_window() {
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

    fn ids(v: &[&str]) -> Vec<WindowId> {
        v.iter().map(|s| (*s).into()).collect()
    }

    #[test]
    fn fallback_prefers_last_focused() {
        assert_eq!(pick_fallback(&ids(&["w2", "w1"]), &ids(&["w1", "w2", "w3"]), &"w1".into()), Some("w2".into()));
    }

    #[test]
    fn fallback_without_focus_history_uses_any_other_candidate() {
        assert_eq!(pick_fallback(&[], &ids(&["w1", "w3"]), &"w1".into()), Some("w3".into()));
    }

    #[test]
    fn no_fallback_for_last_window() {
        assert_eq!(pick_fallback(&[], &ids(&["w1"]), &"w1".into()), None);
    }

    #[test]
    fn focused_window_of_another_project_is_not_a_fallback() {
        // w9 was focused last but is not a candidate (other project).
        assert_eq!(pick_fallback(&ids(&["w9", "w2"]), &ids(&["w1", "w2"]), &"w1".into()), Some("w2".into()));
    }
}
