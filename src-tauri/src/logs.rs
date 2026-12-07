//! The IDE's logs and crash reports (conception phase 6 §7). Nothing is ever sent anywhere.
use absinthe_i18n::tr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use absinthe_core::logging::{RotatingLog, crash_report, tail};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tracing::Level;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::Layer;

/// 0 errors, 1 warnings, 2 information, 3 debug.
static LEVEL: AtomicU8 = AtomicU8::new(2);
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn rank(level: &str) -> u8 {
    match level {
        "error" => 0,
        "warn" => 1,
        "debug" => 3,
        _ => 2,
    }
}

/// `ABSINTHE_LOG` wins over the setting.
pub fn set_level(level: &str) {
    let level = std::env::var("ABSINTHE_LOG").unwrap_or_else(|_| level.into());
    LEVEL.store(rank(&level), Ordering::Relaxed);
}

/// Before anything else logs: the files, and the report a panic leaves behind.
pub fn init(app: &AppHandle, level: &str) {
    set_level(level);
    let Ok(dir) = app.path().app_log_dir() else { return };
    let _ = DIR.set(dir.clone());
    let writer = Mutex::new(RotatingLog::new(dir.clone(), 7, 50 * 1024 * 1024));
    let filter = tracing_subscriber::filter::dynamic_filter_fn(|m, _| {
        let rank = match *m.level() {
            Level::ERROR => 0,
            Level::WARN => 1,
            Level::INFO => 2,
            _ => 3,
        };
        // Libraries speak only of their problems.
        rank <= if m.target().starts_with("absinthe") { LEVEL.load(Ordering::Relaxed) } else { 1 }
    });
    let file = tracing_subscriber::fmt::layer().with_ansi(false).with_writer(writer).with_filter(filter);
    let _ = tracing_subscriber::registry().with(file).try_init();
    let version = app.package_info().version.to_string();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // The trace first: `crash_report` reads the log, which must not be locked by this thread.
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let _ = crash_report(&dir, &info.to_string(), &trace, &version);
        previous(info);
    }));
}

pub fn dir() -> Option<PathBuf> {
    DIR.get().cloned()
}

/// 20 in each minute.
fn allow(window: &mut Option<(Instant, u32)>, now: Instant) -> bool {
    let w = window.get_or_insert((now, 0));
    if now.duration_since(w.0).as_secs() >= 60 {
        *w = (now, 0);
    }
    w.1 = w.1.saturating_add(1);
    w.1 <= 20
}

/// Errors of the interface, 20 a minute at most (a render loop must not fill the disk).
#[tauri::command]
pub async fn log_frontend(message: String, stack: Option<String>) {
    static WINDOW: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    if !allow(&mut WINDOW.lock().unwrap(), Instant::now()) {
        return;
    }
    let cut = |s: String| s.chars().take(4000).collect::<String>();
    tracing::error!("interface : {}\n{}", cut(message), cut(stack.unwrap_or_default()));
}

#[tauri::command]
pub async fn logs_read() -> Result<String, String> {
    let dir = dir().ok_or(tr!("rs.app.logs.logs_folder_not_found"))?;
    tauri::async_runtime::spawn_blocking(move || tail(&dir, 500)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn logs_open_folder() -> Result<(), String> {
    let dir = dir().ok_or(tr!("rs.app.logs.logs_folder_not_found"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct CrashReport {
    file: String,
    text: String,
}

fn crashes() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("crash-")))
        .collect();
    all.sort();
    all
}

/// The last crash not yet acknowledged.
#[tauri::command]
pub async fn last_crash() -> Option<CrashReport> {
    let all = crashes();
    let file = all.last()?;
    if file.with_extension("seen").exists() {
        return None;
    }
    let name = file.file_name()?.to_string_lossy().into_owned();
    Some(CrashReport { file: name, text: std::fs::read_to_string(file).ok()? })
}

#[tauri::command]
pub async fn dismiss_crash() {
    if let Some(file) = crashes().last() {
        let _ = std::fs::write(file.with_extension("seen"), "");
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_interface_logs_twenty_errors_a_minute() {
        let (mut window, start) = (None, Instant::now());
        assert_eq!((0..100).filter(|_| allow(&mut window, start)).count(), 20);
        assert!(!allow(&mut window, start + Duration::from_secs(59)));
        assert!(allow(&mut window, start + Duration::from_secs(60)));
    }
}
