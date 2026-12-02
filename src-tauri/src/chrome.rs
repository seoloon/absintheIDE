//! Window chrome glue for cscl-ui's `WindowControls` (adapted from cscl-ui src/window/README.md v2.1.0).
//! Difference: the traffic-light rect is stored per window label, since the IDE has several windows.
use std::collections::HashMap;
use std::sync::Mutex;

use serde::Deserialize;
use tauri::{Manager, Runtime, State, WebviewWindow};

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct IslandRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Last rect each window reported, re-applied whenever AppKit lays the title bar out again.
#[derive(Default)]
pub struct TrafficLights(pub Mutex<HashMap<String, IslandRect>>);

#[tauri::command]
pub fn position_traffic_lights<R: Runtime>(window: WebviewWindow<R>, state: State<'_, TrafficLights>, rect: IslandRect) {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).insert(window.label().to_string(), rect);
    apply(&window, rect);
}

pub fn reapply<R: Runtime>(window: &tauri::Window<R>, state: &TrafficLights) {
    let rect = state.0.lock().unwrap_or_else(|e| e.into_inner()).get(window.label()).copied();
    if let (Some(rect), Some(w)) = (rect, window.get_webview_window(window.label())) {
        apply(&w, rect);
    }
}

pub fn forget(label: &str, state: &TrafficLights) {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).remove(label);
}

#[cfg(target_os = "macos")]
fn apply<R: Runtime>(window: &WebviewWindow<R>, rect: IslandRect) {
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        if let Ok(ptr) = w.ns_window() {
            // SAFETY: Tauri hands back the live NSWindow of this webview window, on the main thread.
            unsafe { macos::place(ptr, rect) };
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn apply<R: Runtime>(_window: &WebviewWindow<R>, _rect: IslandRect) {}

#[cfg(target_os = "macos")]
mod macos;
