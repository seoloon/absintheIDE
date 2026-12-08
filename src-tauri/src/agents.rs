//! AI agents in the app (conception phase 4 §3, §4.4, §9): the crate's `SessionManager` held by the core, its events
//! relayed to every window in 50 ms batches (preflight F1), the proposals of a session applied to the core's documents
//! (`apply`), each session's memory, and the commands. Sessions outlive the windows; closing a project or the IDE
//! stops their processes. Every launch runs the project's code: it needs the project's trust (preflight F2).

use absinthe_i18n::tr;
pub mod apply;
pub mod outside;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_agents::acp::types::ContentBlock;
use absinthe_agents::manager::{Choice, ManagerConfig, ManagerEvent, SessionError, SessionManager, SessionOptions};
use absinthe_agents::proposals::{FileProposal, FileTexts, HunkId, file_proposals, plan_undo, proposal_id, summary};
use absinthe_agents::repo_config::{self, AgentConfigFile, ConfigTrust};
use absinthe_agents::rules::{self, Rule};
use absinthe_agents::session::{SessionId, SessionInfo};
use absinthe_agents::spec::{AgentSpec, BUILTIN, load_specs};
use absinthe_agents::workspace::CopyWatch;
use absinthe_agents::{AcpAdapter, AgentAdapter, Env, RequestId};
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::registry::PanelKind;
use absinthe_core::trust::canonical;
use absinthe_git::{GitOutput, GitRunner, LocalGit};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use crate::documents::{LocalEdit, apply_workspace_edit, open_doc, release_opened};
use crate::secrets::{Secrets, api_key_name};
use crate::state::Core;
use apply::{Accepted, Region};

/// Entries and states gathered before they go to the windows.
const BATCH: Duration = Duration::from_millis(50);
/// A session's files are compared again this long after its last change (the copy's watch delay, conception §4.3).
const CHANGES_DELAY: Duration = Duration::from_millis(300);
/// Each session's memory, while a window shows the dashboard.
const MEMORY_EVERY: Duration = Duration::from_secs(5);
/// « Sortie › Agents » keeps this much, like a language server's log.
const LOG_CAP: usize = 256 * 1024;

pub struct Agents {
    pub manager: SessionManager,
    data_dir: PathBuf,
    config_dir: PathBuf,
    secrets: Arc<Secrets>,
    /// Lock order: `Core::app`, then this.
    accepted: Mutex<Accepted>,
    /// Rejected blocks by session, kept beside its journal (`<id>.rejected.json`).
    rejected: Mutex<HashMap<SessionId, HashSet<HunkId>>>,
    /// Private bytes of each agent process's tree, by its pid.
    memory: Mutex<HashMap<u32, u64>>,
    /// Windows that show the dashboard.
    dashboards: Mutex<HashSet<WindowId>>,
    /// Sessions whose changes will be compared again.
    pending: Mutex<HashSet<SessionId>>,
    /// « Sortie › Agents »: the agents' stderr, its last `LOG_CAP` bytes.
    log: Mutex<String>,
    /// The copy of each session whose process runs, watched (conception §4.3).
    watches: Mutex<HashMap<SessionId, CopyWatch>>,
}

/// `git` found when first needed (the copy of a project in a repository): never at startup.
struct LazyGit {
    user: Option<PathBuf>,
    modules: PathBuf,
    program: Arc<tokio::sync::OnceCell<PathBuf>>,
}

impl GitRunner for LazyGit {
    fn run(&self, cwd: &Path, args: &[OsString], stdin: Option<Vec<u8>>, read_only: bool, cancel: CancellationToken) -> absinthe_git::runner::BoxFuture<'static, io::Result<GitOutput>> {
        let (program, user, modules, cwd, args) = (self.program.clone(), self.user.clone(), self.modules.clone(), cwd.to_path_buf(), args.to_vec());
        Box::pin(async move {
            let found = program
                .get_or_try_init(|| async { absinthe_git::locate::find_git(user.as_deref(), &modules).await.map(|l| l.program).map_err(|_| io::Error::new(io::ErrorKind::NotFound, tr!("rs.app.agents.git_was_not_found"))) })
                .await?;
            LocalGit { program: found.clone() }.run(&cwd, &args, stdin, read_only, cancel).await
        })
    }
}

/// Starts the agents' part of the core: the sessions of the last run come back (ended), their events are relayed.
pub fn setup(app: &AppHandle, data_dir: PathBuf, config_dir: PathBuf) {
    // Service = the app's identifier: an instance with another identifier never sees these secrets (preflight F14).
    let secrets = Arc::new(Secrets::system(&app.config().identifier, (app.config().identifier == absinthe_core::migrate::IDENTIFIER).then_some(absinthe_core::migrate::OLD_IDENTIFIER)));
    app.manage(secrets.clone());
    let core = app.state::<Core>();
    let git = LazyGit { user: core.store.load_settings().git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from), modules: core.servers.updated.clone().unwrap_or_default(), program: Arc::default() };
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let manager = SessionManager::new(tx, ManagerConfig::new(data_dir.clone(), config_dir.clone(), Some(Arc::new(git))));
    app.manage(Agents {
        manager,
        data_dir,
        config_dir,
        secrets,
        accepted: Mutex::default(),
        rejected: Mutex::default(),
        memory: Mutex::default(),
        dashboards: Mutex::default(),
        pending: Mutex::default(),
        log: Mutex::default(),
        watches: Mutex::default(),
    });
    tauri::async_runtime::spawn(relay(app.clone(), rx));
    tauri::async_runtime::spawn(memory_loop(app.clone()));
}

/// An error a window shows; `agentConfig` and `tooManyActive` ask the user something first.
#[derive(Serialize, Debug)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AgentsError {
    Message { message: String },
    /// « Ce projet configure l'agent »: shown, then `project_agent_trust_approve`, then try again.
    AgentConfig { files: Vec<AgentConfigFile> },
    TooManyActive { max: usize, ready: Vec<SessionId> },
}

impl From<String> for AgentsError {
    fn from(message: String) -> Self {
        AgentsError::Message { message }
    }
}

impl From<&str> for AgentsError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

impl From<SessionError> for AgentsError {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::AgentConfig(files) => AgentsError::AgentConfig { files },
            SessionError::TooManyActive { max, ready } => AgentsError::TooManyActive { max, ready },
            e => e.to_string().into(),
        }
    }
}

type Result<T, E = AgentsError> = std::result::Result<T, E>;

fn slash(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

impl Agents {
    /// The agents table: the shipped one, then `<config>/agents.toml`.
    fn specs(&self) -> Result<Vec<AgentSpec>, String> {
        let user = std::fs::read_to_string(self.config_dir.join("agents.toml")).ok();
        load_specs(BUILTIN, user.as_deref()).map_err(|e| e.to_string())
    }

    fn adapter_of(&self, core: &Core, spec: AgentSpec) -> AcpAdapter {
        AcpAdapter { spec, path_env: None, ide_prefix: Some(self.data_dir.join("agents").join("npm")), modules_dir: core.servers.updated.clone(), node: core.servers.node() }
    }

    fn adapter(&self, core: &Core, agent: &str) -> Result<Arc<dyn AgentAdapter>, String> {
        let spec = self.specs()?.into_iter().find(|s| s.id == agent).ok_or_else(|| tr!("rs.app.agents.unknown_agent", agent = agent))?;
        Ok(Arc::new(self.adapter_of(core, spec)))
    }

    /// The agent's API keys found in the credential store, for its process only (conception §8).
    async fn env(&self, adapter: &dyn AgentAdapter) -> Result<Env, String> {
        let (secrets, id, vars) = (self.secrets.clone(), adapter.spec().id.clone(), adapter.spec().api_key_env.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let mut env = Vec::new();
            for var in vars {
                if let Some(value) = secrets.get(&api_key_name(&id, &var))? {
                    env.push((var, value));
                }
            }
            Ok(env)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    fn info(&self, id: &SessionId) -> Result<SessionInfo, String> {
        self.manager.list().into_iter().find(|i| i.id == *id).ok_or_else(|| tr!("rs.app.agents.unknown_session", id = id))
    }

    /// A session as the windows get it: its memory filled in.
    fn value(&self, info: &SessionInfo) -> Value {
        let mut v = serde_json::to_value(info).unwrap_or_default();
        let bytes = info.pid.and_then(|pid| self.memory.lock().unwrap().get(&pid).copied()).unwrap_or(0);
        v["memoryBytes"] = bytes.into();
        v
    }

    fn rejected_file(&self, id: &SessionId) -> PathBuf {
        self.data_dir.join("agents").join("sessions").join(format!("{id}.rejected.json"))
    }

    fn rejected(&self, id: &SessionId) -> HashSet<HunkId> {
        let mut all = self.rejected.lock().unwrap();
        all.entry(id.clone()).or_insert_with(|| std::fs::read(self.rejected_file(id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).clone()
    }
}

/// The open project whose root is `root` (canonical), if a window shows it.
async fn workspace_of(core: &Core, root: &Path) -> Option<WorkspaceId> {
    let roots: Vec<(WorkspaceId, PathBuf)> = core.app.lock().unwrap().workspaces().map(|w| (w.id, w.root.clone())).collect();
    let root = root.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || roots.into_iter().find(|(_, r)| canonical(r) == root).map(|(ws, _)| ws)).await.ok().flatten()
}

/// The project's modified documents, `/`-separated from its root, as they would be saved: what the agent starts from.
fn unsaved(core: &Core, ws: Option<WorkspaceId>) -> Vec<(String, Vec<u8>)> {
    let a = core.app.lock().unwrap();
    let Some(w) = ws.and_then(|ws| a.workspace(ws)) else { return Vec::new() };
    w.docs.iter().filter(|d| d.is_dirty()).filter_map(|d| Some((slash(d.path.strip_prefix(&w.root).ok()?), d.bytes_for_save().bytes))).collect()
}

/// What the user sees of `path`: the core's document if open, else the disk (`None`: absent).
async fn user_view(core: &Core, ws: Option<WorkspaceId>, root: &Path, path: &str) -> Option<Vec<u8>> {
    let file = root.join(path);
    let open = ws.and_then(|ws| core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(&file).and_then(|id| w.docs.get(id)).map(|d| d.rope().to_string().into_bytes())));
    match open {
        Some(text) => Some(text),
        None => core.fs.read(&file).await.ok(),
    }
}

/// The session's proposals now (conception §4.3), with each changed file's base and agent bytes.
async fn proposals(app: &AppHandle, id: &SessionId) -> Result<(SessionInfo, Option<WorkspaceId>, Vec<FileProposal>, Vec<(String, apply::Sides)>), String> {
    proposals_of(app, id, None).await
}

/// `proposals` for these paths only (`None`: every changed file): one file's review does not compare the others.
async fn proposals_of(app: &AppHandle, id: &SessionId, only: Option<Vec<String>>) -> Result<(SessionInfo, Option<WorkspaceId>, Vec<FileProposal>, Vec<(String, apply::Sides)>), String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let info = agents.info(id)?;
    let ws = workspace_of(&core, &info.project).await;
    let files = agents.manager.files(id, only).await.map_err(|e| e.to_string())?;
    let mut users = Vec::with_capacity(files.len());
    for (path, ..) in &files {
        users.push(user_view(&core, ws, &info.project, path).await);
    }
    let texts: Vec<FileTexts<'_>> = files.iter().zip(&users).map(|((p, b, a), u)| (p.as_str(), b.as_deref(), a.as_deref(), u.as_deref())).collect();
    let found = file_proposals(&texts, &agents.rejected(id));
    let sides = files.into_iter().map(|(p, b, a)| (p, (b, a))).collect();
    Ok((info, ws, found, sides))
}

/// `AgentChanges` for every window: what the session proposes now.
async fn publish_changes(app: &AppHandle, id: &SessionId) -> Result<Vec<absinthe_agents::proposals::FileSummary>, String> {
    let (_, _, found, _) = proposals(app, id).await?;
    let files: Vec<_> = found.iter().map(summary).collect();
    app.state::<Core>().sink.to_all(CoreEvent::AgentChanges { session: id.0.clone(), files: serde_json::to_value(&files).unwrap_or_default() });
    Ok(files)
}

/// Compared again shortly, once: a burst of tool calls is one comparison.
fn schedule_changes(app: &AppHandle, id: SessionId) {
    if !app.state::<Agents>().pending.lock().unwrap().insert(id.clone()) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(CHANGES_DELAY).await;
        app.state::<Agents>().pending.lock().unwrap().remove(&id);
        let _ = publish_changes(&app, &id).await;
    });
}

/// Watches the copy while the session's process runs (its changes compared 300 ms after a burst, conception §4.3);
/// stops when the process does.
fn sync_watch(app: &AppHandle, info: &SessionInfo) {
    let agents = app.state::<Agents>();
    let mut watches = agents.watches.lock().unwrap();
    if info.pid.is_none() {
        watches.remove(&info.id);
        return;
    }
    if watches.contains_key(&info.id) {
        return;
    }
    let Ok((watch, mut batches)) = absinthe_agents::workspace::watch(&info.copy.root) else { return };
    watches.insert(info.id.clone(), watch);
    let (app, id) = (app.clone(), info.id.clone());
    // Ends when the watch is dropped.
    tauri::async_runtime::spawn(async move {
        while batches.recv().await.is_some() {
            schedule_changes(&app, id.clone());
        }
    });
}

/// `text` (stderr of session `title`) at the end of `log`, each line naming the session; what was added.
fn push_log(log: &mut String, title: &str, text: &str) -> String {
    // A line read in two parts is named once (shortcut: two agents writing half-lines at once share one).
    let mut start = log.is_empty() || log.ends_with('\n');
    let added: String = text
        .split_inclusive('\n')
        .map(|l| {
            let line = if start { format!("[{title}] {l}") } else { l.to_string() };
            start = l.ends_with('\n');
            line
        })
        .collect();
    log.push_str(&added);
    keep_tail(log);
    added
}

/// `log` cut to its last `LOG_CAP` bytes.
fn keep_tail(log: &mut String) {
    if log.len() > LOG_CAP {
        let cut = (log.len() - LOG_CAP..log.len()).find(|&i| log.is_char_boundary(i)).unwrap_or(log.len());
        log.drain(..cut);
    }
}

/// « Sortie › Agents » so far; then `agentLog` events.
#[tauri::command]
pub async fn agents_output(app: AppHandle) -> Result<String, String> {
    Ok(app.state::<Agents>().log.lock().unwrap().clone())
}

/// Whether an entry may have changed the copy's files: a tool call that ended, or the end of a turn (besides the
/// copy's watch: a comparison right at the end of a tool).
fn touches_files(entry: &Value) -> bool {
    let event = &entry["event"];
    match event["kind"].as_str() {
        Some("toolCallUpdate") => matches!(event["data"]["status"].as_str(), Some("completed" | "failed")),
        Some("finished" | "exited") => true,
        _ => false,
    }
}

/// The manager's events to the windows: each session's entries and its last state, every 50 ms at most.
async fn relay(app: AppHandle, mut rx: UnboundedReceiver<ManagerEvent>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        let until = tokio::time::Instant::now() + BATCH;
        while let Ok(Some(e)) = tokio::time::timeout_at(until, rx.recv()).await {
            batch.push(e);
        }
        let mut entries: Vec<(SessionId, Vec<Value>)> = Vec::new();
        let mut states: Vec<SessionInfo> = Vec::new();
        let mut changed: Vec<SessionId> = Vec::new();
        let mut log = String::new();
        for e in batch {
            match e {
                ManagerEvent::Entry { session, seq, part, entry } => {
                    let mut v = serde_json::to_value(&entry).unwrap_or_default();
                    v["seq"] = seq.into();
                    if part > 0 {
                        v["part"] = part.into();
                    }
                    if touches_files(&v) && !changed.contains(&session) {
                        changed.push(session.clone());
                    }
                    match entries.iter_mut().find(|(s, _)| *s == session) {
                        Some((_, list)) => list.push(v),
                        None => entries.push((session, vec![v])),
                    }
                }
                ManagerEvent::State(info) => match states.iter_mut().find(|i| i.id == info.id) {
                    Some(last) => *last = info,
                    None => states.push(info),
                },
                ManagerEvent::Removed(session) => app.state::<Core>().sink.to_all(CoreEvent::AgentSessionRemoved { session: session.0 }),
                ManagerEvent::Stderr { session, text } => {
                    let title = app.state::<Agents>().info(&session).map(|i| i.title).unwrap_or(session.0);
                    log.push_str(&push_log(&mut app.state::<Agents>().log.lock().unwrap(), &title, &text));
                }
            }
        }
        let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
        if !log.is_empty() {
            // An agent flooding stderr sends every window at most what the stored log keeps.
            keep_tail(&mut log);
            core.sink.to_all(CoreEvent::AgentLog { text: log });
        }
        for (session, events) in entries {
            core.sink.to_all(CoreEvent::AgentSession { session: session.0, events });
        }
        for info in &states {
            sync_watch(&app, info);
            core.sink.to_all(CoreEvent::AgentSessionState { info: agents.value(info) });
        }
        for id in changed {
            schedule_changes(&app, id);
        }
    }
}

/// Each running session's memory (conception §3), while a window shows the dashboard.
async fn memory_loop(app: AppHandle) {
    loop {
        tokio::time::sleep(MEMORY_EVERY).await;
        let agents = app.state::<Agents>();
        if agents.dashboards.lock().unwrap().is_empty() {
            continue;
        }
        let running: Vec<SessionInfo> = agents.manager.list().into_iter().filter(|i| i.pid.is_some()).collect();
        let pids: Vec<u32> = running.iter().filter_map(|i| i.pid).collect();
        let roots = pids.clone();
        let Ok(bytes) = tauri::async_runtime::spawn_blocking(move || crate::status::memory_of(&roots)).await else { continue };
        *agents.memory.lock().unwrap() = pids.into_iter().zip(bytes).collect();
        for info in &running {
            app.state::<Core>().sink.to_all(CoreEvent::AgentSessionState { info: agents.value(info) });
        }
    }
}

/// What closing these projects would stop: their sessions in a turn (« Agent : <titre> »).
pub(crate) async fn running(app: &AppHandle, roots: Vec<PathBuf>) -> Vec<String> {
    let busy: Vec<SessionInfo> = app.state::<Agents>().manager.list().into_iter().filter(|i| i.state.in_turn()).collect();
    if busy.is_empty() {
        return Vec::new();
    }
    let roots: Vec<PathBuf> = tauri::async_runtime::spawn_blocking(move || roots.iter().map(|r| canonical(r)).collect()).await.unwrap_or_default();
    busy.into_iter().filter(|i| roots.contains(&i.project)).map(|i| tr!("rs.agents.busy", title = i.title)).collect()
}

/// A project closed: its sessions' processes stop (their copies and histories stay).
pub(crate) fn project_closed(app: &AppHandle, root: PathBuf) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let root = tauri::async_runtime::spawn_blocking(move || canonical(&root)).await.unwrap_or_default();
        app.state::<Agents>().manager.stop_project(&root, tr!("rs.app.agents.project_closed")).await;
    });
}

/// The trusted folders changed: the sessions of a project no longer trusted stop (preflight F2).
pub(crate) async fn trust_changed(app: &AppHandle, before: &absinthe_core::trust::Trust, after: &absinthe_core::trust::Trust) {
    let agents = app.state::<Agents>();
    let mut projects: Vec<PathBuf> = agents.manager.list().into_iter().filter(|i| i.pid.is_some()).map(|i| i.project).collect();
    projects.dedup();
    for p in projects {
        if before.is_trusted(&p) && !after.is_trusted(&p) {
            agents.manager.stop_project(&p, tr!("rs.app.agents.the_project_is_no_longer")).await;
        }
    }
}

/// Quitting: every agent process stops (`session/cancel`, then its job), the sessions come back interrupted.
pub(crate) async fn shutdown(app: &AppHandle) {
    app.state::<Agents>().manager.shutdown().await;
}

/// A window closed: it no longer shows the dashboard.
pub(crate) fn forget_window(app: &AppHandle, window: &str) {
    if let Some(agents) = app.try_state::<Agents>() {
        agents.dashboards.lock().unwrap().remove(&WindowId::from(window));
    }
}

#[tauri::command]
pub async fn agents_detect(app: AppHandle) -> Result<Value, String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let mut all = tokio::task::JoinSet::new();
    for (i, spec) in agents.specs()?.into_iter().enumerate() {
        let adapter = agents.adapter_of(&core, spec);
        all.spawn(async move { (i, adapter.spec.id.clone(), adapter.detect().await) });
    }
    let mut found = all.join_all().await;
    found.sort_by_key(|(i, ..)| *i);
    // The latest version is read on demand only (« Vérifier les mises à jour », Task 10).
    let list: Vec<(String, absinthe_agents::detect::Detection, Option<String>)> = found.into_iter().map(|(_, id, d)| (id, d, None)).collect();
    let agents = serde_json::to_value(&list).map_err(|e| e.to_string())?;
    core.sink.to_all(CoreEvent::AgentsDetected { agents: agents.clone() });
    Ok(agents)
}

/// An agent of the table, as the windows name it.
#[derive(Serialize)]
pub struct AgentName {
    id: String,
    name: String,
    badge: String,
}

/// The agents table (shipped, then `<config>/agents.toml`): ids, names and badges, without detecting anything.
#[tauri::command]
pub async fn agents_specs(app: AppHandle) -> Result<Vec<AgentName>, String> {
    Ok(app.state::<Agents>().specs()?.into_iter().map(|s| AgentName { badge: s.badge.clone(), id: s.id, name: s.name }).collect())
}


/// What « Installer », « Mettre à jour » and « Se connecter » type for an agent, for this system: the exact lines
/// the window shows and asks to confirm.
#[derive(Serialize)]
pub struct AgentActions {
    install: Vec<ActionLine>,
    update: Vec<ActionLine>,
    login: Option<String>,
}

#[derive(Serialize)]
pub struct ActionLine {
    label: String,
    /// `system` or `ide` (the IDE's own npm prefix).
    scope: String,
    command: String,
}

fn current_os() -> absinthe_agents::spec::Os {
    if cfg!(windows) { absinthe_agents::spec::Os::Windows } else { absinthe_agents::spec::Os::Macos }
}

fn lines_of(methods: &[absinthe_agents::spec::InstallMethod], prefix: &Path) -> Vec<ActionLine> {
    let os = current_os();
    methods.iter().filter(|m| m.os == os).map(|m| ActionLine {
        // The shipped table's labels are French; the user's own are shown as written.
        label: match m.label.as_str() {
            "Mettre à jour" => tr!("rs.agents.update_label"),
            "Installeur officiel" => tr!("rs.agents.official_installer"),
            "Pour AbsintheIDE" => tr!("rs.agents.for_absinthe"),
            other => other,
        }
        .into(),
        scope: if m.scope == absinthe_agents::spec::Scope::Ide { "ide" } else { "system" }.into(),
        command: m.typed(prefix),
    }).collect()
}

/// The npm registry's latest version of each agent's package, kept 24 h: asked only by « Vérifier les mises à jour ».
static LATEST: std::sync::Mutex<Vec<(String, std::time::Instant, String)>> = std::sync::Mutex::new(Vec::new());

#[tauri::command]
pub async fn agent_latest(app: AppHandle, agent: String) -> Result<Option<String>, String> {
    let spec = app.state::<Agents>().specs()?.into_iter().find(|s| s.id == agent).ok_or_else(|| tr!("rs.app.agents.unknown_agent", agent = agent))?;
    let Some(package) = spec.npm_package else { return Ok(None) };
    let day = std::time::Duration::from_secs(24 * 3600);
    if let Some((_, _, v)) = LATEST.lock().unwrap().iter().find(|(p, at, _)| *p == package && at.elapsed() < day) {
        return Ok(Some(v.clone()));
    }
    let client = reqwest::Client::builder().user_agent("AbsintheIDE (agent version check)").timeout(std::time::Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
    let resp = client.get(format!("https://registry.npmjs.org/{package}/latest")).send().await.map_err(|e| tr!("rs.app.agents.the_npm_registry_is_unreachable", e = e))?;
    if !resp.status().is_success() {
        return Err(tr!("rs.app.agents.the_npm_registry_answered_for", a0 = resp.status().as_u16(), package = package));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    let version = body.get("version").and_then(Value::as_str).ok_or(tr!("rs.app.agents.unreadable_answer_from_the_npm"))?.to_string();
    let mut cache = LATEST.lock().unwrap();
    cache.retain(|(p, ..)| *p != package);
    cache.push((package, std::time::Instant::now(), version.clone()));
    Ok(Some(version))
}

#[tauri::command]
pub async fn agent_actions(app: AppHandle, agent: String) -> Result<AgentActions, String> {
    let agents = app.state::<Agents>();
    let spec = agents.specs()?.into_iter().find(|s| s.id == agent).ok_or_else(|| tr!("rs.app.agents.unknown_agent", agent = agent))?;
    let prefix = agents.data_dir.join("agents").join("npm");
    let update = if spec.update.is_empty() { &spec.install } else { &spec.update };
    Ok(AgentActions {
        install: lines_of(&spec.install, &prefix),
        update: lines_of(update, &prefix),
        login: spec.login_command.as_deref().map(absinthe_agents::spec::shell_line),
    })
}

/// « Installer » / « Mettre à jour » (`kind`, line `index` of `agent_actions`) or « Se connecter »: typed in a new
/// visible terminal of the window after the window confirmed it. The line comes from the table, not from the window.
#[tauri::command]
pub async fn agent_terminal(
    app: AppHandle, core: tauri::State<'_, Core>, terms: tauri::State<'_, absinthe_core::terminal::Terminals>,
    window: WindowId, agent: String, kind: String, index: usize,
) -> Result<absinthe_core::registry::PanelInfo, String> {
    let line = {
        let actions = agent_actions(app.clone(), agent).await?;
        match kind.as_str() {
            "install" => actions.install.into_iter().nth(index).map(|l| l.command),
            "update" => actions.update.into_iter().nth(index).map(|l| l.command),
            "login" => actions.login,
            _ => None,
        }
        .ok_or(tr!("rs.app.agents.unknown_action_for_this_agent"))?
    };
    let info = crate::terminals::open_in(app.clone(), core, terms, window, None, false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, line).await?;
    }
    Ok(info)
}


impl Agents {
    /// The MCP servers of a session: the user's, and the project's when its file is confirmed (the launch gate asks
    /// otherwise); secrets read from the credential store now, for this process only. A server missing a secret is left
    /// out.
    fn mcp_for(&self, store: &absinthe_core::persist::Store, project: &Path) -> Result<Vec<absinthe_agents::acp::types::McpServer>, String> {
        use absinthe_agents::mcp;
        let global = std::fs::read_to_string(self.config_dir.join("mcp.toml")).ok();
        let file = std::fs::read_to_string(project.join(".absinthe").join("mcp.toml")).ok();
        let trusted = matches!(repo_config::check(store, project), repo_config::ConfigTrust::Trusted);
        let loaded = mcp::load(global.as_deref(), file.as_deref(), trusted)?;
        let secrets = self.secrets.clone();
        let (given, missing) = mcp::resolve(&loaded.servers, &|key| secrets.get(key).ok().flatten());
        // Left out, not silently: the log says which servers the session starts without.
        if !missing.is_empty() || !loaded.unconfirmed.is_empty() {
            tracing::warn!("MCP : serveurs non donnés à la session — secret absent : {missing:?} ; fichier du projet non confirmé : {:?}", loaded.unconfirmed);
        }
        Ok(given)
    }
}

/// The servers of a list as saved (references, never values), and whether the project's file is confirmed.
#[derive(Serialize)]
pub struct McpList {
    servers: Vec<absinthe_agents::mcp::McpServer>,
    /// Only for the project's list: its file exists and is not confirmed yet.
    unconfirmed: bool,
}

fn mcp_path(agents: &Agents, core: &Core, workspace: Option<WorkspaceId>) -> Result<PathBuf, String> {
    match workspace {
        None => Ok(agents.config_dir.join("mcp.toml")),
        Some(ws) => {
            let root = core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.agents.project_closed_2"))?;
            Ok(root.join(".absinthe").join("mcp.toml"))
        }
    }
}

/// « Réglages › MCP »: the user's list (`workspace: None`) or the project's.
#[tauri::command]
pub async fn mcp_list(app: AppHandle, workspace: Option<WorkspaceId>) -> Result<McpList, String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let path = mcp_path(&agents, &core, workspace)?;
    let servers = match std::fs::read_to_string(&path) {
        Ok(text) => absinthe_agents::mcp::parse(&text)?,
        Err(_) => Vec::new(),
    };
    let unconfirmed = match (workspace, path.parent().and_then(Path::parent)) {
        (Some(_), Some(root)) if path.is_file() => !matches!(repo_config::check(&core.store, root), repo_config::ConfigTrust::Trusted),
        _ => false,
    };
    Ok(McpList { servers, unconfirmed })
}

/// Saves a list. `secrets` (credential name → value) go to the credential store; the file keeps the references only.
/// Writing the project's file is the user's own edit: it is confirmed with the rest of the project's agent files at the
/// next launch.
#[tauri::command]
pub async fn mcp_set(app: AppHandle, workspace: Option<WorkspaceId>, servers: Vec<absinthe_agents::mcp::McpServer>, secrets: HashMap<String, String>) -> Result<(), String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let path = mcp_path(&agents, &core, workspace)?;
    // The saved file must read back: duplicate or blank names are refused now, not at the next session start.
    let text = absinthe_agents::mcp::render(&servers);
    absinthe_agents::mcp::parse(&text)?;
    if let Some(name) = secrets.keys().find(|n| !n.starts_with("mcp:")) {
        return Err(tr!("rs.app.agents.secret_name_refused", name = name));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // The secrets of the servers just removed or renamed would stay in the keyring unused: deleted with them.
    let before = std::fs::read_to_string(&path).ok().and_then(|t| absinthe_agents::mcp::parse(&t).ok()).unwrap_or_default();
    // The file first: a failed write leaves no secret stored without a reference.
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    for (name, value) in &secrets {
        agents.secrets.set(name, value)?;
    }
    let kept = absinthe_agents::mcp::secret_keys(&servers);
    for key in absinthe_agents::mcp::secret_keys(&before) {
        if key.starts_with("mcp:") && !kept.contains(&key) {
            let _ = agents.secrets.delete(&key);
        }
    }
    Ok(())
}

/// « Importer depuis… »: the servers another agent's configuration describes (`claude`: the project's `.mcp.json`;
/// `codex`: `~/.codex/config.toml`). Values are plain: the window offers to move them to the credential store.
#[tauri::command]
pub async fn mcp_import(app: AppHandle, workspace: Option<WorkspaceId>, from: String) -> Result<Vec<absinthe_agents::mcp::McpServer>, String> {
    let core = app.state::<Core>();
    match from.as_str() {
        "claude" => {
            let root = workspace.and_then(|w| core.app.lock().unwrap().workspace(w).map(|w| w.root.clone())).ok_or(tr!("rs.app.agents.project_closed_2"))?;
            // A repository file starts programs: its servers are only read once the project's agent files are confirmed.
            if !matches!(repo_config::check(&core.store, &root), repo_config::ConfigTrust::Trusted) {
                return Err(tr!("rs.app.agents.this_projects_agent_configuration_files").into());
            }
            match std::fs::read_to_string(root.join(".mcp.json")) {
                Ok(text) => absinthe_agents::mcp::import_claude(&text),
                Err(_) => Err(tr!("rs.app.agents.no_mcp_json_in_this").into()),
            }
        }
        "codex" => {
            let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).ok_or(tr!("rs.app.agents.home_folder_not_found"))?;
            match std::fs::read_to_string(home.join(".codex").join("config.toml")) {
                Ok(text) => absinthe_agents::mcp::import_codex(&text),
                Err(_) => Err(tr!("rs.app.agents.no_codex_config_toml").into()),
            }
        }
        _ => Err(tr!("rs.app.agents.unknown_source").into()),
    }
}

/// « Renommer » a session.
#[tauri::command]
pub async fn session_rename(app: AppHandle, id: SessionId, title: String) -> Result<()> {
    Ok(app.state::<Agents>().manager.rename(&id, &title)?)
}

/// Every session, whatever its project or window.
#[tauri::command]
pub async fn sessions_list(app: AppHandle) -> Result<Vec<Value>, String> {
    let agents = app.state::<Agents>();
    Ok(agents.manager.list().iter().map(|i| agents.value(i)).collect())
}

/// A session of `agent` in a new copy of the project. The project must be trusted: the agent runs its code.
#[tauri::command]
pub async fn session_new(app: AppHandle, workspace: WorkspaceId, agent: String, title: Option<String>, mode: Option<String>) -> Result<String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let root = core.app.lock().unwrap().workspace(workspace).map(|w| w.root.clone()).ok_or(tr!("rs.app.agents.project_closed_2"))?;
    if absinthe_core::host::split_virtual(&root).is_some() {
        // shortcut: an agent works in a session copy on this machine, reading and writing through local paths and its own
        // Node module; running it on the host (worktree there, paths translated in the protocol) is not written.
        return Err(tr!("rs.app.agents.agent_sessions_are_not_available").into());
    }
    let root = crate::project::require_trust(&core, &root).await?;
    let adapter = agents.adapter(&core, &agent)?;
    let env = agents.env(adapter.as_ref()).await?;
    let title = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| "Nouvelle session".into());
    let mcp = agents.mcp_for(&core.store, &root)?;
    let opts = SessionOptions { title, unsaved: unsaved(&core, Some(workspace)), env, mcp, mode };
    let id = agents.manager.new_session(workspace, &root, adapter, opts).await?;
    Ok(id.0)
}

/// The user's message; a process stopped while idle is relaunched, so the project must still be trusted.
#[tauri::command]
pub async fn session_prompt(app: AppHandle, id: SessionId, blocks: Vec<ContentBlock>) -> Result<()> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let info = agents.info(&id)?;
    crate::project::require_trust(&core, &info.project).await?;
    let ws = workspace_of(&core, &info.project).await;
    agents.manager.prompt(&id, blocks, unsaved(&core, ws)).await?;
    Ok(())
}

/// « Reprendre »: a new process loads the session (the agent announced `loadSession`).
#[tauri::command]
pub async fn session_resume(app: AppHandle, id: SessionId) -> Result<()> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let info = agents.info(&id)?;
    crate::project::require_trust(&core, &info.project).await?;
    let adapter = agents.adapter(&core, &info.agent)?;
    let env = agents.env(adapter.as_ref()).await?;
    let mcp = agents.mcp_for(&core.store, &info.project)?;
    agents.manager.resume(&id, adapter, env, mcp).await?;
    Ok(())
}

#[tauri::command]
pub async fn session_cancel(app: AppHandle, id: SessionId) -> Result<()> {
    Ok(app.state::<Agents>().manager.cancel(&id).await?)
}

#[tauri::command]
pub async fn session_set_mode(app: AppHandle, id: SessionId, mode: String) -> Result<()> {
    Ok(app.state::<Agents>().manager.set_mode(&id, &mode).await?)
}

/// « Arrêter »: the process stops (it resumes on the next message if the agent can).
#[tauri::command]
pub async fn session_stop(app: AppHandle, id: SessionId) -> Result<()> {
    Ok(app.state::<Agents>().manager.stop(&id).await?)
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    AllowOnce,
    AlwaysForProject,
    Reject,
}

/// The user's answer to a permission card, from any window of the project.
#[tauri::command]
pub async fn session_answer(app: AppHandle, id: SessionId, request: RequestId, answer: Answer) -> Result<()> {
    let choice = match answer {
        Answer::AllowOnce => Choice::AllowOnce,
        Answer::AlwaysForProject => Choice::AlwaysForProject,
        Answer::Reject => Choice::Reject,
    };
    Ok(app.state::<Agents>().manager.answer(&id, &request, choice).await?)
}

/// « Clore la session »: the copy goes (`agent/<nom>` kept if the agent committed, or `keep_branch`); the history
/// stays. Whether the branch was kept.
#[tauri::command]
pub async fn session_close(app: AppHandle, id: SessionId, keep_branch: bool) -> Result<bool> {
    let agents = app.state::<Agents>();
    let outcome = agents.manager.close(&id, keep_branch).await?;
    agents.watches.lock().unwrap().remove(&id);
    agents.accepted.lock().unwrap().forget_session(&id.0);
    agents.rejected.lock().unwrap().remove(&id);
    let _ = std::fs::remove_file(agents.rejected_file(&id));
    Ok(outcome.branch_kept)
}

/// « Supprimer l'historique » of a closed session: it leaves every list and its journal is deleted.
#[tauri::command]
pub async fn session_forget(app: AppHandle, id: SessionId) -> Result<()> {
    app.state::<Agents>().manager.forget(&id)?;
    Ok(())
}

/// Journal lines before `before` (`None`: the newest), `limit` at most, oldest first.
#[tauri::command]
pub async fn session_history(app: AppHandle, id: SessionId, before: Option<u64>, limit: usize) -> Result<Vec<Value>> {
    Ok(app.state::<Agents>().manager.history(&id, before, limit.min(1000)).await?)
}

/// « Nouvelle session avec ce contexte »: the first message offered.
#[tauri::command]
pub async fn session_context(app: AppHandle, id: SessionId) -> Result<String> {
    Ok(app.state::<Agents>().manager.context(&id).await?)
}

/// The project's agent configuration (conception §8): whether a session may start without asking.
#[tauri::command]
pub async fn project_agent_trust(app: AppHandle, workspace: WorkspaceId) -> Result<ConfigTrust, String> {
    let core = app.state::<Core>();
    let root = core.app.lock().unwrap().workspace(workspace).map(|w| w.root.clone()).ok_or(tr!("rs.app.agents.project_closed_2"))?;
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || repo_config::check(&store, &canonical(&root))).await.map_err(|e| e.to_string())
}

/// A configuration file as the card showed it.
#[derive(Deserialize)]
pub struct ShownFile {
    path: String,
    hash: String,
}

/// « Faire confiance et démarrer »: the files as shown (a file changed since is asked again).
#[tauri::command]
pub async fn project_agent_trust_approve(app: AppHandle, workspace: WorkspaceId, files: Vec<ShownFile>) -> Result<(), String> {
    let core = app.state::<Core>();
    let root = core.app.lock().unwrap().workspace(workspace).map(|w| w.root.clone()).ok_or(tr!("rs.app.agents.project_closed_2"))?;
    let store = core.store.clone();
    let files: Vec<AgentConfigFile> = files.into_iter().map(|f| AgentConfigFile { path: f.path, keys: Vec::new(), hooks: Vec::new(), servers: Vec::new(), hash: f.hash }).collect();
    tauri::async_runtime::spawn_blocking(move || repo_config::approve(&store, &canonical(&root), &files)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct AgentRules {
    shipped: Vec<Rule>,
    global: Vec<Rule>,
    project: Vec<Rule>,
}

/// The IDE's rules: shipped, global (`<config>`) and the project's (`<données>`, never in the repository).
#[tauri::command]
pub async fn agent_rules_get(app: AppHandle, workspace: Option<WorkspaceId>) -> Result<AgentRules, String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let root = workspace.and_then(|ws| core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()));
    let (store, config) = (core.store.clone(), agents.config_dir.clone());
    tauri::async_runtime::spawn_blocking(move || AgentRules { shipped: rules::shipped(), global: rules::load_global(&config), project: root.map(|r| rules::load_project(&store, &canonical(&r))).unwrap_or_default() })
        .await
        .map_err(|e| e.to_string())
}

/// Saves the global rules (`workspace: None`) or the project's.
#[tauri::command]
pub async fn agent_rules_set(app: AppHandle, workspace: Option<WorkspaceId>, list: Vec<Rule>) -> Result<(), String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let root = match workspace {
        Some(ws) => Some(core.app.lock().unwrap().workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.agents.project_closed_2"))?),
        None => None,
    };
    let (store, config) = (core.store.clone(), agents.config_dir.clone());
    tauri::async_runtime::spawn_blocking(move || match root {
        Some(r) => rules::save_project(&store, &canonical(&r), &list),
        None => rules::save_global(&config, &list),
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// The dashboard opened (or closed) in `window`: the sessions' memory is published while one shows it.
#[tauri::command]
pub async fn agents_dashboard(app: AppHandle, window: WindowId, open: bool) -> Result<(), String> {
    let agents = app.state::<Agents>();
    let mut d = agents.dashboards.lock().unwrap();
    if open {
        d.insert(window);
    } else {
        d.remove(&window);
    }
    Ok(())
}

/// What a session proposes now (also sent as `AgentChanges`).
#[tauri::command]
pub async fn proposals_list(app: AppHandle, session: SessionId) -> Result<Vec<absinthe_agents::proposals::FileSummary>, String> {
    publish_changes(&app, &session).await
}

/// One file's proposal with its three texts (`null`: absent there; lossy where not UTF-8).
#[derive(Serialize)]
pub struct ProposalFile {
    proposal: Option<FileProposal>,
    base: Option<String>,
    agent: Option<String>,
    user: Option<String>,
}

#[tauri::command]
pub async fn proposals_file(app: AppHandle, session: SessionId, path: String) -> Result<ProposalFile, String> {
    // One file is compared alone, unless it is created or deleted: it may be half of a rename, which needs the others.
    let (mut info, mut ws, mut found, mut sides) = proposals_of(&app, &session, Some(vec![path.clone()])).await?;
    if found.iter().any(|p| matches!(p, FileProposal::Created { .. } | FileProposal::Deleted { .. })) {
        (info, ws, found, sides) = proposals(&app, &session).await?;
    }
    let text = |b: &Option<Vec<u8>>| b.as_ref().map(|b| String::from_utf8_lossy(b).into_owned());
    let (base, agent) = sides.iter().find(|(p, _)| *p == path).map(|(_, s)| (text(&s.0), text(&s.1))).unwrap_or_default();
    let user = text(&user_view(&app.state::<Core>(), ws, &info.project, &path).await);
    let proposal = found.into_iter().find(|p| match p {
        FileProposal::Text { path: p, .. } | FileProposal::Created { path: p, .. } | FileProposal::Deleted { path: p, .. } | FileProposal::Binary { path: p, .. } => *p == path,
        FileProposal::Renamed { from, to, .. } => *from == path || *to == path,
    });
    Ok(ProposalFile { proposal, base, agent, user })
}

/// Blocks of one file to accept: hunk ids for a text, the proposal's id for a whole file. `take`: « Prendre celle de
/// l'agent » (conflicts included, once the user confirmed what it replaces).
#[derive(Deserialize)]
pub struct Selection {
    path: String,
    ids: Vec<HunkId>,
    #[serde(default)]
    take: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOutcome {
    /// Documents of the accepting window: applied there, undoable by `Ctrl+Z` (`ui/src/lsp/applyEdit.ts`).
    local: Vec<LocalEdit>,
    /// Files changed but not written (« chemin : raison »).
    unsaved: Vec<String>,
    /// Files not accepted, and why (a conflict, a change since the review): nothing changed in them.
    errors: Vec<String>,
    /// The acceptances made (`proposals_undo`, the margin).
    accepted: Vec<u64>,
}

/// Accepts blocks and files (conception §4.4). A text block becomes an edit of the core's document, planned on its
/// text under the lock and pinned to its version (preflight F12): a keystroke since makes it fail, nothing is
/// overwritten. A whole file is recomputed just before it is written or trashed.
#[tauri::command]
pub async fn proposals_apply(app: AppHandle, session: SessionId, window: WindowId, selection: Vec<Selection>) -> Result<ApplyOutcome, String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let info = agents.info(&session)?;
    let ws = workspace_of(&core, &info.project).await.ok_or(tr!("rs.app.agents.open_the_sessions_project_to"))?;
    let (root, local) = {
        let a = core.app.lock().unwrap();
        let w = a.workspace(ws).ok_or(tr!("rs.app.agents.project_closed_2"))?;
        let mine = a.workspace_of(&window) == Some(ws);
        let local: Vec<String> = if mine {
            w.registry.panels_in(&window).iter().filter_map(|p| match &p.kind {
                PanelKind::Editor { doc, .. } => w.docs.get(*doc).map(|d| absinthe_lsp::uri::path_to_uri(&d.path)),
                _ => None,
            }).collect()
        } else {
            Vec::new()
        };
        (w.root.clone(), local)
    };
    let rejected = agents.rejected(&session);
    let mut out = ApplyOutcome::default();
    // Whole files are found among the proposals computed again now; the rest are text blocks.
    let (_, _, found, _) = proposals(&app, &session).await?;
    for s in selection {
        let whole = match &s.ids[..] {
            [id] => found.iter().find(|p| proposal_id(p) == Some(id)),
            _ => None,
        };
        let done = match whole {
            Some(p) => accept_file(&app, &session, &root, p, s.take).await,
            None => accept_text(&core, &agents, &session, ws, &root, &window, &local, &rejected, &s).await.map(|(edit, id)| {
                out.local.extend(edit.local);
                out.unsaved.extend(edit.unsaved);
                out.accepted.push(id);
            }),
        };
        if let Err(e) = done {
            out.errors.push(e);
        }
    }
    let _ = publish_changes(&app, &session).await;
    Ok(out)
}

/// Accepts a whole-file proposal, computed again for its paths just before it is written: the earlier selections
/// awaited, and a file the user made or changed meanwhile is never overwritten.
async fn accept_file(app: &AppHandle, session: &SessionId, root: &Path, p: &FileProposal, take: bool) -> Result<(), String> {
    let paths = match p {
        FileProposal::Renamed { from, to, .. } => vec![from.clone(), to.clone()],
        _ => vec![summary(p).path],
    };
    let (_, _, now, sides) = proposals_of(app, session, Some(paths)).await?;
    let id = proposal_id(p);
    let p = now.iter().find(|q| proposal_id(q) == id).ok_or_else(|| format!("{} : {}", summary(p).path, tr!("rs.agents.proposals.the_proposal_changed_since_read")))?;
    let agent = |path: &str| sides.iter().find(|(q, _)| q == path).and_then(|(_, s)| s.1.clone());
    let ops = apply::file_ops(root, p, agent, take)?;
    apply::apply_files(app.state::<Core>().fs.as_ref(), root, &ops).await
}

/// Accepts the blocks `s` of a text file: its document opened (or reused), the plan made and the acceptance noted
/// under the lock, the edit applied by `apply_workspace_edit` (local to `window`, the core's, or saved).
#[allow(clippy::too_many_arguments)]
async fn accept_text(core: &Core, agents: &Agents, session: &SessionId, ws: WorkspaceId, root: &Path, window: &WindowId, local: &[String], rejected: &HashSet<HunkId>, s: &Selection) -> Result<(crate::documents::EditOutcome, u64), String> {
    let sides = agents.manager.files(session, Some(vec![s.path.clone()])).await.map_err(|e| e.to_string())?.pop().map(|(_, b, a)| (b, a)).unwrap_or_default();
    let file = root.join(&s.path);
    let was_open = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(&file)).is_some();
    let doc = open_doc(core, ws, &file).await.map_err(|e| format!("{} : {e}", s.path))?;
    let planned = {
        let a = core.app.lock().unwrap();
        let d = a.workspace(ws).and_then(|w| w.docs.get(doc)).ok_or(tr!("rs.app.agents.document_closed"))?;
        apply::accept_edit(d, &s.path, &sides, rejected, &s.ids, s.take).map(|(plan, edit)| (agents.accepted.lock().unwrap().add(&session.0, d, &plan), edit))
    };
    let result = match planned {
        Ok((id, edit)) => match apply_workspace_edit(core, ws, Some(window), &edit, local).await {
            Ok(outcome) => Ok((outcome, id)),
            Err(e) => {
                agents.accepted.lock().unwrap().take(&session.0, id);
                Err(format!("{} : {e}", s.path))
            }
        },
        Err(e) => Err(e),
    };
    if !was_open {
        // The regions follow the change while the document is still there (reopened, only its text can be compared).
        if let Some(d) = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.get(doc)) {
            agents.accepted.lock().unwrap().regions(d);
        }
        release_opened(core, ws, doc);
    }
    result
}

/// « Rejeter »: nothing changes for the user; these blocks stay hidden until the agent changes them again.
#[tauri::command]
pub async fn proposals_reject(app: AppHandle, session: SessionId, ids: Vec<HunkId>) -> Result<(), String> {
    let agents = app.state::<Agents>();
    agents.rejected(&session); // read from disk the first time
    {
        // Extended and written under the lock: two rejects at once both stay.
        let mut rejected = agents.rejected.lock().unwrap();
        let all = rejected.entry(session.clone()).or_default();
        all.extend(ids);
        let bytes = serde_json::to_vec(&*all).map_err(|e| e.to_string())?;
        absinthe_core::persist::write_atomic_sync(&agents.rejected_file(&session), &bytes).map_err(|e| e.to_string())?;
    }
    publish_changes(&app, &session).await?;
    Ok(())
}

/// « Annuler l'acceptation »: the text from before, if the accepted region did not move since.
#[tauri::command]
pub async fn proposals_undo(app: AppHandle, session: SessionId, window: WindowId, id: u64) -> Result<crate::documents::EditOutcome, String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let (path, applied) = agents.accepted.lock().unwrap().get(&session.0, id).ok_or(tr!("rs.app.agents.unknown_acceptance"))?;
    let ws = core.app.lock().unwrap().workspaces().find(|w| path.starts_with(&w.root)).map(|w| w.id).ok_or(tr!("rs.app.agents.open_the_sessions_project"))?;
    let was_open = core.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(&path)).is_some();
    let doc = open_doc(&core, ws, &path).await?;
    let (edit, local) = {
        let a = core.app.lock().unwrap();
        let w = a.workspace(ws).ok_or(tr!("rs.app.agents.project_closed_2"))?;
        let d = w.docs.get(doc).ok_or(tr!("rs.app.agents.document_closed"))?;
        let local = a.workspace_of(&window) == Some(ws) && w.registry.panels_in(&window).iter().any(|p| matches!(p.kind, PanelKind::Editor { doc: e, .. } if e == doc));
        let undo = plan_undo(&applied, &d.rope().to_string()).ok_or(tr!("rs.app.agents.the_accepted_text_changed_since").to_string());
        (undo.map(|plan| apply::workspace_edit(d, &plan)), local.then(|| absinthe_lsp::uri::path_to_uri(&d.path)))
    };
    let result = match edit {
        Ok(edit) => apply_workspace_edit(&core, ws, Some(&window), &edit, local.as_slice()).await,
        Err(e) => Err(e),
    };
    if result.is_ok() {
        agents.accepted.lock().unwrap().take(&session.0, id);
    }
    if !was_open {
        release_opened(&core, ws, doc);
    }
    let _ = publish_changes(&app, &session).await;
    result
}

/// The accepted regions of a file of `window`'s project (the editor's margin, the Git legend), as they are now.
#[tauri::command]
pub async fn proposals_accepted(app: AppHandle, window: WindowId, path: String) -> Result<Vec<Region>, String> {
    let (core, agents) = (app.state::<Core>(), app.state::<Agents>());
    let a = core.app.lock().unwrap();
    let Some(w) = a.workspace_of(&window).and_then(|ws| a.workspace(ws)) else { return Ok(Vec::new()) };
    let Some(d) = w.docs.id_for(Path::new(&path)).and_then(|id| w.docs.get(id)) else { return Ok(Vec::new()) };
    Ok(agents.accepted.lock().unwrap().regions(d))
}

#[cfg(test)]
mod tests {
    /// Every launch of an agent runs the project's code (`cargo test`, hooks): refused in restricted mode before the
    /// manager starts anything (preflight F2; the gate itself: `project::tests`).
    #[test]
    fn launches_are_gated_by_trust() {
        let src = include_str!("agents.rs").split("#[cfg(test)]").next().unwrap();
        for f in ["fn session_new(", "fn session_prompt(", "fn session_resume("] {
            let body = &src[src.find(f).unwrap()..];
            let body = &body[..body.find("\n}").unwrap()];
            let gate = body.find("require_trust(&core, ");
            assert!(gate.is_some() && gate < body.find("agents.manager."), "{f}: {body}");
        }
    }

    #[test]
    fn tool_end_and_turn_end_touch_files() {
        let entry = |kind: &str, data: serde_json::Value| serde_json::json!({ "type": "event", "event": { "kind": kind, "data": data } });
        assert!(super::touches_files(&entry("toolCallUpdate", serde_json::json!({ "toolCallId": "1", "status": "completed" }))));
        assert!(!super::touches_files(&entry("toolCallUpdate", serde_json::json!({ "toolCallId": "1", "status": "in_progress" }))));
        assert!(super::touches_files(&entry("finished", serde_json::json!("end_turn"))));
        assert!(!super::touches_files(&entry("message", serde_json::json!({}))));
    }

    /// « Sortie › Agents »: each line says its session; the log keeps its last 256 KiB.
    #[test]
    fn agent_stderr_lines_name_their_session() {
        let mut log = String::new();
        assert_eq!(super::push_log(&mut log, "Docking", "a\nb\n"), "[Docking] a\n[Docking] b\n");
        super::push_log(&mut log, "Autre", "c");
        assert_eq!(log, "[Docking] a\n[Docking] b\n[Autre] c");
        // A line read in two parts is named once.
        assert_eq!(super::push_log(&mut log, "Autre", "d\n"), "d\n");
        assert!(log.ends_with("[Autre] cd\n"));
        super::push_log(&mut log, "X", &"é".repeat(200 * 1024));
        assert!(log.len() <= super::LOG_CAP && log.ends_with('é'));
    }
}
