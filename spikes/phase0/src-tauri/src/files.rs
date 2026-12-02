/// shortcut: UTF-8 only, whole file in memory — Phase 1 goes through the core's Fs/Document.
#[tauri::command]
pub async fn read_file(path: String) -> Result<String, String> {
    tokio::fs::read_to_string(&path).await.map_err(|e| format!("{path}: {e}"))
}

/// Test/measurement aid: files listed in `SPIKE_OPEN` (separated by `;`) open at startup in window `main`.
#[tauri::command]
pub fn startup_files() -> Vec<String> {
    std::env::var("SPIKE_OPEN").map(|v| v.split(';').filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default()
}
