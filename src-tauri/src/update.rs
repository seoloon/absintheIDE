//! Updates of the IDE itself (conception phase 6 §4): `tauri-plugin-updater` checks `stable.json` / `beta.json` (signed
//! artifacts, public key in `tauri.conf.json`), the download is never automatic, and installing goes through the same
//! safeguards as quitting. Every change of state is broadcast as the `update` event.
use absinthe_i18n::tr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_core::settings::UpdateChannel;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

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
    bytes: Option<Arc<Vec<u8>>>,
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

/// A download that sends nothing for this long is given up (the plugin sets no timeout on it).
const STALL: Duration = Duration::from_secs(60);

const AT_START: &str = "install-at-startup";

#[tauri::command]
pub fn update_at_next_start(app: AppHandle) -> Result<(), String> {
    let dir = updates_dir(&app).ok_or(tr!("rs.app.update.data_folder_not_found"))?;
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(AT_START), "")).map_err(|e| e.to_string())
}

fn updates_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("updates"))
}

fn pending_file(app: &AppHandle) -> Option<PathBuf> {
    updates_dir(app).map(|d| d.join("pending-update.json"))
}

/// The downloaded package kept on disk, so quitting (or a failed installation) does not download it again.
/// It is verified against the channel's signature before use, never trusted for being there.
fn package(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("{version}.bin"))
}

/// Removes every kept package but `keep`'s.
fn forget_packages(dir: &Path, keep: Option<&str>) {
    let keep = keep.map(|v| package(dir, v));
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "bin" || x == "part") && Some(&path) != keep.as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Written aside then renamed: a cut write never leaves a half package under the final name.
fn keep_package(dir: &Path, version: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    forget_packages(dir, None);
    let part = dir.join(format!("{version}.part"));
    std::fs::write(&part, bytes)?;
    std::fs::rename(part, package(dir, version))
}

/// The kept package of `update`, if it is there and its signature matches.
async fn kept(app: &AppHandle, update: &Update) -> Option<Arc<Vec<u8>>> {
    let (dir, update) = (updates_dir(app)?, update.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(package(&dir, &update.version)).ok()?;
        update.verify(&bytes).is_ok().then(|| Arc::new(bytes))
    })
    .await
    .ok()?
}

fn explain(e: &Error) -> String {
    match e {
        Error::ReleaseNotFound => tr!("rs.app.update.no_version_published_on_this").into(),
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => tr!("rs.app.update.the_latest_version_is_not").into(),
        e => e.to_string(),
    }
}

/// The version `pending-update.json` was written for, when the running one is not it.
fn unfinished(text: &str, current: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(text).ok()?["version"].as_str().filter(|v| *v != current).map(String::from)
}

/// Registers the state, reports an installation that did not finish, and starts the periodic check.
pub fn setup(app: &AppHandle) {
    let current = app.package_info().version.to_string();
    let mut phase = Phase::Idle;
    if let Some(file) = pending_file(app)
        && let Ok(text) = std::fs::read_to_string(&file)
    {
        match unfinished(&text, &current) {
            Some(version) => phase = Phase::Incomplete { version },
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
    }
    app.manage(Updates { inner: Mutex::new(Inner { snap: Snapshot { current, last_check: None, phase }, ..Inner::default() }) });
    // « Au prochain démarrage »: asked once. The version is checked and verified again; anything that closing would
    // lose leaves it ready, for the user to start.
    if let Some(flag) = updates_dir(app).map(|d| d.join(AT_START))
        && std::fs::remove_file(flag).is_ok()
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if check_now(&app, false).await.is_ok()
                && let Err(e) = update_install(app, false).await
            {
                tracing::warn!("installation au démarrage : {e}");
            }
        });
    }
    // A development build has nothing to update, unless a test server is given.
    if cfg!(debug_assertions) && std::env::var_os("ABSINTHE_UPDATE_BASE_URL").is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The only automatic network access: never during the first minute (startup stays offline).
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            let mut wait = Duration::from_secs(24 * 3600);
            // A failed check (offline at that moment) is tried again within the hour, not the next day.
            if settings(&app).await.update_auto_check {
                if check_now(&app, false).await.is_err() {
                    wait = Duration::from_secs(3600);
                }
                // The plugins at the same moment (no index added: no request).
                match crate::plugins::plugins_browse(app.clone()).await {
                    Ok(found) if found.updates() > 0 => {
                        let _ = app.emit("plugin-updates", found.updates());
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("mises à jour des plugins : {e}"),
                }
            }
            tokio::time::sleep(wait).await;
        }
    });
}

async fn settings(app: &AppHandle) -> absinthe_core::settings::Settings {
    let store = app.state::<Core>().store.clone();
    tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.unwrap_or_default()
}

/// Asks the channel for a newer version. A failure keeps what was already known (an announced or downloaded version);
/// a background one (`manual` false) shows nothing at all.
async fn check_now(app: &AppHandle, manual: bool) -> Result<(), String> {
    // Tested and claimed under one lock: two callers never check at once.
    let mut previous = None;
    set(app, |i| {
        if !matches!(i.snap.phase, Phase::Checking | Phase::Downloading { .. } | Phase::Installing { .. }) {
            previous = Some(std::mem::replace(&mut i.snap.phase, Phase::Checking));
        }
    });
    let Some(previous) = previous else { return Ok(()) };
    let result = async {
        let url = endpoint(&base_url(), settings(app).await.update_channel).parse::<tauri::Url>().map_err(|e| tr!("rs.app.update.invalid_address", e = e))?;
        let updater = app.updater_builder().endpoints(vec![url]).map_err(|e| explain(&e))?.timeout(Duration::from_secs(20)).build().map_err(|e| explain(&e))?;
        updater.check().await.map_err(|e| explain(&e))
    }
    .await;
    match result {
        Ok(found) => {
            let bytes = match &found {
                Some(u) => kept(app, u).await,
                None => {
                    if let Some(dir) = updates_dir(app) {
                        forget_packages(&dir, None);
                    }
                    None
                }
            };
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).ok();
            set(app, |i| {
                i.snap.last_check = now;
                i.snap.phase = match &found {
                    Some(u) if bytes.is_some() => Phase::Ready { version: u.version.clone() },
                    Some(u) => Phase::Available { version: u.version.clone(), notes: u.body.clone() },
                    None => Phase::Idle,
                };
                i.found = found;
                i.bytes = bytes;
            });
            Ok(())
        }
        Err(message) => {
            let keep = !manual || matches!(previous, Phase::Available { .. } | Phase::Ready { .. } | Phase::Incomplete { .. });
            set_phase(app, if keep { previous } else { Phase::Error { message: message.clone() } });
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
    check_now(&app, true).await
}

/// Downloads and verifies the announced version (the plugin refuses a signature that does not match).
#[tauri::command]
pub async fn update_download(app: AppHandle) -> Result<(), String> {
    let mut claimed = None;
    set(&app, |i| {
        if matches!(i.snap.phase, Phase::Downloading { .. } | Phase::Ready { .. } | Phase::Installing { .. }) {
            claimed = Some(None);
        } else if let Some(found) = i.found.clone() {
            i.snap.phase = Phase::Downloading { version: found.version.clone(), done: 0, total: None };
            claimed = Some(Some(found));
        }
    });
    let Some(found) = claimed.ok_or(tr!("rs.app.update.no_update_to_download"))? else { return Ok(()) };
    let version = found.version.clone();
    let seen = Arc::new(Mutex::new(Instant::now()));
    let (mut done, mut last) = (0u64, Instant::now());
    let (handle, progress, alive) = (app.clone(), version.clone(), seen.clone());
    let download = found.download(
        move |n, total| {
            done += n as u64;
            *alive.lock().unwrap() = Instant::now();
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                set_phase(&handle, Phase::Downloading { version: progress.clone(), done, total });
            }
        },
        || {},
    );
    let stalled = async {
        while seen.lock().unwrap().elapsed() < STALL {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    };
    let result = tokio::select! {
        r = download => r.map_err(|e| explain(&e)),
        () = stalled => Err(tr!("rs.app.update.the_download_no_longer_answers").into()),
    };
    match result {
        Ok(bytes) => {
            let bytes = Arc::new(bytes);
            if let Some(dir) = updates_dir(&app) {
                let (v, b) = (version.clone(), bytes.clone());
                // Not kept (disk full): the update still installs from memory.
                if let Ok(Err(e)) = tauri::async_runtime::spawn_blocking(move || keep_package(&dir, &v, &b)).await {
                    tracing::warn!("mise à jour non gardée sur le disque : {e}");
                }
            }
            set(&app, |i| {
                i.bytes = Some(bytes);
                i.snap.phase = Phase::Ready { version };
            });
            Ok(())
        }
        Err(message) => {
            // The announced version stays: « Réessayer » checks and downloads again, nothing was changed.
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
            return Err(tr!("rs.app.update.no_update_ready_to_install").into());
        }
        (i.found.clone(), i.bytes.clone())
    };
    let (Some(update), Some(bytes)) = (update, bytes) else { return Err(tr!("rs.app.update.no_downloaded_update").into()) };
    if !force {
        let wss: Vec<_> = app.state::<Core>().app.lock().unwrap().workspaces().map(|w| w.id).collect();
        let (dirty, running) = crate::close_check(&app, &wss).await;
        if !(dirty.is_empty() && running.is_empty()) {
            return Ok(dirty.into_iter().chain(running).collect());
        }
    }
    // Verified before anything is stopped, and claimed: a second click does nothing.
    update.verify(&bytes).map_err(|e| explain(&e))?;
    let mut claimed = false;
    set(&app, |i| {
        if matches!(i.snap.phase, Phase::Ready { .. }) {
            i.snap.phase = Phase::Installing { version: update.version.clone() };
            claimed = true;
        }
    });
    if !claimed {
        return Ok(Vec::new());
    }
    // Written before the installer starts: a version that is not this one at the next launch means it did not finish.
    if let Some(file) = pending_file(&app) {
        let text = serde_json::json!({ "version": update.version }).to_string();
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        std::fs::write(&file, text).map_err(|e| tr!("rs.app.update.cannot_write", a0 = file.display(), e = e))?;
    }
    // Every child process stops first: a running `node.exe` or `rust-analyzer.exe` would lock files the installer replaces.
    crate::quit::wind_down(&app).await;
    // Windows: the installer starts and this process exits, nothing below runs.
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(bytes.as_slice())).await.map_err(|e| e.to_string())?;
    match installed {
        Ok(()) => app.restart(),
        Err(e) => {
            // The servers are stopped: start again rather than leave a half-alive IDE (« Relancer l'installation » is offered).
            tracing::warn!("update install failed: {e}");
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

    #[test]
    fn pending_update_mismatch_offers_reinstall() {
        assert_eq!(unfinished(r#"{"version":"0.3.0"}"#, "0.2.0").as_deref(), Some("0.3.0"));
        assert_eq!(unfinished(r#"{"version":"0.3.0"}"#, "0.3.0"), None);
        assert_eq!(unfinished("cut", "0.2.0"), None);
    }

    #[test]
    fn only_the_latest_package_is_kept() {
        let dir = std::env::temp_dir().join(format!("absinthe-updates-{}", std::process::id()));
        keep_package(&dir, "0.2.0", b"a").unwrap();
        std::fs::write(dir.join("pending-update.json"), "{}").unwrap();
        keep_package(&dir, "0.3.0", b"b").unwrap();
        assert!(!package(&dir, "0.2.0").exists());
        assert_eq!(std::fs::read(package(&dir, "0.3.0")).unwrap(), b"b");
        forget_packages(&dir, None);
        assert!(!package(&dir, "0.3.0").exists() && dir.join("pending-update.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
