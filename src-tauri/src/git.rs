//! Git of each open project (conception §2): the repository found at opening, its status kept fresh by a
//! `Refresher` (file changes, git dir changes, end of each write) and sent to the project's windows, the writes run
//! by the core (they outlive the window that started them), and « Sortie › Git ».
use absinthe_i18n::tr;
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
use absinthe_git::forge::{self, PrLookup, GH_INSTALL, GH_LOGIN};
use absinthe_git::log::{CommitDetail, LogPage, LogPages, LogQuery};
use absinthe_git::refs::{redact, Branch, Remote, Rev, Stash, Worktree};
use absinthe_git::status::Status;
use absinthe_core::trust::Place;
use absinthe_git::{GitError, GitOp, LocalGit, Loss, Repo};
use absinthe_project::complete::GitNames;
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
    /// Why git refused the repository (« dubious ownership », a damaged `.git`), shown by the panel.
    error: Option<String>,
    /// For the terminal's suggestions: read again when the refs change (`refresh_names`), the changed files with each
    /// status; never during a completion.
    names: GitNames,
    /// One read of the names at a time; a change of the refs meanwhile reads them once more after it.
    names_reading: bool,
    names_stale: bool,
    /// Restricted mode: no git runs in the project (`find_repo`).
    restricted: bool,
}

/// The writes under way of a project: cancelled one by one (« Annuler ») or all with the project (or the app).
#[derive(Default)]
struct ProjectOps {
    project: CancellationToken,
    ops: HashMap<u64, CancellationToken>,
}

/// Each open project's Git.
#[derive(Default)]
pub struct Gits {
    projects: Mutex<HashMap<WorkspaceId, ProjectGit>>,
    /// Separate from `projects`: a reopening (git found again) keeps the writes under way.
    ops: Mutex<HashMap<WorkspaceId, ProjectOps>>,
    next_id: AtomicU64,
    /// Each window's history, read page by page (« Historique »): where its graph stands.
    logs: Mutex<HashMap<WindowId, LogPages>>,
}

impl Gits {
    /// A new write of `ws`: its id and its token (a child of the project's).
    fn begin(&self, ws: WorkspaceId) -> (u64, CancellationToken) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut all = self.ops.lock().unwrap();
        let project = all.entry(ws).or_default();
        let token = project.project.child_token();
        project.ops.insert(id, token.clone());
        (id, token)
    }

    fn end(&self, ws: WorkspaceId, id: u64) {
        if let Some(p) = self.ops.lock().unwrap().get_mut(&ws) {
            p.ops.remove(&id);
        }
    }

    /// « Annuler »: git is killed, the write fails with `Cancelled`. `false`: it had already ended.
    fn cancel(&self, ws: WorkspaceId, id: u64) -> bool {
        self.ops.lock().unwrap().get(&ws).and_then(|p| p.ops.get(&id)).inspect(|t| t.cancel()).is_some()
    }

    /// The project closed: every write under way, and every one waiting its turn, is cancelled.
    fn cancel_project(&self, ws: WorkspaceId) {
        if let Some(p) = self.ops.lock().unwrap().remove(&ws) {
            p.project.cancel();
        }
    }

    /// The window closed: its history's pages are forgotten.
    pub fn forget_window(&self, window: &str) {
        self.logs.lock().unwrap().remove(&WindowId(window.into()));
    }

    /// The app quits.
    pub fn cancel_all(&self) {
        for (_, p) in self.ops.lock().unwrap().drain() {
            p.project.cancel();
        }
    }
}

/// What a window shows of its project's Git (`git_status`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitInfo {
    /// `false` while git and the repository are being looked for.
    ready: bool,
    status: Value,
    missing: Option<GitMissing>,
    root: Option<PathBuf>,
    /// Why git refused the repository.
    error: Option<String>,
    system_install: &'static str,
    /// The writes under way (« Annuler »).
    running: Vec<u64>,
    /// Restricted mode: Git is off for this project.
    restricted: bool,
}

/// The message of an error, for « Sortie › Git » and the commands' errors; never a password of a URL.
fn describe(e: &GitError) -> String {
    redact(&match e {
        GitError::NotARepo => tr!("rs.app.git.this_folder_is_not_in").into(),
        GitError::Missing => tr!("rs.app.git.git_was_not_found").into(),
        GitError::Locked { output } => tr!("rs.app.git.another_git_operation_is_running", output = output),
        GitError::AuthRequired { output, .. } | GitError::Conflict { output } => output.clone(),
        GitError::Rejected { reason } => reason.clone(),
        GitError::Diverged => tr!("rs.app.git.the_branches_have_diverged_merge").into(),
        GitError::NoUpstream => tr!("rs.app.git.the_branch_has_no_remote").into(),
        GitError::Failed { stderr, .. } => stderr.clone(),
        GitError::Cancelled => tr!("rs.app.git.cancelled").into(),
    })
}

/// What Git says in a project not trusted.
fn restricted_git() -> &'static str {
    tr!("rs.app.git.git_is_disabled_in_restricted")
}

/// Git and the project's repository (`runner`: how to run the git found), or why there is none. Restricted mode
/// (`trusted` false) runs no git at all: a repository's `.git/config` can name programs (filters, gpg, ssh, hooks,
/// credential helpers) that no setting turns off one by one.
async fn find_repo(trusted: bool, user: Option<&Path>, modules: &Path, root: &Path, runner: impl FnOnce(PathBuf) -> Arc<dyn absinthe_git::GitRunner>) -> (Option<Repo>, Option<GitMissing>, Option<String>) {
    if !trusted {
        return (None, None, None);
    }
    match locate::find_git(user, modules).await {
        Err(missing) => (None, Some(missing), None),
        Ok(found) => match Repo::discover(runner(found.program), root).await {
            Ok(repo) => (repo, None, None),
            // A repository git refuses (« dubious ownership », a damaged `.git`) is said in « Sortie › Git ».
            Err(e) => (None, None, Some(describe(&e))),
        },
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
    let at = root.clone();
    let place = tauri::async_runtime::spawn_blocking(move || Place::of(&at)).await.unwrap_or_default();
    let trusted = core.trust.lock().unwrap().covers(&place);
    let remote = absinthe_core::host::split_virtual(&root).and_then(|(alias, _)| absinthe_remote::host::connection(&alias).map(|c| (alias, c)));
    let (repo, missing, refused) = match remote {
        // The repository's git runs on its own machine (`git` of the remote PATH).
        Some((host, conn)) if trusted => match Repo::discover(Arc::new(absinthe_remote::git::RemoteGit { host, conn }), &root).await {
            Ok(repo) => (repo, None, None),
            Err(e) => (None, None, Some(describe(&e))),
        },
        Some(_) => (None, None, None),
        None => find_repo(trusted, user.as_deref(), &modules, &root, |program| Arc::new(LocalGit { program })).await,
    };
    let refresher = repo.clone().map(|r| {
        let app = app.clone();
        Refresher::spawn(r, move |status| published(&app, ws, status))
    });
    let watcher = repo.as_ref().and_then(|r| watch_git_dir(&app, ws, &root, r));
    let generation = core.git.next_id.fetch_add(1, Ordering::Relaxed);
    let old = {
        // Checked and inserted under `app` (lock order `app`, then `git`): a project closing meanwhile either is gone
        // here, or closes its Git after this (`close_workspace_now` closes the workspace first).
        let a = core.app.lock().unwrap();
        // Trust changed meanwhile: the opening it started follows, this one would install the other mode.
        if a.workspace(ws).is_none() || core.trust.lock().unwrap().covers(&place) != trusted {
            return;
        }
        let mut projects = core.git.projects.lock().unwrap();
        let mut old = projects.remove(&ws);
        let mut log = old.as_mut().map(|p| std::mem::take(&mut p.log)).unwrap_or_default();
        if let Some(e) = &refused {
            crate::cargo::push_capped(&mut log, &tr!("rs.app.git.git_repository_refused", e = e));
        }
        let entry = ProjectGit { repo: repo.clone(), refresher, missing, status: Value::Null, log, unsent: String::new(), _watcher: watcher, generation, error: refused, names: GitNames::default(), names_reading: false, names_stale: false, restricted: !trusted };
        if let Some(r) = &entry.refresher {
            r.request();
        }
        projects.insert(ws, entry);
        old
    };
    // Dropped unlocked: a git dir watcher's thread may be waiting for the lock (`request`).
    drop(old);
    refresh_names(&app, ws);
    if repo.is_none() {
        emit_ws(&core, ws, CoreEvent::GitStatus { workspace: ws, status: Value::Null });
    } else if settings.git_fetch_minutes > 0 {
        // Settings changed: every project is opened again (`set_settings`), this loop stops (`generation`).
        tauri::async_runtime::spawn(fetch_periodically(app.clone(), ws, generation, settings.git_fetch_minutes));
    }
}

/// « Initialiser un dépôt Git »: `git init` in the project's folder (outside any repository), then its Git is opened
/// again. Refused in restricted mode and where a repository already is.
#[tauri::command]
pub async fn git_init(app: AppHandle, window: WindowId) -> Result<(), String> {
    let core = app.state::<Core>();
    let (ws, root) = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or(tr!("rs.app.git.window_without_a_project"))?;
        (ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.git.project_closed"))?)
    };
    if core.git.projects.lock().unwrap().get(&ws).is_some_and(|p| p.repo.is_some()) {
        return Err(tr!("rs.app.git.this_project_is_already_in").into());
    }
    let place = Place::of(&root);
    if !core.trust.lock().unwrap().covers(&place) {
        return Err(restricted_git().into());
    }
    let store = core.store.clone();
    let settings = tauri::async_runtime::spawn_blocking(move || store.load_settings()).await.unwrap_or_default();
    let user = settings.git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
    let modules = core.servers.updated.clone().unwrap_or_default();
    let found = locate::find_git(user.as_deref(), &modules).await.map_err(|_| tr!("rs.app.git.git_is_not_installed").to_string())?;
    let out = tokio::process::Command::new(&found.program).args(["init", "-q"]).current_dir(&root).output().await.map_err(|e| e.to_string())?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if why.is_empty() { tr!("rs.app.git.git_init_failed_code", a0 = out.status.code().unwrap_or(-1)) } else { why });
    }
    open(app.clone(), ws).await;
    Ok(())
}

/// Every open project's Git found again (git path changed, MinGit installed or removed).
pub fn reopen_all(app: &AppHandle) {
    let all: Vec<WorkspaceId> = app.state::<Core>().app.lock().unwrap().workspaces().map(|w| w.id).collect();
    for ws in all {
        tauri::async_runtime::spawn(open(app.clone(), ws));
    }
}

/// The project closed: its writes are cancelled (git killed, the repository's queue freed); its refresh, watcher and
/// periodic fetch end.
pub fn close(core: &Core, ws: WorkspaceId) {
    core.git.cancel_project(ws);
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
    let (status, changed) = match status {
        Ok(s) => {
            let changed: Vec<String> = s.entries.iter().map(|e| e.path.clone()).collect();
            (serde_json::to_value(s).unwrap_or(Value::Null), changed)
        }
        Err(e) => return log(app, ws, format!("git status : {}\n", describe(&e))),
    };
    match core.git.projects.lock().unwrap().get_mut(&ws) {
        // Read again after late file events (a checkout's last writes) but unchanged: the windows have it.
        Some(p) if p.status == status => return,
        Some(p) => {
            p.status = status.clone();
            if let Some(r) = &p.repo {
                p.names.changed = changed.iter().map(|f| r.root.join(f)).collect();
            }
        }
        None => return,
    }
    emit_ws(&core, ws, CoreEvent::GitStatus { workspace: ws, status });
}

/// Reads the branches, remotes and tags again (the project opened, or its refs changed), for the terminal's
/// suggestions. One read at a time, in order: a burst of ref changes (a fetch) during a read gives one more read.
pub fn refresh_names(app: &AppHandle, ws: WorkspaceId) {
    let repo = {
        let core = app.state::<Core>();
        let mut projects = core.git.projects.lock().unwrap();
        let Some(p) = projects.get_mut(&ws) else { return };
        let Some(repo) = p.repo.clone() else { return };
        if p.names_reading {
            p.names_stale = true;
            return;
        }
        p.names_reading = true;
        repo
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let (branches, remotes, tags) = tokio::join!(repo.branches(), repo.remotes(), repo.tags());
            let core = app.state::<Core>();
            let mut projects = core.git.projects.lock().unwrap();
            let Some(p) = projects.get_mut(&ws) else { return };
            p.names.branches = branches.map(|b| b.into_iter().map(|b| b.name).collect()).unwrap_or_default();
            p.names.remotes = remotes.map(|r| r.into_iter().map(|r| r.name).collect()).unwrap_or_default();
            p.names.tags = tags.unwrap_or_default();
            if !std::mem::take(&mut p.names_stale) {
                p.names_reading = false;
                return;
            }
        }
    });
}

/// A change of the git dir that can change the refs (not the index alone).
fn refs_signal(rel: &Path) -> bool {
    git_dir_signal(rel) && rel.file_name().is_none_or(|f| f != "index")
}

/// Git's names of the project, as last read (`refresh_names`).
pub fn names(core: &Core, ws: WorkspaceId) -> Option<GitNames> {
    core.git.projects.lock().unwrap().get(&ws).map(|p| p.names.clone())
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
        if ev.paths.iter().any(|p| p.strip_prefix(&base).is_ok_and(refs_signal)) {
            refresh_names(&app, ws);
        }
    })
    .ok()?;
    if let Err(e) = watcher.watch(&dir, RecursiveMode::Recursive) {
        tracing::warn!("cannot watch {}: {e}", dir.display());
        return None;
    }
    Some(watcher)
}

/// « Récupérer toutes les n min » (« Réglages › Git », off by default): a `fetch`, shown in « Sortie › Git » only.
/// Ends when the project closes or its Git is opened again (`generation`).
async fn fetch_periodically(app: AppHandle, ws: WorkspaceId, generation: u64, minutes: u32) {
    loop {
        tokio::time::sleep(Duration::from_secs(60 * u64::from(minutes))).await;
        let core = app.state::<Core>();
        let Some(repo) = core.git.projects.lock().unwrap().get(&ws).filter(|p| p.generation == generation).and_then(|p| p.repo.clone()) else { return };
        run(&app, ws, repo, false, GitOp::Fetch { remote: None, prune: false }).await;
    }
}

/// Appends to « Sortie › Git » (no password of a URL); the windows get it at most every 200 ms.
fn log(app: &AppHandle, ws: WorkspaceId, text: String) {
    let text = redact(&text);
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

/// Runs `op` as a write of the project (cancellable: « Annuler », closing the project, quitting). `events`: its
/// `GitOp` events (none for the periodic fetch). Then the status is read again.
async fn run(app: &AppHandle, ws: WorkspaceId, repo: Repo, events: bool, op: GitOp) -> u64 {
    let core = app.state::<Core>();
    let (id, token) = core.git.begin(ws);
    if events {
        emit_ws(&core, ws, CoreEvent::GitOp { workspace: ws, id, state: GitOpState::Running });
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let command = repo.command_line(&op).await.unwrap_or_else(|_| "git".into());
        let result = repo.apply(op, token).await;
        let core = app.state::<Core>();
        core.git.end(ws, id);
        let (text, state) = match result {
            Ok(out) => (out, GitOpState::Done),
            Err(e) => (describe(&e), GitOpState::Failed { error: serde_json::to_value(e.redacted()).unwrap_or(Value::Null) }),
        };
        log(&app, ws, logged(&command, &text));
        if events {
            emit_ws(&core, ws, CoreEvent::GitOp { workspace: ws, id, state });
        }
        request(&core, ws);
    });
    id
}

/// An operation in « Sortie › Git »: its command, then git's output (`log` redacts both).
fn logged(command: &str, text: &str) -> String {
    format!("$ {command}\n{text}{}", if text.ends_with('\n') || text.is_empty() { "" } else { "\n" })
}

/// The window's project and its repository.
fn repo_of(core: &Core, window: &WindowId) -> Result<(WorkspaceId, Repo), String> {
    let ws = core.app.lock().unwrap().workspace_of(window).ok_or(tr!("rs.app.git.window_without_a_project"))?;
    let projects = core.git.projects.lock().unwrap();
    let p = projects.get(&ws).ok_or(tr!("rs.app.git.git_is_not_ready_yet"))?;
    if p.restricted {
        return Err(restricted_git().into());
    }
    if p.missing.is_some() {
        return Err(tr!("rs.app.git.git_is_not_installed").into());
    }
    Ok((ws, p.repo.clone().ok_or(tr!("rs.app.git.this_project_is_not_in"))?))
}

/// The window's Git (a window's initial state; then `gitStatus` events). Also reads the status again
/// (« Actualiser »).
#[tauri::command]
pub async fn git_status(core: State<'_, Core>, window: WindowId) -> Result<GitInfo, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or(tr!("rs.app.git.window_without_a_project"))?;
    let running = core.git.ops.lock().unwrap().get(&ws).map(|p| p.ops.keys().copied().collect()).unwrap_or_default();
    let projects = core.git.projects.lock().unwrap();
    let Some(p) = projects.get(&ws) else {
        return Ok(GitInfo { ready: false, status: Value::Null, missing: None, root: None, error: None, system_install: SYSTEM_INSTALL, running, restricted: false });
    };
    if let Some(r) = &p.refresher {
        r.request();
    }
    Ok(GitInfo {
        ready: true,
        status: p.status.clone(),
        missing: p.missing.clone(),
        root: p.repo.as_ref().map(|r| r.root.components().collect()),
        error: p.error.clone(),
        system_install: SYSTEM_INSTALL,
        running,
        restricted: p.restricted,
    })
}

/// « Sortie › Git » so far; then `gitLog` events.
#[tauri::command]
pub async fn git_output(core: State<'_, Core>, window: WindowId) -> Result<String, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or(tr!("rs.app.git.window_without_a_project"))?;
    Ok(core.git.projects.lock().unwrap().get(&ws).map(|p| p.log.clone()).unwrap_or_default())
}

/// Starts a write (one at a time per repository, the others wait their turn); its `GitOp` events carry `id`.
#[tauri::command]
pub async fn git_op(app: AppHandle, core: State<'_, Core>, window: WindowId, op: GitOp) -> Result<u64, String> {
    let (ws, repo) = repo_of(&core, &window)?;
    Ok(run(&app, ws, repo, true, op).await)
}

/// « Annuler » a write of the window's project (git is killed; it fails with `Cancelled`).
#[tauri::command]
pub async fn git_cancel(core: State<'_, Core>, window: WindowId, id: u64) -> Result<bool, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or(tr!("rs.app.git.window_without_a_project"))?;
    Ok(core.git.cancel(ws, id))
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
    // Shown: no password of a URL.
    repo.command_line(&op).await.map(|c| redact(&c))
}

/// « Réessayer dans un terminal » (credentials, an unknown SSH host): the same command typed in a new terminal of
/// the core at the repository root, visibly; the user answers git there.
#[tauri::command]
pub async fn git_retry_in_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, op: GitOp) -> Result<PanelInfo, String> {
    let (ws, repo) = repo_of(&core, &window)?;
    let command = repo.command_line(&op).await?;
    let term_id = crate::terminals::spawn_shell(&core, &terms, ws, &repo.root, false)?.0;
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
pub async fn git_staged_diff(core: State<'_, Core>, window: WindowId) -> Result<String, String> {
    repo_of(&core, &window)?.1.staged_diff(60_000).await.map_err(|e| describe(&e))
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

/// A file's content for the diff view: `text` when it is UTF-8 without a NUL in its first 8 KiB (git's test), else
/// binary; `exists: false` when absent from that revision.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileText {
    text: Option<String>,
    binary: bool,
    size: u64,
    exists: bool,
}

fn file_text(bytes: Option<Vec<u8>>) -> FileText {
    let Some(bytes) = bytes else { return FileText { text: Some(String::new()), binary: false, size: 0, exists: false } };
    let size = bytes.len() as u64;
    let text = if bytes[..bytes.len().min(8192)].contains(&0) { None } else { String::from_utf8(bytes).ok() };
    FileText { binary: text.is_none(), text, size, exists: true }
}

/// `HEAD`, `INDEX`, `:1` / `:2` / `:3` (stages of a conflict), else a commit.
fn rev_of(rev: &str) -> Rev {
    match rev {
        "HEAD" => Rev::Head,
        "INDEX" => Rev::Index,
        ":1" => Rev::Stage(1),
        ":2" => Rev::Stage(2),
        ":3" => Rev::Stage(3),
        other => Rev::Commit(other.into()),
    }
}

/// `path` (from the repository root) at `rev`, as the diff view compares it with the working copy (git's output
/// filters applied: no false difference of line endings).
#[tauri::command]
pub async fn git_file_at(core: State<'_, Core>, window: WindowId, rev: String, path: String) -> Result<FileText, String> {
    let (_, repo) = repo_of(&core, &window)?;
    in_repo(&repo, &path)?;
    repo.file_at(rev_of(&rev), &path).await.map(file_text).map_err(|e| describe(&e))
}

/// Files outside the project that the user chose in the core's own dialog (« Comparer avec › Un fichier… »), by window:
/// the only ones `file_text_at` reads there. In memory, forgotten with the window.
#[derive(Default)]
pub struct Picked(Mutex<HashMap<WindowId, Vec<PathBuf>>>);

impl Picked {
    fn allow(&self, window: &WindowId, path: PathBuf) {
        self.0.lock().unwrap().entry(window.clone()).or_default().push(path);
    }
    fn allows(&self, window: &WindowId, path: &Path) -> bool {
        self.0.lock().unwrap().get(window).is_some_and(|l| l.iter().any(|p| p == path))
    }
    pub fn forget(&self, window: &str) {
        self.0.lock().unwrap().remove(&WindowId(window.into()));
    }
}

/// `path` (sent by a window) if it may be read: inside `root` once links and `..` are resolved, or chosen by the user
/// in the core's dialog (`picked`).
async fn readable(root: &Path, path: &str, picked: bool) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(format!("{} : chemin relatif", path.display()));
    }
    if picked {
        return Ok(path);
    }
    let real = tokio::fs::canonicalize(&path).await.map_err(|e| format!("{} : {e}", path.display()))?;
    let root = tokio::fs::canonicalize(root).await.map_err(|e| format!("{} : {e}", root.display()))?;
    if !absinthe_core::project::is_within(&root, &real) {
        return Err(tr!("rs.app.git.is_outside_the_project_choose", a0 = path.display()));
    }
    Ok(path)
}

/// « Comparer avec › Un fichier… »: the core's own file dialog; the chosen file may then be read by this window.
#[tauri::command]
pub async fn pick_compare_file(app: AppHandle, picked: State<'_, Picked>, window: WindowId) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_title(tr!("rs.app.git.compare_with_the_file"));
    if let Some(w) = app.get_webview_window(&window.0) {
        dialog = dialog.set_parent(&w);
    }
    dialog.pick_file(move |f| {
        let _ = tx.send(f);
    });
    let Some(file) = rx.await.ok().flatten() else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    picked.allow(&window, path.clone());
    Ok(Some(path.display().to_string()))
}

/// A file of the window's project, or one it picked (`pick_compare_file`), read-only.
#[tauri::command]
pub async fn file_text_at(core: State<'_, Core>, picked: State<'_, Picked>, window: WindowId, path: String) -> Result<FileText, String> {
    const MAX: u64 = 64 << 20;
    let root = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or(tr!("rs.app.git.window_without_a_project"))?;
        a.workspace(ws).ok_or(tr!("rs.app.git.project_closed"))?.root.clone()
    };
    let path = readable(&root, &path, picked.allows(&window, Path::new(&path))).await?;
    let meta = tokio::fs::metadata(&path).await.map_err(|e| format!("{} : {e}", path.display()))?;
    if meta.len() > MAX {
        return Err(tr!("rs.app.git.file_too_large_to_be", a0 = path.display(), a1 = meta.len() >> 20));
    }
    core.fs.read(&path).await.map(|b| file_text(Some(b))).map_err(|e| format!("{} : {e}", path.display()))
}

/// Tracked files whose working copy differs from `rev` (a branch, a commit).
#[tauri::command]
pub async fn git_changed_from(core: State<'_, Core>, window: WindowId, rev: String) -> Result<Vec<String>, String> {
    repo_of(&core, &window)?.1.changed_from(&rev).await.map_err(|e| describe(&e))
}

/// A commit's message body and changed files (a stash: against the commit it was made on).
#[tauri::command]
pub async fn git_show(core: State<'_, Core>, window: WindowId, oid: String) -> Result<CommitDetail, String> {
    if oid.starts_with('-') {
        return Err(tr!("rs.app.git.invalid_revision", oid = oid));
    }
    repo_of(&core, &window)?.1.show(&oid).await.map_err(|e| describe(&e))
}

/// The most commits one `git_log` call reads (the UI's pages are 500).
pub const MAX_LOG_PAGE: usize = 5000;

/// A page of the window's history (« Historique »), its graph continuing the previous page's: `skip` 0 starts again
/// (another query, the refs moved). `path`: one file's history (from the repository root).
#[tauri::command]
pub async fn git_log(core: State<'_, Core>, window: WindowId, mut query: LogQuery) -> Result<LogPage, String> {
    let (_, repo) = repo_of(&core, &window)?;
    // A window asks pages; never the whole history at once.
    query.limit = query.limit.clamp(1, MAX_LOG_PAGE);
    if let Some(path) = &query.path {
        in_repo(&repo, path)?;
    }
    // Taken out while git runs (no lock across an await); a page asked meanwhile starts its layout again.
    let mut pages = core.git.logs.lock().unwrap().remove(&window).unwrap_or_default();
    let page = pages.page(&repo, query).await;
    core.git.logs.lock().unwrap().insert(window, pages);
    page.map_err(|e| describe(&e))
}

/// The web page of the remote a pull request would go to (« Ouvrir sur GitHub »): never a user or password.
#[tauri::command]
pub async fn git_web_url(core: State<'_, Core>, window: WindowId) -> Result<Option<String>, String> {
    let (_, repo) = repo_of(&core, &window)?;
    Ok(repo.forge_remote().await.map_err(|e| describe(&e))?.and_then(|r| forge::remote_web_url(&r.fetch_url)))
}

/// The current branch's pull request card (conception §2.7).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrInfo {
    /// `None`: gh is not on the PATH (« Ouvrir dans le navigateur », « Installer GitHub CLI »).
    lookup: Option<PrLookup>,
    web: Option<String>,
    /// The branch a new pull request targets by default.
    base: String,
    install: &'static str,
    login: &'static str,
}

/// The current branch's pull request through the user's `gh` (its own login), when it is installed.
#[tauri::command]
pub async fn git_pr(core: State<'_, Core>, window: WindowId) -> Result<PrInfo, String> {
    let (_, repo) = repo_of(&core, &window)?;
    let remote = repo.forge_remote().await.map_err(|e| describe(&e))?;
    let web = remote.as_ref().and_then(|r| forge::remote_web_url(&r.fetch_url));
    let base = repo.default_base(remote.as_ref().map_or("origin", |r| r.name.as_str())).await;
    let lookup = match forge::find_gh() {
        Some(gh) => Some(forge::pr_view(&gh, &repo.root).await),
        None => None,
    };
    Ok(PrInfo { lookup, web, base, install: GH_INSTALL, login: GH_LOGIN })
}

/// « Créer une pull request », after the user read the command: `gh pr create`, the description on its input. The new
/// pull request's URL.
#[tauri::command]
pub async fn git_pr_create(core: State<'_, Core>, window: WindowId, title: String, body: String, base: String, draft: bool) -> Result<String, String> {
    let (_, repo) = repo_of(&core, &window)?;
    if title.trim().is_empty() || base.trim().is_empty() {
        return Err(tr!("rs.app.git.the_title_and_the_base").into());
    }
    let gh = forge::find_gh().ok_or(tr!("rs.app.git.github_cli_gh_was_not"))?;
    forge::pr_create(&gh, &repo.root, title.trim(), &body, base.trim(), draft).await
}

/// « Installer GitHub CLI » or « Se connecter » (`git_pr`'s `install` / `login`), after the user confirmed `command`:
/// typed in a new terminal of the window, visibly.
#[tauri::command]
pub async fn git_gh_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, command: String) -> Result<PanelInfo, String> {
    if command != GH_INSTALL && command != GH_LOGIN {
        return Err(tr!("rs.app.git.the_command_changed_read_it").into());
    }
    let info = crate::terminals::open_in(app.clone(), core, terms, window, None, false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, command).await?;
    }
    Ok(info)
}

/// A path of the repository sent by a window (relative to its root): never outside it, never the root itself.
fn in_repo(repo: &Repo, path: &str) -> Result<PathBuf, String> {
    absinthe_core::project::confine(&repo.root, &repo.root.join(path)).filter(|p| *p != repo.root).ok_or_else(|| tr!("rs.app.git.is_outside_the_repository", path = path))
}

/// Untracked files to the system trash (recoverable), after the window's confirmation. Every path is checked first
/// (inside the repository, untracked and not ignored): one that is not refuses the whole request, nothing trashed.
#[tauri::command]
pub async fn git_discard_untracked(core: State<'_, Core>, window: WindowId, paths: Vec<String>) -> Result<(), String> {
    let (ws, repo) = repo_of(&core, &window)?;
    let files = paths.iter().map(|p| in_repo(&repo, p)).collect::<Result<Vec<_>, _>>()?;
    let untracked = repo.untracked(&paths).await.map_err(|e| describe(&e))?;
    if let Some(p) = paths.iter().find(|p| !untracked.contains(p)) {
        return Err(tr!("rs.app.git.is_not_an_untracked_file", p = p));
    }
    let mut errors = Vec::new();
    for (path, file) in paths.iter().zip(&files) {
        if let Err(e) = core.fs.remove_to_trash(file).await {
            errors.push(format!("{path} : {e}"));
        }
    }
    request(&core, ws);
    if errors.is_empty() {
        return Ok(());
    }
    Err(tr!("rs.app.git.file_s_of_moved_to", a0 = paths.len() - errors.len(), a1 = paths.len(), a2 = errors.join("\n")))
}

/// `existing` (a `.gitignore`, any bytes) with `line` appended, in the file's line ending, and nothing else changed.
fn with_line(existing: &[u8], line: &str) -> Vec<u8> {
    let eol: &[u8] = if existing.windows(2).any(|w| w == b"\r\n") { b"\r\n" } else { b"\n" };
    let mut out = existing.to_vec();
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.extend_from_slice(eol);
    }
    out.extend_from_slice(line.as_bytes());
    out.extend_from_slice(eol);
    out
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
    let existing = match tokio::fs::read(&file).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!(".gitignore : {e}")),
    };
    core.fs.write_atomic(&file, &with_line(&existing, &ignore_line(&path))).await.map_err(|e| format!(".gitignore : {e}"))?;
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
        return Err(tr!("rs.app.git.the_install_command_changed_read").into());
    }
    let info = crate::terminals::open_in(app.clone(), core, terms, window, None, false).await?;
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

    /// Restricted mode: Git is off, nothing is run in the repository (not even to find it); trusted, it is found.
    #[tokio::test]
    async fn restricted_project_runs_no_git() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("clone");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
        let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let runner = |program: PathBuf| -> Arc<dyn absinthe_git::GitRunner> {
            runs.fetch_add(1, Ordering::SeqCst);
            Arc::new(LocalGit { program })
        };
        let (found, missing, refused) = find_repo(false, None, Path::new("no-modules"), &repo, runner).await;
        assert!(found.is_none() && missing.is_none() && refused.is_none());
        assert_eq!(runs.load(Ordering::SeqCst), 0, "no git run for a restricted project");
        let (found, _, _) = find_repo(true, None, Path::new("no-modules"), &repo, runner).await;
        assert!(found.is_some() && runs.load(Ordering::SeqCst) == 1, "trusted: its repository");
    }

    #[tokio::test]
    async fn only_project_files_or_picked_ones_are_readable() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, outside) = (tmp.path().join("p"), tmp.path().join("secret.txt"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "a").unwrap();
        std::fs::write(&outside, "s").unwrap();
        let s = |p: &Path| p.display().to_string();
        assert!(readable(&root, &s(&root.join("src/a.rs")), false).await.is_ok());
        assert!(readable(&root, &s(&outside), false).await.is_err(), "outside the project");
        assert!(readable(&root, &s(&root.join("src/../../secret.txt")), false).await.is_err(), "`..` out of it");
        assert!(readable(&root, "src/a.rs", false).await.is_err(), "relative");
        // Chosen in the core's dialog for this window.
        let picked = Picked::default();
        let w = WindowId("w1".into());
        picked.allow(&w, outside.clone());
        assert!(picked.allows(&w, &outside) && !picked.allows(&WindowId("w2".into()), &outside));
        assert!(readable(&root, &s(&outside), picked.allows(&w, &outside)).await.is_ok());
        picked.forget("w1");
        assert!(!picked.allows(&w, &outside), "forgotten with the window");
    }

    #[test]
    fn file_text_tells_text_binary_and_absent() {
        assert_eq!(file_text(Some(b"a\r\n".to_vec())), FileText { text: Some("a\r\n".into()), binary: false, size: 3, exists: true });
        assert_eq!(file_text(Some(vec![b'a', 0, b'b'])), FileText { text: None, binary: true, size: 3, exists: true });
        assert!(file_text(Some(vec![0xff, 0xfe])).binary); // not UTF-8
        assert_eq!(file_text(None), FileText { text: Some(String::new()), binary: false, size: 0, exists: false });
        assert_eq!((rev_of(":2"), rev_of("INDEX"), rev_of("abc^")), (Rev::Stage(2), Rev::Index, Rev::Commit("abc^".into())));
    }

    #[test]
    fn ignore_line_matches_only_that_path() {
        assert_eq!(ignore_line("dist/app.js"), "/dist/app.js");
        assert_eq!(ignore_line("a[1]*.txt"), "/a\\[1\\]\\*.txt");
        assert_eq!(ignore_line("#notes"), "/\\#notes");
    }

    #[test]
    fn gitignore_only_gets_a_line_appended() {
        assert_eq!(with_line(b"", "/a"), b"/a\n");
        assert_eq!(with_line(b"target\r\nnode_modules\r\n", "/a"), b"target\r\nnode_modules\r\n/a\r\n", "CRLF kept");
        assert_eq!(with_line(b"target\r\n# \xff\xfe", "/a"), b"target\r\n# \xff\xfe\r\n/a\r\n", "bytes untouched, line ended first");
        assert_eq!(with_line(b"target", "/a"), b"target\n/a\n");
    }

    #[test]
    fn a_remote_url_s_password_never_reaches_the_log() {
        let args = ["remote", "add", "o", "https://me:ghp_secret@github.com/o/r.git"];
        let line = redact(&logged(&format!("git {}", args.join(" ")), "fatal: unable to access 'https://me:ghp_secret@github.com/o/r.git/'\n"));
        assert!(!line.contains("ghp_secret"), "{line}");
        assert!(line.contains("https://•••@github.com/o/r.git"));
        let e = GitError::AuthRequired { command: "git push https://me:ghp_secret@h/r".into(), output: "x https://me:ghp_secret@h/r".into() };
        assert!(!describe(&e).contains("ghp_secret") && !serde_json::to_string(&e.redacted()).unwrap().contains("ghp_secret"));
    }

    /// `rev-parse` answers like git; a `fetch` stalls until it is cancelled; anything else succeeds at once.
    struct StallingGit;

    impl absinthe_git::GitRunner for StallingGit {
        fn run(&self, cwd: &Path, args: &[std::ffi::OsString], _: Option<Vec<u8>>, _: bool, cancel: CancellationToken) -> absinthe_git::runner::BoxFuture<'static, std::io::Result<absinthe_git::GitOutput>> {
            let first = args.iter().find(|a| !a.to_string_lossy().starts_with('-') && *a != "core.editor=true").map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
            let root = cwd.to_string_lossy().replace('\\', "/");
            Box::pin(async move {
                let ok = |stdout: String| Ok(absinthe_git::GitOutput { status: 0, stdout: stdout.into_bytes(), stderr: String::new() });
                match first.as_str() {
                    "rev-parse" => ok(format!("{root}\n{root}/.git\n{root}/.git\n{root}/.git\n")),
                    "fetch" => {
                        cancel.cancelled().await;
                        Err(std::io::Error::from(std::io::ErrorKind::Interrupted))
                    }
                    _ => ok(String::new()),
                }
            })
        }
    }

    #[tokio::test]
    async fn closing_the_project_cancels_a_stalled_write_and_frees_the_queue() {
        let dir = std::env::temp_dir().join(format!("absinthe-git-cancel-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let repo = Repo::discover(Arc::new(StallingGit), &dir).await.unwrap().unwrap();
        let gits = Gits::default();
        let ws = WorkspaceId(7);
        let (id, token) = gits.begin(ws);
        let stalled = tokio::spawn({
            let repo = repo.clone();
            async move { repo.apply(GitOp::Fetch { remote: None, prune: false }, token).await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        // The next write waits its turn behind the stalled fetch.
        let (_, next_token) = gits.begin(ws);
        let next = tokio::spawn({
            let repo = repo.clone();
            async move { repo.apply(GitOp::StageAll, next_token).await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!stalled.is_finished() && !next.is_finished(), "the fetch holds the queue");
        // The project closes: every write is cancelled, the fetch's git killed, the queue freed.
        gits.cancel_project(ws);
        let fetched = tokio::time::timeout(Duration::from_secs(5), stalled).await.expect("cancelled in time").unwrap();
        assert_eq!(fetched, Err(GitError::Cancelled));
        let staged = tokio::time::timeout(Duration::from_secs(5), next).await.expect("the queue moved on").unwrap();
        assert_eq!(staged, Err(GitError::Cancelled), "a write waiting its turn is cancelled too");
        assert!(!gits.cancel(ws, id), "nothing left to cancel");
        // A new project's write runs: the repository's queue is free.
        let (_, fresh) = gits.begin(ws);
        assert!(tokio::time::timeout(Duration::from_secs(5), repo.apply(GitOp::StageAll, fresh)).await.expect("queue free").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn annuler_cancels_one_write_only() {
        let gits = Gits::default();
        let ws = WorkspaceId(8);
        let (a, ta) = gits.begin(ws);
        let (_, tb) = gits.begin(ws);
        assert!(gits.cancel(ws, a));
        assert!(ta.is_cancelled() && !tb.is_cancelled());
        gits.end(ws, a);
        assert!(!gits.cancel(ws, a), "ended");
        gits.cancel_all();
        assert!(tb.is_cancelled(), "quitting cancels the rest");
    }
}
