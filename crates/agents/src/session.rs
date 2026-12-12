//! What the core knows of a session (conception §3): its state, what the dashboard shows, and the entries of its
//! conversation (the agent's events and what the IDE adds: the user's messages, the decisions on permissions).

use std::path::PathBuf;

use absinthe_core::ids::WorkspaceId;
use serde::{Deserialize, Serialize};

use crate::acp::types::{ContentBlock, PermissionOption, SessionModeState, ToolCallUpdate};
use crate::rules::Verdict;
use crate::workspace::CopyKind;
use crate::{RequestId, SessionEvent};

/// Letters, digits and `-`: also a folder name (`<data>/agents/sessions/<id>`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(transparent)]
pub struct SessionId(pub String);

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `Starting → Ready → Running → (Permission) → Ready … → Finished | Interrupted | Error`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SessionState {
    Starting,
    /// Waiting for the user's message. The process may have been stopped (idle, `pid: None`): the next message
    /// relaunches it.
    Ready,
    /// A turn: the tool running, if any.
    Running { tool: Option<String> },
    Permission,
    /// Closed by the user: the copy is gone, the history stays.
    Finished,
    Interrupted { reason: String },
    Error { message: String },
}

impl SessionState {
    pub fn in_turn(&self) -> bool {
        matches!(self, SessionState::Starting | SessionState::Running { .. } | SessionState::Permission)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CopySummary {
    pub root: PathBuf,
    pub kind: CopyKind,
}

/// A permission request waiting for the user, kept by the core: no window owns it (ADR 0002).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PendingPermission {
    pub request: RequestId,
    /// With what the agent announced of the call before.
    pub tool_call: ToolCallUpdate,
    pub options: Vec<PermissionOption>,
    /// « Toujours pour ce projet » can be offered: one simple command, or one path in the copy.
    pub can_always: bool,
    /// The agent offers `allow_once`, the only allowing answer the IDE gives (no `allow_always`: the agent would
    /// remember it in its own configuration). `false`: only « Refuser » can be answered.
    pub allow_once: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: SessionId,
    pub workspace: WorkspaceId,
    pub project: PathBuf,
    /// The agent's id in the agents table.
    pub agent: String,
    pub title: String,
    pub state: SessionState,
    pub copy: CopySummary,
    /// Plan entries completed, and in all.
    pub plan_progress: Option<(usize, usize)>,
    pub pending_permissions: Vec<PendingPermission>,
    pub files_to_review: usize,
    /// Filled by the app from the process tree of `pid` (preflight F35).
    pub memory_bytes: u64,
    /// Milliseconds since the epoch.
    pub created: u64,
    pub last_active: u64,
    /// The agent's process, while it runs.
    pub pid: Option<u32>,
    /// The agent's own id of the session (`session/load`).
    pub agent_session: Option<String>,
    /// The agent announced `loadSession`: « Reprendre », and the idle stop.
    pub resumable: bool,
    pub modes: Option<SessionModeState>,
}

/// What the conversation shows and the journal keeps, in order.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)] // read from and written to the journal one by one
pub enum Entry {
    Event { event: SessionEvent },
    /// The user's message.
    User { blocks: Vec<ContentBlock> },
    /// A permission answered: by a rule (its pattern; `None` with « Jamais » is the refusal of a path outside the
    /// copy) or by the user (`by_user`).
    #[serde(rename_all = "camelCase")]
    Decision { request: RequestId, title: Option<String>, verdict: Verdict, rule: Option<String>, by_user: bool },
    /// What the IDE says in the conversation (files changed on both sides, resumption…).
    Note { text: String },
}
