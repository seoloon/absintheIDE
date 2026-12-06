//! Updates of the IDE itself (conception phase 6 §4): `tauri-plugin-updater` checks `stable.json` / `beta.json` (signed
//! artifacts, public key in `tauri.conf.json`), the download is never automatic, and installing goes through the same
//! safeguards as quitting. Every change of state is broadcast as the `update` event.
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use absinthe_core::settings::UpdateChannel;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::state::Core;

/// Where the channel files live (« Publication en deux temps »); `ABSINTHE_UPDATE_BASE_URL` overrides it, at run time
/// (tests) or at build time.
const DEFAULT_BASE: &str = "https://github.com/seoloon/absintheIDE/releases/download/updates";

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Available { version: String, notes: Option<String> },
    Downloading { version: String, done: u64, total: Option<u64> },
    Ready { version: String },
    /// The installer is about to start (a second click does nothing).
    Installing { version: String },
    /// The last installation did not finish: the running version is not the one the installer was started for.
    Incomplete { version: String },
    Error { message: String },
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    current: String,
    /// Unix seconds of the last successful check.
    last_check: Option<u64>,
    #[serde(flatten)]
    phase: Phase,
}

#[derive(Default)]
pub struct Updates {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    snap: Snapshot,
    found: Option<Update>,
    bytes: Option<Vec<u8>>,
}

fn set(app: &AppHandle, f: impl FnOnce(&mut Inner)) {
    let updates = app.state::<Updates>();
    let snap = {
        let mut i = updates.inner.lock().unwrap();
        f(&mut i);
        i.snap.clone()
    };
    let _ = app.emit("update", snap);
}

fn set_phase(app: &AppHandle, phase: Phase) {
    set(app, |i| i.snap.phase = phase);
}

/// `<base>/<channel>.json`, the base without a trailing slash.
fn endpoint(base: &str, channel: UpdateChannel) -> String {
    let file = match channel {
        UpdateChannel::Stable => "stable.json",
        UpdateChannel::Beta => "beta.json",
    };
    format!("{}/{file}", base.trim_end_matches('/'))
}

fn base_url() -> String {
    std::env::var("ABSINTHE_UPDATE_BASE_URL").ok().or_else(|| option_env!("ABSINTHE_UPDATE_BASE_URL").map(String::from)).unwrap_or_else(|| DEFAULT_BASE.into())
}

fn pending_file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("updates").join("pending-update.json"))
}

/// Registers the state, reports an installation that did not finish, and starts the periodic check.
pub fn setup(app: &AppHandle) {
    let current = app.package_info().version.to_string();
    let mut phase = Phase::Idle;
    if let Some(file) = pending_file(app)
        && let Ok(text) = std::fs::read_to_string(&file)
    {
        match serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["version"].as_str().map(String::from)) {
            Some(v) if v != current => phase = Phase::Incomplete { version: v },
            _ => {
                let _ = std::fs::remove_file(&file);
            }
        }
    }
    app.manage(Updates { inner: Mutex::new(Inner { snap: Snapshot { current, last_check: None, phase }, ..Inner::default() }) });
    // A development build has nothing to update, unless a test server is given.
    if cfg!(debug_assertions) && std::env::var_os("ABSINTHE_UPDATE_BASE_URL").is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The only automatic network access: never during the first minute (startup stays offline).
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            if settings(&app).await.update_auto_check {
                let _ = check_now(&app).await;
            }
            tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        }
    });
}

async fn settings(app: &AppHandle) -> absinthe_core::settings::Settings {
    let store = app.state::<Core>().store.clone();
    tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.unwrap_or_default()
}

/// Asks the channel for a newer version. Does nothing while a download runs or a downloaded update waits.
async fn check_now(app: &AppHandle) -> Result<(), String> {
    let busy = matches!(app.state::<Updates>().inner.lock().unwrap().snap.phase, Phase::Checking | Phase::Downloading { .. } | Phase::Ready { .. });
    if busy {
        return Ok(());
    }
    set_phase(app, Phase::Checking);
    let result = async {
        let url = endpoint(&base_url(), settings(app).await.update_channel).parse().map_err(|e| format!("adresse invalide : {e}"))?;
        let updater = app.updater_builder().endpoints(vec![url]).map_err(|e| e.to_string())?.timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
        updater.check().await.map_err(|e| e.to_string())
    }
    .await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).ok();
    match result {
        Ok(found) => {
            set(app, |i| {
                i.snap.last_check = now;
                i.snap.phase = match &found {
                    Some(u) => Phase::Available { version: u.version.clone(), notes: u.body.clone() },
                    None => Phase::Idle,
                };
                i.found = found;
            });
            Ok(())
        }
        Err(message) => {
            set_phase(app, Phase::Error { message: message.clone() });
            Err(message)
        }
    }
}

#[tauri::command]
pub fn update_state(updates: State<'_, Updates>) -> Snapshot {
    updates.inner.lock().unwrap().snap.clone()
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<(), String> {
    check_now(&app).await
}

/// Downloads and verifies the announced version (the plugin refuses a signature that does not match).
#[tauri::command]
pub async fn update_download(app: AppHandle) -> Result<(), String> {
    let found = {
        let updates = app.state::<Updates>();
        let i = updates.inner.lock().unwrap();
        if matches!(i.snap.phase, Phase::Downloading { .. }) {
            return Ok(());
        }
        i.found.clone().ok_or("aucune mise à jour à télécharger")?
    };
    let version = found.version.clone();
    set_phase(&app, Phase::Downloading { version: version.clone(), done: 0, total: None });
    let (mut done, mut last) = (0u64, Instant::now());
    let handle = app.clone();
    let progress = version.clone();
    let result = found
        .download(
            move |n, total| {
                done += n as u64;
                if last.elapsed() > Duration::from_millis(150) {
                    last = Instant::now();
                    set_phase(&handle, Phase::Downloading { version: progress.clone(), done, total });
                }
            },
            || {},
        )
        .await;
    match result {
        Ok(bytes) => {
            set(&app, |i| {
                i.bytes = Some(bytes);
                i.snap.phase = Phase::Ready { version };
            });
            Ok(())
        }
        Err(e) => {
            // The announced version stays: « Réessayer » downloads again, nothing was changed.
            let message = e.to_string();
            set_phase(&app, Phase::Error { message: message.clone() });
            Err(message)
        }
    }
}

/// Installs the downloaded update and restarts. Returns what closing would lose (modified documents, running
/// processes) without doing anything, unless `force`: the interface asks, then calls again with `force`.
#[tauri::command]
pub async fn update_install(app: AppHandle, force: bool) -> Result<Vec<String>, String> {
    let (update, bytes) = {
        let updates = app.state::<Updates>();
        let i = updates.inner.lock().unwrap();
        if !matches!(i.snap.phase, Phase::Ready { .. }) {
            return Err("aucune mise à jour prête à installer".into());
        }
        (i.found.clone(), i.bytes.clone())
    };
    let (Some(update), Some(bytes)) = (update, bytes) else { return Err("aucune mise à jour téléchargée".into()) };
    update.verify(&bytes).map_err(|e| e.to_string())?;
    if !force {
        let wss: Vec<_> = app.state::<Core>().app.lock().unwrap().workspaces().map(|w| w.id).collect();
        let (dirty, running) = crate::close_check(&app, &wss).await;
        if !(dirty.is_empty() && running.is_empty()) {
            return Ok(dirty.into_iter().chain(running).collect());
        }
    }
    set_phase(&app, Phase::Installing { version: update.version.clone() });
    // Written before the installer starts: a version that is not this one at the next launch means it did not finish.
    if let Some(file) = pending_file(&app) {
        let text = serde_json::json!({ "version": update.version }).to_string();
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        std::fs::write(&file, text).map_err(|e| format!("écriture de {} impossible : {e}", file.display()))?;
    }
    // Every child process stops first: a running `node.exe` or `rust-analyzer.exe` would lock files the installer replaces.
    crate::quit::wind_down(&app).await;
    // Windows: the installer starts and this process exits, nothing below runs.
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await.map_err(|e| e.to_string())?;
    match installed {
        Ok(()) => app.restart(),
        Err(e) => {
            // The servers are stopped: start again rather than leave a half-alive IDE (« Relancer l'installation » is offered).
            eprintln!("update install failed: {e}");
            app.restart()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_follows_channel_and_ignores_trailing_slash() {
        assert_eq!(endpoint("https://x.test/u/", UpdateChannel::Stable), "https://x.test/u/stable.json");
        assert_eq!(endpoint("https://x.test/u", UpdateChannel::Beta), "https://x.test/u/beta.json");
    }
}
