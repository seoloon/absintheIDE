//! « Dépendances » (conception phase 3 §6): the core lists each project's dependencies when a window asks (the panel
//! opens) and again when a manifest or a lockfile changes, checks them against the registries only on demand, and
//! types the manager's command in a visible terminal once the window had the user confirm it. The IDE itself never
//! writes a manifest or a lockfile.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_project::deps::{self, registry::Crates, Action, Checked, CommandLine, Section};
use absinthe_project::detect::PmKind;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;

#[derive(Default)]
pub struct Deps {
    /// crates.io's index, cached for the session.
    crates: Arc<Crates>,
    /// The projects whose dependencies a window listed (only these are listed again on changes).
    projects: Mutex<HashMap<WorkspaceId, Project>>,
    lists: AtomicU64,
    checks: AtomicU64,
}

#[derive(Default)]
struct Project {
    /// The listing that produced `sections` (a newer one wins).
    seen: u64,
    sections: Vec<Section>,
    checked: Checked,
    /// The check under way (its number, `0`: none) and its task: aborting it kills its processes (with their jobs).
    check: u64,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DepsView {
    sections: Vec<Section>,
    /// « Vérifier les mises à jour » is running.
    checking: bool,
    /// Checked at least once since the project opened.
    checked: bool,
}

impl Deps {
    fn view(&self, ws: WorkspaceId) -> DepsView {
        let all = self.projects.lock().unwrap();
        match all.get(&ws) {
            Some(p) => DepsView { sections: p.sections.clone(), checking: p.check != 0, checked: !p.checked.found.is_empty() || !p.checked.errors.is_empty() },
            None => DepsView { sections: Vec::new(), checking: false, checked: false },
        }
    }

    /// The project closed: its check ends (its processes with it).
    pub fn close(&self, ws: WorkspaceId) {
        if let Some(p) = self.projects.lock().unwrap().remove(&ws)
            && let Some(h) = p.task
        {
            h.abort();
        }
    }
}

/// Files whose change can change the listed dependencies (the profile's manifests, and `Cargo.lock`).
pub fn is_dep_file(p: &Path) -> bool {
    crate::project::is_manifest(p) || p.file_name().is_some_and(|n| n == "Cargo.lock")
}

/// Lists the project's dependencies (no network), keeps what the last check found, and stores them.
async fn relist(core: &Core, ws: WorkspaceId, root: &Path) -> DepsView {
    let n = core.deps.lists.fetch_add(1, Ordering::Relaxed) + 1;
    let profile = match core.project.profile(ws) {
        Some(p) => p,
        None => crate::project::detect(core, ws, root).await,
    };
    let mut sections = deps::list(core.fs.as_ref(), root, &profile).await;
    {
        let mut all = core.deps.projects.lock().unwrap();
        let p = all.entry(ws).or_default();
        if p.seen < n {
            deps::apply(&mut sections, &p.checked, &core.deps.crates);
            p.seen = n;
            p.sections = sections;
        }
    }
    core.deps.view(ws)
}

fn send(core: &Core, ws: WorkspaceId) {
    let view = core.deps.view(ws);
    core.sink.to_all(CoreEvent::DepsUpdated { workspace: ws, deps: serde_json::to_value(&view).unwrap_or_default() });
}

/// A manifest or a lockfile of a project whose dependencies were listed changed: listed again, windows told.
pub fn on_changes(app: &AppHandle, ws: WorkspaceId, batch: &[PathBuf]) {
    if !batch.iter().any(|p| is_dep_file(p)) || !app.state::<Core>().deps.projects.lock().unwrap().contains_key(&ws) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<Core>();
        let Some(root) = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()) else { return };
        relist(&core, ws, &root).await;
        send(&core, ws);
    });
}

/// The window's project's dependencies, listed now (the panel opened, or « Actualiser »).
#[tauri::command]
pub async fn deps_list(core: State<'_, Core>, window: WindowId) -> Result<DepsView, String> {
    let (ws, root) = crate::project::project(&core, &window)?;
    Ok(relist(&core, ws, &root).await)
}

/// « Vérifier les mises à jour » (network): runs in the core (it outlives the window), a new one replaces the one
/// under way; `depsUpdated` when it starts and when it ends.
#[tauri::command]
pub async fn deps_check(app: AppHandle, core: State<'_, Core>, window: WindowId) -> Result<(), String> {
    let (ws, root) = crate::project::project(&core, &window)?;
    let mine = core.deps.checks.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut all = core.deps.projects.lock().unwrap();
        let p = all.entry(ws).or_default();
        p.check = mine;
        // The last check's failures are not this one's: otherwise `deps::check` would skip those sections.
        p.checked.errors.clear();
        if let Some(old) = p.task.take() {
            old.abort();
        }
    }
    send(&core, ws);
    let task_app = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let core = task_app.state::<Core>();
        let sections = relist(&core, ws, &root).await.sections;
        let checked = deps::check(&root, &sections, core.deps.crates.clone()).await;
        // Only the latest check's results (an older one was aborted, or ended after it started).
        if let Some(p) = core.deps.projects.lock().unwrap().get_mut(&ws).filter(|p| p.check == mine) {
            p.checked = checked;
            deps::apply(&mut p.sections, &p.checked, &core.deps.crates);
            p.check = 0;
            p.task = None;
        } else {
            return;
        }
        send(&core, ws);
    });
    if let Some(p) = core.deps.projects.lock().unwrap().get_mut(&ws).filter(|p| p.check == mine) {
        p.task = Some(handle);
    }
    Ok(())
}

async fn command_of(core: &Core, window: &WindowId, manager: PmKind, dir: &str, action: &Action) -> Result<(WorkspaceId, PathBuf, CommandLine), String> {
    let (ws, root) = crate::project::project(core, window)?;
    let known = |core: &Core| core.deps.projects.lock().unwrap().get(&ws).and_then(|p| p.sections.iter().find(|s| s.manager == manager && s.dir == dir).cloned());
    let section = match known(core) {
        Some(s) => s,
        None => {
            relist(core, ws, &root).await;
            known(core).ok_or_else(|| format!("aucune section {} dans « {dir} »", manager.name()))?
        }
    };
    Ok((ws, root, deps::command(action, &section)?))
}

/// The command `action` would type (the core's, from its own listing): what the window shows before confirming.
#[tauri::command]
pub async fn deps_command(core: State<'_, Core>, window: WindowId, manager: PmKind, dir: String, action: Action) -> Result<CommandLine, String> {
    Ok(command_of(&core, &window, manager, &dir, &action).await?.2)
}

/// The user confirmed `action`: its command, computed again by the core, typed in a new terminal of the section's
/// folder. The panel follows when the manager rewrites the lockfile (`FsChanged`).
#[tauri::command]
pub async fn deps_run(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, manager: PmKind, dir: String, action: Action) -> Result<PanelInfo, String> {
    let (_, root, cmd) = command_of(&core, &window, manager, &dir, &action).await?;
    let cwd = root.join(&cmd.cwd).to_string_lossy().into_owned();
    let info = crate::terminals::open_terminal(app.clone(), core, terms, window, Some(cwd)).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, cmd.line).await?;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockfiles_and_manifests_trigger_a_new_listing() {
        for p in ["/p/Cargo.lock", "/p/Cargo.toml", "/p/ui/package.json", "/p/pnpm-lock.yaml", "/p/uv.lock", "/p/yarn.lock"] {
            assert!(is_dep_file(Path::new(p)), "{p}");
        }
        assert!(!is_dep_file(Path::new("/p/src/main.rs")));
    }
}
