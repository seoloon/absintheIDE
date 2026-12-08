//! The project's profile (conception phase 3 §6: detected when the project opens and when a manifest changes), its
//! tasks (a visible terminal of the core each, titled with the task's name) and `.absinthe/run.toml`.
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{TermId, WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_core::trust::{Place, Trust, restricted_reason};
use absinthe_project::run_config::{self, RunConfig, RunConfigs};
use absinthe_project::tasks::{prepare, Prepared, TaskCommand, TaskState, Tasks};
use absinthe_project::ProjectProfile;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;
use crate::windows::{add_titled_panel, schedule_save};

#[derive(Default)]
pub struct Projects {
    /// The latest profile of each open project, with the detection that produced it (a newer one wins).
    profiles: Mutex<HashMap<WorkspaceId, (u64, ProjectProfile)>>,
    detections: AtomicU64,
    pub tasks: Arc<Tasks>,
}

impl Projects {
    pub(crate) fn profile(&self, ws: WorkspaceId) -> Option<ProjectProfile> {
        self.profiles.lock().unwrap().get(&ws).map(|(_, p)| p.clone())
    }

    /// The project closed (its terminals, tasks included, are closed with its panels).
    pub fn close(&self, ws: WorkspaceId) {
        self.profiles.lock().unwrap().remove(&ws);
        self.tasks.forget(ws);
    }
}

/// Files whose change can change the profile (and `.absinthe/run.toml`, whose configurations the windows list).
pub fn is_manifest(p: &Path) -> bool {
    const NAMES: [&str; 23] = [
        "Cargo.toml", "rust-toolchain", "rust-toolchain.toml", "package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml", "package-lock.json",
        "npm-shrinkwrap.json", "yarn.lock", "bun.lock", "bun.lockb", "tauri.conf.json", "tauri.conf.json5", "Tauri.toml", "pyproject.toml",
        "uv.lock", "requirements.txt", ".python-version", "compose.yaml", "compose.yml", ".env.example", "run.toml", "launch.toml",
    ];
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    NAMES.contains(&name) || name.starts_with("docker-compose.") || name == ".env"
}

fn root_of(core: &Core, ws: WorkspaceId) -> Option<PathBuf> {
    core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone())
}

pub(crate) fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or(tr!("rs.app.project.window_without_a_project"))?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.project.project_closed"))?))
}

pub(crate) async fn detect(core: &Core, ws: WorkspaceId, root: &Path) -> ProjectProfile {
    let n = core.project.detections.fetch_add(1, Ordering::Relaxed) + 1;
    let profile = absinthe_project::detect(core.fs.as_ref(), root).await;
    if root_of(core, ws).is_none() {
        return profile;
    }
    // The newest detection's profile, whichever ended last: an older one never replaces it, nor is it sent after it.
    let mut all = core.project.profiles.lock().unwrap();
    if all.get(&ws).is_none_or(|(seen, _)| *seen < n) {
        all.insert(ws, (n, profile));
    }
    all[&ws].1.clone()
}

/// Detects the project's profile again, then tells the windows (not blocking: reads in the background).
pub fn refresh(app: &AppHandle, ws: WorkspaceId) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<Core>();
        let Some(root) = root_of(&core, ws) else { return };
        let profile = detect(&core, ws, &root).await;
        core.sink.to_all(CoreEvent::ProjectProfile { workspace: ws, profile: serde_json::to_value(&profile).unwrap_or_default() });
    });
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectState {
    /// `None` until the first detection ends (a `projectProfile` event follows).
    profile: Option<ProjectProfile>,
    /// `.absinthe/run.toml`'s, in its order.
    runs: Vec<RunConfig>,
    /// Why `.absinthe/run.toml` could not be read.
    run_error: Option<String>,
    tasks: Vec<TaskState>,
}

/// What a window that opens (or a `projectProfile` event) needs: the profile, the run configurations, the tasks.
#[tauri::command]
pub async fn project_profile(core: State<'_, Core>, window: WindowId) -> Result<ProjectState, String> {
    let (ws, root) = project(&core, &window)?;
    let (runs, run_error) = match RunConfigs::load(core.fs.as_ref(), &root).await {
        Ok(r) => {
            let twice = r.duplicates().iter().map(|n| format!("« {n} »")).collect::<Vec<_>>().join(", ");
            let error = (!twice.is_empty()).then(|| tr!("rs.app.project.appears_several_times_in_only", twice = twice, a0 = run_config::FILE));
            (r.runs, error)
        }
        Err(e) => (Vec::new(), Some(e)),
    };
    Ok(ProjectState { profile: core.project.profile(ws), runs, run_error, tasks: core.project.tasks.of(ws) })
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TaskOutcome {
    Started { panel: PanelInfo },
    /// A `.absinthe/run.toml` configuration not allowed yet: show `command`, then `task_approve(hash)`.
    Approve { hash: String, command: TaskCommand },
}

/// Ends a task's processes (blocking: the process table), keeping its terminal and output.
async fn stop_term(app: &AppHandle, term: TermId) {
    let app = app.clone();
    let _ = blocking(move || app.state::<Terminals>().stop(term)).await;
}

/// Until the task's process ends (or its terminal is closed): then its state says so.
fn watch_exit(app: AppHandle, ws: WorkspaceId, task: String, term: TermId) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if !matches!(app.state::<Terminals>().exit_status(term), Ok(None)) {
                break;
            }
        }
        let core = app.state::<Core>();
        core.project.tasks.ended(&*core.sink, ws, &task, term);
    });
}

/// « Exécuter » (`Maj+F10`): the task `id` (a detected script, or `run:<name>`) in a new terminal of this window. A task
/// already running is stopped first (the window asked).
#[tauri::command]
pub async fn task_run(app: AppHandle, core: State<'_, Core>, window: WindowId, id: String) -> Result<TaskOutcome, String> {
    let (ws, root) = project(&core, &window)?;
    let profile = match core.project.profile(ws) {
        Some(p) => p,
        None => detect(&core, ws, &root).await,
    };
    let runs = if id.starts_with("run:") { RunConfigs::load(core.fs.as_ref(), &root).await?.runs } else { Vec::new() };
    let (store, trust) = (core.store.clone(), core.trust.lock().unwrap().clone());
    let cmd = match blocking(move || prepare(&store, &trust, &root, &profile, &runs, &id)).await?? {
        Prepared::Confirm { hash, command } => return Ok(TaskOutcome::Approve { hash, command }),
        Prepared::Run(c) => c,
    };
    if let Some(term) = core.project.tasks.running(ws, &cmd.id) {
        stop_term(&app, term).await;
    }
    let term = core.project.tasks.run(&app.state::<Terminals>(), core.sink.clone(), ws, &cmd)?;
    watch_exit(app.clone(), ws, cmd.id.clone(), term);
    let panel = add_titled_panel(&core, ws, &window, None, PanelKind::Terminal { term_id: term }, None, cmd.name)?;
    schedule_save(&app, ws);
    Ok(TaskOutcome::Started { panel })
}

/// The user saw the command of the configuration whose fingerprint is `hash` and allowed it in this project.
#[tauri::command]
pub async fn task_approve(core: State<'_, Core>, window: WindowId, hash: String) -> Result<(), String> {
    let (_, root) = project(&core, &window)?;
    let store = core.store.clone();
    blocking(move || run_config::approve(&store, &root, &hash)).await?
}

/// « Arrêter » (`Ctrl+F2`): the task and every process it started; its terminal stays.
#[tauri::command]
pub async fn task_stop(app: AppHandle, core: State<'_, Core>, window: WindowId, id: String) -> Result<(), String> {
    let (ws, _) = project(&core, &window)?;
    if let Some(term) = core.project.tasks.running(ws, &id) {
        stop_term(&app, term).await;
    }
    Ok(())
}

/// « Enregistrer comme configuration… »: `config` added to `.absinthe/run.toml`, allowed at once (the IDE wrote it).
#[tauri::command]
pub async fn run_config_save(app: AppHandle, core: State<'_, Core>, window: WindowId, config: RunConfig) -> Result<(), String> {
    let (ws, root) = project(&core, &window)?;
    RunConfigs::save(core.fs.as_ref(), &root, &config).await?;
    let (store, hash) = (core.store.clone(), config.fingerprint());
    blocking(move || run_config::approve(&store, &root, &hash)).await??;
    refresh(&app, ws);
    Ok(())
}

/// « Installer » a recommended tool the user confirmed: its command (the profile's, never the window's) typed in a
/// new terminal of the project.
#[tauri::command]
pub async fn tool_install(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, id: String) -> Result<PanelInfo, String> {
    let (ws, root) = project(&core, &window)?;
    // Typed in the project folder: `cargo install` there follows its `.cargo/config.toml` and `rust-toolchain.toml`.
    require_trust(&core, &root).await?;
    let command = core.project.profile(ws).and_then(|p| p.recommended_tools.into_iter().find(|t| t.id == id)).and_then(|t| t.install).ok_or_else(|| tr!("rs.app.project.no_known_installation_for", id = id))?;
    let info = crate::terminals::open_in(app.clone(), core, terms, window, None, false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, command).await?;
    }
    Ok(info)
}

/// Whether `dir` is trusted (`Trust::covers`: its path and the folder on disk), and that folder: where a process of
/// the project runs, so it never looks up configuration (`.cargo`, `rust-toolchain.toml`) along a link's path.
/// Resolves `dir` off the async threads; the list is only compared, under its lock.
pub(crate) async fn place(core: &Core, dir: &Path) -> (bool, PathBuf) {
    place_in(&core.trust, dir).await
}

async fn place_in(trust: &Mutex<Trust>, dir: &Path) -> (bool, PathBuf) {
    let d = dir.to_path_buf();
    let (place, on_disk) = blocking(move || (Place::of(&d), absinthe_core::trust::canonical(&d))).await.unwrap_or_default();
    (trust.lock().unwrap().covers(&place), on_disk)
}

pub(crate) async fn trusted(core: &Core, dir: &Path) -> bool {
    place(core, dir).await.0
}

/// What runs the project's code checks first: refused, with why, in restricted mode; else the folder to run it in.
pub(crate) async fn require_trust(core: &Core, dir: &Path) -> Result<PathBuf, String> {
    gate(&core.trust, dir).await
}

/// `require_trust` on a list (the core's, or a test's).
pub(crate) async fn gate(trust: &Mutex<Trust>, dir: &Path) -> Result<PathBuf, String> {
    match place_in(trust, dir).await {
        (true, on_disk) => Ok(on_disk),
        _ => Err(restricted_reason().into()),
    }
}

/// Whether the window's project is trusted; the entries that make it so (« Retirer la confiance » removes them); the
/// folder « Faire confiance au dossier parent » offers; the list (« Réglages › Sécurité »).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustInfo {
    trusted: bool,
    covering: Vec<PathBuf>,
    parent: Option<PathBuf>,
    list: Vec<PathBuf>,
}

/// The parent folder offered, unless trusting it would trust far more than the project: a drive or share root, the
/// user's folder or one above it, the downloads.
fn offered_parent(root: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let parent = root.parent()?;
    let broad = parent.parent().is_none() || home.is_some_and(|h| h.starts_with(parent) || parent == h.join("Downloads") || parent == h.join("Téléchargements"));
    (!broad).then(|| parent.to_path_buf())
}

#[tauri::command]
pub async fn project_trust_get(core: State<'_, Core>, window: WindowId) -> Result<TrustInfo, String> {
    let (_, root) = project(&core, &window)?;
    let at = root.clone();
    let place = blocking(move || Place::of(&at)).await?;
    let trust = core.trust.lock().unwrap().clone();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    Ok(TrustInfo { trusted: trust.covers(&place), covering: trust.covering(&place), parent: offered_parent(&root, home.as_deref()), list: trust.list().to_vec() })
}

/// « Faire confiance » (the project, its parent folder, a folder added in « Réglages › Sécurité »).
#[tauri::command]
pub async fn project_trust_grant(app: AppHandle, path: String) -> Result<(), String> {
    if !Path::new(&path).is_dir() {
        return Err(tr!("rs.app.project.is_not_a_folder", path = path));
    }
    change_trust(&app, move |t| t.grant(Path::new(&path))).await
}

/// « Retirer la confiance »: the folder and the entries that covered it.
#[tauri::command]
pub async fn project_trust_revoke(app: AppHandle, path: String) -> Result<(), String> {
    change_trust(&app, move |t| t.revoke(Path::new(&path))).await
}

/// One change of the list at a time, saved before the next.
static SAVING: Mutex<()> = Mutex::new(());

/// Changes a copy of the list, saves it, then puts it in place (the list's lock is never held while the disk is
/// read or written). Then: the servers whose mode changes start again, the projects whose trust changed open their
/// Git again (or close it), and every window is told. Tasks and runs under way go on; the next ones are checked again.
async fn change_trust(app: &AppHandle, change: impl FnOnce(&mut Trust) -> bool + Send + 'static) -> Result<(), String> {
    let core = app.state::<Core>();
    let (trust, store) = (core.trust.clone(), core.store.clone());
    let changed = blocking(move || {
        let _one = SAVING.lock().unwrap();
        let before = trust.lock().unwrap().clone();
        let mut after = before.clone();
        if !change(&mut after) {
            return Ok(None);
        }
        after.save(&store).map_err(|e| format!("{} : {e}", store.trust_file().display()))?;
        *trust.lock().unwrap() = after;
        Ok::<_, String>(Some(before))
    })
    .await??;
    if let Some(before) = changed {
        announce(app, before).await;
    }
    Ok(())
}

/// The list changed from `before`: the servers whose mode changes start again, the open projects whose trust changed
/// open their Git again (or close it), and every window is told.
async fn announce(app: &AppHandle, before: Trust) {
    let core = app.state::<Core>();
    let after = core.trust.lock().unwrap().clone();
    let roots: Vec<(WorkspaceId, PathBuf)> = core.app.lock().unwrap().workspaces().map(|w| (w.id, w.root.clone())).collect();
    let list = after.list().to_vec();
    // The agents stop meanwhile, each waiting up to its cancel's grace: the windows are told now, not after.
    let (handle, b, a) = (app.clone(), before.clone(), after.clone());
    tauri::async_runtime::spawn(async move { crate::agents::trust_changed(&handle, &b, &a).await });
    let moved = blocking(move || roots.into_iter().filter(|(_, r)| before.is_trusted(r) != after.is_trusted(r)).map(|(ws, _)| ws).collect::<Vec<_>>()).await.unwrap_or_default();
    core.lsp.retrust();
    for ws in moved {
        tauri::async_runtime::spawn(crate::git::open(app.clone(), ws));
    }
    core.sink.to_all(CoreEvent::TrustChanged { trusted: list });
}

/// One resolution of the trusted folders at a time (a second one waits for it, then resolves what is still pending).
static RESOLVING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Resolves the trusted folders not resolved yet (`Trust::load` reads none: an offline share would stall the
/// startup), off the async threads: at startup, and when a project opens (a share reachable again). Waits at most
/// `wait`: a folder that resolves later still counts then, and the open projects it covers leave restricted mode.
pub(crate) async fn resolve_trust(app: &AppHandle, wait: Duration) {
    if app.state::<Core>().trust.lock().unwrap().unresolved().is_empty() {
        return;
    }
    let app = app.clone();
    let job = tauri::async_runtime::spawn(async move {
        let _one = RESOLVING.lock().await;
        let trust = app.state::<Core>().trust.clone();
        let before = trust.lock().unwrap().clone();
        if blocking(move || Trust::resolve_pending(&trust)).await.unwrap_or(false) {
            announce(&app, before).await;
        }
    });
    let _ = tokio::time::timeout(wait, job).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gate every project process goes through (dependencies, tasks, Cargo, tools): refused in restricted mode,
    /// else the folder on disk, so a link in the project never makes a process look up configuration along its path.
    #[tokio::test]
    async fn gate_refuses_restricted_and_gives_the_folder_on_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let (real, elsewhere) = (tmp.path().join("real"), tmp.path().join("elsewhere"));
        std::fs::create_dir_all(real.join("crate")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let trust = Mutex::new(Trust::default());
        assert_eq!(gate(&trust, &real).await, Err(restricted_reason().to_string()), "not trusted yet");
        trust.lock().unwrap().grant(&real);
        assert_eq!(gate(&trust, &real.join("crate")).await, Ok(absinthe_core::trust::canonical(&real.join("crate"))));
        assert_eq!(gate(&trust, &elsewhere).await, Err(restricted_reason().to_string()));
        assert_eq!(gate(&trust, &real.join("missing")).await, Err(restricted_reason().to_string()), "unresolvable: refused");
        // A trusted folder reached through a trusted link: the process runs in the folder itself, not the link.
        let alias = tmp.path().join("alias");
        #[cfg(windows)]
        let linked = std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(&alias).arg(&real).output().is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&real, &alias).is_ok();
        assert!(linked || !cfg!(windows), "junctions need no privilege on Windows");
        if linked {
            assert_eq!(gate(&trust, &alias).await, Err(restricted_reason().to_string()), "the link's path is not trusted");
            trust.lock().unwrap().grant(&alias);
            let on_disk = gate(&trust, &alias.join("crate")).await.unwrap();
            assert_eq!(on_disk, absinthe_core::trust::canonical(&real.join("crate")));
            assert!(!on_disk.starts_with(&alias), "{}", on_disk.display());
        }
    }

    #[test]
    fn parent_offered_only_when_not_too_broad() {
        let home = Path::new("/home/ana");
        assert_eq!(offered_parent(Path::new("/home/ana/dev/app"), Some(home)), Some(PathBuf::from("/home/ana/dev")));
        for broad in ["/app", "/home/ana/app", "/home/app", "/home/ana/Downloads/app"] {
            assert_eq!(offered_parent(Path::new(broad), Some(home)), None, "{broad}");
        }
    }

    #[test]
    fn manifests_trigger_a_new_detection() {
        for p in ["/p/Cargo.toml", "/p/ui/package.json", "/p/.absinthe/run.toml", "/p/docker-compose.dev.yml", "/p/uv.lock"] {
            assert!(is_manifest(Path::new(p)), "{p}");
        }
        for p in ["/p/src/main.rs", "/p/ui/src/App.tsx", "/p/Cargo.lock"] {
            assert!(!is_manifest(Path::new(p)), "{p}");
        }
    }
}
