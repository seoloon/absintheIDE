//! Git of each open project (conception §2): the repository found at opening, its status kept fresh by a
//! `Refresher` (file changes, git dir changes, end of each write) and sent to the project's windows, the writes run
//! by the core (they outlive the window that started them), and « Sortie › Git ».
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::events::{CoreEvent, GitOpState};
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_core::watch::git_dir_signal;
use absinthe_git::locate::{self, GitMissing, Located};
use absinthe_git::refresh::Refresher;
use absinthe_git::refs::{Branch, Remote, Stash, Worktree};
use absinthe_git::status::Status;
use absinthe_git::{GitError, GitOp, LocalGit, Loss, Repo};
use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;

use crate::documents::emit_ws;
use crate::state::Core;

/// « Installer Git sur le système »: typed in a visible terminal after the user confirmed it.
pub const SYSTEM_INSTALL: &str = if cfg!(target_os = "macos") { "xcode-select --install" } else { "winget install --id Git.Git -e" };
/// MinGit's module id: `<data>/servers/git` (`servers/manifest.toml`, Windows).
pub const MODULE: &str = "git";

struct ProjectGit {
    repo: Option<Repo>,
    refresher: Option<Refresher>,
    missing: Option<GitMissing>,
    /// The latest status (`Status` as JSON), `Null` until read or without repository.
    status: Value,
    log: String,
    /// Not sent yet (at most every 200 ms).
    unsent: String,
    /// Watches a git dir outside the project (a linked worktree's, or a project inside a repository).
    _watcher: Option<notify::RecommendedWatcher>,
    /// Each opening gets its own: the periodic fetch of an older one stops.
    generation: u64,
}

/// Each open project's Git.
#[derive(Default)]
pub struct Gits {
    projects: Mutex<HashMap<WorkspaceId, ProjectGit>>,
    next_id: AtomicU64,
}

/// What a window shows of its project's Git (`git_status`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitInfo {
    status: Value,
    missing: Option<GitMissing>,
    root: Option<PathBuf>,
    system_install: &'static str,
}

/// The message of an error, for « Sortie › Git » and the commands' errors.
fn describe(e: &GitError) -> String {
    match e {
        GitError::NotARepo => "Ce dossier n'est pas dans un dépôt Git.".into(),
        GitError::Missing => "Git est introuvable.".into(),
        GitError::Locked { output } => format!("Une autre opération Git est en cours (index.lock).\n{output}"),
        GitError::AuthRequired { output, .. } | GitError::Conflict { output } => output.clone(),
        GitError::Rejected { reason } => reason.clone(),
        GitError::Diverged => "Les branches ont divergé : fusionner ou rebaser.".into(),
        GitError::NoUpstream => "La branche n'a pas de branche distante.".into(),
        GitError::Failed { stderr, .. } => stderr.clone(),
        GitError::Cancelled => "Annulé.".into(),
    }
}

/// Finds git and the project's repository, then reads its status (again after « Réglages › Git » or an install of
/// MinGit). Without git or repository, the windows get a `null` status.
pub async fn open(app: AppHandle, ws: WorkspaceId) {
    let core = app.state::<Core>();
    let Some(root) = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()) else { return };
    let store = core.store.clone();
    let settings = tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.unwrap_or_default();
    let user = settings.git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
    let modules = core.servers.updated.clone().unwrap_or_default();
    // A repository git refuses (« dubious ownership », a damaged `.git`) is said in « Sortie › Git ».
    let mut note = String::new();
    let (repo, missing) = match locate::find_git(user.as_deref(), &modules).await {
        Err(missing) => (None, Some(missing)),
        Ok(found) => match Repo::discover(Arc::new(LocalGit { program: found.program }), &root).await {
            Ok(repo) => (repo, None),
            Err(e) => {
                note = format!("Dépôt Git illisible : {}\n", describe(&e));
                (None, None)
            }
        },
    };
    let refresher = repo.clone().map(|r| {
        let app = app.clone();
        Refresher::spawn(r, move |status| published(&app, ws, status))
    });
    let watcher = repo.as_ref().and_then(|r| watch_git_dir(&app, ws, &root, r));
    let generation = core.git.next_id.fetch_add(1, Ordering::Relaxed);
    // The project may have closed meanwhile.
    if core.app.lock().unwrap().workspace(ws).is_none() {
        return;
    }
    let old = {
        let mut projects = core.git.projects.lock().unwrap();
        let mut old = projects.remove(&ws);
        let mut log = old.as_mut().map(|p| std::mem::take(&mut p.log)).unwrap_or_default();
        crate::cargo::push_capped(&mut log, &note);
        let entry = ProjectGit { repo: repo.clone(), refresher, missing, status: Value::Null, log, unsent: String::new(), _watcher: watcher, generation };
        if let Some(r) = &entry.refresher {
            r.request();
        }
        projects.insert(ws, entry);
        old
    };
    // Dropped unlocked: a git dir watcher's thread may be waiting for the lock (`request`).
    drop(old);
    if repo.is_none() {
        emit_ws(&core, ws, CoreEvent::GitStatus { workspace: ws, status: Value::Null });
    } else {
        tauri::async_runtime::spawn(fetch_periodically(app.clone(), ws, generation));
    }
}

/// Every open project's Git found again (git path changed, MinGit installed or removed).
pub fn reopen_all(app: &AppHandle) {
    let all: Vec<WorkspaceId> = app.state::<Core>().app.lock().unwrap().workspaces().map(|w| w.id).collect();
    for ws in all {
        tauri::async_runtime::spawn(open(app.clone(), ws));
    }
}

/// The project closed: its refresh, watcher and periodic fetch end.
pub fn close(core: &Core, ws: WorkspaceId) {
    let closed = core.git.projects.lock().unwrap().remove(&ws);
    // Dropped unlocked: a git dir watcher's thread may be waiting for the lock (`request`).
    drop(closed);
}

/// The status must be read again (files or the git dir changed).
pub fn request(core: &Core, ws: WorkspaceId) {
    if let Some(r) = core.git.projects.lock().unwrap().get(&ws).and_then(|p| p.refresher.as_ref()) {
        r.request();
    }
}

fn published(app: &AppHandle, ws: WorkspaceId, status: Result<Status, GitError>) {
    let core = app.state::<Core>();
    let status = match status {
        Ok(s) => serde_json::to_value(s).unwrap_or(Value::Null),
        Err(e) => return log(app, ws, format!("git status : {}\n", describe(&e))),
    };
    match core.git.projects.lock().unwrap().get_mut(&ws) {
        // Read again after late file events (a checkout's last writes) but unchanged: the windows have it.
        Some(p) if p.status == status => return,
        Some(p) => p.status = status.clone(),
        None => return,
    }
    emit_ws(&core, ws, CoreEvent::GitStatus { workspace: ws, status });
}

/// The git dir when the project's watcher does not see it: watched on its own, its status changes only.
fn watch_git_dir(app: &AppHandle, ws: WorkspaceId, root: &Path, repo: &Repo) -> Option<notify::RecommendedWatcher> {
    if repo.git_dir.starts_with(root) && repo.common_dir.starts_with(root) {
        return None;
    }
    // The common dir holds the refs, and a linked worktree's git dir (`worktrees/<name>`).
    let dir = repo.common_dir.clone();
    let (app, base) = (app.clone(), dir.clone());
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        if ev.paths.iter().any(|p| p.strip_prefix(&base).is_ok_and(git_dir_signal)) {
            request(&app.state::<Core>(), ws);
        }
    })
    .ok()?;
    if let Err(e) = watcher.watch(&dir, RecursiveMode::Recursive) {
        eprintln!("cannot watch {}: {e}", dir.display());
        return None;
    }
    Some(watcher)
}

/// « Récupérer toutes les n min » (« Réglages › Git », off by default): a `fetch`, shown in « Sortie › Git » only.
async fn fetch_periodically(app: AppHandle, ws: WorkspaceId, generation: u64) {
    let mut minutes = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let core = app.state::<Core>();
        let Some(repo) = core.git.projects.lock().unwrap().get(&ws).filter(|p| p.generation == generation).and_then(|p| p.repo.clone()) else { return };
        let store = core.store.clone();
        let every = tauri::async_runtime::spawn_blocking(move || store.load_settings().git_fetch_minutes).await.unwrap_or(0);
        minutes += 1;
        if every > 0 && minutes >= every {
            minutes = 0;
            run(&app, ws, repo, None, GitOp::Fetch { remote: None, prune: false }).await;
        }
    }
}

/// Appends to « Sortie › Git »; the windows get it at most every 200 ms.
fn log(app: &AppHandle, ws: WorkspaceId, text: String) {
    let core = app.state::<Core>();
    let first = {
        let mut projects = core.git.projects.lock().unwrap();
        let Some(p) = projects.get_mut(&ws) else { return };
        crate::cargo::push_capped(&mut p.log, &text);
        let first = p.unsent.is_empty();
        p.unsent.push_str(&text);
        first
    };
    if first {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let core = app.state::<Core>();
            let Some(text) = core.git.projects.lock().unwrap().get_mut(&ws).map(|p| std::mem::take(&mut p.unsent)) else { return };
            emit_ws(&core, ws, CoreEvent::GitLog { workspace: ws, text });
        });
    }
}

/// Runs `op`; `id`: its `GitOp` events (none for the periodic fetch). Then the status is read again.
async fn run(app: &AppHandle, ws: WorkspaceId, repo: Repo, id: Option<u64>, op: GitOp) {
    let command = repo.command_line(&op).await.unwrap_or_else(|_| "git".into());
    let result = repo.apply(op, CancellationToken::new()).await;
    let (text, state) = match result {
        Ok(out) => (out, GitOpState::Done),
        Err(e) => (describe(&e), GitOpState::Failed { error: serde_json::to_value(&e).unwrap_or(Value::Null) }),
    };
    log(app, ws, format!("$ {command}\n{text}{}", if text.ends_with('\n') || text.is_empty() { "" } else { "\n" }));
    let core = app.state::<Core>();
    if let Some(id) = id {
        emit_ws(&core, ws, CoreEvent::GitOp { workspace: ws, id, state });
    }
    request(&core, ws);
}

/// The window's project and its repository.
fn repo_of(core: &Core, window: &WindowId) -> Result<(WorkspaceId, Repo), String> {
    let ws = core.app.lock().unwrap().workspace_of(window).ok_or("fenêtre sans projet")?;
    let projects = core.git.projects.lock().unwrap();
    let p = projects.get(&ws).ok_or("Git n'est pas encore prêt pour ce projet.")?;
    if p.missing.is_some() {
        return Err("Git n'est pas installé.".into());
    }
    Ok((ws, p.repo.clone().ok_or("Ce projet n'est pas dans un dépôt Git.")?))
}

/// The window's Git (a window's initial state; then `gitStatus` events). Also reads the status again
/// (« Actualiser »).
#[tauri::command]
pub async fn git_status(core: State<'_, Core>, window: WindowId) -> Result<GitInfo, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or("fenêtre sans projet")?;
    let projects = core.git.projects.lock().unwrap();
    let Some(p) = projects.get(&ws) else { return Ok(GitInfo { status: Value::Null, missing: None, root: None, system_install: SYSTEM_INSTALL }) };
    if let Some(r) = &p.refresher {
        r.request();
    }
    Ok(GitInfo { status: p.status.clone(), missing: p.missing.clone(), root: p.repo.as_ref().map(|r| r.root.components().collect()), system_install: SYSTEM_INSTALL })
}

/// « Sortie › Git » so far; then `gitLog` events.
#[tauri::command]
pub async fn git_output(core: State<'_, Core>, window: WindowId) -> Result<String, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or("fenêtre sans projet")?;
    Ok(core.git.projects.lock().unwrap().get(&ws).map(|p| p.log.clone()).unwrap_or_default())
}

/// Starts a write (one at a time per repository, the others wait their turn); its `GitOp` events carry `id`.
#[tauri::command]
pub async fn git_op(app: AppHandle, core: State<'_, Core>, window: WindowId, op: GitOp) -> Result<u64, String> {
    let (ws, repo) = repo_of(&core, &window)?;
    let id = core.git.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    emit_ws(&core, ws, CoreEvent::GitOp { workspace: ws, id, state: GitOpState::Running });
    tauri::async_runtime::spawn(async move { run(&app, ws, repo, Some(id), op).await });
    Ok(id)
}

/// What `op` would lose, named by the confirmation; `null`: nothing.
#[tauri::command]
pub async fn git_loss(core: State<'_, Core>, window: WindowId, op: GitOp) -> Result<Option<Loss>, String> {
    let (_, repo) = repo_of(&core, &window)?;
    repo.loss(&op).await.map_err(|e| describe(&e))
}

/// The command `op` runs, as shown and typed in a terminal.
#[tauri::command]
pub async fn git_command_line(core: State<'_, Core>, window: WindowId, op: GitOp) -> Result<String, String> {
    let (_, repo) = repo_of(&core, &window)?;
    repo.command_line(&op).await
}

/// « Réessayer dans un terminal » (credentials, an unknown SSH host): the same command typed in a new terminal of
/// the core at the repository root, visibly; the user answers git there.
#[tauri::command]
pub async fn git_retry_in_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, op: GitOp) -> Result<PanelInfo, String> {
    let (ws, repo) = repo_of(&core, &window)?;
    let command = repo.command_line(&op).await?;
    let term_id = terms.spawn(&repo.root, 80, 24)?;
    let info = crate::windows::add_panel_to(&core, ws, &window, None, PanelKind::Terminal { term_id })?;
    crate::windows::schedule_save(&app, ws);
    crate::terminals::type_when_ready(app, term_id, command).await?;
    Ok(info)
}

#[tauri::command]
pub async fn git_branches(core: State<'_, Core>, window: WindowId) -> Result<Vec<Branch>, String> {
    repo_of(&core, &window)?.1.branches().await.map_err(|e| describe(&e))
}

#[tauri::command]
pub async fn git_remotes(core: State<'_, Core>, window: WindowId) -> Result<Vec<Remote>, String> {
    repo_of(&core, &window)?.1.remotes().await.map_err(|e| describe(&e))
}

#[tauri::command]
pub async fn git_stashes(core: State<'_, Core>, window: WindowId) -> Result<Vec<Stash>, String> {
    repo_of(&core, &window)?.1.stashes().await.map_err(|e| describe(&e))
}

#[tauri::command]
pub async fn git_worktrees(core: State<'_, Core>, window: WindowId) -> Result<Vec<Worktree>, String> {
    repo_of(&core, &window)?.1.worktrees().await.map_err(|e| describe(&e))
}

/// A path of the repository sent by a window (relative to its root): never outside it, never the root itself.
fn in_repo(repo: &Repo, path: &str) -> Result<PathBuf, String> {
    absinthe_core::project::confine(&repo.root, &repo.root.join(path)).filter(|p| *p != repo.root).ok_or_else(|| format!("{path} est hors du dépôt"))
}

/// Untracked files to the system trash (recoverable), after the window's confirmation.
#[tauri::command]
pub async fn git_discard_untracked(core: State<'_, Core>, window: WindowId, paths: Vec<String>) -> Result<(), String> {
    let (ws, repo) = repo_of(&core, &window)?;
    let mut errors = Vec::new();
    for path in &paths {
        let p = in_repo(&repo, path)?;
        if let Err(e) = core.fs.remove_to_trash(&p).await {
            errors.push(format!("{path} : {e}"));
        }
    }
    request(&core, ws);
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}

/// `path` as a `.gitignore` line matching only it: anchored at the root, its special characters escaped.
fn ignore_line(path: &str) -> String {
    let escaped: String = path.chars().flat_map(|c| if "\\*?[]!#".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
    format!("/{escaped}")
}

/// « Ajouter au .gitignore »: a line for `path` at the end of the repository's `.gitignore`.
#[tauri::command]
pub async fn git_ignore(core: State<'_, Core>, window: WindowId, path: String) -> Result<(), String> {
    let (ws, repo) = repo_of(&core, &window)?;
    in_repo(&repo, &path)?;
    let file = repo.root.join(".gitignore");
    let mut text = match tokio::fs::read(&file).await {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!(".gitignore : {e}")),
    };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&ignore_line(&path));
    text.push('\n');
    core.fs.write_atomic(&file, text.as_bytes()).await.map_err(|e| format!(".gitignore : {e}"))?;
    request(&core, ws);
    Ok(())
}

/// « Installer Git pour AbsintheIDE » (Windows, the user confirmed): MinGit at the manifest's version, checked
/// against its SHA-256, into `<data>/servers/git`, like codelldb (« Réglages › Modules »). Then git is found again.
#[tauri::command]
pub async fn git_install_module(app: AppHandle, core: State<'_, Core>) -> Result<(), String> {
    crate::lsp::change_module(&core, MODULE.into(), "install").await?;
    reopen_all(&app);
    Ok(())
}

/// « Installer Git sur le système », after the user confirmed `command` (`git_status`'s `systemInstall`): typed in a
/// new terminal of the window, visibly.
#[tauri::command]
pub async fn git_install_system(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, command: String) -> Result<PanelInfo, String> {
    if command != SYSTEM_INSTALL {
        return Err("La commande d'installation a changé : relisez-la avant de l'exécuter.".into());
    }
    let info = crate::terminals::open_terminal(app.clone(), core, terms, window, None).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, command).await?;
    }
    Ok(info)
}

/// Which git runs (« Réglages › Git »).
#[tauri::command]
pub async fn git_locate(core: State<'_, Core>) -> Result<Located, GitMissing> {
    let store = core.store.clone();
    let settings = tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.unwrap_or_default();
    let user = settings.git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
    locate::find_git(user.as_deref(), &core.servers.updated.clone().unwrap_or_default()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_line_matches_only_that_path() {
        assert_eq!(ignore_line("dist/app.js"), "/dist/app.js");
        assert_eq!(ignore_line("a[1]*.txt"), "/a\\[1\\]\\*.txt");
        assert_eq!(ignore_line("#notes"), "/\\#notes");
    }
}
