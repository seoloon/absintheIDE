use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

/// Set as the very first thing in `run()`.
pub static START: OnceLock<Instant> = OnceLock::new();
static INTERACTIVE_SENT: AtomicBool = AtomicBool::new(false);

fn append(app: &AppHandle, name: &str, value: f64) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("metrics.csv")).map_err(|e| e.to_string())?;
    writeln!(f, "{name},{value},{ts}").map_err(|e| e.to_string())
}

/// Appends `name,value,unix_ms` to `<app_data_dir>/metrics.csv`.
#[tauri::command]
pub fn report_metric(app: AppHandle, name: String, value: f64) -> Result<(), String> {
    append(&app, &name, value)
}

/// Main window's first painted frame after dockview mounted; recorded once per process.
#[tauri::command]
pub fn mark_interactive(app: AppHandle) -> Result<(), String> {
    if INTERACTIVE_SENT.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let ms = START.get().map(|s| s.elapsed().as_secs_f64() * 1000.0).unwrap_or(f64::NAN);
    append(&app, "startup_interactive_ms", ms)
}
