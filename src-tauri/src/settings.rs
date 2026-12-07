//! Settings commands: read, and write + broadcast to every window. Also `<config>/keybindings.json` (the user's
//! shortcuts), reloaded when it changes on disk.
use absinthe_core::settings_io::{self, Sources};
use std::path::PathBuf;
use std::time::Duration;

use absinthe_core::events::CoreEvent;
use absinthe_core::settings::{load_keybindings, save_keybindings, Keybindings, Settings};
use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;

#[tauri::command]
pub async fn get_settings(core: State<'_, Core>) -> Result<Settings, String> {
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.map_err(|e| e.to_string())
}

fn sources(app: &AppHandle) -> Result<Sources, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(Sources { data, config: crate::lsp::config_dir(app.path().app_config_dir().map_err(|e| e.to_string())?) })
}

/// Writes the chosen `parts` to `dest`; returns the files left out (they hold a secret in the clear).
#[tauri::command]
pub async fn settings_export(app: AppHandle, dest: std::path::PathBuf, parts: Vec<String>) -> Result<Vec<String>, String> {
    let (sources, version) = (sources(&app)?, app.package_info().version.to_string());
    tauri::async_runtime::spawn_blocking(move || {
        let plugins: Vec<_> = crate::plugins::store(&sources.data)
            .list()
            .into_iter()
            .filter(|i| !i.dev)
            .map(|i| settings_io::PluginRef { id: i.manifest.id, version: i.manifest.version.to_string(), origin: i.origin })
            .collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let out = settings_io::export(&sources, &version, &parts, serde_json::to_string(&plugins).ok());
        std::fs::write(&dest, out.to_json()).map_err(|e| format!("{} : {e}", dest.display()))?;
        Ok(out.skipped)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn settings_import_preview(path: std::path::PathBuf) -> Result<settings_io::Preview, String> {
    tauri::async_runtime::spawn_blocking(move || settings_io::preview(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// `path` `None`: undoes the last import. The files are read again at the next start (said by the window).
#[tauri::command]
pub async fn settings_import(app: AppHandle, path: Option<std::path::PathBuf>, parts: Option<Vec<String>>) -> Result<(), String> {
    let sources = sources(&app)?;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || match path {
        Some(path) => {
            let parts = parts.unwrap_or_default();
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            settings_io::apply(&sources, &std::fs::read(path).map_err(|e| e.to_string())?, &parts).map_err(|e| e.to_string())
        }
        None => settings_io::undo(&sources).map_err(|e| e.to_string()),
    })
    .await
    .map_err(|e| e.to_string())??;
    // The windows hold the settings in memory: their next change would write the old ones back.
    let core = handle.state::<Core>();
    let store = core.store.clone();
    let settings = tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.map_err(|e| e.to_string())?;
    crate::windows::switch_language(&core, &settings.language);
    core.sink.to_all(CoreEvent::SettingsChanged { settings });
    Ok(())
}

#[tauri::command]
pub async fn set_settings(app: AppHandle, core: State<'_, Core>, settings: Settings) -> Result<(), String> {
    let store = core.store.clone();
    let saved = settings.clone();
    let before = tauri::async_runtime::spawn_blocking(move || {
        let before = store.load_settings();
        store.save_settings(&saved).map(|()| before)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    crate::logs::set_level(&settings.log_level);
    if before.language != settings.language {
        crate::windows::switch_language(&core, &settings.language);
        #[cfg(target_os = "macos")]
        app.set_menu(crate::quit::app_menu(&app).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    // Theme or interface size changes are none of the servers' business.
    if before.clippy_check != settings.clippy_check {
        apply_to_servers(&core.lsp, &settings);
    }
    // The git to run, or the periodic fetch (its loop is started with each project's Git).
    let git_changed = before.git_path != settings.git_path || before.git_fetch_minutes != settings.git_fetch_minutes;
    core.sink.to_all(CoreEvent::SettingsChanged { settings });
    if git_changed {
        crate::git::reopen_all(&app);
    }
    Ok(())
}

/// The settings language servers read: « Vérifier avec Clippy » is rust-analyzer's check command.
pub fn apply_to_servers(lsp: &absinthe_lsp::Lsp, settings: &Settings) {
    let command = if settings.clippy_check { "clippy" } else { "check" };
    lsp.set_settings("rust-analyzer", serde_json::json!({ "rust-analyzer": { "check": { "command": command } } }));
}

/// `<config>/keybindings.json`, and the watcher that reloads it (kept with the app).
pub struct KeybindingsFile {
    pub file: PathBuf,
    _watcher: Option<notify::RecommendedWatcher>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeybindingsState {
    bindings: Keybindings,
    /// Why the file was ignored (« Sortie »).
    error: Option<String>,
    path: String,
}

/// Watches `file`'s folder: each change of `file` (written here or by hand) is read again and sent to every window.
pub fn watch_keybindings(app: &AppHandle, file: PathBuf) -> KeybindingsFile {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let name = file.file_name().map(|n| n.to_owned());
    let watcher = file.parent().and_then(|dir| {
        // The config folder may not exist yet: it is watched from the start.
        std::fs::create_dir_all(dir).ok()?;
        let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if res.is_ok_and(|ev| ev.paths.iter().any(|p| p.file_name() == name.as_deref())) {
                let _ = tx.send(());
            }
        })
        .ok()?;
        w.watch(dir, RecursiveMode::NonRecursive).ok()?;
        Some(w)
    });
    if watcher.is_none() {
        tracing::warn!("keybindings.json not watched: {}", file.display());
    }
    let (app, path) = (app.clone(), file.clone());
    // Ends with the app (the watcher, and so the sender, lives as long).
    tauri::async_runtime::spawn(async move {
        while rx.recv().await.is_some() {
            // A save is a burst of events (a temporary file renamed over it): read once it has settled.
            tokio::time::sleep(Duration::from_millis(100)).await;
            while rx.try_recv().is_ok() {}
            let core = app.state::<Core>();
            let (bindings, error) = load_keybindings(&*core.fs, &path).await;
            core.sink.to_all(CoreEvent::KeybindingsChanged { bindings, error });
        }
    });
    KeybindingsFile { file, _watcher: watcher }
}

#[tauri::command]
pub async fn get_keybindings(core: State<'_, Core>, keys: State<'_, KeybindingsFile>) -> Result<KeybindingsState, String> {
    let (bindings, error) = load_keybindings(&*core.fs, &keys.file).await;
    Ok(KeybindingsState { bindings, error, path: keys.file.display().to_string() })
}

/// « Réglages › Raccourcis »: the whole file, written and sent to every window.
#[tauri::command]
pub async fn set_keybindings(core: State<'_, Core>, keys: State<'_, KeybindingsFile>, bindings: Keybindings) -> Result<(), String> {
    save_keybindings(&*core.fs, &keys.file, &bindings).await.map_err(|e| e.to_string())?;
    core.sink.to_all(CoreEvent::KeybindingsChanged { bindings, error: None });
    Ok(())
}

/// « Ouvrir keybindings.json »: in the system's editor for JSON (an empty one is created first), or shown in the
/// system's file explorer when no application opens `.json`; saved, it is reloaded by the watcher.
#[tauri::command]
pub async fn open_keybindings(core: State<'_, Core>, keys: State<'_, KeybindingsFile>) -> Result<(), String> {
    if let Err(e) = core.fs.read(&keys.file).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.to_string());
        }
        save_keybindings(&*core.fs, &keys.file, &Keybindings::new()).await.map_err(|e| e.to_string())?;
    }
    let file = keys.file.clone();
    tauri::async_runtime::spawn_blocking(move || tauri_plugin_opener::open_path(&file, None::<&str>).or_else(|_| tauri_plugin_opener::reveal_item_in_dir(&file)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// The previous identifier's data folder, while it is still there after the copy (« Anciennes données »).
#[tauri::command]
pub async fn legacy_data(app: AppHandle) -> Result<Option<absinthe_core::migrate::Legacy>, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || absinthe_core::migrate::legacy(&dir)).await.map_err(|e| e.to_string())
}

/// Deletes that folder (the core knows which one: the interface names no path).
#[tauri::command]
pub async fn legacy_data_delete(app: AppHandle) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || absinthe_core::migrate::delete_legacy(&dir)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}
