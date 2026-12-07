//! The ACP client (conception §2.2): starts the agent's process, sends requests, turns its notifications into
//! `SessionEvent`s. The IDE announces neither `fs` nor `terminal`: any such request from the agent is refused.
//! Timeouts: `initialize` 30 s, `session/new` and `session/load` 60 s, none on `session/prompt` nor on a permission.

use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
use tokio::sync::{Mutex, Notify, oneshot};

use super::framing;
use super::types::{
    AuthMethod, ContentBlock, InitializeResult, McpCapabilities, McpServer, PROTOCOL_VERSION, PermissionOutcome, PromptCapabilities,
    PromptResult, RequestPermission, SessionModeState, SessionNotification, SessionResult, SessionUpdate, StopReason,
};
use crate::trace::{Side, Trace};
use crate::{AgentError, AgentSession, BoxFuture, RequestId, Role, SessionEvent, SessionSink};

pub const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(30);
pub const SESSION_TIMEOUT: Duration = Duration::from_secs(60);
pub const SET_MODE_TIMEOUT: Duration = Duration::from_secs(30);
/// Bytes of the agent's stderr kept for `Exited`.
const STDERR_TAIL: usize = 4096;
/// JSON-RPC « method not found ».
const METHOD_NOT_FOUND: i64 = -32601;

/// How to start an agent: what `AgentAdapter::launch` gives.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Added to the IDE's environment, for this process only.
    pub env: Vec<(String, String)>,
    /// Values masked in the protocol trace (API keys of `env`).
    pub secrets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentCaps {
    pub load_session: bool,
    pub prompt_caps: PromptCapabilities,
    pub mcp_caps: McpCapabilities,
    pub auth_methods: Vec<AuthMethod>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewSession {
    pub id: String,
    pub modes: Option<SessionModeState>,
    /// Unstable in ACP: as sent.
    pub models: Option<Value>,
}

type Reply = Result<Value, AgentError>;
/// Requests waiting for their answer: id → (method, waiter).
type Pending = HashMap<u64, (String, oneshot::Sender<Reply>)>;

struct Shared {
    stdin: Mutex<Option<ChildStdin>>,
    /// `None` once the process is gone: no request waits forever.
    pending: StdMutex<Option<Pending>>,
    /// Permission requests not answered yet (answered `cancelled` by `cancel`).
    permissions: StdMutex<Vec<RequestId>>,
    next_id: AtomicU64,
    session: StdMutex<Option<String>>,
    sink: SessionSink,
    trace: Option<Trace>,
    kill: Notify,
}

impl Shared {
    async fn send(&self, msg: Value) -> Result<(), AgentError> {
        let mut stdin = self.stdin.lock().await;
        let w = stdin.as_mut().ok_or(AgentError::Exited)?;
        if let Some(t) = &self.trace {
            t.line(Side::Client, &msg);
        }
        framing::write_message(w, &msg).await.map_err(|_| AgentError::Exited)
    }

    async fn reply_error(&self, id: Value, code: i64, message: String) {
        let _ = self.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})).await;
    }

    fn event(&self, e: SessionEvent) {
        let _ = self.sink.send(e);
    }

    async fn dispatch(&self, msg: Value) {
        let method = msg.get("method").and_then(Value::as_str);
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match (method, msg.get("id").cloned()) {
            (None, Some(id)) => {
                let waiter = id.as_u64().and_then(|n| self.pending.lock().unwrap().as_mut()?.remove(&n));
                let Some((method, waiter)) = waiter else { return self.event(SessionEvent::Raw(msg)) };
                let reply = match msg.get("error") {
                    Some(e) => Err(AgentError::Rpc {
                        code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                        message: e.get("message").and_then(Value::as_str).unwrap_or(tr!("rs.agents.client.agent_error")).to_string(),
                        data: e.get("data").cloned(),
                    }),
                    None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                };
                // Sent here, in the order of the agent's lines: after the turn's updates, before `Exited`.
                if method == "session/prompt"
                    && let Ok(v) = &reply
                    && let Ok(r) = serde_json::from_value::<PromptResult>(v.clone())
                {
                    self.event(SessionEvent::Finished(r.stop_reason));
                }
                let _ = waiter.send(reply);
            }
            (Some("session/request_permission"), Some(id)) => match serde_json::from_value::<RequestPermission>(params) {
                Ok(p) => {
                    let id = RequestId(id);
                    self.permissions.lock().unwrap().push(id.clone());
                    self.event(SessionEvent::PermissionRequest { id, tool_call: p.tool_call, options: p.options });
                }
                // Refused, and shown raw: the user sees that a tool call asked and got no card.
                Err(e) => {
                    self.event(SessionEvent::Raw(msg));
                    self.reply_error(id, -32602, tr!("rs.agents.client.invalid_parameters", e = e)).await;
                }
            },
            // `fs/*`, `terminal/*`…: capabilities the IDE did not announce.
            (Some(m), Some(id)) => self.reply_error(id, METHOD_NOT_FOUND, tr!("rs.agents.client.unsupported_method", m = m)).await,
            (Some("session/update"), None) => match serde_json::from_value::<SessionNotification>(params) {
                Ok(n) => self.event(update_event(n.update)),
                Err(_) => self.event(SessionEvent::Raw(msg)),
            },
            _ => self.event(SessionEvent::Raw(msg)),
        }
    }

    /// The process is gone: every waiting request fails.
    async fn close(&self) {
        *self.stdin.lock().await = None;
        for (_, (_, waiter)) in self.pending.lock().unwrap().take().into_iter().flatten() {
            let _ = waiter.send(Err(AgentError::Exited));
        }
    }
}

fn update_event(u: SessionUpdate) -> SessionEvent {
    let message = |role, c: super::types::ContentChunk| SessionEvent::Message { role, blocks: vec![c.content] };
    match u {
        SessionUpdate::UserMessageChunk(c) => message(Role::User, c),
        SessionUpdate::AgentMessageChunk(c) => message(Role::Agent, c),
        SessionUpdate::AgentThoughtChunk(c) => message(Role::Thought, c),
        SessionUpdate::ToolCall(t) => SessionEvent::ToolCall(t),
        SessionUpdate::ToolCallUpdate(t) => SessionEvent::ToolCallUpdate(t),
        SessionUpdate::Plan(p) => SessionEvent::Plan(p.entries),
        SessionUpdate::AvailableCommandsUpdate(c) => SessionEvent::Commands(c.available_commands),
        SessionUpdate::CurrentModeUpdate(m) => SessionEvent::Mode(m.current_mode_id),
        SessionUpdate::Other(v) => SessionEvent::Raw(v),
    }
}

async fn read_stdout(shared: Arc<Shared>, stdout: ChildStdout) {
    let mut r = BufReader::new(stdout);
    loop {
        let line = match framing::read_line(&mut r).await {
            Ok(Some(line)) => line,
            Ok(None) => return,
            Err(e) => {
                // A line over 64 MiB: the stream can no longer be trusted.
                shared.event(SessionEvent::Raw(json!({"error": e.to_string()})));
                shared.kill.notify_one();
                return;
            }
        };
        match serde_json::from_str::<Value>(&line) {
            Ok(msg) => {
                if let Some(t) = &shared.trace {
                    t.line(Side::Agent, &msg);
                }
                shared.dispatch(msg).await;
            }
            // Text an agent printed on stdout by mistake: shown, not fatal.
            Err(_) => shared.event(SessionEvent::Raw(Value::String(line))),
        }
    }
}

/// Read to the end whatever it is (an agent blocked on a full stderr pipe would hang), passed on and its tail kept.
async fn read_stderr(shared: Arc<Shared>, mut stderr: ChildStderr, tail: Arc<StdMutex<String>>) {
    let mut buf = [0; 4096];
    while let Ok(n @ 1..) = stderr.read(&mut buf).await {
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        let mut t = tail.lock().unwrap();
        t.push_str(&text);
        if t.len() > STDERR_TAIL {
            let cut = t.len() - STDERR_TAIL;
            let cut = (cut..t.len()).find(|&i| t.is_char_boundary(i)).unwrap_or(t.len());
            t.drain(..cut);
        }
        drop(t);
        shared.event(SessionEvent::Stderr(text));
    }
}

/// An agent's process and its ACP connection. Dropping it stops the process (and what it started).
pub struct AcpClient {
    shared: Arc<Shared>,
    pid: Option<u32>,
}

impl Drop for AcpClient {
    fn drop(&mut self) {
        self.shared.kill.notify_one();
    }
}

impl AcpClient {
    /// Starts the agent; its events go to `sink`, ending with `Exited`. Must be called within a tokio runtime.
    pub fn spawn(launch: LaunchSpec, sink: SessionSink) -> Result<AcpClient, AgentError> {
        let mut cmd = absinthe_core::process::command(&launch.program);
        cmd.args(&launch.args)
            .current_dir(&launch.cwd)
            .envs(launch.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| AgentError::Spawn(tr!("rs.agents.client.does_not_start", a0 = launch.program.display(), e = e)))?;
        // Windows: the agent (and the Node, shells and tools it starts) also ends if the IDE crashes or is killed;
        // `kill_on_drop` alone does not work on Tauri's runtime (docs/handoff.md).
        let job = absinthe_core::process::hold(&child);
        let pid = child.id();
        let missing = || AgentError::Spawn(tr!("rs.pipe_missing").into());
        let (stdin, stdout, stderr) = (child.stdin.take().ok_or_else(missing)?, child.stdout.take().ok_or_else(missing)?, child.stderr.take().ok_or_else(missing)?);
        let shared = Arc::new(Shared {
            stdin: Mutex::new(Some(stdin)),
            pending: StdMutex::new(Some(HashMap::new())),
            permissions: StdMutex::new(Vec::new()),
            next_id: AtomicU64::new(1),
            session: StdMutex::new(None),
            sink,
            trace: Trace::from_env(launch.secrets),
            kill: Notify::new(),
        });
        let tail = Arc::new(StdMutex::new(String::new()));
        let reader = tokio::spawn(read_stdout(shared.clone(), stdout));
        let err_reader = tokio::spawn(read_stderr(shared.clone(), stderr, tail.clone()));
        let waiter = shared.clone();
        tokio::spawn(async move {
            let status = tokio::select! {
                s = child.wait() => s.ok(),
                () = waiter.kill.notified() => {
                    let _ = child.start_kill();
                    child.wait().await.ok()
                }
            };
            drop(job);
            // Everything the agent wrote before ending is reported first; a grandchild that kept the pipes open (no
            // job outside Windows) does not hold the end back.
            let _ = tokio::time::timeout(Duration::from_secs(2), reader).await;
            let _ = tokio::time::timeout(Duration::from_secs(2), err_reader).await;
            waiter.close().await;
            let stderr_tail = tail.lock().unwrap().clone();
            waiter.event(SessionEvent::Exited { code: status.and_then(|s| s.code()), stderr_tail });
        });
        Ok(AcpClient { shared, pid })
    }

    /// Stops the process (and, on Windows, what it started): `Exited` follows.
    pub fn kill(&self) {
        self.shared.kill.notify_one();
    }

    /// The agent's process id (memory per session, conception §3).
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn session_id(&self) -> Option<String> {
        self.shared.session.lock().unwrap().clone()
    }

    fn session(&self) -> Result<String, AgentError> {
        self.session_id().ok_or(AgentError::NoSession)
    }

    async fn request(&self, method: &str, params: Value, timeout: Option<Duration>) -> Result<Value, AgentError> {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.shared.pending.lock().unwrap().as_mut().ok_or(AgentError::Exited)?.insert(id, (method.to_string(), tx));
        let forget = || {
            if let Some(p) = self.shared.pending.lock().unwrap().as_mut() {
                p.remove(&id);
            }
        };
        if let Err(e) = self.shared.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await {
            forget();
            return Err(e);
        }
        let reply = match timeout {
            None => rx.await,
            Some(t) => match tokio::time::timeout(t, rx).await {
                Ok(r) => r,
                Err(_) => {
                    forget();
                    return Err(AgentError::Timeout { method: method.into(), secs: t.as_secs() });
                }
            },
        };
        reply.unwrap_or(Err(AgentError::Exited))
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, params: Value, timeout: Option<Duration>) -> Result<T, AgentError> {
        let v = self.request(method, params, timeout).await?;
        serde_json::from_value(v).map_err(|e| AgentError::Protocol(tr!("rs.agents.client.unreadable_answer_to", method = method, e = e)))
    }

    pub async fn initialize(&self) -> Result<AgentCaps, AgentError> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
            "clientInfo": {"name": "absinthe", "title": "AbsintheIDE", "version": env!("CARGO_PKG_VERSION")},
        });
        let r: InitializeResult = self.call("initialize", params, Some(INITIALIZE_TIMEOUT)).await?;
        if r.protocol_version != PROTOCOL_VERSION {
            return Err(AgentError::Protocol(tr!("rs.agents.client.acp_version_not_supported_the", a0 = r.protocol_version, protocol_version = PROTOCOL_VERSION)));
        }
        let c = r.agent_capabilities;
        Ok(AgentCaps { load_session: c.load_session, prompt_caps: c.prompt_capabilities, mcp_caps: c.mcp_capabilities, auth_methods: r.auth_methods })
    }

    /// No time limit: the agent may wait for a login in the browser.
    pub async fn authenticate(&self, method_id: &str) -> Result<(), AgentError> {
        self.request("authenticate", json!({"methodId": method_id}), None).await.map(drop)
    }

    pub async fn new_session(&self, cwd: &Path, mcp: &[McpServer]) -> Result<NewSession, AgentError> {
        let r: SessionResult = self.call("session/new", json!({"cwd": cwd, "mcpServers": mcp}), Some(SESSION_TIMEOUT)).await?;
        let id = r.session_id.ok_or_else(|| AgentError::Protocol(tr!("rs.agents.client.session_new_without_sessionid").into()))?;
        *self.shared.session.lock().unwrap() = Some(id.clone());
        Ok(NewSession { id, modes: r.modes, models: r.models })
    }

    /// Resumes `id` (agents that announce `loadSession`); the history comes back as `session/update`s first.
    pub async fn load_session(&self, id: &str, cwd: &Path, mcp: &[McpServer]) -> Result<NewSession, AgentError> {
        let r: SessionResult = self.call("session/load", json!({"sessionId": id, "cwd": cwd, "mcpServers": mcp}), Some(SESSION_TIMEOUT)).await?;
        *self.shared.session.lock().unwrap() = Some(id.to_string());
        Ok(NewSession { id: id.to_string(), modes: r.modes, models: r.models })
    }

    /// One turn, as long as it takes; `Finished` follows the turn's last event.
    pub async fn prompt(&self, blocks: Vec<ContentBlock>) -> Result<StopReason, AgentError> {
        let r: PromptResult = self.call("session/prompt", json!({"sessionId": self.session()?, "prompt": blocks}), None).await?;
        Ok(r.stop_reason)
    }

    /// Stops the turn: `session/cancel`, then the permissions still waiting are answered `cancelled` (ACP).
    pub async fn cancel(&self) -> Result<(), AgentError> {
        self.shared.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session()?}})).await?;
        let waiting = std::mem::take(&mut *self.shared.permissions.lock().unwrap());
        for id in waiting {
            self.send_answer(id, PermissionOutcome::Cancelled).await?;
        }
        Ok(())
    }

    pub async fn set_mode(&self, mode_id: &str) -> Result<(), AgentError> {
        let params = json!({"sessionId": self.session()?, "modeId": mode_id});
        self.request("session/set_mode", params, Some(SET_MODE_TIMEOUT)).await.map(drop)
    }

    /// Answers a request still waiting, once: a second answer (or one after `cancel`) is `NotWaiting`.
    pub async fn answer_permission(&self, req: RequestId, outcome: PermissionOutcome) -> Result<(), AgentError> {
        let waiting = {
            let mut p = self.shared.permissions.lock().unwrap();
            let before = p.len();
            p.retain(|id| *id != req);
            p.len() < before
        };
        if !waiting {
            return Err(AgentError::NotWaiting);
        }
        self.send_answer(req, outcome).await
    }

    async fn send_answer(&self, req: RequestId, outcome: PermissionOutcome) -> Result<(), AgentError> {
        self.shared.send(json!({"jsonrpc": "2.0", "id": req, "result": {"outcome": outcome}})).await
    }
}

impl AgentSession for AcpClient {
    fn prompt(&self, content: Vec<ContentBlock>) -> BoxFuture<'_, Result<StopReason, AgentError>> {
        Box::pin(AcpClient::prompt(self, content))
    }

    fn answer_permission(&self, req: RequestId, outcome: PermissionOutcome) -> BoxFuture<'_, Result<(), AgentError>> {
        Box::pin(AcpClient::answer_permission(self, req, outcome))
    }

    fn set_mode<'a>(&'a self, mode: &'a str) -> BoxFuture<'a, Result<(), AgentError>> {
        Box::pin(AcpClient::set_mode(self, mode))
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), AgentError>> {
        Box::pin(AcpClient::cancel(self))
    }
}
