use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

/// Appends `name,value,unix_ms` to `<app_data_dir>/metrics.csv`.
#[tauri::command]
pub fn report_metric(app: AppHandle, name: String, value: f64) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("metrics.csv")).map_err(|e| e.to_string())?;
    writeln!(f, "{name},{value},{ts}").map_err(|e| e.to_string())
}
