//! « Créer un paquet de diagnostic »: prepared here, shown file by file, saved where the user chooses. Never sent.
use absinthe_i18n::tr;
use std::path::PathBuf;
use std::sync::Mutex;

use absinthe_core::diagnostics::{BundleFile, DiagnosticInputs, build_bundle, write_zip};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::state::Core;

/// The last bundle prepared: what the user saw is what `diagnostics_save` writes.
static PREPARED: Mutex<Vec<BundleFile>> = Mutex::new(Vec::new());

/// The window shows the end of a long file; the zip holds it whole.
const PREVIEW: usize = 100_000;

#[derive(Serialize)]
pub struct Entry {
    name: String,
    size: usize,
    preview: String,
}

fn preview(text: &str) -> String {
    let mut start = text.len().saturating_sub(PREVIEW);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
}

#[tauri::command]
pub async fn diagnostics_prepare(app: AppHandle) -> Result<Vec<Entry>, String> {
    let store = app.state::<Core>().store.clone();
    let servers = app.state::<Core>().lsp.servers().into_iter().map(|(s, state)| format!("{s} : {}", serde_json::to_string(&state).unwrap_or_default())).collect::<Vec<_>>().join("\n");
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let version = app.package_info().version.to_string();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let settings = store.load_settings();
        let webview = tauri::webview_version().unwrap_or_else(|_| tr!("rs.app.diagnostics.unknown").into());
        let system = tr!("rs.app.diagnostics.absinthe_channel_system_webview_processors", version = version, a0 = format!("{:?}", settings.update_channel), a1 = std::env::consts::OS, a2 = std::env::consts::ARCH, webview = webview, a3 = std::thread::available_parallelism().map_or(0, |n| n.get()));
        let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
        let files = build_bundle(&DiagnosticInputs {
            system,
            extra: vec![
                ("settings.json".into(), serde_json::to_string_pretty(&settings).unwrap_or_default()),
                ("servers.txt".into(), servers),
                ("modules.txt".into(), crate::lsp::module_list(&handle)),
                ("plugins.txt".into(), crate::plugins::summary(&handle)),
            ],
            logs: crate::logs::dir().unwrap_or_default(),
            home,
            user,
        });
        let entries = files.iter().map(|f| Entry { name: f.name.clone(), size: f.content.len(), preview: preview(&f.content) }).collect();
        *PREPARED.lock().unwrap() = files;
        entries
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn diagnostics_save(names: Vec<String>, note: String, dest: PathBuf) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let files: Vec<(String, String)> =
            PREPARED.lock().unwrap().iter().filter(|f| names.contains(&f.name)).map(|f| (f.name.clone(), f.content.clone())).collect();
        // The note is typed by the user: redacted all the same (a pasted token).
        write_zip(&files, &absinthe_core::logging::redact(&note), &dest).map_err(|e| format!("{} : {e}", dest.display()))
    })
    .await
    .map_err(|e| e.to_string())?
}
