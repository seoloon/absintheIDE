//! Debugging sessions owned by the core (conception §9), like terminals and language servers: one tokio task per
//! session runs its adapter connection — `initialize` → `launch` / `attach` → `setBreakpoints` → `configurationDone` —
//! and sends its events to every window (`CoreEvent::Debug*`; the project's windows show them). Windows only ask
//! (`Dap::request`): one that closes or reloads loses its pending answers, never the session. `Dap` methods post to
//! the session's task; they never block.

use absinthe_i18n::tr;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::ids::WorkspaceId;
use absinthe_lsp::framing::{read_message, write_message};
use absinthe_lsp::process::{Launcher, Process};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::breakpoints::{Breakpoint, Breakpoints};
use crate::launch::Request;

const GRACE: Duration = Duration::from_secs(2);
/// A TCP adapter (js-debug) has this long to listen on its port.
const CONNECT: Duration = Duration::from_secs(10);
const OUTPUT_CAP: usize = 256 * 1024;
/// A program that prints in a loop would flood the windows: its output leaves at most this often (as `LspLog`).
const OUTPUT_BATCH: Duration = Duration::from_millis(200);
/// The end of an adapter's stderr, to explain why it stopped.
const STDERR_CAP: usize = 2048;

/// What windows may ask a session (`initialize`, `launch`, `setBreakpoints`… are the core's).
/// `source`: the text of a frame without a file (js-debug's `sourceReference`: Node's internals, `eval`).
pub const REQUESTS: [&str; 12] = ["threads", "stackTrace", "scopes", "variables", "evaluate", "source", "continue", "next", "stepIn", "stepOut", "pause", "disconnect"];
/// Requests after which the debuggee runs again: the core says so (`DebugContinued`), as adapters need not.
const RESUMING: [&str; 4] = ["continue", "next", "stepIn", "stepOut"];
fn ended() -> &'static str {
    tr!("rs.dap.session.the_debug_session_is_over")
}

/// How to start a debug adapter (`launch::adapter`).
#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    /// DAP `adapterID`: the configuration's type.
    pub id: String,
    pub program: String,
    /// `{port}` is replaced by the port it must listen on (`tcp`).
    pub args: Vec<String>,
    /// Listens on a local port (js-debug) rather than talking on stdin / stdout; its child sessions
    /// (`startDebugging`) connect to the same port.
    pub tcp: bool,
    /// A plugin's adapter: the files whose breakpoints it takes (every file when empty, and for the IDE's own).
    pub extensions: Vec<String>,
}

pub struct Start {
    pub workspace: WorkspaceId,
    pub name: String,
    /// Where the adapter runs: the project root.
    pub cwd: PathBuf,
    pub adapter: Adapter,
    pub request: Request,
    /// The `launch` / `attach` arguments (`launch::arguments`).
    pub arguments: Value,
    /// The project's breakpoints when it starts; later changes come through `Dap::set_breakpoints`.
    pub breakpoints: Breakpoints,
}

/// A session as a window that opens later finds it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: u64,
    pub parent: Option<u64>,
    pub workspace: WorkspaceId,
    pub name: String,
    /// The last `stopped` body, while the debuggee is stopped.
    pub stopped: Option<Value>,
    /// The debug console so far (last 256 KiB).
    pub output: String,
    /// What the adapter made of the breakpoints, by file: its DAP `Breakpoint`s (`verified`, `line`, `message`…).
    pub breakpoints: BTreeMap<PathBuf, Vec<Value>>,
}

enum Cmd {
    Request { command: String, arguments: Value, reply: oneshot::Sender<Result<Value, String>> },
    Breakpoints { path: PathBuf, list: Vec<Breakpoint> },
    Stop(Option<oneshot::Sender<()>>),
    /// The output gathered for `OUTPUT_BATCH` leaves.
    Flush,
    /// What the program printed on the adapter's own stdout / stderr (category, text).
    Program(&'static str, String),
    // From the connection's reader.
    FromAdapter(Value),
    Exited(Option<String>),
}

struct Handle {
    tx: mpsc::UnboundedSender<Cmd>,
    info: Arc<Mutex<SessionInfo>>,
}

/// A TCP adapter's port and process: alive as long as one of its sessions is.
struct Server {
    port: u16,
    _process: Mutex<Box<dyn Send>>,
}

struct Shared {
    sink: Arc<dyn EventSink>,
    launcher: Arc<dyn Launcher>,
    sessions: Mutex<HashMap<u64, Handle>>,
    last_id: AtomicU64,
}

#[derive(Clone)]
pub struct Dap(Arc<Shared>);

impl Dap {
    /// `launcher`: `absinthe_lsp::process::LocalLauncher` (no console window, ends with the IDE on Windows).
    pub fn new(sink: Arc<dyn EventSink>, launcher: Arc<dyn Launcher>) -> Self {
        Dap(Arc::new(Shared { sink, launcher, sessions: Mutex::default(), last_id: AtomicU64::new(0) }))
    }

    /// Starts a session (needs a tokio runtime): its id. It ends with `DebugTerminated`, with the reason if it failed.
    pub fn start(&self, start: Start) -> u64 {
        self.spawn(start, None, None)
    }

    fn spawn(&self, start: Start, parent: Option<u64>, server: Option<Arc<Server>>) -> u64 {
        let id = self.0.last_id.fetch_add(1, Ordering::SeqCst) + 1;
        let info = Arc::new(Mutex::new(SessionInfo { id, parent, workspace: start.workspace, name: start.name.clone(), stopped: None, output: String::new(), breakpoints: BTreeMap::new() }));
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.sessions.lock().unwrap().insert(id, Handle { tx: tx.clone(), info: info.clone() });
        self.0.sink.to_all(CoreEvent::DebugStarted { workspace: start.workspace, session: id, parent, name: start.name.clone() });
        let actor = Actor {
            dap: self.clone(),
            id,
            info,
            tx,
            rx,
            start,
            server,
            stdin: None,
            guard: None,
            stderr: Arc::default(),
            seq: 0,
            pending: HashMap::new(),
            capabilities: None,
            configured: false,
            done_pending: false,
            children: Vec::new(),
            batch: Vec::new(),
        };
        tokio::spawn(actor.run());
        id
    }

    fn post(&self, session: u64, cmd: Cmd) -> bool {
        self.0.sessions.lock().unwrap().get(&session).is_some_and(|h| h.tx.send(cmd).is_ok())
    }

    /// A window's request (one of `REQUESTS`) to `session`: the adapter's response body, or its error message.
    /// Dropping the future (the window closed) leaves the session as it is.
    pub async fn request(&self, session: u64, command: &str, arguments: Value) -> Result<Value, String> {
        if !REQUESTS.contains(&command) {
            return Err(tr!("rs.dap.session.debug_request_refused", command = command));
        }
        // The session's end, not a message to pass on: the adapter would leave and the session look crashed.
        if command == "disconnect" {
            return if self.post(session, Cmd::Stop(None)) { Ok(Value::Null) } else { Err(ended().into()) };
        }
        let (reply, answer) = oneshot::channel();
        if !self.post(session, Cmd::Request { command: command.to_string(), arguments, reply }) {
            return Err(ended().into());
        }
        answer.await.unwrap_or_else(|_| Err(ended().into()))
    }

    /// The project's breakpoints of `path` changed (`Breakpoints::set`, `toggle`, `shift`): every session of the
    /// project gets them.
    pub fn set_breakpoints(&self, workspace: WorkspaceId, path: &Path, list: &[Breakpoint]) {
        for h in self.0.sessions.lock().unwrap().values() {
            if h.info.lock().unwrap().workspace == workspace {
                let _ = h.tx.send(Cmd::Breakpoints { path: path.to_path_buf(), list: list.to_vec() });
            }
        }
    }

    /// Every running session, oldest first.
    pub fn sessions(&self) -> Vec<SessionInfo> {
        let mut all: Vec<SessionInfo> = self.0.sessions.lock().unwrap().values().map(|h| h.info.lock().unwrap().clone()).collect();
        all.sort_by_key(|s| s.id);
        all
    }

    /// « Arrêter » (`Maj+F5`): `disconnect` (which ends a launched debuggee), then the adapter is killed, within 2 s.
    pub fn stop(&self, session: u64) {
        self.post(session, Cmd::Stop(None));
    }

    /// The project closed: its sessions stop.
    pub fn stop_project(&self, workspace: WorkspaceId) {
        for h in self.0.sessions.lock().unwrap().values() {
            if h.info.lock().unwrap().workspace == workspace {
                let _ = h.tx.send(Cmd::Stop(None));
            }
        }
    }

    /// Quitting: every session stops (at most 4 s).
    pub async fn stop_all(&self) {
        let acks: Vec<_> = self
            .0
            .sessions
            .lock()
            .unwrap()
            .values()
            .filter_map(|h| {
                let (ack, done) = oneshot::channel();
                h.tx.send(Cmd::Stop(Some(ack))).is_ok().then_some(done)
            })
            .collect();
        for done in acks {
            let _ = tokio::time::timeout(GRACE * 2, done).await;
        }
    }
}

enum Pending {
    Window { command: String, thread: Option<Value>, reply: oneshot::Sender<Result<Value, String>> },
    Initialize,
    /// `launch` or `attach`.
    Start,
    /// The file, and the lines asked for in order (the answer is 1:1 with them).
    Breakpoints(PathBuf, Vec<u32>),
    Other,
}

struct Actor {
    dap: Dap,
    id: u64,
    info: Arc<Mutex<SessionInfo>>,
    tx: mpsc::UnboundedSender<Cmd>,
    rx: mpsc::UnboundedReceiver<Cmd>,
    start: Start,
    server: Option<Arc<Server>>,
    stdin: Option<Box<dyn AsyncWrite + Send + Unpin>>,
    guard: Option<Box<dyn Send>>,
    stderr: Arc<Mutex<String>>,
    seq: i64,
    pending: HashMap<i64, Pending>,
    /// The `initialize` response's body, once it came.
    capabilities: Option<Value>,
    /// The adapter sent `initialized`: breakpoints go to it at once.
    configured: bool,
    /// `initialized` came before the `initialize` response: `configurationDone` waits for the capabilities.
    done_pending: bool,
    children: Vec<u64>,
    /// Output not yet sent to the windows (`OUTPUT_BATCH`).
    batch: Vec<Value>,
}

fn push_capped(text: &mut String, more: &str, cap: usize) {
    text.push_str(more);
    if text.len() > cap {
        let mut cut = text.len() - cap;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text.drain(..cut);
    }
}

/// Reads `r` to its end, keeping its last words in `tail` (it must be read: a full pipe would block the adapter).
/// Ends when `r` does (the process exited, for its stdout).
/// `console`: also the session's console, as that category (the program's own output, when it shares the adapter's).
// shortcut: a UTF-8 character cut between two reads shows as « � »; decode across reads if users see it.
fn drain(mut r: Box<dyn AsyncRead + Send + Unpin>, tail: Arc<Mutex<String>>, console: Option<(mpsc::UnboundedSender<Cmd>, &'static str)>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut buf = vec![0; 4096];
        while let Ok(n @ 1..) = r.read(&mut buf).await {
            let text = String::from_utf8_lossy(&buf[..n]);
            // The tail explains an adapter's failure: its stderr, not the program's output.
            if console.as_ref().is_none_or(|(_, category)| *category == "stderr") {
                push_capped(&mut tail.lock().unwrap(), &text, STDERR_CAP);
            }
            if let Some((tx, category)) = &console {
                let _ = tx.send(Cmd::Program(category, text.into_owned()));
            }
        }
    })
}

// shortcut: the port is free when asked, and could be taken before the adapter listens on it; a failed start says so.
fn free_port() -> io::Result<u16> {
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

/// `exited`: the adapter process's output ended (it is gone: no point waiting for it to listen).
async fn connect_tcp(port: u16, exited: Option<&tokio::task::JoinHandle<()>>) -> Result<TcpStream, String> {
    let deadline = Instant::now() + CONNECT;
    loop {
        match TcpStream::connect(("127.0.0.1", port)).await {
            Ok(s) => return Ok(s),
            Err(_) if exited.is_some_and(|h| h.is_finished()) => return Err(tr!("rs.dap.session.the_debug_adapter_stopped_before").into()),
            Err(e) if Instant::now() >= deadline => return Err(tr!("rs.dap.session.the_debug_adapter_is_not", port = port, e = e)),
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

impl Actor {
    fn emit(&self, ev: CoreEvent) {
        self.dap.0.sink.to_all(ev);
    }

    fn launch(&self, args: &[String]) -> Result<Process, String> {
        let program = &self.start.adapter.program;
        self.dap.0.launcher.launch(program, args, &self.start.cwd, &Default::default()).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => tr!("rs.dap.session.was_not_found_the_debug", program = program),
            _ => tr!("rs.dap.session.could_not_start", program = program, e = e),
        })
    }

    /// The adapter's connection: its own process (stdio), or a connection to its port (tcp; the first session of
    /// the adapter starts it).
    async fn connect(&mut self) -> Result<(), String> {
        let p = if !self.start.adapter.tcp {
            self.launch(&self.start.adapter.args)?
        } else {
            let (server, exited) = match self.server.clone() {
                Some(s) => (s, None),
                None => {
                    let port = free_port().map_err(|e| tr!("rs.dap.session.no_free_port", e = e))?;
                    let args: Vec<String> = self.start.adapter.args.iter().map(|a| a.replace("{port}", &port.to_string())).collect();
                    let p = self.launch(&args)?;
                    // codelldb's program writes where codelldb does (js-debug's process only says it listens).
                    let program = |category| (self.start.adapter.id == "lldb").then(|| (self.tx.clone(), category));
                    let exited = drain(p.stdout, self.stderr.clone(), program("stdout"));
                    drain(p.stderr, self.stderr.clone(), program("stderr"));
                    let s = Arc::new(Server { port, _process: Mutex::new(Box::new((p.guard, p.stdin))) });
                    self.server = Some(s.clone());
                    (s, Some(exited))
                }
            };
            let stream = connect_tcp(server.port, exited.as_ref()).await.map_err(|e| format!("{e}\n{}", self.stderr.lock().unwrap().trim()))?;
            let (r, w) = stream.into_split();
            Process { stdin: Box::new(w), stdout: Box::new(r), stderr: Box::new(tokio::io::empty()), guard: Box::new(()), pid: None }
        };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let mut out = BufReader::new(p.stdout);
            let error = loop {
                match read_message(&mut out).await {
                    Ok(Some(msg)) => {
                        if tx.send(Cmd::FromAdapter(msg)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => break None,
                    Err(e) => break Some(e.to_string()),
                }
            };
            let _ = tx.send(Cmd::Exited(error));
        });
        drain(p.stderr, self.stderr.clone(), None);
        self.stdin = Some(p.stdin);
        self.guard = Some(p.guard);
        Ok(())
    }

    async fn write(&mut self, msg: &Value) {
        // A write error means the adapter is gone: its reader reports the exit.
        if let Some(stdin) = self.stdin.as_mut() {
            let _ = write_message(stdin, msg).await;
        }
    }

    async fn send(&mut self, command: &str, arguments: Value, pending: Pending) -> i64 {
        self.seq += 1;
        let seq = self.seq;
        self.pending.insert(seq, pending);
        self.write(&json!({ "seq": seq, "type": "request", "command": command, "arguments": arguments })).await;
        seq
    }

    /// Only to an adapter of the file's language (`launch::debugs`).
    async fn send_breakpoints(&mut self, path: &Path) {
        if !crate::launch::debugs(&self.start.adapter.id, path) || !crate::launch::takes(&self.start.adapter.extensions, path) {
            return;
        }
        let lines: Vec<u32> = self.start.breakpoints.of(path).iter().map(|b| b.line).collect();
        let breakpoints: Vec<Value> = self
            .start
            .breakpoints
            .of(path)
            .iter()
            .map(|b| match &b.condition {
                Some(c) => json!({ "line": b.line, "condition": c }),
                None => json!({ "line": b.line }),
            })
            .collect();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        self.send("setBreakpoints", json!({ "source": { "name": name, "path": path }, "breakpoints": breakpoints }), Pending::Breakpoints(path.to_path_buf(), lines)).await;
    }

    /// What the adapter made of `path`'s breakpoints (verified or not, moved), for the gutters.
    fn verified(&self, path: &Path, list: Vec<Value>) {
        self.info.lock().unwrap().breakpoints.insert(path.to_path_buf(), list.clone());
        self.emit(CoreEvent::DebugVerified { workspace: self.start.workspace, session: self.id, path: path.display().to_string(), breakpoints: Value::Array(list) });
    }

    /// A `breakpoint` event: the adapter changed its mind about one (js-debug verifies them as scripts load, at times
    /// in a child session that never listed them: then its `source.path` says where it is).
    // shortcut: `removed` is ignored (the next `setBreakpoints` answer replaces the file's list anyway).
    fn breakpoint_changed(&self, body: &Value) {
        let bp = &body["breakpoint"];
        if !(body["reason"] == "changed" || body["reason"] == "new") || bp["id"].is_null() {
            return;
        }
        let found = {
            let info = self.info.lock().unwrap();
            let known = info.breakpoints.iter().find_map(|(path, list)| {
                let i = list.iter().position(|b| b["id"] == bp["id"])?;
                let mut list = list.clone();
                if let (Some(old), Some(new)) = (list[i].as_object_mut(), bp.as_object()) {
                    old.extend(new.clone());
                }
                Some((path.clone(), list))
            });
            known.or_else(|| {
                let path = PathBuf::from(bp.pointer("/source/path")?.as_str()?);
                let mut list = info.breakpoints.get(&path).cloned().unwrap_or_default();
                list.push(bp.clone());
                Some((path, list))
            })
        };
        if let Some((path, list)) = found {
            self.verified(&path, list);
        }
    }

    async fn configuration_done(&mut self) {
        if self.capabilities.as_ref().is_some_and(|c| c["supportsConfigurationDoneRequest"] == true) {
            self.send("configurationDone", json!({}), Pending::Other).await;
        }
    }

    fn continued(&self, body: Value) {
        self.info.lock().unwrap().stopped = None;
        self.emit(CoreEvent::DebugContinued { workspace: self.start.workspace, session: self.id, body });
    }

    /// Kept at once (a window that opens finds it), sent to the windows within `OUTPUT_BATCH`.
    fn output(&mut self, body: Value) {
        push_capped(&mut self.info.lock().unwrap().output, body["output"].as_str().unwrap_or_default(), OUTPUT_CAP);
        if self.batch.is_empty() {
            let tx = self.tx.clone();
            tokio::spawn(async move {
                tokio::time::sleep(OUTPUT_BATCH).await;
                let _ = tx.send(Cmd::Flush);
            });
        }
        // Consecutive output of one category travels as one piece.
        match self.batch.last_mut() {
            Some(last) if last["category"] == body["category"] => {
                let text = format!("{}{}", last["output"].as_str().unwrap_or_default(), body["output"].as_str().unwrap_or_default());
                last["output"] = text.into();
            }
            _ => self.batch.push(json!({ "category": body["category"], "output": body["output"] })),
        }
    }

    fn flush(&mut self) {
        if !self.batch.is_empty() {
            let items = std::mem::take(&mut self.batch);
            self.emit(CoreEvent::DebugOutput { workspace: self.start.workspace, session: self.id, items });
        }
    }

    /// A session the adapter asked for (js-debug: the program itself, under its launcher), in the same project.
    fn child(&mut self, request: Request, arguments: Value) {
        let start = Start {
            workspace: self.start.workspace,
            name: arguments["name"].as_str().map_or_else(|| self.start.name.clone(), str::to_string),
            cwd: self.start.cwd.clone(),
            adapter: self.start.adapter.clone(),
            request,
            arguments,
            breakpoints: self.start.breakpoints.clone(),
        };
        let id = self.dap.spawn(start, Some(self.id), self.server.clone());
        self.children.push(id);
    }

    /// `Err`: the session ends (`Some`: why, when it failed).
    async fn on_message(&mut self, msg: Value) -> Result<(), Option<String>> {
        match msg["type"].as_str() {
            Some("response") => {
                let Some(pending) = msg["request_seq"].as_i64().and_then(|s| self.pending.remove(&s)) else { return Ok(()) };
                let error = || msg.pointer("/body/error/format").or(msg.get("message")).and_then(Value::as_str).unwrap_or(tr!("rs.dap.session.failed_without_a_message")).to_string();
                let ok = msg["success"] == true;
                match pending {
                    Pending::Initialize if !ok => return Err(Some(tr!("rs.dap.session.the_debug_adapter_refused_initialization", a0 = error()))),
                    Pending::Initialize => {
                        self.capabilities = Some(msg["body"].clone());
                        let command = if self.start.request == Request::Attach { "attach" } else { "launch" };
                        let arguments = self.start.arguments.clone();
                        self.send(command, arguments, Pending::Start).await;
                        if std::mem::take(&mut self.done_pending) {
                            self.configuration_done().await;
                        }
                    }
                    Pending::Breakpoints(path, lines) if ok => {
                        let mut list = msg.pointer("/body/breakpoints").and_then(Value::as_array).cloned().unwrap_or_default();
                        // `requested`: the line it answers for, as the adapter may move it (a blank line) or omit `line`.
                        for (b, line) in list.iter_mut().zip(lines) {
                            if let Some(b) = b.as_object_mut() {
                                b.insert("requested".into(), line.into());
                            }
                        }
                        self.verified(&path, list);
                    }
                    Pending::Start if !ok => return Err(Some(tr!("rs.dap.session.the_debug_adapter_refused_to", a0 = error()))),
                    Pending::Window { command, thread, reply } => {
                        if ok && RESUMING.contains(&command.as_str()) {
                            let all = msg.pointer("/body/allThreadsContinued").cloned().unwrap_or(Value::Bool(true));
                            self.continued(json!({ "threadId": thread, "allThreadsContinued": all }));
                        }
                        let _ = reply.send(if ok { Ok(msg.get("body").cloned().unwrap_or(Value::Null)) } else { Err(error()) });
                    }
                    Pending::Start | Pending::Breakpoints(..) | Pending::Other => {}
                }
            }
            Some("event") => {
                let body = msg.get("body").cloned().unwrap_or(Value::Null);
                match msg["event"].as_str().unwrap_or_default() {
                    "initialized" => {
                        self.configured = true;
                        let paths: Vec<PathBuf> = self.start.breakpoints.files().map(|(p, _)| p.to_path_buf()).collect();
                        for path in paths {
                            self.send_breakpoints(&path).await;
                        }
                        // Spec-legal: `initialized` before the `initialize` response, whose capabilities say whether
                        // `configurationDone` is wanted.
                        if self.capabilities.is_some() {
                            self.configuration_done().await;
                        } else {
                            self.done_pending = true;
                        }
                    }
                    "breakpoint" => self.breakpoint_changed(&body),
                    "stopped" => {
                        self.info.lock().unwrap().stopped = Some(body.clone());
                        self.emit(CoreEvent::DebugStopped { workspace: self.start.workspace, session: self.id, body });
                    }
                    "continued" => self.continued(body),
                    "output" if body["category"] != "telemetry" => self.output(body),
                    "exited" => self.output(json!({ "category": "console", "output": tr!("rs.dap.session.the_program_ended_code", a0 = body["exitCode"]) })),
                    "terminated" => return Err(None),
                    _ => {}
                }
            }
            // The adapter's own requests: `startDebugging` (js-debug); anything else (`runInTerminal`) is refused.
            Some("request") => {
                let command = msg["command"].as_str().unwrap_or_default().to_string();
                let success = command == "startDebugging";
                if success {
                    let request = if msg.pointer("/arguments/request") == Some(&json!("attach")) { Request::Attach } else { Request::Launch };
                    self.child(request, msg.pointer("/arguments/configuration").cloned().unwrap_or_else(|| json!({})));
                }
                self.seq += 1;
                let mut response = json!({ "seq": self.seq, "type": "response", "request_seq": msg["seq"], "success": success, "command": command });
                if !success {
                    response["message"] = tr!("rs.dap.session.is_not_supported_by_absintheide", command = command).into();
                }
                self.write(&response).await;
            }
            _ => {}
        }
        Ok(())
    }

    /// `disconnect`, then at most 2 s for the adapter to answer or leave.
    async fn disconnect(&mut self) {
        if self.stdin.is_none() {
            return;
        }
        let terminate = self.start.request == Request::Launch;
        let seq = self.send("disconnect", json!({ "terminateDebuggee": terminate }), Pending::Other).await;
        let _ = tokio::time::timeout(GRACE, async {
            while let Some(cmd) = self.rx.recv().await {
                match cmd {
                    Cmd::FromAdapter(m) if m["type"] == "response" && m["request_seq"] == seq => return,
                    Cmd::Exited(_) => return,
                    Cmd::Request { reply, .. } => drop(reply.send(Err(ended().into()))),
                    // The program's last words, printed as it ends.
                    Cmd::Program(category, output) => self.output(json!({ "category": category, "output": output })),
                    Cmd::FromAdapter(m) if m["event"] == "output" && m["body"]["category"] != "telemetry" => self.output(m["body"].clone()),
                    _ => {}
                }
            }
        })
        .await;
    }

    fn end(&mut self, error: Option<String>) {
        self.flush();
        self.stdin = None;
        self.guard = None;
        self.server = None;
        for (_, p) in self.pending.drain() {
            if let Pending::Window { reply, .. } = p {
                let _ = reply.send(Err(ended().into()));
            }
        }
        self.dap.0.sessions.lock().unwrap().remove(&self.id);
        for child in &self.children {
            self.dap.stop(*child);
        }
        self.emit(CoreEvent::DebugTerminated { workspace: self.start.workspace, session: self.id, error });
    }

    async fn run(mut self) {
        // Connecting may wait up to 10 s for a TCP adapter: « Arrêter » (or quitting) must not wait with it. What else
        // arrives meanwhile is handled once connected.
        let (_, closed) = mpsc::unbounded_channel();
        let mut rx = std::mem::replace(&mut self.rx, closed);
        let mut early = Vec::new();
        let connected = {
            let connect = self.connect();
            tokio::pin!(connect);
            loop {
                tokio::select! {
                    r = &mut connect => break Ok(r),
                    Some(cmd) = rx.recv() => match cmd {
                        Cmd::Stop(ack) => break Err(ack),
                        cmd => early.push(cmd),
                    },
                }
            }
        };
        self.rx = rx;
        match connected {
            Err(ack) => return self.stop(ack).await,
            Ok(Err(e)) => return self.end(Some(e)),
            Ok(Ok(())) => {}
        }
        let initialize = json!({
            "clientID": "absinthe", "clientName": "AbsintheIDE", "adapterID": self.start.adapter.id, "locale": "fr",
            "pathFormat": "path", "linesStartAt1": true, "columnsStartAt1": true, "supportsVariableType": true,
            "supportsRunInTerminalRequest": false, "supportsStartDebuggingRequest": true,
        });
        self.send("initialize", initialize, Pending::Initialize).await;
        for cmd in early {
            if !self.command(cmd).await {
                return;
            }
        }
        while let Some(cmd) = self.rx.recv().await {
            if !self.command(cmd).await {
                return;
            }
        }
    }

    async fn stop(&mut self, ack: Option<oneshot::Sender<()>>) {
        self.disconnect().await;
        self.end(None);
        if let Some(ack) = ack {
            let _ = ack.send(());
        }
    }

    /// `false`: the session ended.
    async fn command(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::FromAdapter(msg) => {
                if let Err(error) = self.on_message(msg).await {
                    self.disconnect().await;
                    self.end(error);
                    return false;
                }
            }
            Cmd::Exited(error) => {
                let mut message = tr!("rs.dap.session.the_debug_adapter_stopped").to_string();
                if let Some(e) = error {
                    message.push_str(&format!(" ({e})"));
                }
                let tail = self.stderr.lock().unwrap().trim().to_string();
                if !tail.is_empty() {
                    message.push_str(&format!("\n{tail}"));
                }
                self.end(Some(message));
                return false;
            }
            Cmd::Request { command, arguments, reply } => {
                let thread = arguments.get("threadId").cloned();
                self.send(&command.clone(), arguments, Pending::Window { command, thread, reply }).await;
            }
            Cmd::Breakpoints { path, list } => {
                self.start.breakpoints.set(&path, list);
                if self.configured {
                    self.send_breakpoints(&path).await;
                }
            }
            Cmd::Flush => self.flush(),
            Cmd::Program(category, output) => self.output(json!({ "category": category, "output": output })),
            Cmd::Stop(ack) => {
                self.stop(ack).await;
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::events::RecordingSink;
    use std::sync::atomic::AtomicUsize;
    use tokio::io::{duplex, split};

    /// An in-memory adapter: stops at the first breakpoint after `configurationDone`, prints on `continue`; with
    /// `"child": true` in its launch arguments, asks for a child session (`startDebugging`, as js-debug does).
    #[derive(Default)]
    struct Fake {
        launches: AtomicUsize,
        /// (launch number, message received)
        received: Arc<Mutex<Vec<(usize, Value)>>>,
        missing: bool,
        /// Sends `initialized` before its `initialize` response (spec-legal).
        early: bool,
        /// A TCP adapter that never listens: `Some(true)` keeps running, `Some(false)` exits at once.
        silent_tcp: Option<bool>,
        kept: Mutex<Vec<tokio::io::DuplexStream>>,
    }

    impl Fake {
        fn received(&self, launch: usize) -> Vec<Value> {
            self.received.lock().unwrap().iter().filter(|(n, _)| *n == launch).map(|(_, v)| v.clone()).collect()
        }
        fn commands(&self, launch: usize) -> Vec<String> {
            self.received(launch).iter().filter(|m| m["type"] == "request").map(|m| m["command"].as_str().unwrap().to_string()).collect()
        }
        fn request(&self, launch: usize, command: &str) -> Value {
            self.received(launch).into_iter().find(|m| m["command"] == command).unwrap_or_else(|| panic!("{command} jamais reçu"))
        }
    }

    impl Launcher for Fake {
        fn launch(&self, _command: &str, _args: &[String], _cwd: &Path, _env: &std::collections::BTreeMap<String, String>) -> io::Result<Process> {
            if self.missing {
                return Err(io::ErrorKind::NotFound.into());
            }
            let n = self.launches.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(running) = self.silent_tcp {
                let (out, alive) = duplex(64);
                if running {
                    self.kept.lock().unwrap().push(alive);
                }
                return Ok(Process { stdin: Box::new(tokio::io::sink()), stdout: Box::new(out), stderr: Box::new(tokio::io::empty()), guard: Box::new(()), pid: None });
            }
            let early = self.early;
            let (core, adapter) = duplex(1 << 20);
            let (core_out, core_in) = split(core);
            let received = self.received.clone();
            tokio::spawn(async move {
                let (r, mut w) = split(adapter);
                let mut r = BufReader::new(r);
                let mut seq = 0;
                let mut options = Value::Null;
                let mut send = async |w: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>, mut m: Value| {
                    seq += 1;
                    m["seq"] = seq.into();
                    let _ = write_message(w, &m).await;
                };
                while let Ok(Some(msg)) = read_message(&mut r).await {
                    received.lock().unwrap().push((n, msg.clone()));
                    if msg["type"] != "request" {
                        continue;
                    }
                    let command = msg["command"].as_str().unwrap_or_default().to_string();
                    let ok = |body: Value| json!({ "type": "response", "request_seq": msg["seq"], "success": true, "command": command, "body": body });
                    let event = |event: &str, body: Value| json!({ "type": "event", "event": event, "body": body });
                    match command.as_str() {
                        "initialize" if early => {
                            send(&mut w, event("initialized", json!({}))).await;
                            send(&mut w, ok(json!({ "supportsConfigurationDoneRequest": true }))).await;
                        }
                        "initialize" => {
                            send(&mut w, ok(json!({ "supportsConfigurationDoneRequest": true }))).await;
                            send(&mut w, event("initialized", json!({}))).await;
                        }
                        "launch" => {
                            options = msg["arguments"].clone();
                            send(&mut w, ok(json!({}))).await;
                            if msg["arguments"]["child"] == true {
                                let configuration = json!({ "name": "programme", "__pendingTargetId": "t1" });
                                send(&mut w, json!({ "type": "request", "command": "startDebugging", "arguments": { "request": "launch", "configuration": configuration } })).await;
                            }
                        }
                        "configurationDone" => {
                            send(&mut w, ok(json!({}))).await;
                            if options["chatty"] == true {
                                for _ in 0..100 {
                                    send(&mut w, event("output", json!({ "category": "stdout", "output": "x" }))).await;
                                }
                                send(&mut w, event("output", json!({ "category": "stderr", "output": "!" }))).await;
                            }
                            if options["unverify"] == true {
                                let bp = json!({ "id": 3, "verified": false, "message": "pas encore chargé" });
                                send(&mut w, event("breakpoint", json!({ "reason": "changed", "breakpoint": bp }))).await;
                                // One this session never listed (js-debug's child sessions): found by its file.
                                let bp = json!({ "id": 9, "verified": true, "line": 3, "source": { "path": main_rs() } });
                                send(&mut w, event("breakpoint", json!({ "reason": "changed", "breakpoint": bp }))).await;
                            }
                            send(&mut w, event("stopped", json!({ "reason": "breakpoint", "threadId": 1, "allThreadsStopped": true }))).await;
                        }
                        "setBreakpoints" => {
                            let verified: Vec<Value> = msg["arguments"]["breakpoints"].as_array().unwrap().iter().map(|b| json!({ "id": b["line"], "verified": true, "line": b["line"] })).collect();
                            send(&mut w, ok(json!({ "breakpoints": verified }))).await;
                        }
                        "threads" => send(&mut w, ok(json!({ "threads": [{ "id": 1, "name": "main" }] }))).await,
                        "stackTrace" => send(&mut w, ok(json!({ "stackFrames": [{ "id": 1, "name": "main", "line": 3, "column": 1 }] }))).await,
                        "continue" => {
                            send(&mut w, ok(json!({ "allThreadsContinued": true }))).await;
                            send(&mut w, event("output", json!({ "category": "stdout", "output": "bonjour\n" }))).await;
                            send(&mut w, event("output", json!({ "category": "telemetry", "output": "rien" }))).await;
                        }
                        "disconnect" => {
                            send(&mut w, event("output", json!({ "category": "stdout", "output": "adieu" }))).await;
                            send(&mut w, ok(json!({}))).await;
                            return;
                        }
                        _ => send(&mut w, json!({ "type": "response", "request_seq": msg["seq"], "success": false, "command": command, "message": "inconnue" })).await,
                    }
                }
            });
            Ok(Process { stdin: Box::new(core_in), stdout: Box::new(core_out), stderr: Box::new(tokio::io::empty()), guard: Box::new(()), pid: None })
        }
    }

    fn dap(fake: &Arc<Fake>) -> (Dap, Arc<RecordingSink>) {
        let sink = Arc::new(RecordingSink::default());
        (Dap::new(sink.clone(), fake.clone()), sink)
    }

    fn main_rs() -> PathBuf {
        std::env::temp_dir().join("p").join("src").join("main.rs")
    }

    fn start(arguments: Value) -> Start {
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle(&main_rs(), 3);
        let adapter = Adapter { id: "lldb".into(), program: "codelldb".into(), args: vec![], tcp: false, extensions: vec![] };
        Start { workspace: WorkspaceId(1), name: "demo".into(), cwd: std::env::temp_dir().join("p"), adapter, request: Request::Launch, arguments, breakpoints }
    }

    fn events(sink: &RecordingSink, pick: impl Fn(&CoreEvent) -> Option<Value>) -> Vec<Value> {
        sink.0.lock().unwrap().iter().filter(|(to, _)| to.is_none()).filter_map(|(_, e)| pick(e)).collect()
    }

    fn stopped(sink: &RecordingSink) -> Vec<Value> {
        events(sink, |e| if let CoreEvent::DebugStopped { session, body, .. } = e { Some(json!([session, body])) } else { None })
    }

    fn terminated(sink: &RecordingSink) -> Vec<Value> {
        events(sink, |e| if let CoreEvent::DebugTerminated { session, error, .. } = e { Some(json!([session, error])) } else { None })
    }

    /// Waits (in paused tokio time) until `cond` holds.
    async fn until(what: &str, mut cond: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3600);
        while !cond() {
            assert!(Instant::now() < deadline, "jamais : {what}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn session_survives_window_close() {
        let fake = Arc::new(Fake::default());
        let (dap, sink) = dap(&fake);
        let id = dap.start(start(json!({ "program": "demo.exe" })));
        until("arrêt au point d'arrêt", || stopped(&sink).len() == 1).await;
        // As DAP asks: the breakpoints, then `configurationDone`.
        assert_eq!(fake.commands(1), ["initialize", "launch", "setBreakpoints", "configurationDone"]);
        assert_eq!(fake.request(1, "launch")["arguments"], json!({ "program": "demo.exe" }));
        assert_eq!(fake.request(1, "setBreakpoints")["arguments"], json!({ "source": { "name": "main.rs", "path": main_rs() }, "breakpoints": [{ "line": 3 }] }));

        // The window asks for the call stack and closes before the answer: only its request is dropped.
        let gone = tokio::time::timeout(Duration::ZERO, dap.request(id, "stackTrace", json!({ "threadId": 1 }))).await;
        assert!(gone.is_err(), "the window left before the answer");
        until("pile demandée", || fake.commands(1).contains(&"stackTrace".to_string())).await;
        // The session is intact, still stopped, for the window that opens next.
        let info = dap.sessions();
        assert_eq!((info.len(), info[0].id, info[0].stopped.as_ref().map(|s| s["reason"].clone())), (1, id, Some(json!("breakpoint"))));
        assert_eq!(dap.request(id, "threads", json!({})).await.unwrap()["threads"][0]["name"], "main");
        assert_eq!(dap.request(id, "stackTrace", json!({ "threadId": 1 })).await.unwrap()["stackFrames"][0]["line"], 3);

        // A breakpoint moved meanwhile reaches the running session at once.
        dap.set_breakpoints(WorkspaceId(1), &main_rs(), &[Breakpoint { line: 5, condition: Some("x > 1".into()) }]);
        dap.set_breakpoints(WorkspaceId(2), &main_rs(), &[]);
        until("points d'arrêt renvoyés", || fake.commands(1).iter().filter(|c| *c == "setBreakpoints").count() == 2).await;
        let last = fake.received(1).into_iter().rfind(|m| m["command"] == "setBreakpoints").unwrap();
        assert_eq!(last["arguments"]["breakpoints"], json!([{ "line": 5, "condition": "x > 1" }]), "only this project's");

        // Continue: the windows learn it runs again, and get its output (not the telemetry).
        dap.request(id, "continue", json!({ "threadId": 1 })).await.unwrap();
        until("sortie", || dap.sessions()[0].output == "bonjour\n").await;
        let continued = events(&sink, |e| if let CoreEvent::DebugContinued { body, .. } = e { Some(body.clone()) } else { None });
        assert_eq!(continued, [json!({ "threadId": 1, "allThreadsContinued": true })]);
        assert_eq!(dap.sessions()[0].stopped, None);
        assert!(terminated(&sink).is_empty() && !fake.commands(1).contains(&"disconnect".to_string()));

        // Windows may not drive the adapter beyond the debugging requests.
        assert!(dap.request(id, "launch", json!({})).await.unwrap_err().contains("refusée"));
        assert_eq!(dap.request(id, "evaluate", json!({ "expression": "?" })).await.unwrap_err(), "inconnue", "the adapter's error");

        // « Arrêter » (a window's `disconnect` is `Dap::stop`): ends the launched program; then the session is gone.
        assert_eq!(dap.request(id, "disconnect", json!({})).await, Ok(Value::Null));
        until("terminée", || !terminated(&sink).is_empty()).await;
        assert_eq!(terminated(&sink), [json!([id, null])]);
        assert_eq!(fake.request(1, "disconnect")["arguments"], json!({ "terminateDebuggee": true }));
        let last = events(&sink, |e| if let CoreEvent::DebugOutput { items, .. } = e { Some(Value::Array(items.clone())) } else { None });
        assert_eq!(last.last(), Some(&json!([{ "category": "stdout", "output": "bonjour\nadieu" }])), "printed while it stopped: kept");
        assert!(dap.sessions().is_empty());
        assert_eq!(dap.request(id, "threads", json!({})).await.unwrap_err(), ended());
        assert_eq!(fake.launches.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn adapter_child_session_runs_beside_its_parent() {
        let fake = Arc::new(Fake::default());
        let (dap, sink) = dap(&fake);
        let parent = dap.start(start(json!({ "child": true })));
        until("enfant arrêté", || stopped(&sink).len() == 2).await;
        let started = events(&sink, |e| if let CoreEvent::DebugStarted { session, parent, name, .. } = e { Some(json!([session, parent, name])) } else { None });
        assert_eq!(started, [json!([parent, null, "demo"]), json!([parent + 1, parent, "programme"])]);
        // The child got the configuration the adapter gave, and the project's breakpoints.
        assert_eq!(fake.request(2, "launch")["arguments"], json!({ "name": "programme", "__pendingTargetId": "t1" }));
        assert_eq!(fake.request(2, "setBreakpoints")["arguments"]["breakpoints"], json!([{ "line": 3 }]));
        let answer = fake.received(1).into_iter().find(|m| m["type"] == "response").unwrap();
        assert_eq!((&answer["command"], &answer["success"]), (&json!("startDebugging"), &json!(true)));
        // Stopping the parent stops its child.
        dap.stop(parent);
        until("toutes terminées", || terminated(&sink).len() == 2).await;
        assert!(dap.sessions().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn adapter_that_cannot_start_ends_the_session_with_its_reason() {
        let fake = Arc::new(Fake { missing: true, ..Fake::default() });
        let (dap, sink) = dap(&fake);
        let id = dap.start(start(json!({})));
        until("terminée", || !terminated(&sink).is_empty()).await;
        let error = terminated(&sink)[0][1].as_str().unwrap().to_string();
        assert!(error.contains("« codelldb » est introuvable"), "{error}");
        assert_eq!(terminated(&sink)[0][0], id);
        assert!(dap.sessions().is_empty());
    }

    fn outputs(sink: &RecordingSink) -> Vec<Value> {
        events(sink, |e| if let CoreEvent::DebugOutput { items, .. } = e { Some(Value::Array(items.clone())) } else { None })
    }

    fn verified(sink: &RecordingSink) -> Vec<Value> {
        events(sink, |e| if let CoreEvent::DebugVerified { path, breakpoints, .. } = e { Some(json!([path, breakpoints])) } else { None })
    }

    #[tokio::test(start_paused = true)]
    async fn initialized_before_the_initialize_response_still_configures() {
        let fake = Arc::new(Fake { early: true, ..Fake::default() });
        let (dap, sink) = dap(&fake);
        let mut s = start(json!({ "chatty": true, "unverify": true }));
        // A TypeScript file's breakpoint is not codelldb's business.
        let ts = std::env::temp_dir().join("p").join("web").join("app.ts");
        s.breakpoints.toggle(&ts, 7);
        let id = dap.start(s);
        until("arrêt au point d'arrêt", || stopped(&sink).len() == 1).await;
        let commands = fake.commands(1);
        assert_eq!(commands.iter().filter(|c| *c == "configurationDone").count(), 1, "{commands:?}");
        assert_eq!(commands.iter().filter(|c| *c == "setBreakpoints").count(), 1, "only main.rs: {commands:?}");
        assert_eq!(fake.request(1, "setBreakpoints")["arguments"]["source"]["path"], json!(main_rs()));

        // The gutter learns what the adapter made of them: verified, then not (a `breakpoint` event).
        let path = main_rs().display().to_string();
        until("vérifiés", || verified(&sink).len() == 3).await;
        assert_eq!(verified(&sink)[0], json!([path, [{ "id": 3, "verified": true, "line": 3, "requested": 3 }]]));
        let unverified = json!({ "id": 3, "verified": false, "line": 3, "requested": 3, "message": "pas encore chargé" });
        assert_eq!(verified(&sink)[1], json!([path, [unverified]]));
        assert_eq!(verified(&sink)[2], json!([path, [unverified, { "id": 9, "verified": true, "line": 3, "source": { "path": main_rs() } }]]));
        assert_eq!(dap.sessions()[0].breakpoints[&main_rs()][0]["verified"], false, "for windows that open later");

        // 101 output events reach the windows as one, within 200 ms, consecutive pieces of a category merged.
        until("sortie", || !outputs(&sink).is_empty()).await;
        assert_eq!(outputs(&sink), [json!([{ "category": "stdout", "output": "x".repeat(100) }, { "category": "stderr", "output": "!" }])]);
        assert_eq!(dap.sessions()[0].output, format!("{}!", "x".repeat(100)));
        dap.stop(id);
        until("terminée", || !terminated(&sink).is_empty()).await;
    }

    fn tcp_start() -> Start {
        Start { adapter: Adapter { id: "pwa-node".into(), program: "node".into(), args: vec!["{port}".into()], tcp: true, extensions: vec![] }, ..start(json!({})) }
    }

    #[tokio::test]
    async fn stop_while_connecting_does_not_wait_for_the_adapter() {
        let fake = Arc::new(Fake { silent_tcp: Some(true), ..Fake::default() });
        let (dap, sink) = dap(&fake);
        let id = dap.start(tcp_start());
        tokio::time::sleep(Duration::from_millis(50)).await;
        let began = std::time::Instant::now();
        dap.stop_all().await;
        assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
        assert_eq!(terminated(&sink), [json!([id, null])]);
        assert!(dap.sessions().is_empty());
    }

    #[tokio::test]
    async fn adapter_gone_before_listening_ends_the_session_at_once() {
        let fake = Arc::new(Fake { silent_tcp: Some(false), ..Fake::default() });
        let (dap, sink) = dap(&fake);
        let began = std::time::Instant::now();
        dap.start(tcp_start());
        while terminated(&sink).is_empty() {
            assert!(began.elapsed() < CONNECT, "still retrying");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let error = terminated(&sink)[0][1].as_str().unwrap().to_string();
        assert!(error.contains("avant d'écouter"), "{error}");
    }
}
