//! Core → UI notifications. The app implements `EventSink`; tests use `RecordingSink`.
use std::sync::Mutex;

use serde::Serialize;

use crate::ids::{TermId, WindowId, WorkspaceId};
use crate::terminal::shell::ShellState;

pub trait EventSink: Send + Sync {
    fn to_window(&self, window: &WindowId, ev: CoreEvent);
    fn to_all(&self, ev: CoreEvent);
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CoreEvent {
    /// A language server message for this window's LSP client of `server` (`absinthe_lsp::ServerKey`).
    LspMessage { server: String, message: serde_json::Value },
    /// A language server changed state (status bar, « Sortie »).
    LspStatus { server: String, state: LspState },
    /// New text of a language server's log (« Sortie »), sent at most every 200 ms.
    LspLog { server: String, text: String },
    /// The latest diagnostics of `server` for the file `uri` (LSP `Diagnostic[]`, UTF-16 positions); empty clears them.
    Diagnostics { server: String, uri: String, diagnostics: serde_json::Value },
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
    /// A task of the project (`task`: its id) runs in terminal `term`, or ended; `url`: the local address its output
    /// showed (`http://localhost:1420/`).
    TaskState { workspace: WorkspaceId, task: String, term: TermId, running: bool, url: Option<String> },
    /// A terminal's shell changed state (its integration's marks, or the alternate screen): suggestions are offered
    /// in `input` only.
    TerminalShell { term: TermId, state: ShellState },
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
