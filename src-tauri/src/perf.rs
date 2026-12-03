//! Measurement aids, active only with `ABSINTHE_PERF=1` (scripts/perf): startup metric, and an
//! automatic scenario (file, terminal, extra windows) so measurements need no clicks.
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use absinthe_core::ids::WindowId;
use tauri::{AppHandle, Manager};

pub static START: OnceLock<Instant> = OnceLock::new();
static INTERACTIVE_SENT: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    std::env::var("ABSINTHE_PERF").is_ok_and(|v| v == "1")
}

/// First painted frame of the first window; appended once to `<app_data>/metrics.csv`.
/// Async: a sync command would do this disk I/O on the main thread.
#[tauri::command]
pub async fn mark_interactive(app: AppHandle) -> Result<(), String> {
    if !enabled() || INTERACTIVE_SENT.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let ms = START.get().map_or(f64::NAN, |s| s.elapsed().as_secs_f64() * 1000.0);
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("metrics.csv")).map_err(|e| e.to_string())?;
    writeln!(f, "startup_interactive_ms,{ms},{ts}").map_err(|e| e.to_string())
}

/// `ABSINTHE_PERF_FILE=<path>`, `ABSINTHE_PERF_TERMINAL=1`, `ABSINTHE_PERF_EXTRA_WINDOWS=<n>`.
pub async fn scenario(app: AppHandle, window: WindowId) {
    if !enabled() {
        return;
    }
    if let Ok(path) = std::env::var("ABSINTHE_PERF_FILE") {
        let _ = crate::documents::open_file(app.clone(), app.state(), window.clone(), path).await;
    }
    if std::env::var("ABSINTHE_PERF_TERMINAL").is_ok_and(|v| v == "1") {
        let _ = crate::terminals::open_terminal(app.clone(), app.state(), app.state(), window.clone(), None).await;
    }
    let extra: usize = std::env::var("ABSINTHE_PERF_EXTRA_WINDOWS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    for _ in 0..extra {
        let _ = crate::windows::new_window(app.clone(), app.state(), window.clone(), Some(false)).await;
    }
}
