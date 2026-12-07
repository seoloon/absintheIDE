//! AbsintheIDE AI agents (conception phase 4): the agents table, their detection, the one ACP client that drives
//! every agent, the session copy the agent works in (`workspace`) and what it proposes (`proposals`); the sessions the
//! core owns (`manager`, `session`, `journal`), the IDE's permission rules (`rules`) and the repository's agent
//! configuration to confirm (`repo_config`). Events go out through channels (`SessionSink`, `manager::ManagerSink`),
//! never the core's `EventSink`: `src-tauri` batches them for the windows (preflight F1). No Tauri dependency.

use absinthe_i18n::tr;
pub mod acp;
pub mod adapter;
pub mod detect;
pub mod journal;
pub mod manager;
pub mod mcp;
pub mod proposals;
pub mod repo_config;
pub mod rules;
pub mod session;
pub mod spec;
pub mod trace;
pub mod workspace;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use acp::types::{AvailableCommand, ContentBlock, PermissionOption, PermissionOutcome, PlanEntry, StopReason, ToolCall, ToolCallUpdate};

pub use adapter::{AcpAdapter, AgentAdapter, Env};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where a session's events go.
pub type SessionSink = tokio::sync::mpsc::UnboundedSender<SessionEvent>;

/// The id of a request the agent sent (a JSON-RPC id: number or string), to answer it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(transparent)]
pub struct RequestId(pub Value);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Agent,
    /// The agent's thoughts, shown folded.
    Thought,
}

/// What a session reports (conception §5). Message chunks come one by one: merging them is the reader's job.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum SessionEvent {
    Message { role: Role, blocks: Vec<ContentBlock> },
    ToolCall(ToolCall),
    /// Only the fields that changed.
    ToolCallUpdate(ToolCallUpdate),
    Plan(Vec<PlanEntry>),
    Mode(String),
    Commands(Vec<AvailableCommand>),
    /// Waits for `answer_permission`, with no time limit.
    PermissionRequest { id: RequestId, tool_call: ToolCallUpdate, options: Vec<PermissionOption> },
    Finished(StopReason),
    /// What the agent wrote on stderr, as it comes (« Sortie › Agents »); the manager does not journal it.
    Stderr(String),
    /// The agent's process ended (crash, kill or exit); always the last event.
    Exited { code: Option<i32>, stderr_tail: String },
    /// Whatever the IDE does not read, as received.
    Raw(Value),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentError {
    /// A program or module the launch needs is not there.
    Missing(String),
    Spawn(String),
    Timeout { method: String, secs: u64 },
    /// The agent answered with an error.
    Rpc { code: i64, message: String, data: Option<Value> },
    /// The agent's answer is not ACP as the IDE speaks it.
    Protocol(String),
    NoSession,
    Exited,
    /// A permission answered already (or cancelled): it is answered once.
    NotWaiting,
}

impl AgentError {
    /// ACP's `auth_required`: the agent wants `authenticate` (or the user's own login) first.
    pub fn is_auth_required(&self) -> bool {
        matches!(self, AgentError::Rpc { code: -32000, .. })
    }
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentError::Missing(m) | AgentError::Spawn(m) | AgentError::Protocol(m) => f.write_str(m),
            AgentError::Timeout { method, secs } => write!(f, "{}", tr!("rs.agents.agents.the_agent_did_not_answer", method = method, secs = secs)),
            e @ AgentError::Rpc { message, .. } if e.is_auth_required() => write!(f, "{}", tr!("rs.agents.agents.the_agent_asks_you_to", message = message)),
            AgentError::Rpc { message, code, .. } => write!(f, "{message} (code {code})"),
            AgentError::NoSession => f.write_str(tr!("rs.agents.agents.no_session_open_with_the")),
            AgentError::Exited => f.write_str(tr!("rs.agents.agents.the_agent_process_stopped")),
            AgentError::NotWaiting => f.write_str(tr!("rs.agents.agents.this_request_no_longer_awaits")),
        }
    }
}

impl std::error::Error for AgentError {}

/// A running agent session (conception §5). `&self` everywhere: a permission is answered while `prompt` waits.
pub trait AgentSession: Send + Sync {
    fn prompt(&self, content: Vec<ContentBlock>) -> BoxFuture<'_, Result<StopReason, AgentError>>;
    fn answer_permission(&self, req: RequestId, outcome: PermissionOutcome) -> BoxFuture<'_, Result<(), AgentError>>;
    fn set_mode<'a>(&'a self, mode: &'a str) -> BoxFuture<'a, Result<(), AgentError>>;
    fn cancel(&self) -> BoxFuture<'_, Result<(), AgentError>>;
}
