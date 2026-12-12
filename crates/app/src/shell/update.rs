//! Updates of the IDE itself (`src-tauri/src/update.rs` and `tauri-plugin-updater`, ported): the same channel files
//! (`stable.json` / `beta.json`), key and installer switches as the Tauri app. The download is never automatic; a
//! package is used only if the publisher signed it, for the version the channel announces.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_core::settings::UpdateChannel;
use absinthe_i18n::tr;
use base64::Engine as _;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde::Deserialize;

use super::Shell;

/// Where the channel files live; `ABSINTHE_UPDATE_BASE_URL` overrides it, at run time (tests) or at build time.
const DEFAULT_BASE: &str = "https://github.com/seoloon/absintheIDE/releases/download/updates";

/// The publisher's minisign key (`plugins.updater.pubkey` of `tauri.conf.json`, decoded).
const PUBLIC_KEY: &str = "RWR8GSE4C6XNmKvxiMa0u5faoDgXi3aDXcTRaVj3Sq51Hmlf7XK4xAti";

/// This app's entry in a channel file. Not the Tauri app's (`windows-x86_64-nsis`): until the GPUI app replaces it, the
/// channel carries Tauri installers, which this app must never install.
const PLATFORM: &str = if cfg!(all(windows, target_arch = "x86_64")) {
    "windows-x86_64-gpui"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "darwin-aarch64-gpui"
} else if cfg!(target_os = "macos") {
    "darwin-x86_64-gpui"
} else {
    "unsupported"
};

/// A download that sends nothing for this long is given up.
const STALL: Duration = Duration::from_secs(60);

const AT_START: &str = "install-at-startup";
const PENDING: &str = "pending-update.json";

#[derive(Clone, Default, PartialEq, Debug)]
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

#[derive(Clone, Default)]
pub struct Snapshot {
    /// Unix seconds of the last successful check.
    pub last_check: Option<i64>,
    pub phase: Phase,
}

/// The announced version, with this platform's package.
#[derive(Clone)]
struct Found {
    version: String,
    notes: Option<String>,
    url: String,
    signature: String,
}

#[derive(Default)]
pub(super) struct Updates {
    inner: Mutex<Inner>,
    listeners: Mutex<Vec<UnboundedSender<()>>>,
}

struct Inner {
    snap: Snapshot,
    found: Option<Found>,
    bytes: Option<Arc<Vec<u8>>>,
    base: String,
    key: String,
}

impl Default for Inner {
    fn default() -> Self {
        let base = std::env::var("ABSINTHE_UPDATE_BASE_URL").ok().or_else(|| option_env!("ABSINTHE_UPDATE_BASE_URL").map(String::from)).unwrap_or_else(|| DEFAULT_BASE.into());
        // Another key only in a development build, to try an update against a test server.
        let key = std::env::var("ABSINTHE_UPDATE_PUBKEY").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| PUBLIC_KEY.into());
        Self { snap: Snapshot::default(), found: None, bytes: None, base, key }
    }
}

impl Updates {
    fn set<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        let out = f(&mut self.inner.lock().unwrap());
        self.listeners.lock().unwrap().retain(|l| l.unbounded_send(()).is_ok());
        out
    }

    fn set_phase(&self, phase: Phase) {
        self.set(|i| i.snap.phase = phase);
    }

    fn key(&self) -> String {
        self.inner.lock().unwrap().key.clone()
    }
}

#[derive(Deserialize)]
struct Channel {
    version: String,
    notes: Option<String>,
    platforms: HashMap<String, Package>,
}

#[derive(Deserialize)]
struct Package {
    url: String,
    signature: String,
}

/// `<base>/<channel>.json`, the base without a trailing slash.
fn endpoint(base: &str, channel: UpdateChannel) -> String {
    let file = match channel {
        UpdateChannel::Stable => "stable.json",
        UpdateChannel::Beta => "beta.json",
    };
    format!("{}/{file}", base.trim_end_matches('/'))
}

/// The update a channel file announces to `current`, if it is newer. Not published for this platform: an error.
fn announced(json: &[u8], current: &str) -> Result<Option<Found>, String> {
    let mut c: Channel = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let version = |v: &str| semver::Version::parse(v.trim_start_matches('v')).map_err(|e| format!("{v} : {e}"));
    let new = version(&c.version)?;
    if new <= version(current)? {
        return Ok(None);
    }
    let p = c.platforms.remove(PLATFORM).ok_or(tr!("rs.app.update.the_latest_version_is_not"))?;
    // The parsed version, never the text: it names files (`package`).
    Ok(Some(Found { version: new.to_string(), notes: c.notes, url: p.url, signature: p.signature }))
}

/// `bytes` are what the publisher signed, for `version`: the channel file itself is not signed, so without the second
/// check an altered one could announce a new number over an old, validly signed package.
fn verify(bytes: &[u8], signature: &str, key: &str, version: &str) -> Result<(), String> {
    let refused = |e: &dyn std::fmt::Display| tr!("rs.app.update.package_refused", e = e);
    let key = minisign_verify::PublicKey::from_base64(key).map_err(|e| refused(&e))?;
    let text = base64::engine::general_purpose::STANDARD.decode(signature.trim()).map_err(|e| refused(&e))?;
    let signature = minisign_verify::Signature::decode(&String::from_utf8_lossy(&text)).map_err(|e| refused(&e))?;
    key.verify(bytes, &signature, false).map_err(|e| refused(&e))?;
    // Covered by the signature, so read only now: `timestamp:…\tfile:…\tversion:1.2.3`.
    let signed = signature.trusted_comment().split('\t').find_map(|f| f.trim().strip_prefix("version:"));
    if signed.map(|v| v.trim_start_matches('v')) == Some(version) {
        return Ok(());
    }
    Err(refused(&format!("{} ≠ {version}", signed.unwrap_or("?"))))
}

/// HTTPS only, its redirects included, except in a development build (a test server on this machine).
fn client() -> reqwest::ClientBuilder {
    reqwest::Client::builder().user_agent("AbsintheIDE (updater)").https_only(!cfg!(debug_assertions))
}

/// The downloaded package kept on disk, so quitting (or a failed installation) does not download it again.
/// It is verified against the channel's signature before use, never trusted for being there.
fn package(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("{version}.bin"))
}

/// Removes the kept packages, and the installers already run.
fn forget_packages(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "bin" || x == "part" || x == "exe") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Written aside then renamed: a cut write never leaves a half package under the final name.
fn keep_package(dir: &Path, version: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    forget_packages(dir);
    let part = dir.join(format!("{version}.part"));
    std::fs::write(&part, bytes)?;
    std::fs::rename(part, package(dir, version))
}

/// The version `pending-update.json` was written for, when the running one is not it.
fn unfinished(text: &str, current: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(text).ok()?["version"].as_str().filter(|v| *v != current).map(String::from)
}

/// One argument of this run for the installer's `/ARGS`, which starts the new version with it: quoted as Windows
/// programs read it, and when it holds a `/`, which NSIS would take for a switch of its own.
#[cfg(windows)]
fn nsis_arg(arg: &std::ffi::OsStr) -> std::ffi::OsString {
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    let (quote, backslash) = (u16::from(b'"'), u16::from(b'\\'));
    let quoted = arg.is_empty() || arg.encode_wide().any(|c| [b' ', b'\t', b'/'].map(u16::from).contains(&c));
    let mut out = Vec::new();
    if quoted {
        out.push(quote);
    }
    let mut slashes = 0;
    for c in arg.encode_wide() {
        if c == quote {
            // 2n + 1 backslashes before a quote inside the argument.
            out.extend(std::iter::repeat_n(backslash, slashes + 1));
        }
        slashes = if c == backslash { slashes + 1 } else { 0 };
        out.push(c);
    }
    if quoted {
        out.extend(std::iter::repeat_n(backslash, slashes));
        out.push(quote);
    }
    std::ffi::OsString::from_wide(&out)
}

/// Starts the NSIS installer: a progress bar alone (`/P`), over the installed version (`/UPDATE`), then the new version
/// with this run's arguments (`/R /ARGS`). What `tauri-plugin-updater` passes.
#[cfg(windows)]
fn start_installer(installer: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt as _;
    let mut c = std::process::Command::new(installer);
    // Not from the install folder: the installer replaces it.
    c.current_dir(std::env::temp_dir()).args(["/P", "/UPDATE", "/R", "/ARGS"]);
    for arg in std::env::args_os().skip(1) {
        c.raw_arg(nsis_arg(&arg));
    }
    c.spawn().map(drop)
}

/// The `.app` this runs from.
#[cfg(target_os = "macos")]
fn bundle() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    exe.ancestors().find(|d| d.extension().is_some_and(|x| x == "app")).map(PathBuf::from).ok_or_else(|| std::io::ErrorKind::Unsupported.into())
}

/// The app of `archive` (an `.app.tar.gz`), unpacked in `to`.
#[cfg(any(target_os = "macos", test))]
fn unpack(archive: &[u8], to: &Path) -> std::io::Result<PathBuf> {
    let new = to.join("new");
    tar::Archive::new(flate2::read::GzDecoder::new(archive)).unpack(&new)?;
    let app = std::fs::read_dir(&new)?.flatten().map(|e| e.path()).find(|p| p.join("Contents").join("MacOS").is_dir());
    app.ok_or_else(|| std::io::ErrorKind::InvalidData.into())
}

/// Puts the app of `archive` in the place of `bundle`, which comes back if that fails. Beside it: each move is then a
/// rename, on the same disk.
#[cfg(any(target_os = "macos", test))]
fn replace_bundle(archive: &[u8], bundle: &Path) -> std::io::Result<()> {
    let work = tempfile::Builder::new().prefix(".absinthe-update").tempdir_in(bundle.parent().unwrap_or(bundle))?;
    let (new, old) = (unpack(archive, work.path())?, work.path().join("old"));
    std::fs::rename(bundle, &old)?;
    if let Err(e) = std::fs::rename(&new, bundle) {
        if std::fs::rename(&old, bundle).is_err() {
            // The old app is all there is left: never deleted with the folder.
            tracing::error!("ancienne version restée dans {}", work.keep().display());
        }
        return Err(e);
    }
    Ok(())
}

/// Run as root: `$1` the verified archive, `$2` its SHA-256, `$3` the app. Everything root puts in place is unpacked by
/// root, from its own copy of the archive, checked there: no process of the user can swap it while the password is asked.
#[cfg(target_os = "macos")]
const REPLACE_AS_ROOT: &str = r#"set -eu
app=$3
work=$(mktemp -d /private/var/root/absinthe-update.XXXXXX)
trap 'rm -rf "$work"' EXIT
cp "$1" "$work/update.tar.gz"
echo "$2  $work/update.tar.gz" | shasum -a 256 -c - >/dev/null
mkdir "$work/new"
tar -xzf "$work/update.tar.gz" -C "$work/new"
set -- "$work"/new/*.app
test $# -eq 1 -a -d "$1"
chown -R root:admin "$1"
chmod -R go-w "$1"
mv "$app" "$work/old"
mv "$1" "$app" || { mv "$work/old" "$app" || trap - EXIT; exit 1; }
"#;

/// As `replace_bundle`, where only an administrator may write: macOS asks for the password.
#[cfg(target_os = "macos")]
fn replace_bundle_as_admin(archive: &[u8], bundle: &Path) -> std::io::Result<()> {
    let work = tempfile::Builder::new().prefix("absinthe-update").tempdir()?;
    let file = work.path().join("update.tar.gz");
    std::fs::write(&file, archive)?;
    let sum = absinthe_core::persist::fingerprint(archive);
    // The script and the paths are arguments, never part of the AppleScript.
    const ASK: &str = r#"on run argv
set {root, archive, digest, app} to {quoted form of item 1 of argv, quoted form of item 2 of argv, quoted form of item 3 of argv, quoted form of item 4 of argv}
do shell script "/bin/sh -c " & root & " sh " & archive & " " & digest & " " & app with administrator privileges
end run"#;
    let out = std::process::Command::new("/usr/bin/osascript").args(["-e", ASK, REPLACE_AS_ROOT]).arg(&file).arg(&sum).arg(bundle).output()?;
    if out.status.success() {
        return Ok(());
    }
    Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, String::from_utf8_lossy(&out.stderr).trim().to_string()))
}

/// Installs the update over the running app, which keeps running from its moved files until it quits.
#[cfg(target_os = "macos")]
fn install_bundle(archive: &[u8]) -> Result<(), String> {
    let bundle = bundle().map_err(|e| e.to_string())?;
    replace_bundle(archive, &bundle)
        .or_else(|e| if e.kind() == std::io::ErrorKind::PermissionDenied { replace_bundle_as_admin(archive, &bundle) } else { Err(e) })
        .map_err(|e| tr!("rs.app.update.cannot_write", a0 = bundle.display(), e = e))?;
    // The Finder reads the new version and icon again.
    let _ = std::process::Command::new("/usr/bin/touch").arg(&bundle).status();
    Ok(())
}

impl Shell {
    fn updates_dir(&self) -> PathBuf {
        self.store.data_dir().join("updates")
    }

    pub fn update_state(&self) -> Snapshot {
        self.updates.inner.lock().unwrap().snap.clone()
    }

    /// Wakes at each change of `update_state`.
    pub fn update_changed(&self) -> UnboundedReceiver<()> {
        let (tx, rx) = unbounded();
        self.updates.listeners.lock().unwrap().push(tx);
        rx
    }

    /// At startup: an installation that did not finish is reported. Whether « Au prochain démarrage » was asked (once).
    pub fn update_setup(&self) -> bool {
        let dir = self.updates_dir();
        if let Ok(text) = std::fs::read_to_string(dir.join(PENDING)) {
            match unfinished(&text, env!("CARGO_PKG_VERSION")) {
                Some(version) => self.updates.set_phase(Phase::Incomplete { version }),
                // Installed: its package and its installer are of no more use.
                None => {
                    let _ = std::fs::remove_file(dir.join(PENDING));
                    forget_packages(&dir);
                }
            }
        }
        std::fs::remove_file(dir.join(AT_START)).is_ok()
    }

    pub fn update_at_next_start(&self) -> Result<(), String> {
        let dir = self.updates_dir();
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(AT_START), "")).map_err(|e| e.to_string())
    }

    /// Asks the channel for a newer version. A failure keeps what was already known (an announced or downloaded
    /// version); a background one (`manual` false) shows nothing at all.
    pub fn update_check(self: &Arc<Self>, manual: bool) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let this = self.clone();
        let running = self.spawn(async move { this.check_update(manual).await });
        async move { running.await.unwrap_or(Ok(())) }
    }

    async fn check_update(&self, manual: bool) -> Result<(), String> {
        // Tested and claimed under one lock: two callers never check at once.
        let claimed = self.updates.set(|i| {
            let busy = matches!(i.snap.phase, Phase::Checking | Phase::Downloading { .. } | Phase::Installing { .. });
            (!busy).then(|| (std::mem::replace(&mut i.snap.phase, Phase::Checking), i.base.clone(), i.key.clone()))
        });
        let Some((previous, base, key)) = claimed else { return Ok(()) };
        let asked = async {
            let client = client().timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
            let answer = client.get(endpoint(&base, self.store.load_settings().update_channel)).header("Accept", "application/json").send().await.map_err(|e| e.to_string())?;
            if !answer.status().is_success() {
                return Err(tr!("rs.app.update.no_version_published_on_this").to_string());
            }
            announced(&answer.bytes().await.map_err(|e| e.to_string())?, env!("CARGO_PKG_VERSION"))
        };
        match asked.await {
            Ok(found) => {
                let (dir, wanted) = (self.updates_dir(), found.clone());
                let bytes = tokio::task::spawn_blocking(move || {
                    let Some(f) = wanted else {
                        forget_packages(&dir);
                        return None;
                    };
                    let bytes = std::fs::read(package(&dir, &f.version)).ok()?;
                    verify(&bytes, &f.signature, &key, &f.version).is_ok().then(|| Arc::new(bytes))
                })
                .await
                .unwrap_or_default();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs() as i64);
                self.updates.set(|i| {
                    i.snap.last_check = now;
                    i.snap.phase = match &found {
                        Some(f) if bytes.is_some() => Phase::Ready { version: f.version.clone() },
                        Some(f) => Phase::Available { version: f.version.clone(), notes: f.notes.clone() },
                        None => Phase::Idle,
                    };
                    i.found = found;
                    i.bytes = bytes;
                });
                Ok(())
            }
            Err(message) => {
                let keep = !manual || matches!(previous, Phase::Available { .. } | Phase::Ready { .. } | Phase::Incomplete { .. });
                self.updates.set_phase(if keep { previous } else { Phase::Error { message: message.clone() } });
                Err(message)
            }
        }
    }

    /// Downloads and verifies the announced version.
    pub fn update_download(self: &Arc<Self>) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let this = self.clone();
        let running = self.spawn(async move { this.download_update().await });
        async move { running.await.unwrap_or(Ok(())) }
    }

    async fn download_update(&self) -> Result<(), String> {
        let claimed = self.updates.set(|i| {
            if matches!(i.snap.phase, Phase::Downloading { .. } | Phase::Ready { .. } | Phase::Installing { .. }) {
                return Ok(None);
            }
            let found = i.found.clone().ok_or(tr!("rs.app.update.no_update_to_download"))?;
            i.snap.phase = Phase::Downloading { version: found.version.clone(), done: 0, total: None };
            Ok::<_, String>(Some(found))
        });
        let Some(found) = claimed? else { return Ok(()) };
        let version = found.version.clone();
        let result = async {
            let bytes = self.fetch(&found).await?;
            let (dir, key) = (self.updates_dir(), self.updates.key());
            tokio::task::spawn_blocking(move || {
                verify(&bytes, &found.signature, &key, &found.version)?;
                // Not kept (disk full): the update still installs from memory.
                if let Err(e) = keep_package(&dir, &found.version, &bytes) {
                    tracing::warn!("mise à jour non gardée sur le disque : {e}");
                }
                Ok::<_, String>(bytes)
            })
            .await
            .map_err(|e| e.to_string())?
        }
        .await;
        match result {
            Ok(bytes) => {
                self.updates.set(|i| {
                    i.bytes = Some(Arc::new(bytes));
                    i.snap.phase = Phase::Ready { version };
                });
                Ok(())
            }
            Err(message) => {
                // The announced version stays: « Réessayer » checks and downloads again, nothing was changed.
                self.updates.set_phase(Phase::Error { message: message.clone() });
                Err(message)
            }
        }
    }

    /// `found`'s package as received, its progress shown.
    async fn fetch(&self, found: &Found) -> Result<Vec<u8>, String> {
        let client = client().connect_timeout(STALL).read_timeout(STALL).build().map_err(|e| e.to_string())?;
        let explain = |e: reqwest::Error| if e.is_timeout() { tr!("rs.app.update.the_download_no_longer_answers").to_string() } else { e.to_string() };
        let mut answer = client.get(&found.url).header("Accept", "application/octet-stream").send().await.map_err(explain)?;
        if !answer.status().is_success() {
            return Err(tr!("rs.app.plugins.answer", url = found.url, status = answer.status().as_u16()));
        }
        let total = answer.content_length();
        let (mut bytes, mut last) = (Vec::new(), Instant::now());
        while let Some(chunk) = answer.chunk().await.map_err(explain)? {
            bytes.extend_from_slice(&chunk);
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                self.updates.set_phase(Phase::Downloading { version: found.version.clone(), done: bytes.len() as u64, total });
            }
        }
        Ok(bytes)
    }

    /// Stops everything the IDE started and installs the downloaded update. `Ok(true)`: the app must quit now (Windows:
    /// the installer, or this version again if it could not start, takes over) or restart (macOS: the new version is
    /// already in place); `Ok(false)`: already asked.
    pub fn update_install(self: &Arc<Self>) -> impl std::future::Future<Output = Result<bool, String>> + use<> {
        let this = self.clone();
        let running = self.spawn(async move { this.install_update().await });
        async move { running.await.unwrap_or(Ok(false)) }
    }

    async fn install_update(&self) -> Result<bool, String> {
        // Claimed first: a second click does nothing. Given back if it fails before anything is stopped.
        let claimed = self.updates.set(|i| {
            let ready = match &i.snap.phase {
                Phase::Ready { version } => Phase::Installing { version: version.clone() },
                Phase::Installing { .. } => return Ok(None),
                _ => return Err(tr!("rs.app.update.no_update_ready_to_install")),
            };
            let what = i.found.clone().zip(i.bytes.clone()).ok_or(tr!("rs.app.update.no_downloaded_update"))?;
            i.snap.phase = ready;
            Ok(Some(what))
        });
        let Some((found, bytes)) = claimed? else { return Ok(false) };
        let version = found.version.clone();
        let (dir, key) = (self.updates_dir(), self.updates.key());
        // Verified and written before anything is stopped.
        let prepared = tokio::task::spawn_blocking(move || {
            verify(&bytes, &found.signature, &key, &found.version)?;
            let write = |path: PathBuf, data: &[u8]| match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, data)) {
                Ok(()) => Ok(path),
                Err(e) => Err(tr!("rs.app.update.cannot_write", a0 = path.display(), e = e)),
            };
            #[cfg(windows)]
            let installer = write(dir.join(format!("{}-setup.exe", found.version)), &bytes)?;
            // A version that is not this one at the next launch means the installation did not finish.
            let pending = write(dir.join(PENDING), serde_json::json!({ "version": found.version }).to_string().as_bytes())?;
            #[cfg(target_os = "macos")]
            if let Err(e) = install_bundle(&bytes) {
                // Nothing was changed, nothing is stopped: « Réessayer » is offered here.
                let _ = std::fs::remove_file(pending);
                return Err(e);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = pending;
            #[cfg(windows)]
            return Ok::<_, String>(installer);
            #[cfg(not(windows))]
            Ok::<_, String>(())
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        let installer = match prepared {
            Ok(path) => path,
            Err(e) => {
                self.updates.set_phase(Phase::Ready { version });
                return Err(e);
            }
        };
        // Every child process stops first: a running `node.exe` or `rust-analyzer.exe` would lock files the installer replaces.
        self.wind_down().await;
        #[cfg(not(windows))]
        let () = installer;
        #[cfg(windows)]
        if let Err(e) = start_installer(&installer) {
            // The servers are stopped: start again rather than leave a half-alive IDE (« Relancer l'installation » is offered).
            tracing::warn!("installation de la mise à jour : {e}");
            crate::instance::release();
            let again = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn());
            if let Err(e) = again {
                tracing::warn!("relance : {e}");
            }
        }
        Ok(true)
    }

    /// Everything before the exit: what the IDE started is stopped.
    #[cfg(target_os = "macos")]
    pub fn stop_all(self: &Arc<Self>) -> impl std::future::Future<Output = ()> + use<> {
        let this = self.clone();
        let stopped = self.spawn(async move { this.wind_down().await });
        async move {
            stopped.await;
        }
    }

    async fn wind_down(&self) {
        self.cargo_stop_all();
        self.dap.stop_all().await;
        self.lsp.shutdown_all().await;
        if let Some(agents) = self.agents.get() {
            agents.manager().shutdown().await;
        }
        self.db_forget_temporary(None).await;
    }

    /// What quitting would stop, terminals aside (`close_check`): Cargo runs, debugging sessions, agents in a turn,
    /// temporary databases.
    pub fn running(self: &Arc<Self>) -> impl std::future::Future<Output = Vec<String>> + use<> {
        let this = self.clone();
        let found = self.spawn(async move {
            let mut out = this.cargo_all_running();
            out.extend(this.dap.sessions().iter().filter(|s| s.parent.is_none()).map(|s| tr!("rs.app.app.debugging", a0 = s.name)));
            if let Some(agents) = this.agents.get() {
                out.extend(agents.manager().list().into_iter().filter(|i| i.state.in_turn()).map(|i| tr!("rs.agents.busy", title = i.title)));
            }
            out.extend(this.db_temporary_names().await);
            out
        });
        async move { found.await.unwrap_or_default() }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::io::{Read as _, Write as _};
    use std::sync::{Arc, Mutex};

    use absinthe_core::settings::UpdateChannel;
    use base64::Engine as _;

    use super::{announced, endpoint, forget_packages, keep_package, package, unfinished, verify, Phase, PLATFORM};
    use crate::shell::Shell;

    /// A `.sig` as `tauri signer sign` writes it, in base64, with `version` in its signed comment.
    fn sign(keys: &minisign::KeyPair, bytes: &[u8], version: &str) -> String {
        let comment = format!("timestamp:1700000000\tfile:setup.exe\tversion:{version}");
        let signed = minisign::sign(None, &keys.sk, bytes, Some(&comment), None).unwrap();
        base64::engine::general_purpose::STANDARD.encode(signed.into_string())
    }

    fn channel(version: &str, url: &str, signature: &str) -> Vec<u8> {
        serde_json::json!({ "version": version, "notes": "## New", "pub_date": "2026-12-12T00:00:00Z", "platforms": {
            PLATFORM: { "url": url, "signature": signature },
            "windows-x86_64-nsis": { "url": "https://x.test/tauri.exe", "signature": "s" },
        } })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn endpoint_follows_channel_and_ignores_trailing_slash() {
        assert_eq!(endpoint("https://x.test/u/", UpdateChannel::Stable), "https://x.test/u/stable.json");
        assert_eq!(endpoint("https://x.test/u", UpdateChannel::Beta), "https://x.test/u/beta.json");
    }

    #[test]
    fn only_a_newer_version_published_for_this_app_is_announced() {
        let at = |v: &str| announced(&channel("0.2.0-beta.2", "https://x.test/a.exe", "s"), v);
        assert_eq!(at("0.1.0").unwrap().unwrap().url, "https://x.test/a.exe");
        assert!(at("0.2.0-beta.1").unwrap().is_some());
        assert!(at("0.2.0-beta.2").unwrap().is_none() && at("0.2.0").unwrap().is_none(), "never a downgrade");
        // The Tauri app's installer alone: refused, never proposed.
        let tauri = br#"{"version":"9.0.0","platforms":{"windows-x86_64-nsis":{"url":"https://x.test/t.exe","signature":"s"}}}"#;
        assert!(announced(tauri, "0.1.0").is_err());
        assert!(announced(&channel("../../evil", "u", "s"), "0.1.0").is_err(), "the version names a file");
    }

    #[test]
    fn only_what_the_publisher_signed_for_that_version_is_accepted() {
        let (ours, theirs) = (minisign::KeyPair::generate_unencrypted_keypair().unwrap(), minisign::KeyPair::generate_unencrypted_keypair().unwrap());
        let key = ours.pk.to_base64();
        let sig = sign(&ours, b"setup", "0.2.0");
        assert_eq!(verify(b"setup", &sig, &key, "0.2.0"), Ok(()));
        assert!(verify(b"setuq", &sig, &key, "0.2.0").is_err(), "altered package");
        assert!(verify(b"setup", &sig, &key, "0.3.0").is_err(), "an old package under a new number");
        assert!(verify(b"setup", &sign(&theirs, b"setup", "0.2.0"), &key, "0.2.0").is_err(), "another key");
        let unversioned = base64::engine::general_purpose::STANDARD.encode(minisign::sign(None, &ours.sk, &b"setup"[..], None, None).unwrap().into_string());
        assert!(verify(b"setup", &unversioned, &key, "0.2.0").is_err(), "no signed version");
    }

    #[test]
    fn the_key_is_the_one_tauri_conf_json_carries() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../../../src-tauri/tauri.conf.json")).unwrap();
        let text = base64::engine::general_purpose::STANDARD.decode(conf["plugins"]["updater"]["pubkey"].as_str().unwrap()).unwrap();
        assert_eq!(String::from_utf8(text).unwrap().lines().nth(1), Some(super::PUBLIC_KEY));
    }

    #[test]
    fn pending_update_mismatch_offers_reinstall() {
        assert_eq!(unfinished(r#"{"version":"0.3.0"}"#, "0.2.0").as_deref(), Some("0.3.0"));
        assert_eq!(unfinished(r#"{"version":"0.3.0"}"#, "0.3.0"), None);
        assert_eq!(unfinished("cut", "0.2.0"), None);
    }

    #[test]
    fn only_the_latest_package_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        keep_package(dir, "0.2.0", b"a").unwrap();
        std::fs::write(dir.join("pending-update.json"), "{}").unwrap();
        std::fs::write(dir.join("0.2.0-setup.exe"), "ran").unwrap();
        keep_package(dir, "0.3.0", b"b").unwrap();
        assert!(!package(dir, "0.2.0").exists() && !dir.join("0.2.0-setup.exe").exists());
        assert_eq!(std::fs::read(package(dir, "0.3.0")).unwrap(), b"b");
        forget_packages(dir);
        assert!(!package(dir, "0.3.0").exists() && dir.join("pending-update.json").exists());
    }

    /// An `.app.tar.gz` holding `files`.
    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (path, text) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(text.len() as u64);
            h.set_mode(0o755);
            tar.append_data(&mut h, path, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn a_macos_app_is_replaced_whole_or_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Absinthe.app");
        let exe = app.join("Contents/MacOS/absinthe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(app.join("Contents/gone"), "").unwrap();
        assert!(super::replace_bundle(b"cut", &app).is_err());
        assert!(super::replace_bundle(&archive(&[("readme.txt", "no app")]), &app).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
        super::replace_bundle(&archive(&[("Absinthe.app/Contents/MacOS/absinthe", "new")]), &app).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert!(!app.join("Contents/gone").exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "nothing left beside the app");
    }

    #[cfg(windows)]
    #[test]
    fn the_installer_gets_this_run_s_arguments_back() {
        let q = |s: &str| super::nsis_arg(std::ffi::OsStr::new(s)).into_string().unwrap();
        assert_eq!(q(r"D:\projet"), r"D:\projet");
        assert_eq!(q(r"D:\mon projet\"), r#""D:\mon projet\\""#);
        assert_eq!(q("ssh://vps/srv"), r#""ssh://vps/srv""#, "NSIS would read `/srv` as a switch");
        assert_eq!(q(r#"a\"b"#), r#"a\\\"b"#);
    }

    type Files = Arc<Mutex<Vec<(&'static str, Vec<u8>)>>>;

    /// A server on this machine answering each path with its bytes, 404 otherwise; its address.
    fn serve(files: Files) -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in server.incoming().flatten() {
                let mut request = [0; 2048];
                let n = s.read(&mut request).unwrap_or(0);
                let path = String::from_utf8_lossy(&request[..n]).split(' ').nth(1).unwrap_or_default().to_string();
                let body = files.lock().unwrap().iter().find(|(p, _)| *p == path).map(|(_, b)| b.clone());
                let (status, body) = body.map_or(("404 Not Found", Vec::new()), |b| ("200 OK", b));
                let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).and_then(|()| s.write_all(&body));
            }
        });
        base
    }

    fn wait<T>(f: impl Future<Output = T>) -> T {
        futures::executor::block_on(f)
    }

    /// The whole way against a server: announced, an altered package refused, the right one ready, and ready again
    /// after a restart without another download.
    #[test]
    fn an_update_is_checked_downloaded_and_kept() {
        let keys = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let files: Files = Arc::default();
        let base = serve(files.clone());
        let publish = |package: &[u8]| {
            let json = channel("99.0.0", &format!("{base}/setup.exe"), &sign(&keys, b"the installer", "99.0.0"));
            *files.lock().unwrap() = vec![("/stable.json", json.clone()), ("/beta.json", json), ("/setup.exe", package.to_vec())];
        };
        let data = tempfile::tempdir().unwrap();
        let start = || {
            let shell = Shell::new(data.path().to_path_buf());
            shell.updates.set(|i| (i.base, i.key) = (base.clone(), keys.pk.to_base64()));
            shell
        };
        let shell = start();
        assert!(wait(shell.update_check(true)).is_err(), "nothing published");
        assert!(matches!(shell.update_state().phase, Phase::Error { .. }));
        publish(b"something else");
        wait(shell.update_check(true)).unwrap();
        assert_eq!(shell.update_state().phase, Phase::Available { version: "99.0.0".into(), notes: Some("## New".into()) });
        assert!(wait(shell.update_download()).is_err());
        assert!(!package(&shell.updates_dir(), "99.0.0").exists(), "an altered package is never kept");
        publish(b"the installer");
        wait(shell.update_check(true)).unwrap();
        wait(shell.update_download()).unwrap();
        assert_eq!(shell.update_state().phase, Phase::Ready { version: "99.0.0".into() });
        files.lock().unwrap().retain(|(p, _)| *p != "/setup.exe");
        let again = start();
        wait(again.update_check(false)).unwrap();
        assert_eq!(again.update_state().phase, Phase::Ready { version: "99.0.0".into() });
        // The new version's first start.
        std::fs::write(again.updates_dir().join(super::PENDING), format!(r#"{{"version":"{}"}}"#, env!("CARGO_PKG_VERSION"))).unwrap();
        assert!(!again.update_setup());
        assert_eq!(std::fs::read_dir(again.updates_dir()).unwrap().count(), 0, "nothing left of the update");
    }
}
