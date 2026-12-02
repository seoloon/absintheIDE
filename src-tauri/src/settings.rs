//! Settings commands: read, and write + broadcast to every window.
use absinthe_core::events::CoreEvent;
use absinthe_core::settings::Settings;
use tauri::State;

use crate::state::Core;

#[tauri::command]
pub async fn get_settings(core: State<'_, Core>) -> Result<Settings, String> {
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_settings(core: State<'_, Core>, settings: Settings) -> Result<(), String> {
    let store = core.store.clone();
    let saved = settings.clone();
    tauri::async_runtime::spawn_blocking(move || store.save_settings(&saved)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    core.sink.to_all(CoreEvent::SettingsChanged { settings });
    Ok(())
}
