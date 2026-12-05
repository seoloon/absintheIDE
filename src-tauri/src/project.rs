//! The project's profile (conception phase 3 §6: detected when the project opens and when a manifest changes), its
//! tasks (a visible terminal of the core each, titled with the task's name) and `.absinthe/run.toml`.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{TermId, WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_core::trust::{Trust, RESTRICTED};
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
    let ws = a.workspace_of(window).ok_or("fenêtre sans projet")?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or("projet fermé")?))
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
            let error = (!twice.is_empty()).then(|| format!("{twice} apparaît plusieurs fois dans {} : seule la première est utilisée.", run_config::FILE));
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
    require_trust(&core, &root)?;
    let command = core.project.profile(ws).and_then(|p| p.recommended_tools.into_iter().find(|t| t.id == id)).and_then(|t| t.install).ok_or_else(|| format!("aucune installation connue pour « {id} »"))?;
    let info = crate::terminals::open_in(app.clone(), core, terms, window, None, false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, command).await?;
    }
    Ok(info)
}

/// Whether the project at `root` is trusted (resolves links: a few file system calls).
pub(crate) fn trusted(core: &Core, root: &Path) -> bool {
    let list = core.trust.lock().unwrap().clone();
    list.is_trusted(root)
}

/// What runs the project's code (debugging, Cargo) checks first: refused, with why, in restricted mode.
pub(crate) fn require_trust(core: &Core, root: &Path) -> Result<(), String> {
    if trusted(core, root) { Ok(()) } else { Err(RESTRICTED.into()) }
}

/// Whether the window's project is trusted; the folder « Faire confiance au dossier parent » would trust; the list
/// (« Réglages › Sécurité »).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustInfo {
    trusted: bool,
    parent: Option<PathBuf>,
    list: Vec<PathBuf>,
}

#[tauri::command]
pub async fn project_trust_get(core: State<'_, Core>, window: WindowId) -> Result<TrustInfo, String> {
    let (_, root) = project(&core, &window)?;
    let trust = core.trust.lock().unwrap().clone();
    let trusted = blocking({
        let (trust, root) = (trust.clone(), root.clone());
        move || trust.is_trusted(&root)
    })
    .await?;
    Ok(TrustInfo { trusted, parent: root.parent().map(Path::to_path_buf), list: trust.trusted })
}

/// « Faire confiance » (the project, its parent folder, a folder added in « Réglages › Sécurité »).
#[tauri::command]
pub async fn project_trust_grant(app: AppHandle, path: String) -> Result<(), String> {
    if !Path::new(&path).is_dir() {
        return Err(format!("{path} n'est pas un dossier"));
    }
    change_trust(&app, move |t| t.grant(Path::new(&path))).await
}

/// « Retirer la confiance »: the folder and the entries that covered it.
#[tauri::command]
pub async fn project_trust_revoke(app: AppHandle, path: String) -> Result<(), String> {
    change_trust(&app, move |t| t.revoke(Path::new(&path))).await
}

/// Changes and saves the list (in that order, one change at a time), then: the servers whose mode changes start
/// again, the projects whose trust changed find their Git again (hooks on or off), and every window is told.
/// Tasks and runs under way go on; the next ones are checked again.
async fn change_trust(app: &AppHandle, change: impl FnOnce(&mut Trust) -> bool + Send + 'static) -> Result<(), String> {
    let core = app.state::<Core>();
    let (trust, store) = (core.trust.clone(), core.store.clone());
    let roots: Vec<(WorkspaceId, PathBuf)> = core.app.lock().unwrap().workspaces().map(|w| (w.id, w.root.clone())).collect();
    let changed = blocking(move || {
        let mut t = trust.lock().unwrap();
        let before = t.clone();
        if !change(&mut t) {
            return Ok(None);
        }
        t.save(&store).map_err(|e| format!("{} : {e}", store.trust_file().display()))?;
        let after = t.clone();
        drop(t);
        let moved: Vec<WorkspaceId> = roots.into_iter().filter(|(_, r)| before.is_trusted(r) != after.is_trusted(r)).map(|(ws, _)| ws).collect();
        Ok::<_, String>(Some((after, moved)))
    })
    .await??;
    let Some((after, moved)) = changed else { return Ok(()) };
    core.lsp.retrust();
    for ws in moved {
        tauri::async_runtime::spawn(crate::git::open(app.clone(), ws));
    }
    core.sink.to_all(CoreEvent::TrustChanged { trusted: after.trusted });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
