//! Core → UI notifications. The Tauri shell implements `EventSink`; tests use `RecordingSink`.
use std::sync::Mutex;

use serde::Serialize;

use crate::ids::{DocId, PanelId, TermId, WindowId, WorkspaceId};
use crate::registry::{DropTarget, PanelInfo};
use crate::settings::{Keybindings, Settings};
use crate::terminal::shell::ShellState;

pub trait EventSink: Send + Sync {
    fn to_window(&self, window: &WindowId, ev: CoreEvent);
    fn to_all(&self, ev: CoreEvent);
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CoreEvent {
    PanelAdded { panel: PanelInfo, drop: Option<DropTarget> },
    PanelRemoved { id: PanelId },
    DocChanged { doc: DocId, version: u64 },
    DocStatus { doc: DocId, dirty: bool, conflict: bool },
    FsChanged { workspace: WorkspaceId, paths: Vec<String> },
    /// Closing this project (`None`: quitting the app) would lose unsaved work or stop running processes: ask the user.
    ConfirmClose { workspace: Option<WorkspaceId>, dirty: Vec<String>, running: Vec<String> },
    /// Settings changed (in any window): every window applies them.
    SettingsChanged { settings: Settings },
    /// `keybindings.json` changed (written by « Réglages › Raccourcis » or by hand): every window applies it; `error`:
    /// why it was ignored.
    KeybindingsChanged { bindings: Keybindings, error: Option<String> },
    /// A language server message for this window's LSP client of `server` (`absinthe_lsp::ServerKey`).
    LspMessage { server: String, message: serde_json::Value },
    /// A language server changed state (status bar, « Sortie »).
    LspStatus { server: String, state: LspState },
    /// New text of a language server's log (« Sortie »), sent at most every 200 ms.
    LspLog { server: String, text: String },
    /// The latest diagnostics of `server` for the file `uri` (LSP `Diagnostic[]`, UTF-16 positions); empty clears them.
    Diagnostics { server: String, uri: String, diagnostics: serde_json::Value },
    /// New output of the project's Cargo run (ANSI colours, LF line ends), for its « Cargo » panels.
    CargoOutput { workspace: WorkspaceId, text: String },
    /// The project's Cargo run started or ended.
    CargoRun { workspace: WorkspaceId, run: CargoRun },
    /// A debugging session of the project started (`parent`: the session whose adapter asked for it, js-debug).
    DebugStarted { workspace: WorkspaceId, session: u64, parent: Option<u64>, name: String },
    /// The debuggee stopped: the DAP `stopped` event's body (`reason`, `threadId`, `allThreadsStopped`…).
    DebugStopped { workspace: WorkspaceId, session: u64, body: serde_json::Value },
    /// The debuggee runs again: the DAP `continued` body (also sent by the core when a `continue` or step succeeds).
    DebugContinued { workspace: WorkspaceId, session: u64, body: serde_json::Value },
    /// Output of the debuggee or the adapter: the DAP `output` body (`category`, `output`…), console of the session.
    /// (Gathered for at most 200 ms: `{ category, output }` pieces in order.)
    DebugOutput { workspace: WorkspaceId, session: u64, items: Vec<serde_json::Value> },
    /// What a session's adapter made of the breakpoints of `path`: its DAP `Breakpoint`s (`verified`, `line`…).
    DebugVerified { workspace: WorkspaceId, session: u64, path: String, breakpoints: serde_json::Value },
    /// The project's breakpoints of `path` changed (added, removed, moved with the text): `[{ line, condition? }]`.
    DebugBreakpoints { workspace: WorkspaceId, path: String, breakpoints: serde_json::Value },
    /// The session ended; `error`: why, when it did not end normally (adapter missing, launch refused, crash).
    DebugTerminated { workspace: WorkspaceId, session: u64, error: Option<String> },
    /// The project's latest Git status (`absinthe_git::status::Status`); `null`: no repository (or no usable git).
    GitStatus { workspace: WorkspaceId, status: serde_json::Value },
    /// A Git write of the project (`git_op` returned `id`) started or ended.
    GitOp { workspace: WorkspaceId, id: u64, state: GitOpState },
    /// New text of the project's Git output (« Sortie › Git »), sent at most every 200 ms.
    GitLog { workspace: WorkspaceId, text: String },
    /// What the project is made of (`absinthe_project::ProjectProfile`), detected again when a manifest changes
    /// (also `.absinthe/run.toml`: the window reads its configurations again).
    ProjectProfile { workspace: WorkspaceId, profile: serde_json::Value },
    /// A task of the project (`task`: its id) runs in terminal `term`, or ended; `url`: the local address its output
    /// showed (`http://localhost:1420/`).
    TaskState { workspace: WorkspaceId, task: String, term: TermId, running: bool, url: Option<String> },
    /// A terminal's shell changed state (its integration's marks, or the alternate screen): suggestions are offered
    /// in `input` only.
    TerminalShell { term: TermId, state: ShellState },
    /// Files found by the window's search `search` since the last event (`absinthe_search::FileMatches[]`), gathered
    /// for 50 ms; `done`: the search ended (`truncated`: at its cap of matches).
    /// `error`: why the search stopped short (sent with `done`).
    SearchResults { search: u64, files: serde_json::Value, done: bool, truncated: bool, error: Option<String> },
    /// The project's dependencies were listed again or checked (`{ sections: absinthe_project::deps::Section[],
    /// checking }`), after « Vérifier les mises à jour » or a change of a manifest or a lockfile.
    DepsUpdated { workspace: WorkspaceId, deps: serde_json::Value },
    /// The Docker engine's state and snapshot changed (`absinthe_docker::watch::DockerView`).
    DockerView { view: serde_json::Value },
    /// New lines of the followed container log, gathered for 50 ms (`absinthe_docker::model::LogLine[]`); `next`: the
    /// sequence number after them.
    DockerLogs { container: String, lines: serde_json::Value, next: u64 },
    /// The saved database connections changed (added, edited, removed): each window lists them again.
    DbChanged,
    /// A step of creating a test database (« Téléchargement de l'image… », « En attente du serveur… »).
    DbProvision { step: String },
    /// An SSH host's link changed: `state` is `connected`, `reconnecting` or `offline` (`message`: why, when it failed).
    SshStatus { alias: String, state: String, message: Option<String> },
    /// A question of an SSH connection (host key, passphrase, password) for the window that connects; answered by `ssh_answer`.
    SshPrompt { id: String, alias: String, prompt: serde_json::Value },
    /// A progress line of `git clone` (the clone `id` the window started).
    CloneProgress { id: String, line: String },
    /// The project's active environment changed: new terminals and tasks start with its variables.
    EnvironmentChanged { workspace: WorkspaceId, name: String },
    /// A SQL console's statement went on (`absinthe` `db::Update`: statement started, columns, rows, state).
    DbQuery { console: String, update: serde_json::Value },
    /// The trusted folders changed (`trust::Trust`): each window asks again whether its project is trusted.
    TrustChanged { trusted: Vec<std::path::PathBuf> },
    /// New entries of an agent session's conversation, gathered for 50 ms (`absinthe_agents::session::Entry`, each
    /// with its journal `seq`). Payloads are JSON: the core cannot name the agents crate's types (preflight F1).
    AgentSession { session: String, events: Vec<serde_json::Value> },
    /// A session's state changed (`absinthe_agents::session::SessionInfo`, `memoryBytes` filled by the shell).
    AgentSessionState { info: serde_json::Value },
    /// « Supprimer l'historique »: the closed session is gone (its journal deleted).
    AgentSessionRemoved { session: String },
    /// What a session proposes now (`absinthe_agents::proposals::FileSummary[]`).
    AgentChanges { session: String, files: serde_json::Value },
    /// The agents of the table as found on this machine: `[id, Detection, latest version or null][]`.
    AgentsDetected { agents: serde_json::Value },
    /// What the agents wrote on stderr since the last event (« Sortie › Agents »), each line naming its session.
    AgentLog { text: String },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitOpState {
    Running,
    Done,
    /// `error`: an `absinthe_git::GitError` (its `kind` tells the banner what to offer).
    Failed { error: serde_json::Value },
}

/// A `cargo build | check | clippy` of a project. `id` grows with each run: a new one empties the panels.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CargoRun {
    pub id: u64,
    /// `cargo build`, `cargo clippy`…
    pub command: String,
    /// `None` while it runs; then whether it succeeded (`false` also when stopped).
    pub success: Option<bool>,
    pub errors: u32,
    pub warnings: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LspState {
    Starting,
    /// `busy`: working (a `$/progress` under way, or not `quiescent` for rust-analyzer).
    Running { busy: bool },
    /// Crashed after it ran; relaunched (attempt 1..=3).
    Restarting { attempt: u32 },
    /// Will not be relaunched by itself: `install` is the command to propose when it is missing.
    Failed { message: String, install: Option<String> },
    /// Stopped after staying idle; starts again with the next document.
    Stopped,
    /// Not started: the project is not trusted and the server would run its code (ESLint, Tailwind).
    Restricted,
}

/// Test double: records every event with its target window (`None` = all windows).
#[derive(Default)]
pub struct RecordingSink(pub Mutex<Vec<(Option<WindowId>, CoreEvent)>>);

impl EventSink for RecordingSink {
    fn to_window(&self, window: &WindowId, ev: CoreEvent) {
        self.0.lock().unwrap().push((Some(window.clone()), ev));
    }
    fn to_all(&self, ev: CoreEvent) {
        self.0.lock().unwrap().push((None, ev));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_events_serialize_with_kind() {
        let view = serde_json::json!({ "state": { "kind": "stopped", "app": null }, "snapshot": null });
        let ev = CoreEvent::DockerView { view: view.clone() };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "dockerView", "view": view }));
        let ev = CoreEvent::DockerLogs { container: "a1".into(), lines: serde_json::json!([]), next: 3 };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "dockerLogs", "container": "a1", "lines": [], "next": 3 }));
    }

    #[test]
    fn git_status_serializes_with_kind() {
        let status = serde_json::json!({ "branch": "main", "state": { "kind": "rebasing", "step": 2, "total": 5 } });
        let ev = CoreEvent::GitStatus { workspace: WorkspaceId(3), status: status.clone() };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "gitStatus", "workspace": 3, "status": status }));
        let none = CoreEvent::GitStatus { workspace: WorkspaceId(3), status: serde_json::Value::Null };
        assert_eq!(serde_json::to_value(none).unwrap()["status"], serde_json::Value::Null, "no repository");
        let error = serde_json::json!({ "kind": "noUpstream" });
        let ev = CoreEvent::GitOp { workspace: WorkspaceId(3), id: 7, state: GitOpState::Failed { error: error.clone() } };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "gitOp", "workspace": 3, "id": 7, "state": { "kind": "failed", "error": error } }));
        let ev = CoreEvent::GitOp { workspace: WorkspaceId(3), id: 8, state: GitOpState::Running };
        assert_eq!(serde_json::to_value(ev).unwrap()["state"], serde_json::json!({ "kind": "running" }));
    }

    #[test]
    fn agent_events_serialize_with_kind() {
        let entry = serde_json::json!({ "seq": 4, "type": "event", "event": { "kind": "message", "data": { "role": "agent", "blocks": [] } } });
        let ev = CoreEvent::AgentSession { session: "s1-0".into(), events: vec![entry.clone()] };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "agentSession", "session": "s1-0", "events": [entry] }));
        let info = serde_json::json!({ "id": "s1-0", "state": { "state": "ready" }, "memoryBytes": 0 });
        let ev = CoreEvent::AgentSessionState { info: info.clone() };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "agentSessionState", "info": info }));
        let files = serde_json::json!([{ "path": "src/a.rs", "status": "modified", "added": 2, "removed": 1, "conflicts": 0 }]);
        let ev = CoreEvent::AgentChanges { session: "s1-0".into(), files: files.clone() };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "agentChanges", "session": "s1-0", "files": files }));
        let agents = serde_json::json!([["claude-code", { "kind": "missing" }, null]]);
        let ev = CoreEvent::AgentsDetected { agents: agents.clone() };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "agentsDetected", "agents": agents }));
        let ev = CoreEvent::AgentLog { text: "[Docking] erreur".into() };
        assert_eq!(serde_json::to_value(ev).unwrap(), serde_json::json!({ "type": "agentLog", "text": "[Docking] erreur" }));
    }

    #[test]
    fn task_state_serializes_flat() {
        let ev = CoreEvent::TaskState { workspace: WorkspaceId(2), task: "npm:ui:dev".into(), term: TermId(4), running: true, url: Some("http://localhost:5173/".into()) };
        assert_eq!(
            serde_json::to_value(ev).unwrap(),
            serde_json::json!({ "type": "taskState", "workspace": 2, "task": "npm:ui:dev", "term": 4, "running": true, "url": "http://localhost:5173/" })
        );
    }

    #[test]
    fn lsp_status_serializes_with_kind() {
        let ev = CoreEvent::LspStatus { server: "rust-analyzer@/p".into(), state: LspState::Failed { message: "absent".into(), install: Some("rustup component add rust-analyzer".into()) } };
        assert_eq!(
            serde_json::to_value(ev).unwrap(),
            serde_json::json!({ "type": "lspStatus", "server": "rust-analyzer@/p", "state": { "kind": "failed", "message": "absent", "install": "rustup component add rust-analyzer" } })
        );
    }
}
