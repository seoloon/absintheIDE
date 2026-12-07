//! « Dépendances » (conception phase 3 §6): the core lists each project's dependencies when a window asks (the panel
//! opens) and again when a manifest or a lockfile changes, checks them against the registries only on demand, and
//! types the manager's command in a visible terminal once the window had the user confirm it. The IDE itself never
//! writes a manifest or a lockfile.
use absinthe_i18n::tr;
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
    /// A check ended since the project opened (even one that found nothing: everything up to date).
    checked_once: bool,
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
            Some(p) => DepsView { sections: p.sections.clone(), checking: p.check != 0, checked: p.checked_once },
            None => DepsView { sections: Vec::new(), checking: false, checked: false },
        }
    }

    /// A window asked for the project's dependencies: from now on they follow its changes.
    fn open(&self, ws: WorkspaceId) {
        self.projects.lock().unwrap().entry(ws).or_default();
    }

    /// Keeps listing `n` (with what the last check found) unless a newer one is there, or the project closed meanwhile.
    fn store(&self, ws: WorkspaceId, n: u64, mut sections: Vec<Section>) {
        if let Some(p) = self.projects.lock().unwrap().get_mut(&ws)
            && p.seen < n
        {
            deps::apply(&mut sections, &p.checked, &self.crates);
            p.seen = n;
            p.sections = sections;
        }
    }

    /// A new check starts: its number; the one under way (if any) is aborted.
    fn begin_check(&self, ws: WorkspaceId) -> u64 {
        let mine = self.checks.fetch_add(1, Ordering::Relaxed) + 1;
        let mut all = self.projects.lock().unwrap();
        let p = all.entry(ws).or_default();
        p.check = mine;
        // The last check's failures are not this one's: otherwise `deps::check` would skip those sections.
        p.checked.errors.clear();
        if let Some(old) = p.task.take() {
            old.abort();
        }
        mine
    }

    /// Check `mine`'s results, kept only if it is still the one under way (not replaced, cancelled, or closed).
    fn finish_check(&self, ws: WorkspaceId, mine: u64, checked: Checked) -> bool {
        let mut all = self.projects.lock().unwrap();
        let Some(p) = all.get_mut(&ws).filter(|p| p.check == mine) else { return false };
        p.checked = checked;
        deps::apply(&mut p.sections, &p.checked, &self.crates);
        (p.check, p.task, p.checked_once) = (0, None, true);
        true
    }

    /// « Annuler la vérification »: the check's task aborted (its processes killed with their jobs).
    fn cancel(&self, ws: WorkspaceId) -> bool {
        let mut all = self.projects.lock().unwrap();
        let Some(p) = all.get_mut(&ws).filter(|p| p.check != 0) else { return false };
        if let Some(h) = p.task.take() {
            h.abort();
        }
        p.check = 0;
        true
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
    let sections = deps::list(core.fs.as_ref(), root, &profile).await;
    core.deps.store(ws, n, sections);
    core.deps.view(ws)
}

/// The project's windows only: the list can be long.
fn send(core: &Core, ws: WorkspaceId) {
    let deps = serde_json::to_value(core.deps.view(ws)).unwrap_or_default();
    let windows = core.app.lock().unwrap().windows_of(ws);
    for w in windows {
        core.sink.to_window(&w, CoreEvent::DepsUpdated { workspace: ws, deps: deps.clone() });
    }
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
        // No longer trusted since it was listed: not listed again.
        let Ok(dir) = crate::project::require_trust(&core, &root).await else { return };
        relist(&core, ws, &dir).await;
        send(&core, ws);
    });
}

/// Every dependency command goes through here: refused in restricted mode. Listing (`cargo metadata`, `npm
/// outdated`…) reads the project's configuration, which can name programs to run; an install runs its lifecycle
/// scripts. The folder returned is the project's on disk: where every dependency process runs (conception §12).
async fn trusted_project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let (ws, root) = crate::project::project(core, window)?;
    Ok((ws, crate::project::require_trust(core, &root).await?))
}

/// The window's project's dependencies, listed now (the panel opened, or « Actualiser »).
#[tauri::command]
pub async fn deps_list(core: State<'_, Core>, window: WindowId) -> Result<DepsView, String> {
    let (ws, root) = trusted_project(&core, &window).await?;
    core.deps.open(ws);
    Ok(relist(&core, ws, &root).await)
}

/// « Vérifier les mises à jour » (network): runs in the core (it outlives the window), a new one replaces the one
/// under way; `depsUpdated` when it starts and when it ends.
#[tauri::command]
pub async fn deps_check(app: AppHandle, core: State<'_, Core>, window: WindowId) -> Result<(), String> {
    let (ws, root) = trusted_project(&core, &window).await?;
    let mine = core.deps.begin_check(ws);
    send(&core, ws);
    let task_app = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let core = task_app.state::<Core>();
        let sections = relist(&core, ws, &root).await.sections;
        let checked = deps::check(&root, &sections, core.deps.crates.clone()).await;
        if core.deps.finish_check(ws, mine, checked) {
            send(&core, ws);
        }
    });
    if let Some(p) = core.deps.projects.lock().unwrap().get_mut(&ws).filter(|p| p.check == mine) {
        p.task = Some(handle);
    }
    Ok(())
}

/// « Annuler la vérification ».
#[tauri::command]
pub async fn deps_cancel(core: State<'_, Core>, window: WindowId) -> Result<(), String> {
    let (ws, _) = crate::project::project(&core, &window)?;
    if core.deps.cancel(ws) {
        send(&core, ws);
    }
    Ok(())
}

async fn command_of(core: &Core, window: &WindowId, manager: PmKind, dir: &str, action: &Action) -> Result<(WorkspaceId, PathBuf, CommandLine), String> {
    let (ws, root) = trusted_project(core, window).await?;
    core.deps.open(ws);
    let known = |core: &Core| core.deps.projects.lock().unwrap().get(&ws).and_then(|p| p.sections.iter().find(|s| s.manager == manager && s.dir == dir).cloned());
    let section = match known(core) {
        Some(s) => s,
        None => {
            relist(core, ws, &root).await;
            known(core).ok_or_else(|| tr!("rs.app.deps.no_section_in", a0 = manager.name(), dir = dir))?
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
    // The section's folder too (a link of the project may lead elsewhere), as it is on disk.
    let cwd = crate::project::require_trust(&core, &root.join(&cmd.cwd)).await?.to_string_lossy().into_owned();
    let info = crate::terminals::open_in(app.clone(), core, terms, window, Some(cwd), false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, cmd.line).await?;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Restricted mode: list, check, command and run are refused before anything runs, the `cargo metadata` that
    /// `command_of` runs for a section not listed yet included, and a manifest change lists nothing again. Each
    /// command's first step is the gate (`trusted_project`, whose refusal and folder on disk
    /// `project::tests::gate_refuses_restricted_and_gives_the_folder_on_disk` checks); read from this file, so a new
    /// command or a refactor that skips it fails here.
    #[test]
    fn every_dependency_command_starts_with_the_trust_gate() {
        let src = include_str!("deps.rs").split("#[cfg(test)]").next().unwrap();
        let body = |name: &str| {
            let rest = &src[src.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("{name}"))..];
            &rest[..rest.find("\n}").unwrap()]
        };
        let first_step = |name: &str| body(name).lines().skip(1).map(str::trim).find(|l| !l.is_empty() && !l.starts_with("//")).unwrap().to_string();
        let commands: Vec<&str> = src.split("#[tauri::command]").skip(1).map(|c| c[c.find("fn ").unwrap() + 3..].split('(').next().unwrap()).collect();
        assert_eq!(commands, ["deps_list", "deps_check", "deps_cancel", "deps_command", "deps_run"], "a new command: gate it, then list it here");
        for name in ["deps_list", "deps_check", "command_of"] {
            assert!(first_step(name).starts_with("let (ws, root) = trusted_project("), "{name}: {}", first_step(name));
        }
        for name in ["deps_command", "deps_run"] {
            assert!(first_step(name).contains("command_of("), "{name}: {}", first_step(name));
        }
        // `relist` (`cargo metadata`) only after the gate, in the folder it gave.
        let cmd = body("command_of");
        assert!(cmd.find("trusted_project(").is_some() && cmd.find("trusted_project(") < cmd.find("relist("));
        let changes = body("on_changes");
        assert!(changes.find("require_trust(").is_some() && changes.find("require_trust(") < changes.find("relist(&core, ws, &dir)"));
        // « Annuler la vérification » runs nothing.
        assert!(!["relist(", "deps::check(", "open_in("].iter().any(|c| body("deps_cancel").contains(c)));
        // The section's folder is gated too before its terminal opens (a link inside the project).
        let run = body("deps_run");
        assert!(run.find("require_trust(").is_some() && run.find("require_trust(") < run.find("open_in("));
    }

    fn section(dir: &str) -> Section {
        Section { manager: PmKind::Npm, dir: dir.into(), manifest: "package.json".into(), lockfile: None, deps: Vec::new(), error: None, note: None, missing: None, berry: false, legacy_dev: false }
    }

    #[test]
    fn a_check_keeps_its_results_only_while_it_is_the_one_under_way() {
        let deps = Deps::default();
        let ws = WorkspaceId(1);
        let found = |name: &str| {
            let mut c = Checked::default();
            c.found.insert((PmKind::Npm, String::new(), name.into()), Default::default());
            c
        };
        // A second check replaces the first: the first one's results are dropped.
        let first = deps.begin_check(ws);
        assert!(deps.view(ws).checking);
        let second = deps.begin_check(ws);
        assert!(!deps.finish_check(ws, first, found("a")));
        assert!(deps.finish_check(ws, second, found("b")));
        let v = deps.view(ws);
        assert!(!v.checking && v.checked);

        // Cancelled: nothing kept, no longer checking.
        let third = deps.begin_check(ws);
        assert!(deps.cancel(ws));
        assert!(!deps.view(ws).checking);
        assert!(!deps.finish_check(ws, third, found("c")));
        assert!(!deps.cancel(ws), "nothing to cancel");
        assert!(deps.projects.lock().unwrap()[&ws].checked.found.contains_key(&(PmKind::Npm, String::new(), "b".into())));

        // A check that found nothing (all up to date) still counts as done.
        let other = WorkspaceId(2);
        let n = deps.begin_check(other);
        assert!(deps.finish_check(other, n, Checked::default()));
        assert!(deps.view(other).checked);

        // Closed: a check or a listing that ends afterwards does not bring the project back.
        let n = deps.begin_check(ws);
        deps.close(ws);
        assert!(!deps.finish_check(ws, n, found("d")));
        deps.store(ws, 99, Vec::new());
        assert!(!deps.projects.lock().unwrap().contains_key(&ws));
        // Opened again by a window: listings are kept, a newer one wins.
        deps.open(ws);
        deps.store(ws, 5, vec![section("b")]);
        deps.store(ws, 4, vec![section("a")]);
        assert_eq!(deps.view(ws).sections[0].dir, "b");
    }

    #[test]
    fn lockfiles_and_manifests_trigger_a_new_listing() {
        for p in ["/p/Cargo.lock", "/p/Cargo.toml", "/p/ui/package.json", "/p/pnpm-lock.yaml", "/p/uv.lock", "/p/yarn.lock"] {
            assert!(is_dep_file(Path::new(p)), "{p}");
        }
        assert!(!is_dep_file(Path::new("/p/src/main.rs")));
    }
}
