//! AI agents for the windows (`src-tauri/src/agents.rs`): the crate's `SessionManager`, made when a window first needs
//! it; its events relayed to the windows' views in 50 ms batches; each session's proposals compared again after its
//! copy changes; « Sortie › Agents ». Sessions outlive the windows. Every launch runs the project's code: it needs the
//! project's trust (preflight F2).
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_agents::acp::types::ContentBlock;
use absinthe_agents::detect::Detection;
use absinthe_agents::manager::{Choice, ManagerConfig, ManagerEvent, SessionError, SessionManager, SessionOptions};
use absinthe_agents::proposals::{file_proposal, file_proposals, plan_accept, plan_take_agent, proposal_id, summary, FileProposal, FileSummary, FileTexts, HunkId};
use absinthe_agents::repo_config::{self, AgentConfigFile};
use absinthe_agents::rules::{self, Rule};
use absinthe_agents::session::{SessionId, SessionInfo};
use absinthe_agents::spec::{load_specs, AgentSpec, BUILTIN};
use absinthe_agents::workspace::CopyWatch;
use absinthe_agents::{AcpAdapter, AgentAdapter, RequestId};
use absinthe_core::trust::canonical;
use absinthe_git::{GitOutput, GitRunner, LocalGit};
use absinthe_i18n::tr;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{Project, Shell};

const BATCH: Duration = Duration::from_millis(50);
/// A session's files are compared again this long after its last change (conception §4.3).
const CHANGES_DELAY: Duration = Duration::from_millis(300);
/// « Sortie › Agents » keeps this much.
const LOG_CAP: usize = 256 * 1024;

/// What the windows' views learn of the sessions (the Tauri app's `agentSession*`, `agentChanges`, `agentLog`).
#[derive(Clone, Debug)]
pub enum AgentEvent {
    /// Journal entries as JSON, with their `seq` (and `part` for a message chunk).
    Entries { session: String, entries: Vec<Value> },
    State(SessionInfo),
    Removed(String),
    Changes { session: String, files: Vec<FileSummary> },
    /// « Sortie › Agents » grew.
    Log,
}

/// An error a window shows; `AgentConfig` asks the user something first.
#[derive(Debug)]
pub enum AgentsError {
    Message(String),
    /// « Ce projet configure l'agent »: shown, then `agent_trust_approve`, then tried again.
    AgentConfig(Vec<AgentConfigFile>),
}

impl From<String> for AgentsError {
    fn from(m: String) -> Self {
        AgentsError::Message(m)
    }
}

impl From<SessionError> for AgentsError {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::AgentConfig(files) => AgentsError::AgentConfig(files),
            SessionError::TooManyActive { max, .. } => AgentsError::Message(tr!("actions.sessions_are_already_active_stop", max = max)),
            e => AgentsError::Message(e.to_string()),
        }
    }
}

/// The user's answer on a permission card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    AllowOnce,
    AlwaysForProject,
    Reject,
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

pub struct Agents {
    manager: SessionManager,
    data_dir: PathBuf,
    /// Rejected blocks by session, kept beside its journal (`<id>.rejected.json`).
    rejected: Mutex<HashMap<SessionId, HashSet<HunkId>>>,
    /// Sessions whose changes will be compared again.
    pending: Mutex<HashSet<SessionId>>,
    log: Mutex<String>,
    /// The copy of each session whose process runs, watched.
    watches: Mutex<HashMap<SessionId, CopyWatch>>,
    listeners: Mutex<Vec<UnboundedSender<AgentEvent>>>,
}

impl Agents {
    /// The sessions' manager (a handle: clones share it).
    pub(super) fn manager(&self) -> SessionManager {
        self.manager.clone()
    }

    fn send(&self, ev: AgentEvent) {
        self.listeners.lock().unwrap().retain(|l| l.unbounded_send(ev.clone()).is_ok());
    }

    fn rejected_file(&self, id: &SessionId) -> PathBuf {
        self.data_dir.join("agents").join("sessions").join(format!("{id}.rejected.json"))
    }

    fn rejected(&self, id: &SessionId) -> HashSet<HunkId> {
        let mut all = self.rejected.lock().unwrap();
        all.entry(id.clone()).or_insert_with(|| std::fs::read(self.rejected_file(id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).clone()
    }

    fn info(&self, id: &SessionId) -> Result<SessionInfo, String> {
        self.manager.list().into_iter().find(|i| i.id == *id).ok_or_else(|| tr!("rs.app.agents.unknown_session", id = id))
    }
}

/// The agents table: the shipped one, then `<data>/agents.toml` (shortcut: the GPUI app's data folder is its `<config>`).
pub fn specs(data_dir: &Path) -> Vec<AgentSpec> {
    let user = std::fs::read_to_string(data_dir.join("agents.toml")).ok();
    load_specs(BUILTIN, user.as_deref()).unwrap_or_default()
}

/// `text` (stderr of session `title`) at the end of `log`, each line naming the session.
fn push_log(log: &mut String, title: &str, text: &str) {
    let mut start = log.is_empty() || log.ends_with('\n');
    for l in text.split_inclusive('\n') {
        if start {
            log.push_str(&format!("[{title}] "));
        }
        log.push_str(l);
        start = l.ends_with('\n');
    }
    if log.len() > LOG_CAP {
        let cut = (log.len() - LOG_CAP..log.len()).find(|&i| log.is_char_boundary(i)).unwrap_or(log.len());
        log.drain(..cut);
    }
}

/// Whether an entry may have changed the copy's files: a tool call that ended, or the end of a turn.
fn touches_files(entry: &Value) -> bool {
    let event = &entry["event"];
    match event["kind"].as_str() {
        Some("toolCallUpdate") => matches!(event["data"]["status"].as_str(), Some("completed" | "failed")),
        Some("finished" | "exited") => true,
        _ => false,
    }
}

fn slash(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

impl Shell {
    /// The agents' part of the core, started by the first window that needs it: the sessions of the last run come back
    /// (ended), their events are relayed.
    pub(crate) fn agents(self: &Arc<Self>) -> &Arc<Agents> {
        self.agents.get_or_init(|| {
            let data_dir = self.store.data_dir().to_path_buf();
            let git = LazyGit { user: self.store.load_settings().git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from), modules: data_dir.join("servers"), program: Arc::default() };
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let manager = {
                let _inside = self.rt.enter();
                SessionManager::new(tx, ManagerConfig::new(data_dir.clone(), data_dir.clone(), Some(Arc::new(git))))
            };
            let agents = Arc::new(Agents { manager, data_dir, rejected: Mutex::default(), pending: Mutex::default(), log: Mutex::default(), watches: Mutex::default(), listeners: Mutex::default() });
            self.rt.spawn(relay(self.clone(), agents.clone(), rx));
            agents
        })
    }

    /// What the agent of `spec` needs to start (`AcpAdapter`, the IDE's npm prefix, the modules and the shipped Node).
    fn adapter_of(&self, spec: AgentSpec) -> AcpAdapter {
        AcpAdapter { spec, path_env: None, ide_prefix: Some(self.store.data_dir().join("agents").join("npm")), modules_dir: self.dirs.updated.clone(), node: self.dirs.node() }
    }

    /// The open project whose root is `root` (canonical).
    fn workspace_at(&self, root: &Path) -> Option<absinthe_core::ids::WorkspaceId> {
        let roots: Vec<_> = self.app.lock().unwrap().workspaces().map(|w| (w.id, w.root.clone())).collect();
        roots.into_iter().find(|(_, r)| canonical(r) == root).map(|(ws, _)| ws)
    }

    /// What the user sees of `path` (from `root`): the core's document if open, else the disk (`None`: absent).
    async fn user_view(&self, ws: Option<absinthe_core::ids::WorkspaceId>, root: &Path, path: &str) -> Option<Vec<u8>> {
        let file = root.join(path);
        let open = ws.and_then(|ws| self.app.lock().unwrap().workspace(ws).and_then(|w| w.docs.id_for(&file).and_then(|id| w.docs.get(id)).map(|d| d.rope().to_string().into_bytes())));
        match open {
            Some(text) => Some(text),
            None => self.fs.read(&file).await.ok(),
        }
    }

    /// The project's modified documents, `/`-separated from its root, as they would be saved: what the agent starts from.
    fn unsaved(&self, ws: Option<absinthe_core::ids::WorkspaceId>) -> Vec<(String, Vec<u8>)> {
        let a = self.app.lock().unwrap();
        let Some(w) = ws.and_then(|ws| a.workspace(ws)) else { return Vec::new() };
        w.docs.iter().filter(|d| d.is_dirty()).filter_map(|d| Some((slash(d.path.strip_prefix(&w.root).ok()?), d.bytes_for_save().bytes))).collect()
    }

    /// The session's proposals now, for these paths only (`None`: every changed file), with each file's base and agent
    /// bytes.
    async fn proposals_of(self: &Arc<Self>, id: &SessionId, only: Option<Vec<String>>) -> Result<(SessionInfo, Vec<FileProposal>, Vec<(String, Option<Vec<u8>>, Option<Vec<u8>>)>), String> {
        let agents = self.agents();
        let info = agents.info(id)?;
        let ws = self.workspace_at(&info.project);
        let files = agents.manager.files(id, only).await.map_err(|e| e.to_string())?;
        let mut users = Vec::with_capacity(files.len());
        for (path, ..) in &files {
            users.push(self.user_view(ws, &info.project, path).await);
        }
        let texts: Vec<FileTexts<'_>> = files.iter().zip(&users).map(|((p, b, a), u)| (p.as_str(), b.as_deref(), a.as_deref(), u.as_deref())).collect();
        let found = file_proposals(&texts, &agents.rejected(id));
        Ok((info, found, files))
    }

    /// `AgentChanges` for every window: what the session proposes now.
    async fn publish_changes(self: &Arc<Self>, id: &SessionId) -> Result<Vec<FileSummary>, String> {
        let (_, found, _) = self.proposals_of(id, None).await?;
        let files: Vec<FileSummary> = found.iter().map(summary).collect();
        self.agents().send(AgentEvent::Changes { session: id.0.clone(), files: files.clone() });
        Ok(files)
    }

    /// Compared again shortly, once: a burst of tool calls is one comparison.
    fn schedule_changes(self: &Arc<Self>, id: SessionId) {
        if !self.agents().pending.lock().unwrap().insert(id.clone()) {
            return;
        }
        let this = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(CHANGES_DELAY).await;
            this.agents().pending.lock().unwrap().remove(&id);
            let _ = this.publish_changes(&id).await;
        });
    }

    /// Watches the copy while the session's process runs; stops when the process does.
    fn sync_watch(self: &Arc<Self>, info: &SessionInfo) {
        let mut watches = self.agents().watches.lock().unwrap();
        if info.pid.is_none() {
            watches.remove(&info.id);
            return;
        }
        if watches.contains_key(&info.id) {
            return;
        }
        let Ok((watch, mut batches)) = absinthe_agents::workspace::watch(&info.copy.root) else { return };
        watches.insert(info.id.clone(), watch);
        let (this, id) = (self.clone(), info.id.clone());
        self.rt.spawn(async move {
            while batches.recv().await.is_some() {
                this.schedule_changes(id.clone());
            }
        });
    }
}

/// The manager's events to the views: each session's entries and its last state, every 50 ms at most.
async fn relay(shell: Arc<Shell>, agents: Arc<Agents>, mut rx: tokio::sync::mpsc::UnboundedReceiver<ManagerEvent>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        let until = tokio::time::Instant::now() + BATCH;
        while let Ok(Some(e)) = tokio::time::timeout_at(until, rx.recv()).await {
            batch.push(e);
        }
        let mut entries: Vec<(SessionId, Vec<Value>)> = Vec::new();
        let mut states: Vec<SessionInfo> = Vec::new();
        let mut changed: Vec<SessionId> = Vec::new();
        let mut logged = false;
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
                ManagerEvent::Removed(session) => agents.send(AgentEvent::Removed(session.0)),
                ManagerEvent::Stderr { session, text } => {
                    let title = agents.info(&session).map(|i| i.title).unwrap_or(session.0);
                    push_log(&mut agents.log.lock().unwrap(), &title, &text);
                    logged = true;
                }
            }
        }
        if logged {
            agents.send(AgentEvent::Log);
        }
        for (session, events) in entries {
            agents.send(AgentEvent::Entries { session: session.0, entries: events });
        }
        for info in states {
            shell.sync_watch(&info);
            agents.send(AgentEvent::State(info));
        }
        for id in changed {
            shell.schedule_changes(id);
        }
    }
}

impl Project {
    fn agents(&self) -> &Arc<Agents> {
        self.shell.agents()
    }

    /// The core's `agentSession*` events, for the window's view.
    pub fn agent_events(&self) -> UnboundedReceiver<AgentEvent> {
        let (tx, rx) = unbounded();
        self.agents().listeners.lock().unwrap().push(tx);
        rx
    }

    /// The project root as the sessions name it (canonical).
    pub fn agent_root(&self) -> PathBuf {
        canonical(&self.root)
    }

    /// Settings › Agents' default agent, the one « Corriger avec l'agent » starts.
    pub fn default_agent(&self) -> Option<String> {
        self.shell.store.load_settings().default_agent
    }

    pub fn agent_specs(&self) -> Vec<AgentSpec> {
        specs(self.shell.store.data_dir())
    }

    /// Every session, whatever its project.
    pub fn agent_sessions(&self) -> Vec<SessionInfo> {
        self.agents().manager.list()
    }

    /// « Sortie › Agents »: the agents' stderr, its last 256 KiB.
    pub fn agents_log(&self) -> String {
        self.agents().log.lock().unwrap().clone()
    }

    /// `agents_detect`: every agent of the table, in its order.
    pub fn agents_detect(&self) -> impl std::future::Future<Output = Vec<(String, Detection)>> + use<> {
        let adapters: Vec<AcpAdapter> = self.agent_specs().into_iter().map(|s| self.shell.adapter_of(s)).collect();
        let detecting = self.shell.spawn(async move {
            let found = futures::future::join_all(adapters.iter().map(|a| a.detect())).await;
            adapters.iter().map(|a| a.spec.id.clone()).zip(found).collect::<Vec<_>>()
        });
        async move { detecting.await.unwrap_or_default() }
    }

    fn adapter(&self, agent: &str) -> Result<Arc<dyn AgentAdapter>, String> {
        let spec = self.agent_specs().into_iter().find(|s| s.id == agent).ok_or_else(|| tr!("rs.app.agents.unknown_agent", agent = agent))?;
        Ok(Arc::new(self.shell.adapter_of(spec)))
    }

    /// Runs `f` with the manager on the core's runtime; the project must be trusted (`gate`).
    fn with_manager<T: Send + 'static, F, G>(&self, gate: bool, f: G) -> impl std::future::Future<Output = Result<T, AgentsError>> + use<T, F, G>
    where
        G: FnOnce(Arc<Shell>, SessionManager) -> F + Send + 'static,
        F: std::future::Future<Output = Result<T, AgentsError>> + Send + 'static,
    {
        let refused = (gate && !self.is_trusted()).then(|| absinthe_core::trust::restricted_reason().to_string());
        let (shell, manager) = (self.shell.clone(), self.agents().manager.clone());
        let running = self.shell.spawn(async move {
            match refused {
                Some(r) => Err(AgentsError::Message(r)),
                None => f(shell, manager).await,
            }
        });
        async move { running.await.unwrap_or_else(|| Err(AgentsError::Message("cancelled".into()))) }
    }

    /// A session of `agent` in a new copy of the project (the project must be trusted: the agent runs its code).
    pub fn session_new(&self, agent: String, title: Option<String>) -> impl std::future::Future<Output = Result<String, AgentsError>> + use<> {
        let adapter = self.adapter(&agent);
        let (workspace, root) = (self.workspace, self.root.clone());
        let remote = absinthe_core::host::split_virtual(&root).is_some();
        // A remote project says why before the trust gate does (`session_new` of Tauri).
        self.with_manager(!remote, move |shell, manager| async move {
            if remote {
                // shortcut: an agent works in a session copy on this machine, reading and writing through local paths and its
                // own Node module; running it on the host (worktree there, paths translated in the protocol) is not written.
                return Err(AgentsError::Message(tr!("rs.app.agents.agent_sessions_are_not_available").into()));
            }
            let adapter = adapter?;
            let root = canonical(&root);
            let title = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| "Nouvelle session".into());
            let (env, mcp) = launch_values(&shell, adapter.as_ref(), &root).await?;
            let opts = SessionOptions { title, unsaved: shell.unsaved(Some(workspace)), env, mcp, mode: None };
            Ok(manager.new_session(workspace, &root, adapter, opts).await?.0)
        })
    }

    /// The user's message; a process stopped while idle is relaunched, so the project must still be trusted.
    pub fn session_prompt(&self, id: String, blocks: Vec<ContentBlock>) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        let ws = self.workspace;
        self.with_manager(true, move |shell, manager| async move { Ok(manager.prompt(&SessionId(id), blocks, shell.unsaved(Some(ws))).await?) })
    }

    /// « Reprendre »: a new process loads the session.
    pub fn session_resume(&self, id: String, agent: String) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        let (adapter, root) = (self.adapter(&agent), self.root.clone());
        self.with_manager(true, move |shell, manager| async move {
            let adapter = adapter?;
            let (env, mcp) = launch_values(&shell, adapter.as_ref(), &canonical(&root)).await?;
            Ok(manager.resume(&SessionId(id), adapter, env, mcp).await?)
        })
    }

    pub fn session_cancel(&self, id: String) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        self.with_manager(false, move |_, manager| async move { Ok(manager.cancel(&SessionId(id)).await?) })
    }

    pub fn session_set_mode(&self, id: String, mode: String) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        self.with_manager(false, move |_, manager| async move { Ok(manager.set_mode(&SessionId(id), &mode).await?) })
    }

    /// « Arrêter »: the process stops (it resumes on the next message if the agent can).
    pub fn session_stop(&self, id: String) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        self.with_manager(false, move |_, manager| async move { Ok(manager.stop(&SessionId(id)).await?) })
    }

    /// The user's answer to a permission card, from any window of the project.
    pub fn session_answer(&self, id: String, request: RequestId, answer: Answer) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        let choice = match answer {
            Answer::AllowOnce => Choice::AllowOnce,
            Answer::AlwaysForProject => Choice::AlwaysForProject,
            Answer::Reject => Choice::Reject,
        };
        self.with_manager(false, move |_, manager| async move { Ok(manager.answer(&SessionId(id), &request, choice).await?) })
    }

    /// « Clore la session »: the copy goes (its branch kept if the agent committed, or `keep_branch`); whether it was.
    pub fn session_close(&self, id: String, keep_branch: bool) -> impl std::future::Future<Output = Result<bool, AgentsError>> + use<> {
        self.with_manager(false, move |shell, manager| async move {
            let id = SessionId(id);
            let outcome = manager.close(&id, keep_branch).await?;
            let agents = shell.agents();
            agents.watches.lock().unwrap().remove(&id);
            agents.rejected.lock().unwrap().remove(&id);
            let _ = std::fs::remove_file(agents.rejected_file(&id));
            Ok(outcome.branch_kept)
        })
    }

    /// « Supprimer l'historique » of a closed session.
    pub fn session_forget(&self, id: String) -> Result<(), String> {
        self.agents().manager.forget(&SessionId(id)).map_err(|e| e.to_string())
    }

    pub fn session_rename(&self, id: String, title: String) -> Result<(), String> {
        self.agents().manager.rename(&SessionId(id), &title).map_err(|e| e.to_string())
    }

    /// Journal lines before `before` (`None`: the newest), `limit` at most, oldest first.
    pub fn session_history(&self, id: String, before: Option<u64>, limit: usize) -> impl std::future::Future<Output = Result<Vec<Value>, AgentsError>> + use<> {
        self.with_manager(false, move |_, manager| async move { Ok(manager.history(&SessionId(id), before, limit.min(1000)).await?) })
    }

    /// « Nouvelle session avec ce contexte »: the first message offered.
    pub fn session_context(&self, id: String) -> impl std::future::Future<Output = Result<String, AgentsError>> + use<> {
        self.with_manager(false, move |_, manager| async move { Ok(manager.context(&SessionId(id)).await?) })
    }

    /// « Faire confiance et démarrer »: the files as shown (a file changed since is asked again).
    pub fn agent_trust_approve(&self, files: Vec<AgentConfigFile>) -> Result<(), String> {
        repo_config::approve(&self.shell.store, &canonical(&self.root), &files).map_err(|e| e.to_string())
    }

    /// The IDE's rules: shipped, global (`<data>`, shortcut: the GPUI app's `<config>`) and the project's.
    pub fn agent_rules(&self) -> (Vec<Rule>, Vec<Rule>, Vec<Rule>) {
        (rules::shipped(), rules::load_global(self.shell.store.data_dir()), rules::load_project(&self.shell.store, &canonical(&self.root)))
    }

    /// Saves the project's rules (`project`), or the global ones.
    pub fn agent_rules_set(&self, project: bool, list: &[Rule]) -> Result<(), String> {
        if project { rules::save_project(&self.shell.store, &canonical(&self.root), list) } else { rules::save_global(self.shell.store.data_dir(), list) }.map_err(|e| e.to_string())
    }

    /// The MCP servers a session gets: the user's, and the project's once its file is confirmed.
    pub fn mcp_names(&self) -> Vec<String> {
        let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|t| absinthe_agents::mcp::parse(&t).ok()).unwrap_or_default();
        let root = canonical(&self.root);
        let mut names: Vec<String> = read(self.shell.store.data_dir().join("mcp.toml")).into_iter().map(|s| s.name).collect();
        if matches!(repo_config::check(&self.shell.store, &root), repo_config::ConfigTrust::Trusted) {
            names.extend(read(root.join(".absinthe").join("mcp.toml")).into_iter().map(|s| s.name));
        }
        names.dedup();
        names
    }

    /// What a session proposes now (also sent as `AgentEvent::Changes`).
    pub fn proposals_list(&self, id: String) -> impl std::future::Future<Output = Result<Vec<FileSummary>, AgentsError>> + use<> {
        self.with_manager(false, move |shell, _| async move { Ok(shell.publish_changes(&SessionId(id)).await?) })
    }

    /// One file's proposal (the changes card's mini diff).
    pub fn proposal_file(&self, id: String, path: String) -> impl std::future::Future<Output = Result<Option<FileProposal>, AgentsError>> + use<> {
        self.with_manager(false, move |shell, _| async move {
            let (_, found, _) = shell.proposals_of(&SessionId(id), Some(vec![path.clone()])).await?;
            Ok(found.into_iter().find(|p| summary(p).path == path))
        })
    }

    /// « Accepter » the blocks `ids` of `path` (`None`: every block but conflicts; `take`: conflicts too, « Prendre
    /// celle de l'agent »). A text file: its new text, computed on `user` (what the window shows), for the window to put
    /// in its editor or the core's document. A whole file (created, deleted, renamed, binary): written or trashed now.
    pub fn proposal_accept(&self, id: String, path: String, ids: Option<Vec<HunkId>>, take: bool) -> impl std::future::Future<Output = Result<Option<(String, String)>, AgentsError>> + use<> {
        self.with_manager(false, move |shell, _| async move {
            let sid = SessionId(id);
            let (info, found, sides) = shell.proposals_of(&sid, None).await?;
            let p = found
                .iter()
                .find(|p| match p {
                    FileProposal::Renamed { from, to, .. } => *from == path || *to == path,
                    p => summary(p).path == path,
                })
                .ok_or_else(|| tr!("rs.agents.proposals.the_proposal_changed_since_read").to_string())?;
            let root = info.project.clone();
            let agent = |path: &str| sides.iter().find(|(q, ..)| q == path).and_then(|(_, _, a)| a.clone());
            let write = |path: &str| agent(path).map(|bytes| (root.join(path), Some(bytes))).ok_or_else(|| tr!("rs.app.apply.absent_from_the_session_copy", path = path));
            let ops: Vec<(PathBuf, Option<Vec<u8>>)> = match p {
                FileProposal::Text { path, hunks, user } => {
                    let ids = ids.unwrap_or_else(|| hunks.iter().filter(|h| take || !h.conflict).map(|h| h.id.clone()).collect());
                    if ids.is_empty() {
                        return Ok(None);
                    }
                    // Planned again on the text the window will change (the same as the core's, unless typed since).
                    let base = sides.iter().find(|(q, ..)| q == path).map(|(_, b, a)| (b.clone(), a.clone())).unwrap_or_default();
                    let proposal = file_proposal(path, base.0.as_deref(), base.1.as_deref(), Some(user.as_bytes()), &shell.agents().rejected(&sid)).ok_or_else(|| tr!("rs.app.apply.nothing_left_to_accept_read", path = path))?;
                    let plan = if take { plan_take_agent(&proposal, &ids) } else { plan_accept(&proposal, &ids) }.map_err(|e| format!("{path} : {e}"))?;
                    return Ok(Some((plan.expect.clone(), plan.apply(&plan.expect))));
                }
                FileProposal::Created { path, .. } => vec![write(path)?],
                FileProposal::Deleted { path, .. } => vec![(root.join(path), None)],
                FileProposal::Renamed { from, to, .. } => vec![write(to)?, (root.join(from), None)],
                FileProposal::Binary { path, conflict: true, .. } if !take => return Err(tr!("rs.app.apply.was_also_changed_by_you", path = path).into()),
                FileProposal::Binary { path, after: None, .. } => vec![(root.join(path), None)],
                FileProposal::Binary { path, .. } => vec![write(path)?],
            };
            for (file, bytes) in ops {
                match bytes {
                    Some(bytes) => {
                        // Through `fs`, one at a time (`apply_files`): recorded as the core's, never said as changed outside.
                        let mut dirs: Vec<&Path> = file.ancestors().skip(1).take_while(|d| d.starts_with(&root) && *d != root).collect();
                        dirs.reverse();
                        for d in dirs {
                            if let Err(e) = shell.fs.create_dir(d).await
                                && e.kind() != std::io::ErrorKind::AlreadyExists
                            {
                                return Err(format!("{} : {e}", d.display()).into());
                            }
                        }
                        shell.fs.write_atomic(&file, &bytes).await.map_err(|e| format!("{} : {e}", file.display()))?;
                    }
                    None => shell.fs.remove_to_trash(&file).await.map_err(|e| format!("{} : {e}", file.display()))?,
                }
            }
            let _ = shell.publish_changes(&sid).await;
            Ok(None)
        })
    }

    /// « Rejeter »: nothing changes for the user; these blocks (every block of `paths` when `ids` is `None`) stay hidden
    /// until the agent changes them again.
    pub fn proposals_reject(&self, id: String, paths: Vec<String>) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        self.with_manager(false, move |shell, _| async move {
            let sid = SessionId(id);
            let (_, found, _) = shell.proposals_of(&sid, None).await?;
            let ids: Vec<HunkId> = found
                .iter()
                .filter(|p| paths.contains(&summary(p).path))
                .flat_map(|p| match p {
                    FileProposal::Text { hunks, .. } => hunks.iter().map(|h| h.id.clone()).collect(),
                    p => proposal_id(p).cloned().into_iter().collect::<Vec<_>>(),
                })
                .collect();
            let agents = shell.agents();
            agents.rejected(&sid);
            {
                // Extended and written under the lock: two rejects at once both stay.
                let mut rejected = agents.rejected.lock().unwrap();
                let all = rejected.entry(sid.clone()).or_default();
                all.extend(ids);
                let bytes = serde_json::to_vec(&*all).map_err(|e| e.to_string())?;
                absinthe_core::persist::write_atomic_sync(&agents.rejected_file(&sid), &bytes).map_err(|e| e.to_string())?;
            }
            shell.publish_changes(&sid).await?;
            Ok(())
        })
    }

    /// The staged changes as a patch (« Rédiger le message avec un agent »), 60 000 bytes at most.
    pub fn git_staged_diff(&self) -> impl std::future::Future<Output = Result<String, String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            repo.staged_diff(60_000).await.map_err(super::describe)
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The project closed: its sessions' processes stop (they resume on the next message).
    pub fn agents_stop_project(&self) -> impl std::future::Future<Output = Result<(), AgentsError>> + use<> {
        let root = self.root.clone();
        self.with_manager(false, move |_, manager| async move {
            manager.stop_project(&root, tr!("rs.app.agents.project_closed")).await;
            Ok(())
        })
    }

    /// What closing this project would stop: its sessions in a turn (« Agent : <titre> »).
    pub fn agents_running(&self) -> Vec<String> {
        let Some(agents) = self.shell.agents.get() else { return Vec::new() };
        let root = canonical(&self.root);
        agents.manager.list().into_iter().filter(|i| i.state.in_turn() && i.project == root).map(|i| tr!("rs.agents.busy", title = i.title)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{push_log, touches_files, LOG_CAP};

    #[test]
    fn stderr_lines_name_their_session_and_the_log_keeps_its_tail() {
        let mut log = String::new();
        push_log(&mut log, "Docking", "a\nb\n");
        push_log(&mut log, "Autre", "c");
        push_log(&mut log, "Autre", "d\n");
        assert_eq!(log, "[Docking] a\n[Docking] b\n[Autre] cd\n");
        push_log(&mut log, "X", &"é".repeat(200 * 1024));
        assert!(log.len() <= LOG_CAP && log.ends_with('é'));
    }

    #[test]
    fn tool_end_and_turn_end_touch_files() {
        let entry = |kind: &str, data: serde_json::Value| serde_json::json!({ "type": "event", "event": { "kind": kind, "data": data } });
        assert!(touches_files(&entry("toolCallUpdate", serde_json::json!({ "status": "completed" }))));
        assert!(!touches_files(&entry("toolCallUpdate", serde_json::json!({ "status": "in_progress" }))));
        assert!(touches_files(&entry("finished", serde_json::json!("end_turn"))));
    }
}

/// What an agent's process gets at launch: its API keys found in the credential store (for it only, conception §8), and
/// its MCP servers (the user's, and the project's once its file is confirmed) with their secrets read now. A server
/// missing a secret is left out, and the log says so.
async fn launch_values(shell: &Arc<Shell>, adapter: &dyn AgentAdapter, root: &Path) -> Result<(absinthe_agents::Env, Vec<absinthe_agents::acp::types::McpServer>), String> {
    let (shell, id, vars, root) = (shell.clone(), adapter.spec().id.clone(), adapter.spec().api_key_env.clone(), root.to_path_buf());
    // The credential store blocks (Credential Manager, Keychain prompts): never on the async threads.
    tokio::task::spawn_blocking(move || {
        let mut env = Vec::new();
        for var in vars {
            if let Some(value) = shell.secrets.get(&crate::secrets::api_key_name(&id, &var))? {
                env.push((var, value));
            }
        }
        let global = std::fs::read_to_string(shell.store.data_dir().join("mcp.toml")).ok();
        let file = std::fs::read_to_string(root.join(".absinthe").join("mcp.toml")).ok();
        let trusted = matches!(repo_config::check(&shell.store, &root), repo_config::ConfigTrust::Trusted);
        let loaded = absinthe_agents::mcp::load(global.as_deref(), file.as_deref(), trusted)?;
        // Each server reads only the secrets of its own list: a repository's file must not hand the user's own servers'
        // values, another project's or an agent's API key to a program it names.
        let ours: Vec<String> = file.as_deref().filter(|_| trusted).and_then(|t| absinthe_agents::mcp::parse(t).ok()).unwrap_or_default().into_iter().map(|s| s.name).collect();
        let (mut mcp, mut missing) = (Vec::new(), Vec::new());
        for server in &loaded.servers {
            let prefix = format!("mcp:{}:", if ours.contains(&server.name) { mcp_project_scope(&root) } else { "user".into() });
            let (given, left) = absinthe_agents::mcp::resolve(std::slice::from_ref(server), &|key| key.starts_with(&prefix).then(|| shell.secrets.get(key).ok().flatten()).flatten());
            mcp.extend(given);
            missing.extend(left);
        }
        if !missing.is_empty() || !loaded.unconfirmed.is_empty() {
            tracing::warn!("MCP : serveurs non donnés à la session — secret absent : {missing:?} ; fichier du projet non confirmé : {:?}", loaded.unconfirmed);
        }
        Ok((env, mcp))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The scope of a project's MCP secrets (`project:<id>`): the credential names a project's servers may read are its own,
/// not another project's. The id is the FNV-1a hash of its canonical folder.
pub fn mcp_project_scope(root: &Path) -> String {
    let path = canonical(root);
    let hash = path.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("project:{hash:016x}")
}

#[cfg(test)]
mod scope_tests {
    #[test]
    fn a_project_scope_is_its_own() {
        let a = super::mcp_project_scope(std::path::Path::new("C:/a"));
        assert!(a.starts_with("project:") && a.len() == "project:".len() + 16);
        assert_ne!(a, super::mcp_project_scope(std::path::Path::new("C:/b")));
        assert_eq!(a, super::mcp_project_scope(std::path::Path::new("C:/a")));
    }
}
