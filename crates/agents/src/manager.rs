//! Sessions owned by the core (conception §3): one agent process per session, working in its session copy. No window
//! owns a session: a permission request waits here, with no time limit, until someone answers it. The IDE's rules
//! answer what they can before any card (§6). Everything goes out through a `ManagerSink` channel, which the app
//! relays to the windows (preflight F1).
//!
//! The project's trust (restricted mode) is checked by the caller before `new_session`, `resume` and `prompt`
//! (`require_trust`, preflight F2); `stop_project` stops the sessions of a project whose trust was revoked.

use absinthe_i18n::tr;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use absinthe_core::ids::WorkspaceId;
use absinthe_core::persist::Store;
use absinthe_core::trust::canonical;
use absinthe_git::{GitRunner, Repo};
use serde_json::Value;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

use crate::acp::AcpClient;
use crate::acp::types::{ContentBlock, McpServer, PermissionOption, PermissionOptionKind, PermissionOutcome, ToolCall, ToolCallUpdate};
use crate::journal::{self, Journal};
use crate::repo_config::{self, AgentConfigFile, ConfigTrust};
use crate::rules::{self, PermissionRequestView, Verdict};
use crate::session::{CopySummary, Entry, PendingPermission, SessionId, SessionInfo, SessionState};
use crate::workspace::{CloseOutcome, CopyError, SessionCopy, Snapshot, project_hash, session_env};
use crate::{AgentAdapter, AgentError, Env, RequestId, SessionEvent};

pub struct ManagerConfig {
    /// `<données>`: copies, journals, the project rules and approvals (`Store`).
    pub data_dir: PathBuf,
    /// `<config>`: the global rules.
    pub config_dir: PathBuf,
    /// To find the project's repository; `None`: every copy is a folder copy.
    pub git: Option<Arc<dyn GitRunner>>,
    /// A ready session of an agent that can resume is stopped after this long (15 min).
    pub idle_stop: Duration,
    /// « Sessions actives au plus » (4): processes running at once.
    pub max_active: usize,
    /// How long a turn may take to end after `session/cancel` before the process is stopped (2 s).
    pub stop_grace: Duration,
    pub journal_max: u64,
}

impl ManagerConfig {
    pub fn new(data_dir: PathBuf, config_dir: PathBuf, git: Option<Arc<dyn GitRunner>>) -> ManagerConfig {
        ManagerConfig {
            data_dir,
            config_dir,
            git,
            idle_stop: Duration::from_secs(15 * 60),
            max_active: 4,
            stop_grace: Duration::from_secs(2),
            journal_max: journal::MAX_BYTES,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ManagerEvent {
    /// An entry of a session's conversation, as journaled (message chunks one by one; the journal merges them, `part`
    /// is a chunk's index in its line).
    Entry { session: SessionId, seq: u64, part: u64, entry: Entry },
    State(SessionInfo),
    /// « Supprimer l'historique »: the session is gone.
    Removed(SessionId),
    /// The agent's stderr (« Sortie › Agents »): not in the journal.
    Stderr { session: SessionId, text: String },
}

pub type ManagerSink = mpsc::UnboundedSender<ManagerEvent>;

pub struct SessionOptions {
    pub title: String,
    /// The unsaved documents, `/`-separated from the project's root (preflight F5).
    pub unsaved: Vec<(String, Vec<u8>)>,
    /// For the agent's process only (API keys): never journaled.
    pub env: Env,
    /// Resolved for this process only (conception §7).
    pub mcp: Vec<McpServer>,
    pub mode: Option<String>,
}

/// The user's answer on a permission card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    AllowOnce,
    /// A project rule, then `allow_once` (the agent's own configuration is never written).
    AlwaysForProject,
    Reject,
}

#[derive(Debug)]
pub enum SessionError {
    /// The repository configures the agent: show the files, `repo_config::approve`, then try again.
    AgentConfig(Vec<AgentConfigFile>),
    /// « Sessions actives au plus » reached; `ready`: the ones that could be stopped.
    TooManyActive { max: usize, ready: Vec<SessionId> },
    Unknown(SessionId),
    /// Not in this state: why.
    Busy(String),
    /// « Toujours pour ce projet » on a compound command or several paths.
    CannotAlways,
    Copy(CopyError),
    Agent(AgentError),
    Io(io::Error),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::AgentConfig(files) => write!(f, "{}", tr!("rs.agents.manager.this_project_configures_the_agent", a0 = files.len())),
            SessionError::TooManyActive { max, .. } => write!(f, "{}", tr!("rs.agents.manager.at_most_active_session_s", max = max)),
            SessionError::Unknown(id) => write!(f, "{}", tr!("rs.agents.manager.unknown_session", id = id)),
            SessionError::Busy(why) => f.write_str(why),
            SessionError::CannotAlways => f.write_str(tr!("rs.agents.manager.always_is_only_granted_to")),
            SessionError::Copy(e) => e.fmt(f),
            SessionError::Agent(e) => e.fmt(f),
            SessionError::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for SessionError {}

/// Why the process is being stopped: what its end means for the session.
#[derive(Clone, Debug, PartialEq)]
enum Stop {
    Idle,
    User,
    Closing,
    Shutdown,
    Revoked(String),
    /// The launch failed: the caller sets the state.
    Failed,
}

#[derive(Default)]
struct Live {
    agent: Option<Arc<dyn AgentAdapter>>,
    env: Env,
    mcp: Vec<McpServer>,
    client: Option<Arc<AcpClient>>,
    pump: Option<JoinHandle<()>>,
    stopping: Option<Stop>,
    /// The turn's tool calls as announced so far, by id.
    tools: HashMap<String, ToolCallUpdate>,
    /// Counts the user's messages: an idle stop is for the turn it was armed after.
    turn: u64,
}

struct Session {
    id: SessionId,
    info: Mutex<SessionInfo>,
    live: Mutex<Live>,
    /// `None` once closed, or after a restart until it is needed.
    copy: tokio::sync::Mutex<Option<SessionCopy>>,
    journal: Mutex<Journal>,
    /// Woken at the end of each turn and of the process.
    quiet: Notify,
}

struct Inner {
    sink: ManagerSink,
    config: ManagerConfig,
    store: Store,
    sessions: Mutex<HashMap<SessionId, Arc<Session>>>,
    counter: AtomicU64,
}

#[derive(Clone)]
pub struct SessionManager {
    inner: Arc<Inner>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn busy(why: &str) -> SessionError {
    SessionError::Busy(why.into())
}

impl SessionManager {
    /// The sessions of the last run come back, ended: interrupted unless closed or failed.
    pub fn new(sink: ManagerSink, config: ManagerConfig) -> SessionManager {
        let store = Store::new(config.data_dir.clone());
        let mut sessions = HashMap::new();
        for mut info in journal::load_sessions(&config.data_dir) {
            if !matches!(info.state, SessionState::Finished | SessionState::Interrupted { .. } | SessionState::Error { .. }) {
                info.state = SessionState::Interrupted { reason: tr!("rs.agents.manager.the_ide_stopped_during_the").into() };
            }
            info.pid = None;
            info.pending_permissions.clear();
            let journal = Journal::open(&config.data_dir, &info.id, config.journal_max);
            sessions.insert(info.id.clone(), Arc::new(Session::new(info, Live::default(), None, journal)));
        }
        SessionManager { inner: Arc::new(Inner { sink, config, store, sessions: Mutex::new(sessions), counter: AtomicU64::new(0) }) }
    }

    /// A session of `agent` in a new copy of `project_root` (canonical, trusted by the caller). Asks first when the
    /// repository configures the agent (`AgentConfig`) or when too many sessions run (`TooManyActive`).
    pub async fn new_session(&self, workspace: WorkspaceId, project_root: &Path, agent: Arc<dyn AgentAdapter>, opts: SessionOptions) -> Result<SessionId, SessionError> {
        let inner = &self.inner;
        let (data, project) = (inner.config.data_dir.clone(), project_root.to_path_buf());
        let p = project.clone();
        let trust = tokio::task::spawn_blocking(move || repo_config::check(&Store::new(data), &p)).await.map_err(|e| SessionError::Io(io::Error::other(e)))?;
        if let ConfigTrust::NeedsConfirmation(files) = trust {
            return Err(SessionError::AgentConfig(files));
        }
        inner.check_limit()?;
        let id = SessionId(format!("s{}-{}", now(), inner.counter.fetch_add(1, Ordering::Relaxed)));
        let repo = inner.repo(&project).await;
        let snapshot = Snapshot::take(&project, repo.as_ref(), opts.unsaved).await.map_err(SessionError::Copy)?;
        let copy = SessionCopy::create(&project, repo.as_ref(), &id.0, &opts.title, snapshot, &inner.config.data_dir).await.map_err(SessionError::Copy)?;
        let at = now();
        let info = SessionInfo {
            id: id.clone(),
            workspace,
            project,
            agent: agent.spec().id.clone(),
            title: opts.title,
            state: SessionState::Starting,
            copy: CopySummary { root: copy.root.clone(), kind: copy.kind.clone() },
            plan_progress: None,
            pending_permissions: Vec::new(),
            files_to_review: 0,
            memory_bytes: 0,
            created: at,
            last_active: at,
            pid: None,
            agent_session: None,
            resumable: false,
            modes: None,
        };
        let live = Live { agent: Some(agent), env: opts.env, mcp: opts.mcp, ..Live::default() };
        let journal = Journal::open(&inner.config.data_dir, &id, inner.config.journal_max);
        let s = Arc::new(Session::new(info, live, Some(copy), journal));
        inner.sessions.lock().unwrap().insert(id.clone(), s.clone());
        if let Err(e) = inner.launch(&s, None).await {
            // Nothing stays of a session that never started.
            inner.sessions.lock().unwrap().remove(&id);
            if let Some(copy) = s.copy.lock().await.take() {
                let _ = copy.close(repo.as_ref()).await;
            }
            let _ = journal::remove(&inner.config.data_dir, &id);
            return Err(e);
        }
        if let Some(mode) = opts.mode {
            let client = s.live.lock().unwrap().client.clone();
            if let Some(client) = client
                && let Err(e) = client.set_mode(&mode).await
            {
                inner.log(&s, Entry::Note { text: tr!("rs.agents.manager.mode_refused_by_the_agent", mode = mode, e = e) });
            }
        }
        inner.update(&s, |i| i.state = SessionState::Ready);
        inner.save();
        Ok(id)
    }

    /// Sends the user's message: the copy first receives what the user changed and the agent did not (conception
    /// §4.3), and a process stopped while idle is relaunched. Returns once sent; the turn goes on in the background.
    pub async fn prompt(&self, id: &SessionId, blocks: Vec<ContentBlock>, unsaved: Vec<(String, Vec<u8>)>) -> Result<(), SessionError> {
        let inner = &self.inner;
        let s = inner.get(id)?;
        {
            let i = s.info.lock().unwrap();
            if i.state.in_turn() {
                return Err(busy(tr!("rs.agents.manager.the_agent_has_not_finished")));
            }
            if i.state == SessionState::Finished {
                return Err(busy(tr!("rs.agents.manager.the_session_is_closed")));
            }
        }
        // Counted before anything waits: an idle stop armed after the last turn no longer applies.
        let stopped = {
            let mut l = s.live.lock().unwrap();
            if l.stopping.is_some() {
                return Err(busy(tr!("rs.agents.manager.the_agent_process_is_stopping")));
            }
            l.turn += 1;
            l.client.is_none()
        };
        let relaunch = if stopped {
            let agent = s.live.lock().unwrap().agent.is_some();
            let sid = {
                let i = s.info.lock().unwrap();
                i.agent_session.clone().filter(|_| i.resumable && agent)
            };
            let Some(sid) = sid else {
                return Err(busy(tr!("rs.agents.manager.the_agent_process_is_stopped")));
            };
            inner.ensure_copy(&s).await?;
            Some(sid)
        } else {
            None
        };
        // Synced before a relaunch: the new process's configuration check sees what it will read.
        {
            let mut copy = s.copy.lock().await;
            let copy = copy.as_mut().ok_or_else(|| busy(tr!("rs.agents.manager.the_session_copy_no_longer")))?;
            let changes = copy.user_changes(unsaved).await.map_err(SessionError::Copy)?;
            let both = copy.sync_from_user(&changes).await.map_err(SessionError::Io)?;
            if !both.is_empty() {
                inner.log(&s, Entry::Note { text: tr!("rs.agents.manager.changed_by_you_and_by", a0 = both.join(", ")) });
            }
        }
        if let Some(sid) = relaunch {
            inner.relaunch(&s, sid).await?;
        }
        let client = s.live.lock().unwrap().client.clone().ok_or_else(|| busy(tr!("rs.agents.manager.the_agent_process_stopped")))?;
        inner.log(&s, Entry::User { blocks: blocks.clone() });
        inner.update(&s, |i| {
            i.state = SessionState::Running { tool: None };
            i.last_active = now();
        });
        let (inner, s) = (inner.clone(), s.clone());
        tokio::spawn(async move {
            match client.prompt(blocks).await {
                // The pump reports the end (`Finished`) or the process's (`Exited`).
                Ok(_) | Err(AgentError::Exited) => {}
                Err(e) => {
                    inner.update(&s, |i| i.state = SessionState::Error { message: e.to_string() });
                    s.quiet.notify_waiters();
                    inner.save();
                }
            }
        });
        Ok(())
    }

    /// Stops the turn (`session/cancel`); the permissions still waiting are answered `cancelled`.
    pub async fn cancel(&self, id: &SessionId) -> Result<(), SessionError> {
        let s = self.inner.get(id)?;
        let client = s.live.lock().unwrap().client.clone().ok_or_else(|| busy(tr!("rs.agents.manager.the_agent_process_is_stopped_2")))?;
        client.cancel().await.map_err(SessionError::Agent)?;
        self.inner.update(&s, |i| i.pending_permissions.clear());
        Ok(())
    }

    pub async fn set_mode(&self, id: &SessionId, mode: &str) -> Result<(), SessionError> {
        let s = self.inner.get(id)?;
        let client = s.live.lock().unwrap().client.clone().ok_or_else(|| busy(tr!("rs.agents.manager.the_agent_process_is_stopped_2")))?;
        client.set_mode(mode).await.map_err(SessionError::Agent)
    }

    /// The user's answer to a waiting request, from whichever window.
    pub async fn answer(&self, id: &SessionId, request: &RequestId, choice: Choice) -> Result<(), SessionError> {
        let inner = &self.inner;
        let s = inner.get(id)?;
        let answered = || busy(tr!("rs.agents.manager.this_request_was_already_answered"));
        let p = s.info.lock().unwrap().pending_permissions.iter().find(|p| p.request == *request).cloned().ok_or_else(answered)?;
        // Everything that can refuse comes before the request is taken: a refusal leaves the card as it was.
        let verdict = if choice == Choice::Reject { Verdict::Never } else { Verdict::Always };
        let answer = outcome(&p.options, verdict).ok_or_else(|| busy(tr!("rs.agents.manager.the_agent_does_not_offer")))?;
        let (root, project) = s.paths();
        let rule = match choice {
            Choice::AlwaysForProject => Some(rules::rule_for(&PermissionRequestView::of(&p.tool_call), &root).ok_or(SessionError::CannotAlways)?),
            _ => None,
        };
        let client = s.live.lock().unwrap().client.clone().ok_or_else(|| busy(tr!("rs.agents.manager.the_agent_process_is_stopped_2")))?;
        // Taken once (review I2): a second window, or a cancel, finds it gone.
        let taken = {
            let mut i = s.info.lock().unwrap();
            let before = i.pending_permissions.len();
            i.pending_permissions.retain(|q| q.request != *request);
            i.pending_permissions.len() < before
        };
        if !taken {
            return Err(answered());
        }
        // Not put back on failure: the client answered it already (a cancel), or the process is gone.
        client.answer_permission(request.clone(), answer).await.map_err(SessionError::Agent)?;
        // The rule is saved for an answer that reached the agent only.
        if let Some(rule) = &rule {
            let mut all = rules::load_project(&inner.store, &project);
            if !all.contains(rule) {
                all.push(rule.clone());
                rules::save_project(&inner.store, &project, &all).map_err(SessionError::Io)?;
            }
        }
        inner.log(&s, Entry::Decision { request: request.clone(), title: p.tool_call.title.clone(), verdict, rule: rule.map(|r| r.pattern), by_user: true });
        inner.update(&s, |i| {
            if i.pending_permissions.is_empty() && i.state == SessionState::Permission {
                i.state = SessionState::Running { tool: p.tool_call.title.clone() };
            }
        });
        Ok(())
    }

    /// « Clore la session »: the process stops (before the copy goes: Windows keeps an open folder), the copy is
    /// removed, `agent/<name>` deleted unless the agent committed or `keep_branch`. The history stays.
    pub async fn close(&self, id: &SessionId, keep_branch: bool) -> Result<CloseOutcome, SessionError> {
        let inner = &self.inner;
        let s = inner.get(id)?;
        inner.stop_process(&s, Stop::Closing, None).await;
        let (_, project) = s.paths();
        let repo = inner.repo(&project).await;
        // A copy from before a restart that is gone already: nothing to remove.
        let _ = inner.ensure_copy(&s).await;
        let copy = s.copy.lock().await.take();
        let outcome = match copy {
            Some(c) => c.close_keeping(repo.as_ref(), keep_branch).await.map_err(SessionError::Copy)?,
            None => CloseOutcome { branch_kept: false },
        };
        inner.update(&s, |i| {
            i.state = SessionState::Finished;
            i.files_to_review = 0;
            i.pending_permissions.clear();
        });
        let _ = s.journal.lock().unwrap().flush();
        inner.save();
        Ok(outcome)
    }

    /// « Reprendre » (agents that announce `loadSession`): a new process, `session/load`, the same copy.
    pub async fn resume(&self, id: &SessionId, agent: Arc<dyn AgentAdapter>, env: Env, mcp: Vec<McpServer>) -> Result<(), SessionError> {
        let inner = &self.inner;
        let s = inner.get(id)?;
        if s.live.lock().unwrap().client.is_some() {
            return Ok(());
        }
        let (state, sid) = {
            let i = s.info.lock().unwrap();
            (i.state.clone(), i.agent_session.clone().filter(|_| i.resumable))
        };
        if state == SessionState::Finished {
            return Err(busy(tr!("rs.agents.manager.the_session_is_closed")));
        }
        let Some(sid) = sid else {
            return Err(busy(tr!("rs.agents.manager.this_agent_cannot_resume_a")));
        };
        {
            let mut l = s.live.lock().unwrap();
            l.agent = Some(agent);
            l.env = env;
            l.mcp = mcp;
        }
        inner.relaunch(&s, sid).await?;
        inner.log(&s, Entry::Note { text: tr!("rs.agents.session_resumed").into() });
        inner.save();
        Ok(())
    }

    /// « Renommer »: the session's title (an empty one is refused).
    pub fn rename(&self, id: &SessionId, title: &str) -> Result<(), SessionError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(busy(tr!("rs.agents.manager.the_title_is_empty")));
        }
        let s = self.inner.get(id)?;
        self.inner.update(&s, |i| i.title = title.to_string());
        self.inner.save();
        Ok(())
    }

    /// « Supprimer l'historique » of a closed session: it leaves the list and its journal is deleted (an open session's
    /// copy and proposals still need it).
    pub fn forget(&self, id: &SessionId) -> Result<(), SessionError> {
        let inner = &self.inner;
        if inner.get(id)?.info.lock().unwrap().state != SessionState::Finished {
            return Err(busy(tr!("rs.agents.manager.only_a_closed_session_can")));
        }
        inner.sessions.lock().unwrap().remove(id);
        inner.save();
        journal::remove(&inner.config.data_dir, id).map_err(SessionError::Io)?;
        inner.emit(ManagerEvent::Removed(id.clone()));
        Ok(())
    }

    /// What the IDE says in the session's conversation (« Modifié hors de la copie… »), journaled.
    pub fn note(&self, id: &SessionId, text: String) -> Result<(), SessionError> {
        let s = self.inner.get(id)?;
        self.inner.log(&s, Entry::Note { text });
        Ok(())
    }

    /// Stops a session's process (« Arrêter », to free a place): it resumes on the next message if the agent can.
    pub async fn stop(&self, id: &SessionId) -> Result<(), SessionError> {
        let s = self.inner.get(id)?;
        self.inner.stop_process(&s, Stop::User, None).await;
        Ok(())
    }

    /// Each agent process and its project (memory by project); an ended session's id is in no process tree.
    pub fn processes(&self) -> Vec<(PathBuf, u32)> {
        self.inner.sessions.lock().unwrap().values().filter_map(|s| {
            let i = s.info.lock().unwrap();
            Some((i.project.clone(), i.pid?))
        }).collect()
    }

    /// The project lost its trust: its sessions stop (their copies stay).
    pub async fn stop_project(&self, root: &Path, reason: &str) {
        let root = canonical(root);
        let of_project: Vec<Arc<Session>> = self.inner.sessions.lock().unwrap().values().filter(|s| canonical(&s.info.lock().unwrap().project) == root).cloned().collect();
        for s in of_project {
            self.inner.stop_process(&s, Stop::Revoked(reason.into()), None).await;
        }
    }

    /// What the proposals are computed on (conception §4.3, with the user's text read by the caller): the files whose
    /// copy differs from their base, or `only` these paths, each with its base and the copy's bytes (`None`: absent).
    pub async fn files(&self, id: &SessionId, only: Option<Vec<String>>) -> Result<Vec<(String, Option<Vec<u8>>, Option<Vec<u8>>)>, SessionError> {
        let s = self.inner.get(id)?;
        self.inner.ensure_copy(&s).await?;
        let copy = s.copy.lock().await;
        let copy = copy.as_ref().ok_or_else(|| busy(tr!("rs.agents.manager.the_session_copy_no_longer")))?;
        let paths = match only {
            Some(paths) => paths,
            None => copy.changed_files().await.map_err(SessionError::Io)?,
        };
        let mut out = Vec::with_capacity(paths.len());
        // `bases` and `current` refuse a path outside the copy.
        let bases = copy.bases(&paths).await.map_err(SessionError::Io)?;
        for (path, base) in paths.into_iter().zip(bases) {
            let agent = copy.current(&path).map_err(SessionError::Io)?;
            out.push((path, base, agent));
        }
        Ok(out)
    }

    /// Every session, whatever its project or window, oldest first.
    pub fn list(&self) -> Vec<SessionInfo> {
        let mut all: Vec<SessionInfo> = self.inner.sessions.lock().unwrap().values().map(|s| s.info.lock().unwrap().clone()).collect();
        all.sort_by_key(|i| (i.created, i.id.clone()));
        all
    }

    /// Journal lines before `before` (`None`: the newest), `limit` at most, oldest first.
    pub async fn history(&self, id: &SessionId, before: Option<u64>, limit: usize) -> Result<Vec<Value>, SessionError> {
        let s = self.inner.get(id)?;
        let unwritten = s.journal.lock().unwrap().unwritten();
        let (data, id) = (self.inner.config.data_dir.clone(), id.clone());
        tokio::task::spawn_blocking(move || journal::page(&data, &id, before, limit, unwritten)).await.map_err(|e| SessionError::Io(io::Error::other(e)))?.map_err(SessionError::Io)
    }

    /// « Nouvelle session avec ce contexte »: the end of the conversation, as a first message the user can edit.
    pub async fn context(&self, id: &SessionId) -> Result<String, SessionError> {
        const MAX_CHARS: usize = 4000;
        let title = self.inner.get(id)?.info.lock().unwrap().title.clone();
        let mut lines: Vec<String> = Vec::new();
        for l in self.history(id, None, 200).await? {
            let (who, blocks) = match (l["type"].as_str(), l["event"]["data"]["role"].as_str()) {
                (Some("user"), _) => (tr!("rs.agents.manager.you"), &l["blocks"]),
                (Some("event"), Some("user")) => (tr!("rs.agents.manager.you"), &l["event"]["data"]["blocks"]),
                (Some("event"), Some("agent")) => ("Agent", &l["event"]["data"]["blocks"]),
                _ => continue,
            };
            let text: String = blocks.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect();
            if !text.trim().is_empty() {
                lines.push(format!("{who} : {}", text.trim()));
            }
        }
        let mut kept = Vec::new();
        let mut size = 0;
        for line in lines.into_iter().rev() {
            size += line.chars().count() + 1;
            if size > MAX_CHARS && !kept.is_empty() {
                break;
            }
            kept.push(line);
        }
        kept.reverse();
        Ok(tr!("rs.agents.manager.continuation_of_the_session_what", title = title, a0 = kept.join("\n")))
    }

    /// Closing the IDE: every process gets `session/cancel`, `stop_grace` to end its turn, then is stopped with
    /// what it started (Windows job). The copies stay; the sessions come back interrupted.
    pub async fn shutdown(&self) {
        let all: Vec<Arc<Session>> = self.inner.sessions.lock().unwrap().values().cloned().collect();
        let mut stops = tokio::task::JoinSet::new();
        for s in &all {
            let (inner, s) = (self.inner.clone(), s.clone());
            stops.spawn(async move { inner.stop_process(&s, Stop::Shutdown, None).await });
        }
        while stops.join_next().await.is_some() {}
        for s in &all {
            let _ = s.journal.lock().unwrap().flush();
            let ended = matches!(s.info.lock().unwrap().state, SessionState::Finished | SessionState::Interrupted { .. } | SessionState::Error { .. });
            if !ended {
                self.inner.update(s, |i| i.state = SessionState::Interrupted { reason: tr!("rs.agents.manager.stopped_when_the_ide_closed").into() });
            }
        }
        self.inner.save();
    }
}

fn agent_resumable(s: &Session) -> bool {
    s.info.lock().unwrap().resumable
}

impl Session {
    fn new(info: SessionInfo, live: Live, copy: Option<SessionCopy>, journal: Journal) -> Session {
        Session { id: info.id.clone(), info: Mutex::new(info), live: Mutex::new(live), copy: tokio::sync::Mutex::new(copy), journal: Mutex::new(journal), quiet: Notify::new() }
    }

    /// The copy's root and the project's.
    fn paths(&self) -> (PathBuf, PathBuf) {
        let i = self.info.lock().unwrap();
        (i.copy.root.clone(), i.project.clone())
    }
}

impl Inner {
    fn emit(&self, e: ManagerEvent) {
        // No window listening is fine: the session does not depend on one.
        let _ = self.sink.send(e);
    }

    fn log(&self, s: &Session, entry: Entry) {
        let (seq, part) = s.journal.lock().unwrap().push(&entry, now());
        self.emit(ManagerEvent::Entry { session: s.id.clone(), seq, part, entry });
    }

    fn update(&self, s: &Session, f: impl FnOnce(&mut SessionInfo)) {
        let info = {
            let mut i = s.info.lock().unwrap();
            f(&mut i);
            i.clone()
        };
        self.emit(ManagerEvent::State(info));
    }

    /// `sessions.json`: a failure loses the list of the next start, never a session.
    fn save(&self) {
        let infos: Vec<SessionInfo> = self.sessions.lock().unwrap().values().map(|s| s.info.lock().unwrap().clone()).collect();
        let _ = journal::save_sessions(&self.config.data_dir, &infos);
    }

    fn get(&self, id: &SessionId) -> Result<Arc<Session>, SessionError> {
        self.sessions.lock().unwrap().get(id).cloned().ok_or_else(|| SessionError::Unknown(id.clone()))
    }

    async fn repo(&self, project: &Path) -> Option<Repo> {
        Repo::discover(self.config.git.clone()?, project).await.ok().flatten()
    }

    fn check_limit(&self) -> Result<(), SessionError> {
        let sessions = self.sessions.lock().unwrap();
        let active: Vec<&Arc<Session>> = sessions.values().filter(|s| s.live.lock().unwrap().client.is_some()).collect();
        if active.len() < self.config.max_active {
            return Ok(());
        }
        let mut ready: Vec<SessionId> = active.iter().filter(|s| s.info.lock().unwrap().state == SessionState::Ready).map(|s| s.id.clone()).collect();
        ready.sort();
        Err(SessionError::TooManyActive { max: self.config.max_active, ready })
    }

    /// The copy of a session from before a restart.
    async fn ensure_copy(&self, s: &Session) -> Result<(), SessionError> {
        let mut copy = s.copy.lock().await;
        if copy.is_some() {
            return Ok(());
        }
        let (summary, project) = {
            let i = s.info.lock().unwrap();
            if i.state == SessionState::Finished {
                return Err(busy(tr!("rs.agents.manager.the_session_is_closed")));
            }
            (i.copy.clone(), i.project.clone())
        };
        let repo = self.repo(&project).await;
        let reopened = SessionCopy::reopen(&project, repo.as_ref(), &s.id.0, summary.root, summary.kind, &self.config.data_dir).await;
        *copy = Some(reopened.map_err(SessionError::Copy)?);
        Ok(())
    }

    /// A new process for a session the agent can load.
    async fn relaunch(self: &Arc<Self>, s: &Arc<Session>, agent_session: String) -> Result<(), SessionError> {
        self.ensure_copy(s).await?;
        let before = s.info.lock().unwrap().state.clone();
        self.update(s, |i| i.state = SessionState::Starting);
        match self.launch(s, Some(agent_session)).await {
            Ok(()) => {
                self.update(s, |i| i.state = SessionState::Ready);
                Ok(())
            }
            // Nothing started: the session is as it was until the user confirms.
            Err(e @ SessionError::AgentConfig(_)) => {
                self.update(s, |i| i.state = before);
                Err(e)
            }
            Err(e) => {
                self.update(s, |i| i.state = SessionState::Error { message: e.to_string() });
                self.save();
                Err(e)
            }
        }
    }

    /// Starts the agent in the copy: `initialize`, then `session/new` or `session/load`.
    async fn launch(self: &Arc<Self>, s: &Arc<Session>, load: Option<String>) -> Result<(), SessionError> {
        self.check_limit()?;
        let (agent, mut env, mcp) = {
            let l = s.live.lock().unwrap();
            (l.agent.clone().ok_or_else(|| busy(tr!("rs.agents.manager.unknown_agent_resume_the_session")))?, l.env.clone(), l.mcp.clone())
        };
        let (root, project) = s.paths();
        // Every process reads the configuration anew: what it reads now is what must have been confirmed.
        let (data, p, c) = (self.config.data_dir.clone(), project.clone(), root.clone());
        let trust = tokio::task::spawn_blocking(move || repo_config::check_session(&Store::new(data), &p, &c)).await.map_err(|e| SessionError::Io(io::Error::other(e)))?;
        if let ConfigTrust::NeedsConfirmation(files) = trust {
            return Err(SessionError::AgentConfig(files));
        }
        env.extend(session_env(&project_hash(&project), &self.config.data_dir));
        let spec = agent.launch(&root, &env).map_err(SessionError::Agent)?;
        let (tx, rx) = mpsc::unbounded_channel();
        let client = Arc::new(AcpClient::spawn(spec, tx).map_err(SessionError::Agent)?);
        {
            let mut l = s.live.lock().unwrap();
            l.client = Some(client.clone());
            l.stopping = None;
            l.tools.clear();
            l.pump = Some(tokio::spawn(pump(self.clone(), s.clone(), client.clone(), rx)));
        }
        self.update(s, |i| i.pid = client.pid());
        let started = async {
            let caps = client.initialize().await?;
            let session = match &load {
                Some(id) => client.load_session(id, &root, &mcp).await?,
                None => client.new_session(&root, &mcp).await?,
            };
            Ok::<_, AgentError>((caps, session))
        }
        .await;
        match started {
            Ok((caps, session)) => {
                self.update(s, |i| {
                    i.agent_session = Some(session.id);
                    i.resumable = caps.load_session;
                    if session.modes.is_some() {
                        i.modes = session.modes;
                    }
                });
                Ok(())
            }
            Err(e) => {
                self.stop_process(s, Stop::Failed, None).await;
                Err(SessionError::Agent(e))
            }
        }
    }

    /// Stops the session's process and waits for its end. In a turn: `session/cancel` and `stop_grace` first.
    /// `turn`: only if no message came since (the idle stop).
    async fn stop_process(&self, s: &Session, why: Stop, turn: Option<u64>) {
        let (client, pump) = {
            let mut l = s.live.lock().unwrap();
            if l.client.is_none() || turn.is_some_and(|t| t != l.turn) {
                return;
            }
            l.stopping = Some(why);
            (l.client.clone(), l.pump.take())
        };
        let Some(client) = client else { return };
        let quiet = s.quiet.notified();
        let in_turn = s.info.lock().unwrap().state.in_turn();
        if in_turn {
            let _ = tokio::time::timeout(self.config.stop_grace, async {
                let _ = client.cancel().await;
                quiet.await;
            })
            .await;
        }
        client.kill();
        drop(client);
        if let Some(pump) = pump {
            let _ = tokio::time::timeout(Duration::from_secs(10), pump).await;
        }
    }

    /// What the rules decide before a card is shown.
    async fn permission(&self, s: &Session, client: &AcpClient, request: RequestId, call: ToolCallUpdate, options: Vec<PermissionOption>) {
        let merged = {
            let l = s.live.lock().unwrap();
            let mut m = l.tools.get(&call.tool_call_id).cloned().unwrap_or_else(|| call.clone());
            merge(&mut m, &call);
            m
        };
        let view = PermissionRequestView::of(&merged);
        let (root, project) = s.paths();
        let all = rules::load(&self.config.config_dir, &self.store, &project);
        let (verdict, rule) = rules::decide(&all, &view, &root);
        // « Toujours » answers `allow_once` only: an agent that offers none gets the card.
        let automatic = match verdict {
            Verdict::Always => pick(&options, &[PermissionOptionKind::AllowOnce]).map(|o| (verdict, o)),
            Verdict::Never => outcome(&options, verdict).map(|o| (verdict, o)),
            Verdict::Ask => None,
        };
        match automatic {
            Some((verdict, answer)) => {
                let rule = rule.map(|r| r.pattern.clone());
                if client.answer_permission(request.clone(), answer).await.is_ok() {
                    self.log(s, Entry::Decision { request, title: merged.title.clone(), verdict, rule, by_user: false });
                }
            }
            None => {
                let allow_once = options.iter().any(|o| o.kind == PermissionOptionKind::AllowOnce);
                let can_always = allow_once && rules::rule_for(&view, &root).is_some();
                self.log(s, Entry::Event { event: SessionEvent::PermissionRequest { id: request.clone(), tool_call: merged.clone(), options: options.clone() } });
                self.update(s, |i| {
                    i.pending_permissions.push(PendingPermission { request, tool_call: merged, options, can_always, allow_once });
                    i.state = SessionState::Permission;
                });
            }
        }
    }

    /// The turn ended: the session is ready, its files to review counted, the idle stop armed.
    async fn turn_end(self: &Arc<Self>, s: &Arc<Session>) {
        let _ = s.journal.lock().unwrap().flush();
        let files = match s.copy.lock().await.as_ref() {
            Some(copy) => copy.changed_files().await.ok().map(|f| f.len()),
            None => None,
        };
        let turn = {
            let mut l = s.live.lock().unwrap();
            l.tools.clear();
            l.turn
        };
        self.update(s, |i| {
            if i.state.in_turn() {
                i.state = SessionState::Ready;
            }
            i.pending_permissions.clear();
            i.last_active = now();
            if let Some(n) = files {
                i.files_to_review = n;
            }
        });
        s.quiet.notify_waiters();
        self.save();
        if agent_resumable(s) {
            let (inner, s, delay) = (self.clone(), s.clone(), self.config.idle_stop);
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                let idle = {
                    let i = s.info.lock().unwrap();
                    i.state == SessionState::Ready && i.pending_permissions.is_empty()
                };
                if idle {
                    inner.stop_process(&s, Stop::Idle, Some(turn)).await;
                }
            });
        }
    }

    /// The process ended: what it means depends on who stopped it.
    fn exited(&self, s: &Session, code: Option<i32>, stderr_tail: &str) {
        let stop = {
            let mut l = s.live.lock().unwrap();
            l.client = None;
            l.tools.clear();
            l.stopping.take()
        };
        let resumable = agent_resumable(s);
        let state = match stop {
            Some(Stop::Idle) => None,
            Some(Stop::User) if resumable => Some(SessionState::Ready),
            Some(Stop::User) => Some(SessionState::Interrupted { reason: tr!("rs.agents.manager.stopped_by_the_user").into() }),
            Some(Stop::Closing) => Some(SessionState::Finished),
            Some(Stop::Shutdown) => Some(SessionState::Interrupted { reason: tr!("rs.agents.manager.stopped_when_the_ide_closed").into() }),
            Some(Stop::Revoked(reason)) => Some(SessionState::Interrupted { reason }),
            Some(Stop::Failed) => None,
            None => {
                let code = code.map_or(tr!("rs.agents.manager.no_code").into(), |c| format!("code {c}"));
                let last = stderr_tail.lines().rev().find(|l| !l.trim().is_empty()).map(|l| format!(" : {}", l.trim())).unwrap_or_default();
                Some(SessionState::Interrupted { reason: tr!("rs.agents.manager.the_agent_process_stopped_2", code = code, last = last) })
            }
        };
        let _ = s.journal.lock().unwrap().flush();
        self.update(s, |i| {
            i.pid = None;
            i.pending_permissions.clear();
            if let Some(state) = state {
                i.state = state;
            }
        });
        s.quiet.notify_waiters();
        self.save();
    }
}

/// Reads one process's events, in order, until it ends.
async fn pump(inner: Arc<Inner>, s: Arc<Session>, client: Arc<AcpClient>, mut rx: mpsc::UnboundedReceiver<SessionEvent>) {
    while let Some(event) = rx.recv().await {
        match event {
            SessionEvent::PermissionRequest { id, tool_call, options } => inner.permission(&s, &client, id, tool_call, options).await,
            SessionEvent::Stderr(text) => inner.emit(ManagerEvent::Stderr { session: s.id.clone(), text }),
            SessionEvent::Exited { code, stderr_tail } => {
                inner.log(&s, Entry::Event { event: SessionEvent::Exited { code, stderr_tail: stderr_tail.clone() } });
                inner.exited(&s, code, &stderr_tail);
                break;
            }
            event => {
                match &event {
                    SessionEvent::ToolCall(t) => {
                        s.live.lock().unwrap().tools.insert(t.tool_call_id.clone(), as_update(t));
                        inner.update(&s, |i| {
                            if matches!(i.state, SessionState::Running { .. }) {
                                i.state = SessionState::Running { tool: Some(t.title.clone()) };
                            }
                        });
                    }
                    SessionEvent::ToolCallUpdate(u) => {
                        let mut l = s.live.lock().unwrap();
                        match l.tools.get_mut(&u.tool_call_id) {
                            Some(known) => merge(known, u),
                            None => drop(l.tools.insert(u.tool_call_id.clone(), u.clone())),
                        }
                    }
                    SessionEvent::Plan(entries) => {
                        let done = entries.iter().filter(|e| e.status == "completed").count();
                        inner.update(&s, |i| i.plan_progress = Some((done, entries.len())));
                    }
                    SessionEvent::Mode(mode) => inner.update(&s, |i| {
                        if let Some(m) = i.modes.as_mut() {
                            m.current_mode_id = mode.clone();
                        }
                    }),
                    _ => {}
                }
                let finished = matches!(event, SessionEvent::Finished(_));
                inner.log(&s, Entry::Event { event });
                if finished {
                    inner.turn_end(&s).await;
                }
            }
        }
    }
}

fn as_update(t: &ToolCall) -> ToolCallUpdate {
    ToolCallUpdate {
        tool_call_id: t.tool_call_id.clone(),
        title: Some(t.title.clone()),
        kind: Some(t.kind),
        status: Some(t.status),
        content: Some(t.content.clone()),
        locations: Some(t.locations.clone()),
        raw_input: t.raw_input.clone(),
        raw_output: t.raw_output.clone(),
        extra: t.extra.clone(),
    }
}

/// `u`'s fields over `known`'s.
fn merge(known: &mut ToolCallUpdate, u: &ToolCallUpdate) {
    macro_rules! over {
        ($($f:ident),*) => { $(if u.$f.is_some() { known.$f = u.$f.clone(); })* };
    }
    over!(title, kind, status, content, locations, raw_input, raw_output);
    known.extra.extend(u.extra.clone());
}

/// The first option of the first kind offered.
fn pick(options: &[PermissionOption], kinds: &[PermissionOptionKind]) -> Option<PermissionOutcome> {
    kinds.iter().find_map(|k| options.iter().find(|o| o.kind == *k)).map(|o| PermissionOutcome::Selected { option_id: o.option_id.clone() })
}

/// The only answers the IDE gives (review I1): `allow_once` to allow (`None` if the agent offers none),
/// `reject_once` to refuse, else the request is cancelled. Never `*_always`: the agent would remember the decision in
/// its own configuration, and decisions are the IDE's.
fn outcome(options: &[PermissionOption], verdict: Verdict) -> Option<PermissionOutcome> {
    match verdict {
        Verdict::Always => pick(options, &[PermissionOptionKind::AllowOnce]),
        _ => Some(pick(options, &[PermissionOptionKind::RejectOnce]).unwrap_or(PermissionOutcome::Cancelled)),
    }
}
