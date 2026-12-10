//! AI agents in the window (`ui/src/agents/*`, conception phase 4 §3, §9, §10): the project's view of the core's
//! sessions (`agentsStore.ts`; they outlive the windows), what the panels do to them (`actions.ts`,
//! `sessionActions.ts`, `fixActions.ts`), and the three panels: « Sessions », the conversation (« Agents ») and
//! « Réglages de la session ».
pub mod conversation;
mod chat;
mod sessions;
mod side;

pub use chat::ConversationPanel;
pub use sessions::SessionsPanel;
pub use side::SettingsPanel;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use absinthe_agents::acp::types::{ContentBlock, ResourceLink};
use absinthe_agents::detect::Detection;
use absinthe_agents::proposals::{FileStatus, FileSummary};
use absinthe_agents::session::{PendingPermission, SessionInfo, SessionState};
use absinthe_agents::spec::AgentSpec;
use absinthe_core::ids::WorkspaceId;
use absinthe_i18n::{tr, trn};
use gpui_kit::*;
use serde_json::Value;

use crate::shell::{AgentEvent, AgentsError, Project};
use crate::ui::dialog::{self, Answer, Confirm, Prompt};
use conversation::{add_entries, history_loaded, Conversation, HISTORY_PAGE};

/// The title the core gives a session nobody named: shown as the agent's name.
const UNNAMED: &str = "Nouvelle session";

/// What the composer sends besides its text (`contextChips.ts`): a file, absolute.
// shortcut: the selection and problems chips of the Tauri composer need the editor's selection and `@` search, not
// ported; files only.
#[derive(Clone, Debug, PartialEq)]
pub enum Chip {
    File(PathBuf),
}

impl Chip {
    pub fn path(&self) -> &Path {
        match self {
            Chip::File(p) => p,
        }
    }

    pub fn label(&self) -> String {
        base_name(self.path())
    }
}

pub fn base_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// `path` from `root`, `/`-separated (the path itself when outside).
pub fn relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).map_or_else(|_| path.display().to_string(), |r| r.to_string_lossy().replace('\\', "/"))
}

/// The message's ACP blocks: the text, then each chip as a link.
pub fn prompt_blocks(text: &str, chips: &[Chip], root: &Path) -> Vec<ContentBlock> {
    let mut blocks: Vec<ContentBlock> = if text.trim().is_empty() { Vec::new() } else { vec![ContentBlock::text(text)] };
    for c in chips {
        let rel = relative(c.path(), root);
        blocks.push(match c {
            Chip::File(p) => ContentBlock::ResourceLink(ResourceLink { uri: absinthe_lsp::uri::path_to_uri(p), name: rel, extra: Default::default() }),
        });
    }
    blocks
}

/// The agents' three panels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Sessions,
    Conversation,
    Settings,
}

/// The answer's text as the commit message: no code fence around it (`commitMessage.pure.ts`).
pub fn clean_message(text: &str) -> String {
    let t = text.trim();
    let inner = t.strip_prefix("```").and_then(|r| r.split_once('\n')).and_then(|(lang, rest)| lang.chars().all(|c| c.is_ascii_lowercase()).then_some(rest)).and_then(|r| r.strip_suffix("```")).and_then(|r| r.strip_suffix('\n'));
    inner.unwrap_or(t).trim().to_string()
}

/// What « Demander à l'agent », a quote or a problem adds to the composer: chips, and text to put in the field.
#[derive(Clone, Default)]
pub struct Compose {
    pub chips: Vec<Chip>,
    pub text: String,
    pub n: u64,
}

pub fn is_open(s: &SessionInfo) -> bool {
    s.state != SessionState::Finished
}

/// « Arrêter » ends the agent's process (the session stays, « Reprendre » loads it again).
pub fn can_stop(s: &SessionInfo) -> bool {
    s.pid.is_some() && is_open(s)
}

pub fn can_resume(s: &SessionInfo) -> bool {
    s.pid.is_none() && is_open(s) && s.resumable
}

/// « Actives »: working on a turn.
pub fn is_active(s: &SessionInfo) -> bool {
    matches!(s.state, SessionState::Starting | SessionState::Running { .. })
}

/// « En attente »: a permission to answer, or proposals to review in a session not closed.
pub fn is_waiting(s: &SessionInfo, files: usize) -> bool {
    is_open(s) && (!s.pending_permissions.is_empty() || s.state == SessionState::Permission || files > 0)
}

/// A project root's folder name.
pub fn project_name(root: &Path) -> String {
    base_name(root)
}

pub fn same_root(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    n(a) == n(b)
}

/// The kind of a tool call (`KIND_LABEL` of ToolBlock.tsx).
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "read" => tr!("toolBlock.read"),
        "edit" => tr!("toolBlock.edit"),
        "delete" => tr!("toolBlock.delete"),
        "move" => tr!("toolBlock.move"),
        "search" => tr!("toolBlock.search"),
        "execute" => tr!("toolBlock.command"),
        "think" => tr!("toolBlock.thinking"),
        "fetch" => tr!("toolBlock.network_access"),
        "switch_mode" => tr!("toolBlock.mode_change"),
        _ => tr!("toolBlock.tool"),
    }
}

/// What the agent wants to touch: its paths (locations, diffs, `rawInput`).
fn paths_of(p: &PendingPermission) -> Vec<String> {
    let t = serde_json::to_value(&p.tool_call).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for l in t["locations"].as_array().into_iter().flatten() {
        out.extend(l["path"].as_str().map(str::to_string));
    }
    for c in t["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "diff") {
        out.extend(c["path"].as_str().map(str::to_string));
    }
    for k in ["file_path", "path", "notebook_path", "url"] {
        out.extend(t["rawInput"][k].as_str().map(str::to_string));
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// « Claude Code veut exécuter une commande », « … veut modifier monitor.rs »: by the kind of the call.
pub fn permission_title(agent: &str, p: &PendingPermission) -> String {
    let names: Vec<String> = paths_of(p).iter().map(|x| base_name(Path::new(x))).collect();
    let title = p.tool_call.title.clone().unwrap_or_default();
    let what = if names.is_empty() { title.clone() } else { names.join(", ") };
    let kind = serde_json::to_value(&p.tool_call.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    match kind.as_str() {
        "execute" => tr!("permissionCard.wants_to_run_a_command", agent = agent),
        "edit" => tr!("permissionCard.wants_to_edit", agent = agent, what = what),
        "delete" => tr!("permissionCard.wants_to_delete", agent = agent, what = what),
        "move" => tr!("permissionCard.wants_to_move", agent = agent, what = what),
        "read" => tr!("permissionCard.wants_to_read", agent = agent, what = what),
        "fetch" => tr!("permissionCard.wants_to_access", agent = agent, what = what),
        _ => tr!("permissionCard.asks", agent = agent, what = if title.is_empty() { tr!("permissionCard.an_action").to_string() } else { title }),
    }
}

/// What the card shows under its title: the command (read or not), or the paths.
pub fn permission_detail(p: &PendingPermission) -> (String, Option<bool>) {
    let kind = serde_json::to_value(&p.tool_call.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    if kind == "execute" {
        let (text, read) = conversation::shown_command(p.tool_call.raw_input.as_ref(), p.tool_call.title.as_deref());
        if !text.is_empty() {
            return (text, Some(read));
        }
    }
    (paths_of(p).join("\n"), None)
}

/// The kinds of state a row's badge shows (`sessionsFilter.ts` `BadgeTone`).
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Warn,
    Accent,
    Danger,
    Muted,
}

/// The row's badge (PERMISSION, EN COURS, TERMINÉE, ERREUR); a ready session has none.
pub fn state_badge(s: &SessionInfo) -> Option<(&'static str, Tone)> {
    Some(match s.state {
        SessionState::Permission => ("Permission", Tone::Warn),
        SessionState::Starting | SessionState::Running { .. } => (tr!("sessionsFilter.running"), Tone::Accent),
        SessionState::Finished => (tr!("sessionsFilter.finished"), Tone::Muted),
        SessionState::Error { .. } => (tr!("sessionsFilter.error"), Tone::Danger),
        SessionState::Interrupted { .. } => (tr!("sessionsFilter.interrupted"), Tone::Danger),
        SessionState::Ready => return None,
    })
}

/// The tab tooltip's state (`STATE_LABEL` of ConversationPanel.tsx).
pub fn state_label(s: &SessionInfo) -> &'static str {
    match s.state {
        SessionState::Starting => tr!("conversationPanel.starting"),
        SessionState::Ready => tr!("conversationPanel.ready"),
        SessionState::Running { .. } => tr!("conversationPanel.working"),
        SessionState::Permission => tr!("conversationPanel.waiting_for_permission"),
        SessionState::Finished => tr!("status.closed"),
        SessionState::Interrupted { .. } => tr!("status.interrupted"),
        SessionState::Error { .. } => tr!("status.error"),
    }
}

/// « 12 min » since the session started.
pub fn age(created: u64, now: u64) -> String {
    let min = now.saturating_sub(created) / 60_000;
    if min < 60 {
        format!("{min} min")
    } else if min < 24 * 60 {
        format!("{} h", min / 60)
    } else {
        tr!("age.days", n = min / 1440)
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The project's view of the core's sessions (`agentsStore.ts`), one per project, shared by its windows.
pub struct AgentsView {
    pub project: Project,
    /// The project's root as the sessions name it (canonical).
    pub root: PathBuf,
    pub specs: Vec<AgentSpec>,
    /// Each agent of the table and what the machine has of it, once read.
    pub detected: Option<Vec<(String, Detection)>>,
    /// Every project's sessions (the dashboard's list), oldest first.
    pub all: Vec<SessionInfo>,
    /// By session: what the panel shows (once its history was read, or from its start).
    pub conversations: HashMap<String, Conversation>,
    /// Entries of a session whose history is not read yet.
    waiting: HashMap<String, Vec<Value>>,
    /// Sessions that existed when the view started: their history is read first.
    listed: Vec<String>,
    loading: HashSet<String>,
    pub changes: HashMap<String, Vec<FileSummary>>,
    /// The session the conversation shows (`None`: the project's latest open one).
    pub selected: Option<String>,
    /// A request for the composer, not taken yet.
    pub compose: Option<Compose>,
    compose_n: u64,
    /// Each session's draft, kept while the app runs.
    pub drafts: HashMap<String, (String, Vec<Chip>)>,
    /// Session → the last `seq` when a commit message was asked: only an answer after it gets the button.
    pub commit_asked: HashMap<String, i64>,
    _events: Task<()>,
}

/// What a view tells its windows: a commit message chosen in a conversation (« Utiliser comme message du commit »).
pub enum AgentsViewEvent {
    CommitMessage(String),
}

impl EventEmitter<AgentsViewEvent> for AgentsView {}

#[derive(Default)]
struct Views(HashMap<WorkspaceId, Entity<AgentsView>>);

impl Global for Views {}

impl AgentsView {
    /// The project's view, made by its first window.
    pub fn of(project: &Project, cx: &mut App) -> Entity<AgentsView> {
        if let Some(v) = cx.default_global::<Views>().0.get(&project.workspace) {
            return v.clone();
        }
        let view = cx.new(|cx| AgentsView::new(project.clone(), cx));
        cx.global_mut::<Views>().0.insert(project.workspace, view.clone());
        view
    }

    fn new(project: Project, cx: &mut Context<Self>) -> Self {
        let mut events = project.agent_events();
        let following = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(ev) = events.next().await {
                if this.update(cx, |v, cx| v.on_event(ev, cx)).is_err() {
                    break;
                }
            }
        });
        let all = project.agent_sessions();
        let root = project.agent_root();
        let listed = all.iter().filter(|s| same_root(&s.project, &root)).map(|s| s.id.0.clone()).collect();
        let specs = project.agent_specs();
        let mut this = Self { project, root, specs, detected: None, all, conversations: HashMap::new(), waiting: HashMap::new(), listed, loading: HashSet::new(), changes: HashMap::new(), selected: None, compose: None, compose_n: 0, drafts: HashMap::new(), commit_asked: HashMap::new(), _events: following };
        for id in this.open_sessions().iter().map(|s| s.id.0.clone()).collect::<Vec<_>>() {
            drop(this.project.proposals_list(id));
        }
        this.detect(cx);
        this
    }

    fn on_event(&mut self, ev: AgentEvent, cx: &mut Context<Self>) {
        match ev {
            AgentEvent::State(info) => {
                let id = info.id.0.clone();
                let mine = same_root(&info.project, &self.root);
                match self.all.iter_mut().find(|x| x.id == info.id) {
                    Some(x) => *x = info,
                    None => self.all.push(info),
                }
                // Started after this view: its whole conversation came live.
                if mine && !self.conversations.contains_key(&id) && !self.listed.contains(&id) {
                    let mut c = Conversation::new();
                    add_entries(&mut c, &self.waiting.remove(&id).unwrap_or_default());
                    self.conversations.insert(id, c);
                }
            }
            AgentEvent::Entries { session, entries } => match self.conversations.get_mut(&session) {
                Some(c) => add_entries(c, &entries),
                None => {
                    // shortcut: other projects' sessions wait here too (2000 entries at most each).
                    let w = self.waiting.entry(session).or_default();
                    w.extend(entries);
                    let over = w.len().saturating_sub(2000);
                    w.drain(..over);
                    return;
                }
            },
            AgentEvent::Removed(id) => {
                self.all.retain(|x| x.id.0 != id);
                self.conversations.remove(&id);
                self.waiting.remove(&id);
                self.changes.remove(&id);
                self.loading.remove(&id);
                if self.selected.as_deref() == Some(id.as_str()) {
                    self.selected = None;
                }
            }
            AgentEvent::Changes { session, files } => {
                if !self.sessions().iter().any(|s| s.id.0 == session) {
                    return;
                }
                self.changes.insert(session, files);
            }
            AgentEvent::Log => return,
        }
        cx.notify();
    }

    /// `agents_detect`: what the machine has of each agent.
    pub fn detect(&mut self, cx: &mut Context<Self>) {
        let detecting = self.project.agents_detect();
        cx.spawn(async move |this, cx| {
            let found = detecting.await;
            this.update(cx, |v, cx| {
                v.detected = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// This project's sessions, oldest first.
    pub fn sessions(&self) -> Vec<&SessionInfo> {
        self.all.iter().filter(|s| same_root(&s.project, &self.root)).collect()
    }

    /// The sessions the conversation shows as tabs (closed ones are in the dashboard's history).
    pub fn open_sessions(&self) -> Vec<&SessionInfo> {
        self.sessions().into_iter().filter(|s| is_open(s)).collect()
    }

    /// The session the conversation shows: the chosen one, else the project's latest open one.
    pub fn shown(&self) -> Option<&SessionInfo> {
        let open = self.open_sessions();
        open.iter().find(|s| Some(&s.id.0) == self.selected.as_ref()).or(open.last()).copied()
    }

    pub fn session(&self, id: &str) -> Option<&SessionInfo> {
        self.all.iter().find(|s| s.id.0 == id)
    }

    pub fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected = id;
        cx.notify();
    }

    /// Files to review: the live proposals, else the count of the last turn.
    pub fn files_to_review(&self, id: &str) -> usize {
        self.changes.get(id).map(Vec::len).or_else(|| self.session(id).map(|s| s.files_to_review)).unwrap_or(0)
    }

    /// The Agents icon's badge: permissions waiting and files to review in the project's open sessions.
    pub fn badge(&self) -> (usize, usize) {
        let open = self.open_sessions();
        (open.iter().map(|s| s.pending_permissions.len()).sum(), open.iter().map(|s| self.files_to_review(&s.id.0)).sum())
    }

    pub fn agent_name(&self, id: &str) -> String {
        self.specs.iter().find(|s| s.id == id).map_or_else(|| id.to_string(), |s| s.name.clone())
    }

    pub fn agent_badge(&self, id: &str) -> String {
        self.specs.iter().find(|s| s.id == id).map(|s| s.badge.clone()).filter(|b| !b.is_empty()).unwrap_or_else(|| self.agent_name(id).chars().take(2).collect::<String>().to_uppercase())
    }

    /// The title a row and a tab show: a session nobody named shows its agent.
    pub fn title(&self, s: &SessionInfo) -> String {
        if s.title == UNNAMED { self.agent_name(&s.agent) } else { s.title.clone() }
    }

    /// The line under a row's title (`subtitleOf`): what needs the user first, what went wrong, the progress.
    pub fn subtitle(&self, s: &SessionInfo) -> String {
        let files = self.files_to_review(&s.id.0);
        let what = if let Some(p) = s.pending_permissions.first() {
            let call = conversation::command_of(p.tool_call.raw_input.as_ref()).or_else(|| p.tool_call.title.clone()).unwrap_or_else(|| "permission".into());
            tr!("rs.app.agents.waiting_for", what = call)
        } else if files > 0 {
            format!("{files} {}", if files > 1 { tr!("sessionsFilter.files_to_review") } else { tr!("sessionsFilter.file_to_review") })
        } else {
            match &s.state {
                SessionState::Error { message } => message.clone(),
                SessionState::Interrupted { reason } => reason.clone(),
                _ if !same_root(&s.project, &self.root) => tr!("sessionsFilter.other_window").into(),
                SessionState::Running { .. } | SessionState::Starting if s.plan_progress.is_some() => {
                    let (a, b) = s.plan_progress.unwrap_or_default();
                    tr!("sessionsFilter.steps", value = a, value2 = b)
                }
                SessionState::Running { tool } => tool.clone().unwrap_or_else(|| tr!("sessionsFilter.working").into()),
                SessionState::Starting => tr!("sessionsFilter.starting").into(),
                SessionState::Finished => tr!("status.closed").into(),
                SessionState::Permission => tr!("status.permission_waiting").into(),
                SessionState::Ready => tr!("sessionsFilter.ready").into(),
            }
        };
        format!("{} · {what}", self.agent_name(&s.agent))
    }

    /// Reads the session's conversation once, when a panel shows it.
    pub fn ensure_history(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.conversations.contains_key(id) || !self.loading.insert(id.to_string()) {
            return;
        }
        let reading = self.project.session_history(id.to_string(), None, HISTORY_PAGE);
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let lines = reading.await.unwrap_or_default();
            this.update(cx, |v, cx| {
                v.loading.remove(&id);
                let waiting = v.waiting.remove(&id).unwrap_or_default();
                v.conversations.insert(id, history_loaded(&lines, &waiting));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Scrolled to the top: the page before what is shown.
    pub fn load_older(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(first) = self.conversations.get(id).filter(|c| c.older).and_then(|c| c.first_seq) else { return };
        if !self.loading.insert(id.to_string()) {
            return;
        }
        let reading = self.project.session_history(id.to_string(), Some(first), HISTORY_PAGE);
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let lines = reading.await.unwrap_or_default();
            this.update(cx, |v, cx| {
                v.loading.remove(&id);
                if let Some(c) = v.conversations.get_mut(&id) {
                    conversation::prepend_history(c, &lines);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// « Demander à l'agent », « Citer dans la réponse »: chips and text for the composer.
    pub fn request_compose(&mut self, chips: Vec<Chip>, text: String, cx: &mut Context<Self>) {
        self.compose_n += 1;
        self.compose = Some(Compose { chips, text, n: self.compose_n });
        cx.notify();
    }
}

/// Runs `make` (an action of the core's sessions); « Ce projet configure l'agent » is shown and approved (then `make`
/// again), any other error shown. `done` gets the result.
pub fn attempt<T: 'static, F>(project: &Project, make: impl Fn(&Project) -> F + 'static, done: impl FnOnce(T, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App)
where
    F: std::future::Future<Output = Result<T, AgentsError>> + 'static,
{
    let project = project.clone();
    window
        .spawn(cx, async move |cx| loop {
            match make(&project).await {
                Ok(v) => {
                    cx.update(|window, cx| done(v, window, cx)).ok();
                    return;
                }
                Err(AgentsError::AgentConfig(files)) => {
                    let code = files
                        .iter()
                        .map(|f| {
                            let lines = f.hooks.iter().map(|h| tr!("actions.hook", h = h)).chain(f.servers.iter().map(|s| tr!("actions.server", s = s))).chain((!f.keys.is_empty()).then(|| tr!("actions.settings", value = f.keys.join(", "))));
                            std::iter::once(f.path.clone()).chain(lines.map(|l| format!("  {l}"))).collect::<Vec<_>>().join("\n")
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let Ok(asked) = cx.update(|window, cx| {
                        let c = Confirm { title: tr!("actions.this_project_configures_the_agent").into(), body: Some(tr!("actions.these_files_of_the_repository").into()), code: Some(code), confirm_label: tr!("actions.trust_and_start").into(), primary: true, ..Default::default() };
                        dialog::confirm(c, window, cx)
                    }) else { return };
                    if asked.await != Ok(Answer::Yes) {
                        return;
                    }
                    if let Err(e) = project.agent_trust_approve(files) {
                        cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
                        return;
                    }
                }
                Err(AgentsError::Message(m)) => {
                    cx.update(|window, cx| {
                        let c = Confirm { title: tr!("actions.agent_action_failed").into(), body: Some(m), confirm_label: tr!("actions.close").into(), primary: true, ..Default::default() };
                        drop(dialog::confirm(c, window, cx));
                    })
                    .ok();
                    return;
                }
            }
        })
        .detach();
}

/// « + » / « Nouvelle session <agent> »: the new session is shown (`then`: the window shows its conversation).
pub fn start_session(view: &Entity<AgentsView>, agent: String, title: Option<String>, then: impl FnOnce(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let project = view.read(cx).project.clone();
    let view = view.downgrade();
    attempt(
        &project,
        move |p| p.session_new(agent.clone(), title.clone()),
        move |id: String, window, cx| {
            view.update(cx, |v, cx| v.select(Some(id.clone()), cx)).ok();
            then(id, window, cx);
        },
        window,
        cx,
    );
}

/// A session just started is not ready at once: waits for it (30 s at most).
async fn wait_ready(view: &WeakEntity<AgentsView>, id: &str, cx: &mut AsyncWindowContext) -> Result<(), String> {
    for _ in 0..300 {
        let state = view.read_with(cx, |v, _| v.session(id).map(|s| s.state.clone())).ok().flatten();
        match state {
            Some(SessionState::Ready) | None => break,
            Some(SessionState::Error { .. } | SessionState::Finished) => return Err(tr!("fixActions.the_session_did_not_start").into()),
            _ => cx.background_executor().timer(std::time::Duration::from_millis(100)).await,
        }
    }
    match view.read_with(cx, |v, _| v.session(id).map(|s| s.state.clone())).ok().flatten() {
        Some(SessionState::Ready) => Ok(()),
        _ => Err(tr!("fixActions.the_session_is_not_ready").into()),
    }
}

/// `prompt` to the project's ready session (the one shown first), else to a new one (`title`) with the default agent or
/// the first installed; the conversation is shown (`show`). Used by « Corriger avec l'agent » and the commit message.
pub fn send_to_agent(view: &Entity<AgentsView>, prompt: Vec<ContentBlock>, title: String, show: impl Fn(&mut Window, &mut App) + 'static, sent: impl FnOnce(String, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let v = view.read(cx);
    let ready: Vec<&SessionInfo> = v.sessions().into_iter().filter(|s| s.state == SessionState::Ready).collect();
    let target = ready.iter().find(|s| Some(&s.id.0) == v.shown().map(|x| &x.id.0)).or(ready.last()).map(|s| s.id.0.clone());
    let (project, weak) = (v.project.clone(), view.downgrade());
    let default = project.default_agent();
    let send = move |id: String, window: &mut Window, cx: &mut App| {
        weak.update(cx, |v, cx| v.select(Some(id.clone()), cx)).ok();
        show(window, cx);
        let weak = weak.clone();
        window
            .spawn(cx, async move |cx| {
                let result = match wait_ready(&weak, &id, cx).await {
                    Ok(()) => weak.read_with(cx, |v, _| v.project.session_prompt(id.clone(), prompt)).map_err(|e| e.to_string()),
                    Err(e) => Err(e),
                };
                let result = match result {
                    Ok(f) => f.await.map_err(|e| match e {
                        AgentsError::Message(m) => m,
                        AgentsError::AgentConfig(_) => tr!("actions.this_project_configures_the_agent").into(),
                    }),
                    Err(e) => Err(e),
                };
                cx.update(|window, cx| match result {
                    Ok(()) => sent(id, cx),
                    Err(e) => dialog::fail(e, window, cx),
                })
                .ok();
            })
            .detach();
    };
    if let Some(id) = target {
        return send(id, window, cx);
    }
    let detecting = project.agents_detect();
    let view = view.clone();
    window
        .spawn(cx, async move |cx| {
            let found = detecting.await;
            let ready = |d: &Detection| matches!(d, Detection::Installed { .. } | Detection::NeedsAuth { .. });
            let agent = found.iter().find(|(id, d)| Some(id) == default.as_ref() && ready(d)).or_else(|| found.iter().find(|(_, d)| ready(d))).map(|(id, _)| id.clone());
            cx.update(|window, cx| match agent {
                Some(agent) => start_session(&view, agent, Some(title), send, window, cx),
                None => {
                    let c = Confirm { title: tr!("fixActions.no_agent_installed").into(), body: Some(tr!("fixActions.install_an_agent_agents_panel").into()), confirm_label: tr!("fixActions.close").into(), primary: true, ..Default::default() };
                    drop(dialog::confirm(c, window, cx));
                }
            })
            .ok();
        })
        .detach();
}

/// Shows the window's conversation panel.
/// The conversation panel of this window in a new window of the project.
pub fn detach_conversation(window: &mut Window, cx: &mut App) {
    let wb = crate::workbench::of_window(window, cx);
    wb.update(cx, |w, cx| w.detach_conversation(window, cx)).ok();
}

pub fn show_conversation(window: &mut Window, cx: &mut App) {
    let wb = crate::workbench::of_window(window, cx);
    wb.update(cx, |w, cx| w.show_agents(Pane::Conversation, window, cx)).ok();
}

/// « Rédiger le message avec un agent » (`commitMessage.ts`): the staged patch to a session; its next answer gets « Utiliser
/// comme message du commit ».
pub fn ask_commit_message(view: &Entity<AgentsView>, window: &mut Window, cx: &mut App) {
    let diff = view.read(cx).project.git_staged_diff();
    let view = view.clone();
    window
        .spawn(cx, async move |cx| {
            let diff = match diff.await {
                Ok(d) => d,
                Err(e) => return drop(cx.update(|window, cx| dialog::fail(e, window, cx))),
            };
            let prompt = vec![ContentBlock::text(format!("{}\n\n```diff\n{diff}\n```", tr!("commitMessage.write_the_commit_message_for")))];
            let weak = view.downgrade();
            cx.update(|window, cx| {
                send_to_agent(
                    &view,
                    prompt,
                    tr!("commitMessage.commit_message").into(),
                    show_conversation,
                    move |id, cx| {
                        weak.update(cx, |v, cx| {
                            // Sent: the answer is what comes after the user's message, already in the conversation or not.
                            let at = v.conversations.get(&id).map_or(-1, |c| c.last_seq);
                            v.commit_asked.insert(id, at);
                            cx.notify();
                        })
                        .ok();
                    },
                    window,
                    cx,
                )
            })
            .ok();
        })
        .detach();
}

/// « Corriger avec l'agent » (`fixActions.ts`): the problems with the code around them, to a session.
pub fn fix_with_agent(view: &Entity<AgentsView>, problems: Vec<(PathBuf, u32, String)>, window: &mut Window, cx: &mut App) {
    if problems.is_empty() {
        return;
    }
    let root = view.read(cx).project.root.clone();
    let prompt = fix_prompt(&problems, &root, &|p| std::fs::read_to_string(p).map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default());
    send_to_agent(view, prompt, tr!("builtin.agents_fix_project_errors").into(), show_conversation, |_, _| {}, window, cx);
}

pub fn rename_session(view: &Entity<AgentsView>, s: &SessionInfo, window: &mut Window, cx: &mut App) {
    let p = Prompt { title: tr!("sessionActions.rename_session").into(), label: Some(tr!("sessionActions.title").into()), initial: s.title.clone(), confirm_label: tr!("sessionActions.rename").into(), ..Default::default() };
    let asked = dialog::prompt(p, window, cx);
    let (project, id) = (view.read(cx).project.clone(), s.id.0.clone());
    window
        .spawn(cx, async move |cx| {
            if let Ok(Some(title)) = asked.await
                && let Err(e) = project.session_rename(id, title)
            {
                cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
            }
        })
        .detach();
}

fn report<T>(f: impl std::future::Future<Output = Result<T, AgentsError>> + 'static, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            if let Err(AgentsError::Message(e)) = f.await {
                cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
            }
        })
        .detach();
}

pub fn stop_session(view: &Entity<AgentsView>, s: &SessionInfo, window: &mut Window, cx: &mut App) {
    report(view.read(cx).project.session_stop(s.id.0.clone()), window, cx);
}

pub fn resume_session(view: &Entity<AgentsView>, s: &SessionInfo, window: &mut Window, cx: &mut App) {
    report(view.read(cx).project.session_resume(s.id.0.clone(), s.agent.clone()), window, cx);
}

pub fn cancel_turn(view: &Entity<AgentsView>, id: &str, window: &mut Window, cx: &mut App) {
    report(view.read(cx).project.session_cancel(id.to_string()), window, cx);
}

pub fn set_mode(view: &Entity<AgentsView>, id: &str, mode: String, window: &mut Window, cx: &mut App) {
    report(view.read(cx).project.session_set_mode(id.to_string(), mode), window, cx);
}

/// « Clore la session »: the files still to review are counted first (conception §4.5).
pub fn close_session(view: &Entity<AgentsView>, s: &SessionInfo, window: &mut Window, cx: &mut App) {
    let n = view.read(cx).files_to_review(&s.id.0);
    let lost = if n > 0 { trn!("sessionActions.lost_one", "sessionActions.lost_other", n) } else { String::new() };
    let c = Confirm { title: tr!("sessionActions.close_session", title = s.title.as_str()), body: Some(format!("{lost}{}", tr!("sessionActions.copy_removed"))), confirm_label: tr!("sessionActions.close_session_2").into(), ..Default::default() };
    let asked = dialog::confirm(c, window, cx);
    let branch = match &s.copy.kind {
        absinthe_agents::workspace::CopyKind::Worktree { branch, .. } => Some(branch.clone().unwrap_or_else(|| tr!("sessionActions.of_the_agent").into())),
        _ => None,
    };
    let (project, id) = (view.read(cx).project.clone(), s.id.0.clone());
    window
        .spawn(cx, async move |cx| {
            if asked.await != Ok(Answer::Yes) {
                return;
            }
            // A worktree's branch is deleted with it unless the agent committed: the user may want it anyway.
            let mut keep = false;
            if let Some(b) = &branch {
                let Ok(asked) = cx.update(|window, cx| {
                    let c = Confirm { title: tr!("sessionActions.keep_the_branch").into(), body: Some(tr!("sessionActions.the_branch_is_deleted_with", value = b.as_str())), confirm_label: tr!("sessionActions.keep_branch").into(), primary: true, ..Default::default() };
                    dialog::confirm(c, window, cx)
                }) else { return };
                keep = asked.await == Ok(Answer::Yes);
            }
            let closed = project.session_close(id, keep).await;
            cx.update(|window, cx| match (closed, &branch) {
                (Ok(true), Some(b)) => {
                    let c = Confirm { title: tr!("sessionActions.branch_kept").into(), body: Some(tr!("sessionActions.the_agent_made_commits_in", value = b.as_str())), confirm_label: tr!("sessionActions.close").into(), primary: true, ..Default::default() };
                    drop(dialog::confirm(c, window, cx));
                }
                (Err(AgentsError::Message(e)), _) => dialog::fail(e, window, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
}

/// « Supprimer l'historique » of a closed session.
pub fn forget_session(view: &Entity<AgentsView>, s: &SessionInfo, window: &mut Window, cx: &mut App) {
    let c = Confirm { title: tr!("sessionActions.delete_the_history_of", title = s.title.as_str()), body: Some(tr!("sessionActions.this_session_s_conversation_is").into()), confirm_label: tr!("sessionActions.delete").into(), ..Default::default() };
    let asked = dialog::confirm(c, window, cx);
    let (project, id) = (view.read(cx).project.clone(), s.id.0.clone());
    window
        .spawn(cx, async move |cx| {
            if asked.await == Ok(Answer::Yes)
                && let Err(e) = project.session_forget(id)
            {
                cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
            }
        })
        .detach();
}

/// « Nouvelle session avec ce contexte »: the same agent, in a new session told what the earlier one said and left.
pub fn continue_in_new(view: &Entity<AgentsView>, s: &SessionInfo, show: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let (project, id, agent, title) = (view.read(cx).project.clone(), s.id.0.clone(), s.agent.clone(), tr!("sessionActions.continued", title = s.title.as_str()));
    let view = view.clone();
    window
        .spawn(cx, async move |cx| {
            let context = match project.session_context(id).await {
                Ok(c) => c,
                Err(AgentsError::Message(e)) => return drop(cx.update(|window, cx| dialog::fail(e, window, cx))),
                Err(_) => return,
            };
            cx.update(|window, cx| {
                let weak = view.downgrade();
                start_session(
                    &view,
                    agent,
                    Some(title),
                    move |id, window, cx| {
                        show(window, cx);
                        window
                            .spawn(cx, async move |cx| {
                                let sent = match wait_ready(&weak, &id, cx).await {
                                    Ok(()) => match weak.read_with(cx, |v, _| v.project.session_prompt(id.clone(), vec![ContentBlock::text(context)])) {
                                        Ok(f) => f.await.map_err(|e| format!("{e:?}")),
                                        Err(e) => Err(e.to_string()),
                                    },
                                    Err(e) => Err(e),
                                };
                                if let Err(e) = sent {
                                    cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
                                }
                            })
                            .detach();
                    },
                    window,
                    cx,
                )
            })
            .ok();
        })
        .detach();
}

/// « Accepter »: every block of these files that is not a conflict (a conflict is never applied as is). A file open in
/// this window changes in its editor (one undoable edit); a closed one through the core's document, saved. What could
/// not be done is shown.
pub fn accept_files(view: &Entity<AgentsView>, session: String, files: Vec<FileSummary>, window: &mut Window, cx: &mut App) {
    let project = view.read(cx).project.clone();
    let wb = crate::workbench::of_window(window, cx);
    let root = project.root.clone();
    window
        .spawn(cx, async move |cx| {
            let mut problems: Vec<String> = files.iter().filter(|f| f.conflicts > 0).map(|f| absinthe_i18n::fill(&trn!("actions.conflicts_to_review_one", "actions.conflicts_to_review_other", f.conflicts), &[("path", f.path.clone())])).collect();
            for f in &files {
                match project.proposal_accept(session.clone(), f.path.clone(), None, false).await {
                    Ok(Some((expect, text))) => {
                        let path = root.join(&f.path);
                        let editor = cx.update(|_, cx| wb.upgrade().and_then(|w| w.read(cx).editor_of(&path))).ok().flatten();
                        if let Some(e) = editor {
                            let done = cx.update(|window, cx| {
                                if e.read(cx).text(cx) != expect {
                                    return false;
                                }
                                e.update(cx, |e, cx| e.set_text(text.clone(), window, cx));
                                true
                            });
                            if !matches!(done, Ok(true)) {
                                problems.push(tr!("actions.changed_meanwhile_not_modified", u = f.path.as_str()));
                            }
                            continue;
                        }
                        let written = match project.open_doc(path).await {
                            Some(Ok(snapshot)) => {
                                project.set_text(snapshot.id, &text);
                                matches!(project.save(snapshot.id).await, Some(Ok(true)))
                            }
                            _ => false,
                        };
                        if !written {
                            problems.push(tr!("actions.not_saved_left_open", u = f.path.as_str()));
                        }
                    }
                    Ok(None) => {}
                    Err(AgentsError::Message(e)) => problems.push(e),
                    Err(_) => {}
                }
            }
            drop(project.proposals_list(session).await);
            if !problems.is_empty() {
                cx.update(|window, cx| {
                    let c = Confirm { title: tr!("actions.proposals_partly_accepted").into(), body: Some(problems.join("\n")), confirm_label: tr!("actions.close").into(), primary: true, ..Default::default() };
                    drop(dialog::confirm(c, window, cx));
                })
                .ok();
            }
        })
        .detach();
}

/// « Rejeter »: nothing changes for the user; these blocks come back only if the agent changes them again.
pub fn reject_files(view: &Entity<AgentsView>, session: String, files: Vec<FileSummary>, window: &mut Window, cx: &mut App) {
    report(view.read(cx).project.proposals_reject(session, files.into_iter().map(|f| f.path).collect()), window, cx);
}

/// The status tag of a file of the changes card (« Nouveau », « Supprimé »…).
pub fn status_tag(s: FileStatus) -> Option<&'static str> {
    Some(match s {
        FileStatus::Created => tr!("changesCard.new"),
        FileStatus::Deleted => tr!("changesCard.deleted"),
        FileStatus::Renamed => tr!("changesCard.renamed"),
        FileStatus::Binary => tr!("changesCard.binary"),
        FileStatus::Modified => return None,
    })
}

/// « Corriger avec l'agent » (`fixWithAgent.ts`): the problems as text, then ±10 numbered lines around each, per
/// file; at most 200 problems and 2 000 lines.
pub fn fix_prompt(problems: &[(PathBuf, u32, String)], root: &Path, lines_of: &dyn Fn(&Path) -> Vec<String>) -> Vec<ContentBlock> {
    const MAX_PROBLEMS: usize = 200;
    const CONTEXT: u32 = 10;
    let sent = &problems[..problems.len().min(MAX_PROBLEMS)];
    let more = problems.len() - sent.len();
    let listed: Vec<String> = sent.iter().map(|(p, line, m)| format!("{}:{}: {m}", relative(p, root), line + 1)).collect();
    let mut budget: u32 = 2000;
    let mut blocks = Vec::new();
    let mut paths: Vec<&PathBuf> = sent.iter().map(|(p, ..)| p).collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        let text = lines_of(path);
        let total = text.len() as u32;
        let mut wins: Vec<(u32, u32)> = Vec::new();
        let mut at: Vec<u32> = sent.iter().filter(|(p, ..)| p == path).map(|(_, l, _)| *l).collect();
        at.sort();
        for n in at {
            let (from, to) = ((n + 1).saturating_sub(CONTEXT).max(1), (n + 1 + CONTEXT).min(total));
            match wins.last_mut() {
                Some(last) if from <= last.1 + 1 => last.1 = last.1.max(to),
                _ => wins.push((from, to)),
            }
        }
        let mut parts = Vec::new();
        for (from, to) in wins {
            let end = to.min(from + budget.saturating_sub(1));
            if end < from || budget == 0 {
                break;
            }
            parts.push((from..=end).map(|i| format!("{i:>4}  {}", text.get(i as usize - 1).map(String::as_str).unwrap_or_default())).collect::<Vec<_>>().join("\n"));
            budget -= end - from + 1;
        }
        if !parts.is_empty() {
            blocks.push(format!("{}\n```\n{}\n```", relative(path, root), parts.join("\n  …\n")));
        }
    }
    let more = if more > 0 { format!("\n{}", trn!("fixWithAgent.more_one", "fixWithAgent.more_other", more)) } else { String::new() };
    let head = tr!("fixWithAgent.fix_these_problems_changing_as", value = listed.join("\n"), value2 = more);
    vec![ContentBlock::text(std::iter::once(head).chain(blocks).collect::<Vec<_>>().join("\n\n"))]
}

#[cfg(test)]
mod tests {
    use super::{fix_prompt, prompt_blocks, Chip};
    use absinthe_agents::acp::types::ContentBlock;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_file_chip_is_a_link_after_the_text() {
        let root = Path::new("C:/p");
        let blocks = prompt_blocks("fais-le", &[Chip::File(root.join("src/a.rs"))], root);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(&blocks[0], ContentBlock::Text(t) if t.text == "fais-le"));
        assert!(matches!(&blocks[1], ContentBlock::ResourceLink(l) if l.name == "src/a.rs"));
        assert_eq!(prompt_blocks("  ", &[], root).len(), 0);
    }

    #[test]
    fn a_commit_message_loses_its_fence() {
        assert_eq!(super::clean_message("```text\nfeat: x\n```"), "feat: x");
        assert_eq!(super::clean_message("  feat: y "), "feat: y");
    }

    #[test]
    fn a_fix_prompt_numbers_the_lines_around_each_problem() {
        let root = PathBuf::from("C:/p");
        let lines: Vec<String> = (1..=40).map(|i| format!("l{i}")).collect();
        let blocks = fix_prompt(&[(root.join("a.rs"), 19, "erreur".into())], &root, &|_| lines.clone());
        let ContentBlock::Text(t) = &blocks[0] else { panic!() };
        assert!(t.text.contains("a.rs:20: erreur"), "{}", t.text);
        assert!(t.text.contains("  10  l10") && t.text.contains("  30  l30") && !t.text.contains("  31  l31"), "{}", t.text);
    }
}
