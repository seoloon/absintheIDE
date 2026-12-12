//! « Taille de l'interface » (`setZoom` of the Tauri app): GPUI has no zoom of a window, but it redraws everything, text,
//! mouse and input method included, for the screen density Windows announces (`WM_DPICHANGED`). The zoom is that density,
//! multiplied on its way to the window.
// shortcut: Windows only; macOS gives the density itself, a zoom there needs a change in GPUI (`general.rs` hides the setting).
#![cfg(windows)]
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use gpui_kit::{App, Window};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, IsIconic, SendMessageW, SetWindowPos, MINMAXINFO, SWP_NOACTIVATE, SWP_NOZORDER, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_GETMINMAXINFO, WM_MOVE, WM_SIZE,
};

/// The zoom of every window, in percent.
static PERCENT: AtomicU32 = AtomicU32::new(100);

fn percent(scale: f64) -> u32 {
    (scale.clamp(0.5, 2.) * 100.).round() as u32
}

/// Kept for the windows to come, and applied to those already open.
pub fn set(scale: f64, cx: &mut App) {
    PERCENT.store(percent(scale), Relaxed);
    // Deferred: the window the size is chosen in is being updated, so not to be had yet.
    cx.defer(|cx| {
        for window in cx.windows() {
            window.update(cx, |_, window, cx| apply(window, cx)).ok();
        }
    });
}

/// To call once for each new window.
pub fn install(window: &Window, cx: &App) {
    let Some(hwnd) = handle(window) else { return };
    // SAFETY: the window exists, and this is its own thread.
    unsafe { SetWindowSubclass(hwnd as HWND, Some(zoomed), 1, MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST) as usize) };
    if PERCENT.load(Relaxed) != 100 {
        apply(window, cx);
    }
}

fn handle(window: &Window) -> Option<isize> {
    match raw_window_handle::HasWindowHandle::window_handle(window).ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Announces its own density again to the window, which keeps its place and its size on the screen.
fn apply(window: &Window, cx: &App) {
    let Some(hwnd) = handle(window) else { return };
    // Later: GPUI answers these messages at once, which it cannot do while it updates.
    cx.spawn(async move |_| {
        let hwnd = hwnd as HWND;
        // SAFETY: on the windows' thread; the calls do nothing on a window closed meanwhile.
        unsafe {
            let (mut place, mut inside): (RECT, RECT) = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut place) == 0 {
                return;
            }
            SendMessageW(hwnd, WM_DPICHANGED, GetDpiForWindow(hwnd) as WPARAM, &place as *const RECT as LPARAM);
            // GPUI counts its size again only when told one; a minimized window is told when it comes back.
            if IsIconic(hwnd) == 0 {
                // GPUI moves a maximized window to the work area, without the margins Windows gives it.
                SetWindowPos(hwnd, std::ptr::null_mut(), place.left, place.top, place.right - place.left, place.bottom - place.top, SWP_NOZORDER | SWP_NOACTIVATE);
                GetClientRect(hwnd, &mut inside);
                SendMessageW(hwnd, WM_SIZE, 0, ((inside.bottom as LPARAM) << 16) | inside.right as LPARAM);
            }
        }
    })
    .detach();
}

/// Between Windows and GPUI's own window procedure. `monitor`: the one the window was last seen on.
unsafe extern "system" fn zoomed(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, monitor: usize) -> LRESULT {
    let percent = PERCENT.load(Relaxed);
    // SAFETY: the arguments are those Windows gave; `lparam` of WM_GETMINMAXINFO points to a MINMAXINFO.
    unsafe {
        match msg {
            WM_DPICHANGED => DefSubclassProc(hwnd, msg, zoomed_dpi(wparam, percent), lparam),
            WM_GETMINMAXINFO => {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                // The smallest window stays the same on the screen: at ×2 it would not fit a small one.
                let min = &mut (*(lparam as *mut MINMAXINFO)).ptMinTrackSize;
                (min.x, min.y) = (min.x * 100 / percent as i32, min.y * 100 / percent as i32);
                result
            }
            WM_MOVE => {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                // GPUI compares the window's place, zoomed, with the screens', not zoomed: it could miss the change.
                let now = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) as usize;
                if now != monitor {
                    SetWindowSubclass(hwnd, Some(zoomed), id, now);
                    SendMessageW(hwnd, WM_DISPLAYCHANGE, 0, 0);
                }
                result
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

/// `WM_DPICHANGED`'s density (the same in both halves), zoomed.
fn zoomed_dpi(wparam: WPARAM, percent: u32) -> WPARAM {
    let dpi = (wparam & 0xffff) * percent as usize / 100;
    dpi << 16 | dpi
}

#[cfg(test)]
mod tests {
    use super::{percent, zoomed_dpi};

    #[test]
    fn the_density_is_zoomed_within_bounds() {
        assert_eq!((percent(0.1), percent(0.75), percent(1.), percent(1.25), percent(9.)), (50, 75, 100, 125, 200));
        assert_eq!(zoomed_dpi(96 << 16 | 96, 100), 96 << 16 | 96);
        assert_eq!(zoomed_dpi(144, 175), 252 << 16 | 252);
    }
}
