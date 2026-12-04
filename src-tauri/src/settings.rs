//! Settings commands: read, and write + broadcast to every window.
use absinthe_core::events::CoreEvent;
use absinthe_core::settings::Settings;
use tauri::{AppHandle, State};

use crate::state::Core;

#[tauri::command]
pub async fn get_settings(core: State<'_, Core>) -> Result<Settings, String> {
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.map_err(|e| e.to_string())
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
    // Theme or density changes are none of the servers' business.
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
