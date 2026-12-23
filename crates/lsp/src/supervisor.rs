//! Server processes owned by the core: one tokio task per (server, root) runs the process, its `Mux`, and
//! its life — lazy start, relaunch at most 3 times in 3 minutes, stop after 10 minutes without an open
//! document, stderr kept for « Sortie ». `Lsp` methods only post to that task: they never block.

use absinthe_i18n::tr;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::changeset::Rope;
use absinthe_core::events::{CoreEvent, EventSink, LspState};
use absinthe_core::fs::Fs;
use absinthe_core::ids::WindowId;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWrite, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::cargo::CARGO;
use crate::channel::{Channel, Out};
use crate::config::{Registry, ServerConfig};
use crate::framing::{read_message, write_message};
use crate::mux::{Mux, MuxConfig, Route};
use crate::process::Launcher;
use crate::root::find_root;
use crate::uri::path_to_uri;

pub const IDLE: Duration = Duration::from_secs(10 * 60);
/// Over the memory budget, a server with no open document stops after this, not after `IDLE`.
pub const TRIM_GRACE: Duration = Duration::from_secs(60);
pub const RESTART_WINDOW: Duration = Duration::from_secs(3 * 60);
pub const MAX_RESTARTS: usize = 3;
const BACKOFF: Duration = Duration::from_secs(1);
const GRACE: Duration = Duration::from_secs(2);
const LOG_CAP: usize = 256 * 1024;
/// « Sortie » gets a server's new log text at most this often (a busy server writes many small lines).
const LOG_BATCH: Duration = Duration::from_millis(200);
const SHUTDOWN_ID: &str = "absinthe-shutdown";
/// A server that has not answered `initialize` by then is given up.
const INIT_LIMIT: Duration = Duration::from_secs(60);

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Whether the project a server root belongs to is trusted (`absinthe_core::trust`): asked at each launch.
pub type Trusted = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// Applies a server's `workspace/applyEdit` to the core's documents; resolves to whether it was applied.
pub trait EditHandler: Send + Sync {
    fn apply(&self, edit: Value) -> BoxFuture<'static, bool>;
}

/// One server process: which server, at which root. Written `id@root` for the UI.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerKey {
    pub server: String,
    pub root: PathBuf,
}

impl fmt::Display for ServerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.server, self.root.display())
    }
}

impl FromStr for ServerKey {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let (server, root) = s.split_once('@').ok_or(())?;
        Ok(ServerKey { server: server.into(), root: root.into() })
    }
}

enum Cmd {
    Open { uri: String, language_id: String, version: u64, text: Rope },
    Change { uri: String, version: u64, changes: Vec<Value>, after: Rope },
    Save { uri: String },
    Close { uri: String },
    Client { client: WindowId, msg: Value },
    /// The core's own request (`Lsp::ask`) under `id`, answered to `reply`.
    Request { id: String, method: String, params: Value, reply: oneshot::Sender<Result<Value, String>> },
    /// `Lsp::ask` stopped waiting for `id` (timed out, or dropped).
    CancelCore(String),
    ClientGone(WindowId),
    Restart,
    /// The trusted projects changed (`Lsp::retrust`): relaunch if this server's mode changes.
    Retrust,
    Shutdown(oneshot::Sender<()>),
    /// The process ends, the server stays (`Lsp::stop`).
    Stop(oneshot::Sender<()>),
    /// The user's settings changed (`Lsp::set_settings`): merged over the server's, then sent.
    Settings,
    /// Project closed: stop unless a document (of another project) is still open.
    StopIfIdle,
    /// Over the memory budget (`Lsp::stop_idle`): stop if no document has been open for `TRIM_GRACE`.
    Trim,
    // From the process readers; `launch_no` tells a relaunched process from the previous one.
    FromServer { launch_no: u64, msg: Value },
    Exited { launch_no: u64, error: Option<String> },
    /// The core's answer to a request of the process `launch_no` (after the changes it caused).
    Answer { launch_no: u64, msg: Value },
}

struct Handle {
    tx: mpsc::UnboundedSender<Cmd>,
    state: Arc<Mutex<LspState>>,
    log: Arc<Log>,
    /// The running process's id, when it runs on this machine (its memory is watched).
    pid: Arc<Mutex<Option<u32>>>,
}

/// A server's stderr and log messages: the last 256 KiB, and the text not yet sent to the windows.
struct Log {
    server: String,
    sink: Arc<dyn EventSink>,
    /// (whole log, unsent text)
    text: Mutex<(String, String)>,
}

impl Log {
    /// Needs a tokio runtime: the first text of a batch schedules its sending.
    fn push(self: &Arc<Self>, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut t = self.text.lock().unwrap();
        push_capped(&mut t.0, text);
        let first = t.1.is_empty();
        push_capped(&mut t.1, text);
        if first {
            let log = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(LOG_BATCH).await;
                let text = std::mem::take(&mut log.text.lock().unwrap().1);
                log.sink.to_all(CoreEvent::LspLog { server: log.server.clone(), text });
            });
        }
    }

    fn text(&self) -> String {
        self.text.lock().unwrap().0.clone()
    }
}

struct Shared {
    registry: Registry,
    fs: Arc<dyn Fs>,
    sink: Arc<dyn EventSink>,
    launcher: Arc<dyn Launcher>,
    edits: Arc<dyn EditHandler>,
    trusted: Trusted,
    servers: Mutex<HashMap<ServerKey, Handle>>,
    /// Latest `publishDiagnostics` per server key (`id@root`) and URI: windows read them when they open.
    diagnostics: Mutex<HashMap<String, HashMap<String, Value>>>,
    /// `Lsp::set_settings` by server id: merged over `languages.toml`'s settings, also for servers started later.
    overrides: Mutex<HashMap<String, Value>>,
    channels: Mutex<Channels>,
    /// The core's version of each open document (by URI): a channel's partial results must still describe it.
    versions: Mutex<HashMap<String, u64>>,
    /// Numbers the core's own requests (`absinthe-core:N`).
    core_ids: AtomicU64,
}

/// Files with several servers (a `.tsx`: vtsls, ESLint, Tailwind) talk to them through one channel per window.
#[derive(Default)]
struct Channels {
    /// The servers of each multi-server channel, by name, in priority order.
    names: HashMap<String, Vec<ServerKey>>,
    /// Each window's state of each channel it uses.
    open: HashMap<(WindowId, String), Channel>,
    count: u64,
}

impl Shared {
    /// Kept for windows that open later, and sent to every window. Empty clears the file's.
    /// Cargo's (`cargo@…`) leave out what a server already shows (same range, code and message); rust-analyzer's
    /// replace Cargo's for that file (its check is newer, and they are the same rustc messages).
    fn publish(&self, server: &str, uri: &str, diagnostics: &Value) {
        let mut all = self.diagnostics.lock().unwrap();
        let mut diagnostics = diagnostics.clone();
        let mut dropped = Vec::new();
        if server.starts_with(CARGO) {
            let same = |a: &Value, b: &Value| ["range", "code", "message"].iter().all(|k| a.get(k) == b.get(k));
            let shown: Vec<&Value> = all.iter().filter(|(k, _)| !k.starts_with(CARGO)).filter_map(|(_, by_uri)| by_uri.get(uri)?.as_array()).flatten().collect();
            if let Some(list) = diagnostics.as_array_mut() {
                list.retain(|d| !shown.iter().any(|s| same(s, d)));
            }
        } else if server.starts_with("rust-analyzer@") {
            dropped = all.iter_mut().filter(|(k, _)| k.starts_with(CARGO)).filter_map(|(k, by_uri)| by_uri.remove(uri).map(|_| k.clone())).collect();
        }
        let by_uri = all.entry(server.to_string()).or_default();
        if diagnostics.as_array().is_none_or(Vec::is_empty) {
            by_uri.remove(uri);
        } else {
            by_uri.insert(uri.to_string(), diagnostics.clone());
        }
        drop(all);
        for k in dropped {
            self.sink.to_all(CoreEvent::Diagnostics { server: k, uri: uri.to_string(), diagnostics: json!([]) });
        }
        self.sink.to_all(CoreEvent::Diagnostics { server: server.to_string(), uri: uri.to_string(), diagnostics });
    }

    /// `server`'s diagnostics of `uri` only (cleared everywhere).
    fn clear_file(&self, server_prefix: &str, uri: &str) {
        let gone: Vec<String> = self.diagnostics.lock().unwrap().iter_mut().filter(|(k, _)| k.starts_with(server_prefix)).filter_map(|(k, by_uri)| by_uri.remove(uri).map(|_| k.clone())).collect();
        for server in gone {
            self.sink.to_all(CoreEvent::Diagnostics { server, uri: uri.to_string(), diagnostics: json!([]) });
        }
    }

    /// Every diagnostic of `server`, cleared everywhere.
    fn clear(&self, server: &str) {
        let gone = self.diagnostics.lock().unwrap().remove(server).unwrap_or_default();
        for uri in gone.into_keys() {
            self.sink.to_all(CoreEvent::Diagnostics { server: server.to_string(), uri, diagnostics: json!([]) });
        }
    }
}

/// `patch` over `base`: objects merge key by key, anything else replaces.
fn merge(base: &Value, patch: &Value) -> Value {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            let mut out = b.clone();
            for (k, v) in p {
                out.insert(k.clone(), merge(b.get(k).unwrap_or(&Value::Null), v));
            }
            Value::Object(out)
        }
        _ => patch.clone(),
    }
}

/// `{root}` and `{root_uri}` in the strings of `v`: the server's root (ESLint's `workspaceFolder`).
fn with_root(v: &Value, root: &Path) -> Value {
    match v {
        Value::String(s) => Value::String(s.replace("{root_uri}", &path_to_uri(root)).replace("{root}", &absinthe_core::host::split_virtual(root).map_or_else(|| root.display().to_string(), |(_, posix)| posix))),
        Value::Array(a) => a.iter().map(|x| with_root(x, root)).collect(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), with_root(x, root))).collect()),
        x => x.clone(),
    }
}

/// vtsls's `autoUseWorkspaceTsdk` only looks at its root, and in a monorepo (root = the workspace) the project's
/// TypeScript is in the package: the nearest `node_modules/typescript/lib` from `file` up to `root`, for an absolute
/// `typescript.tsdk`; a file outside every package (a script at the root, opened first) takes the first package's
/// (`ui/`, `packages/app/`). `None` when the root has its own, the user set one, or the server does not want it.
fn workspace_tsdk(settings: &Value, root: &Path, file: &Path) -> Option<PathBuf> {
    if settings.pointer("/vtsls/autoUseWorkspaceTsdk") != Some(&Value::Bool(true)) || settings.pointer("/typescript/tsdk").is_some() {
        return None;
    }
    let lib = |d: &Path| d.join("node_modules").join("typescript").join("lib");
    let has = |l: &PathBuf| l.join("tsserver.js").is_file();
    if has(&lib(root)) {
        return None;
    }
    let folders = |d: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.starts_with('.') && n != "node_modules")).collect();
        v.sort();
        v
    };
    let near = file.ancestors().skip(1).take_while(|d| d.starts_with(root)).map(lib).find(has);
    near.or_else(|| {
        let children = folders(root);
        children.iter().map(|c| lib(c)).find(has).or_else(|| children.iter().flat_map(|c| folders(c)).map(|g| lib(&g)).find(has))
    })
}

/// The schema at `uri`, for the JSON server (`vscode/content`: every schema goes through the core). `http(s)`: the
/// one shipped under its file name (`https://json.schemastore.org/tsconfig` → `tsconfig.json`), never downloaded;
/// `file:`: a local file inside the project `root` only, never a share (Windows would open an SMB connection and
/// send the user's NTLM hash) nor a link out of it. Otherwise an empty schema: a missing one must not show as a
/// problem in the user's file.
fn schema_text(dir: Option<&Path>, root: &Path, uri: &str) -> String {
    let text = if uri.starts_with("file:") {
        crate::uri::uri_to_path(uri).filter(|p| inside_locally(p, root)).and_then(|p| std::fs::read_to_string(p).ok())
    } else if uri.starts_with("https:") || uri.starts_with("http:") {
        let name = uri.split(['?', '#']).next().unwrap_or_default().rsplit('/').next().unwrap_or_default();
        let name = if name.contains('.') { name.to_string() } else { format!("{name}.json") };
        let safe = !name.starts_with('.') && !name.contains(['\\', ':']);
        dir.filter(|_| safe).and_then(|d| std::fs::read_to_string(d.join(&name)).ok())
    } else {
        None
    };
    text.unwrap_or_else(|| "{}".into())
}

/// `path` is under `root`, both on a local drive (no share, no `..`), and no folder or file between them is a link.
fn inside_locally(path: &Path, root: &Path) -> bool {
    use std::path::{Component, Prefix};
    let local = |p: &Path| match p.components().next() {
        Some(Component::Prefix(x)) => matches!(x.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
        Some(Component::RootDir) => !cfg!(windows),
        _ => false,
    };
    let Ok(rest) = path.strip_prefix(root) else { return false };
    let mut at = root.to_path_buf();
    local(path)
        && local(root)
        && rest.components().all(|c| {
            at.push(c);
            matches!(c, Component::Normal(_)) && std::fs::symlink_metadata(&at).is_ok_and(|m| !m.file_type().is_symlink())
        })
}

#[derive(Clone)]
pub struct Lsp(Arc<Shared>);

/// Tells the server to stop an `ask` nobody waits for any more.
struct CancelOnDrop {
    lsp: Lsp,
    key: ServerKey,
    /// `None` once answered.
    id: Option<String>,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.lsp.post(&self.key, Cmd::CancelCore(id), false);
        }
    }
}

fn push_capped(log: &mut String, text: &str) {
    log.push_str(text);
    if log.len() > LOG_CAP {
        let mut cut = log.len() - LOG_CAP;
        while !log.is_char_boundary(cut) {
            cut += 1;
        }
        log.drain(..cut);
    }
}

impl Lsp {
    pub fn new(registry: Registry, fs: Arc<dyn Fs>, sink: Arc<dyn EventSink>, launcher: Arc<dyn Launcher>, edits: Arc<dyn EditHandler>, trusted: Trusted) -> Self {
        Lsp(Arc::new(Shared { registry, fs, sink, launcher, edits, trusted, servers: Mutex::default(), diagnostics: Mutex::default(), overrides: Mutex::default(), channels: Mutex::default(), versions: Mutex::default(), core_ids: AtomicU64::new(0) }))
    }

    pub fn registry(&self) -> &Registry {
        &self.0.registry
    }

    /// The servers for `file` of project `workspace`, in priority order (none outside the project or
    /// without a root marker). Reads marker files: call it when a document opens, not per keystroke.
    pub async fn servers_for(&self, workspace: &Path, file: &Path) -> Vec<ServerKey> {
        let mut keys = Vec::new();
        for s in self.0.registry.servers_for(file) {
            if let Some(root) = find_root(self.0.fs.as_ref(), workspace, file, s).await {
                keys.push(ServerKey { server: s.id.clone(), root });
            }
        }
        keys
    }

    /// Posts to the server's task; `start`: launch it first if it is not running.
    /// Starting needs a tokio runtime.
    fn post(&self, key: &ServerKey, cmd: Cmd, start: bool) -> bool {
        let mut servers = self.0.servers.lock().unwrap();
        if !servers.contains_key(key) {
            let Some(cfg) = start.then(|| self.0.registry.server(&key.server)).flatten() else { return false };
            // The file that starts it: vtsls's project TypeScript is looked for from there (`workspace_tsdk`).
            let file = match &cmd {
                Cmd::Open { uri, .. } => crate::uri::uri_to_path(uri),
                _ => None,
            };
            let handle = Actor::spawn(self.0.clone(), key.clone(), cfg.clone(), file.as_deref());
            servers.insert(key.clone(), handle);
        }
        servers[key].tx.send(cmd).is_ok()
    }

    /// A document of this server's language opened in the core; starts the server if needed.
    pub fn open(&self, key: &ServerKey, path: &Path, version: u64, text: Rope) {
        let language_id = self.0.registry.language_of(path).unwrap_or("plaintext").to_string();
        self.0.versions.lock().unwrap().insert(path_to_uri(path), version);
        self.post(key, Cmd::Open { uri: path_to_uri(path), language_id, version, text }, true);
    }

    /// The document accepted `changes` (collab change sets, in order) and is now `after` at `version`.
    pub fn change(&self, key: &ServerKey, path: &Path, version: u64, changes: Vec<Value>, after: Rope) {
        self.0.versions.lock().unwrap().insert(path_to_uri(path), version);
        self.post(key, Cmd::Change { uri: path_to_uri(path), version, changes, after }, false);
    }

    pub fn save(&self, key: &ServerKey, path: &Path) {
        self.post(key, Cmd::Save { uri: path_to_uri(path) }, false);
    }

    pub fn close(&self, key: &ServerKey, path: &Path) {
        self.0.versions.lock().unwrap().remove(&path_to_uri(path));
        self.post(key, Cmd::Close { uri: path_to_uri(path) }, false);
    }

    /// A message from `client`. A request to a stopped server fails at once.
    pub fn client_message(&self, key: &ServerKey, client: &WindowId, msg: Value) {
        let id = msg.get("method").and(msg.get("id")).cloned();
        if !self.post(key, Cmd::Client { client: client.clone(), msg }, false)
            && let Some(id) = id
        {
            let message = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32803, "message": tr!("rs.lsp.supervisor.the_server_is_stopped") } });
            self.answer(client, key, message);
        }
    }

    /// The channel an editor of a file with these servers talks to (`None`: no server). One server: its key;
    /// several: a name for all of them (opaque for windows).
    pub fn channel(&self, keys: &[ServerKey]) -> Option<String> {
        match keys {
            [] => None,
            [key] => Some(key.to_string()),
            _ => {
                let name = keys.iter().map(ToString::to_string).collect::<Vec<_>>().join(" + ");
                self.0.channels.lock().unwrap().names.insert(name.clone(), keys.to_vec());
                Some(name)
            }
        }
    }

    /// A message from `client`'s LSP client of `channel` (`Lsp::channel`).
    pub fn channel_message(&self, channel: &str, client: &WindowId, msg: Value) -> Result<(), String> {
        let (keys, outs) = {
            let mut c = self.0.channels.lock().unwrap();
            let Some(keys) = c.names.get(channel).cloned() else {
                drop(c);
                let key: ServerKey = channel.parse().map_err(|_| tr!("rs.lsp.supervisor.unknown_server", channel = channel))?;
                self.client_message(&key, client, msg);
                return Ok(());
            };
            let id = (client.clone(), channel.to_string());
            if !c.open.contains_key(&id) {
                c.count += 1;
                let embedded = keys.iter().enumerate().filter(|(_, k)| self.0.registry.server(&k.server).is_some_and(|s| s.embedded)).map(|(i, _)| i).collect();
                let ch = Channel::new(c.count, keys.iter().map(ToString::to_string).collect()).with_embedded(embedded);
                c.open.insert(id.clone(), ch);
            }
            let version = msg.pointer("/params/textDocument/uri").and_then(Value::as_str).and_then(|u| self.version(u));
            (keys, c.open.get_mut(&id).expect("just inserted").client_message(msg, Instant::now(), version))
        };
        self.run(client, channel, &keys, outs);
        Ok(())
    }

    /// Delivers what a channel decided. Called without the channels' lock: sending may answer at once.
    fn run(&self, client: &WindowId, channel: &str, keys: &[ServerKey], outs: Vec<Out>) {
        for out in outs {
            match out {
                Out::Server(i, msg) => self.client_message(&keys[i], client, msg),
                Out::Client(message) => self.0.sink.to_window(client, CoreEvent::LspMessage { server: channel.to_string(), message }),
                Out::Wake(at) => {
                    let (lsp, client, channel) = (self.clone(), client.clone(), channel.to_string());
                    tokio::spawn(async move {
                        tokio::time::sleep_until(at).await;
                        let found = {
                            let mut c = lsp.0.channels.lock().unwrap();
                            let keys = c.names.get(&channel).cloned().unwrap_or_default();
                            c.open.get_mut(&(client.clone(), channel.clone())).map(|ch| (keys, ch.expire(Instant::now(), |u| lsp.version(u))))
                        };
                        if let Some((keys, outs)) = found {
                            lsp.run(&client, &channel, &keys, outs);
                        }
                    });
                }
            }
        }
    }

    /// The core's version of an open document (`versions` is taken last: never held while taking another lock).
    fn version(&self, uri: &str) -> Option<u64> {
        self.0.versions.lock().unwrap().get(&crate::uri::normalize_uri(uri)).copied()
    }

    /// A server's answer to `client`: to the channel that asked (its own request ids), else to the client of `key`.
    fn answer(&self, client: &WindowId, key: &ServerKey, message: Value) {
        let Some(no) = message.get("id").and_then(Channel::number_of) else {
            return self.0.sink.to_window(client, CoreEvent::LspMessage { server: key.to_string(), message });
        };
        let found = {
            let mut c = self.0.channels.lock().unwrap();
            let Channels { names, open, .. } = &mut *c;
            let key = key.to_string();
            open.iter_mut().find(|((w, _), ch)| w == client && ch.number() == no).and_then(|((_, name), ch)| {
                let i = ch.servers().iter().position(|s| *s == key)?;
                Some((name.clone(), names.get(name).cloned().unwrap_or_default(), ch.server_message(i, message, |u| self.version(u))))
            })
        };
        // None: the window closed meanwhile.
        if let Some((name, keys, outs)) = found {
            self.run(client, &name, &keys, outs);
        }
    }

    /// The names under which `client` hears `key`'s notifications: its key, and the channels it uses that have it.
    fn names_for(&self, client: &WindowId, key: &ServerKey) -> Vec<String> {
        let c = self.0.channels.lock().unwrap();
        let channels = c.open.keys().filter(|(w, name)| w == client && c.names.get(name).is_some_and(|k| k.contains(key))).map(|(_, name)| name.clone());
        std::iter::once(key.to_string()).chain(channels).collect()
    }

    /// The window closed or reloaded: its pending requests are cancelled.
    pub fn client_gone(&self, client: &WindowId) {
        self.0.channels.lock().unwrap().open.retain(|(w, _), _| w != client);
        for h in self.0.servers.lock().unwrap().values() {
            let _ = h.tx.send(Cmd::ClientGone(client.clone()));
        }
    }

    /// A request of the core itself to a running server (`workspace/symbol` for the palette): it is not started for
    /// this, and its answer never reaches a window. Past `timeout`, or when the caller stops waiting (the future is
    /// dropped), the server gets `$/cancelRequest` and its late answer is dropped.
    pub async fn ask(&self, key: &ServerKey, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = format!("absinthe-core:{}", self.0.core_ids.fetch_add(1, Ordering::Relaxed) + 1);
        let (reply, rx) = oneshot::channel();
        if !self.post(key, Cmd::Request { id: id.clone(), method: method.to_string(), params, reply }, false) {
            return Err(tr!("rs.lsp.supervisor.the_server_is_not_running").into());
        }
        let mut waiting = CancelOnDrop { lsp: self.clone(), key: key.clone(), id: Some(id) };
        let answer = match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(tr!("rs.lsp.supervisor.the_server_stopped").into()),
            Err(_) => return Err(tr!("rs.lsp.supervisor.no_answer_within_s", a0 = timeout.as_secs_f32())),
        };
        waiting.id = None;
        answer
    }

    /// The running servers that run on this machine, with their process id (`ShellMemory` measures them).
    pub fn processes(&self) -> Vec<(ServerKey, u32)> {
        let servers = self.0.servers.lock().unwrap();
        servers.iter().filter(|(_, h)| matches!(*h.state.lock().unwrap(), LspState::Running { .. })).filter_map(|(k, h)| Some((k.clone(), (*h.pid.lock().unwrap())?))).collect()
    }

    /// The servers running for a project (their root under `root`).
    pub fn running_under(&self, root: &Path) -> Vec<ServerKey> {
        let servers = self.0.servers.lock().unwrap();
        servers.iter().filter(|(k, h)| k.root.starts_with(root) && matches!(*h.state.lock().unwrap(), LspState::Running { .. })).map(|(k, _)| k.clone()).collect()
    }

    /// Relaunch now, whatever the state (« Redémarrer » button).
    pub fn restart(&self, key: &ServerKey) {
        self.post(key, Cmd::Restart, false);
    }

    /// Ends its process and waits for it; its documents are kept, `restart` launches it again. For what replaces its
    /// files (Windows holds them while it runs).
    pub async fn stop(&self, key: &ServerKey) {
        let (ack, done) = tokio::sync::oneshot::channel();
        if self.post(key, Cmd::Stop(ack), false) {
            let _ = done.await;
        }
    }

    /// The trusted projects changed: each server whose mode changes (restricted or not) starts again in its new one.
    pub fn retrust(&self) {
        for h in self.0.servers.lock().unwrap().values() {
            let _ = h.tx.send(Cmd::Retrust);
        }
    }

    /// `None`: not running (never started, or stopped after idling).
    pub fn state(&self, key: &ServerKey) -> Option<LspState> {
        self.0.servers.lock().unwrap().get(key).map(|h| h.state.lock().unwrap().clone())
    }

    /// Every server started and not stopped: (server key, state).
    pub fn servers(&self) -> Vec<(String, LspState)> {
        self.0.servers.lock().unwrap().iter().map(|(k, h)| (k.to_string(), h.state.lock().unwrap().clone())).collect()
    }

    /// The server's stderr and log messages (last 256 KiB).
    pub fn log(&self, key: &ServerKey) -> String {
        self.0.servers.lock().unwrap().get(key).map(|h| h.log.text()).unwrap_or_default()
    }

    /// Every server's latest diagnostics: (server key, URI, `Diagnostic[]`).
    pub fn diagnostics(&self) -> Vec<(String, String, Value)> {
        let all = self.0.diagnostics.lock().unwrap();
        all.iter().flat_map(|(server, by_uri)| by_uri.iter().map(|(uri, d)| (server.clone(), uri.clone(), d.clone()))).collect()
    }

    /// Diagnostics found by something else than a server (`cargo@root`: « Cargo »), shown like a server's.
    pub fn publish_diagnostics(&self, source: &str, uri: &str, diagnostics: Value) {
        self.0.publish(source, uri, &diagnostics);
    }

    /// Clears every diagnostic `publish_diagnostics` gave for `source`.
    pub fn clear_diagnostics(&self, source: &str) {
        self.0.clear(source);
    }

    /// The file changed or was saved: Cargo's diagnostics of it describe an older text, they go (until the next run).
    /// Cheap when there are none: called for every accepted change.
    pub fn forget_cargo_diagnostics(&self, path: &Path) {
        self.0.clear_file(CARGO, &path_to_uri(path));
    }

    /// The user's settings for server `id` (e.g. `{ "rust-analyzer": { "check": { "command": "clippy" } } }`), merged
    /// over `languages.toml`'s: running servers get `workspace/didChangeConfiguration`, later ones start with them.
    pub fn set_settings(&self, id: &str, settings: Value) {
        self.0.overrides.lock().unwrap().insert(id.to_string(), settings);
        for (key, h) in self.0.servers.lock().unwrap().iter() {
            if key.server == id {
                let _ = h.tx.send(Cmd::Settings);
            }
        }
    }

    /// A project closed: its servers (roots under `root`) stop, except one another project still has a
    /// document open in.
    pub fn stop_under(&self, root: &Path) {
        for (key, h) in self.0.servers.lock().unwrap().iter() {
            if key.root.starts_with(root) {
                let _ = h.tx.send(Cmd::StopIfIdle);
            }
        }
    }

    /// Over the memory budget: every server without an open document for `TRIM_GRACE` stops, not after `IDLE`.
    pub fn stop_idle(&self) {
        for h in self.0.servers.lock().unwrap().values() {
            let _ = h.tx.send(Cmd::Trim);
        }
    }

    /// Asks every server to shut down (`shutdown` + `exit`), killing those that do not within 2 s.
    pub async fn shutdown_all(&self) {
        let handles: Vec<Handle> = self.0.servers.lock().unwrap().drain().map(|(_, h)| h).collect();
        let mut acks = Vec::new();
        for h in handles {
            let (tx, rx) = oneshot::channel();
            if h.tx.send(Cmd::Shutdown(tx)).is_ok() {
                acks.push(rx);
            }
        }
        for rx in acks {
            let _ = tokio::time::timeout(GRACE * 2, rx).await;
        }
    }
}

struct Actor {
    shared: Arc<Shared>,
    key: ServerKey,
    cfg: ServerConfig,
    tx: mpsc::UnboundedSender<Cmd>,
    rx: mpsc::UnboundedReceiver<Cmd>,
    state: Arc<Mutex<LspState>>,
    log: Arc<Log>,
    pid: Arc<Mutex<Option<u32>>>,
    mux: Mux,
    clients: HashSet<WindowId>,
    launch_no: u64,
    stdin: Option<Box<dyn AsyncWrite + Send + Unpin>>,
    guard: Option<Box<dyn Send>>,
    stderr_task: Option<JoinHandle<()>>,
    /// Initialized at least once since the last launch: a later exit is a crash.
    ran: bool,
    crashes: VecDeque<Instant>,
    restart_at: Option<Instant>,
    idle_since: Option<Instant>,
    /// `$/progress` tokens begun and not ended.
    progress: HashSet<String>,
    /// The project was not trusted at the last launch (`Trusted`): restricted mode's options and settings.
    restricted: bool,
    /// vtsls: the package's TypeScript (`workspace_tsdk`), used only in a trusted project.
    tsdk: Option<PathBuf>,
    /// When the launched process must have answered `initialize` (`INIT_LIMIT`).
    init_by: Option<Instant>,
    /// rust-analyzer's `experimental/serverStatus`: false while it loads the workspace.
    quiescent: bool,
    /// Commands received while `stop_process` waited for the old process: handled next, in order.
    backlog: VecDeque<Cmd>,
    /// The core's requests in flight (`Cmd::Request`), by their id in the `Mux`.
    core_replies: HashMap<String, oneshot::Sender<Result<Value, String>>>,
}

impl Actor {
    fn spawn(shared: Arc<Shared>, key: ServerKey, mut cfg: ServerConfig, file: Option<&Path>) -> Handle {
        cfg.settings = with_root(&cfg.settings, &key.root);
        let tsdk = file.and_then(|f| workspace_tsdk(&cfg.settings, &key.root, f));
        let (tx, rx) = mpsc::unbounded_channel();
        let state = Arc::new(Mutex::new(LspState::Starting));
        let log = Arc::new(Log { server: key.to_string(), sink: shared.sink.clone(), text: Mutex::default() });
        // Set by each launch (`launch`), which knows whether the project is trusted.
        let mux = Mux::new(MuxConfig { root: key.root.clone(), init_options: Value::Null, settings: Value::Null });
        let pid = Arc::new(Mutex::new(None));
        let actor = Actor {
            shared,
            key,
            cfg,
            tx: tx.clone(),
            rx,
            state: state.clone(),
            log: log.clone(),
            pid: pid.clone(),
            mux,
            clients: HashSet::new(),
            launch_no: 0,
            stdin: None,
            guard: None,
            stderr_task: None,
            ran: false,
            crashes: VecDeque::new(),
            restart_at: None,
            idle_since: None,
            progress: HashSet::new(),
            restricted: false,
            tsdk,
            init_by: None,
            quiescent: true,
            backlog: VecDeque::new(),
            core_replies: HashMap::new(),
        };
        tokio::spawn(actor.run());
        Handle { tx, state, log, pid }
    }

    fn set_state(&self, s: LspState) {
        if matches!(s, LspState::Stopped | LspState::Failed { .. } | LspState::Restricted) {
            self.clear_diagnostics();
        }
        *self.state.lock().unwrap() = s.clone();
        self.shared.sink.to_all(CoreEvent::LspStatus { server: self.key.to_string(), state: s });
    }

    /// Kept for windows that open later, and sent to every window (not through the LSP clients: the
    /// library shows one view per file, and the Problems panel needs them all).
    fn store_diagnostics(&self, message: &Value) {
        let (Some(uri), Some(diagnostics)) = (message.pointer("/params/uri").and_then(Value::as_str), message.pointer("/params/diagnostics")) else { return };
        self.shared.publish(&self.key.to_string(), uri, diagnostics);
    }

    /// A stopped or failed server's diagnostics are stale: cleared everywhere.
    fn clear_diagnostics(&self) {
        self.shared.clear(&self.key.to_string());
    }

    fn busy(&self) -> bool {
        !self.progress.is_empty() || !self.quiescent
    }

    /// Progress notifications make a running server busy (status bar), then idle again.
    fn track_progress(&mut self, msg: &Value) {
        match msg.get("method").and_then(Value::as_str) {
            Some("$/progress") => {
                let token = msg.pointer("/params/token").map(Value::to_string).unwrap_or_default();
                match msg.pointer("/params/value/kind").and_then(Value::as_str) {
                    Some("begin") => self.progress.insert(token),
                    Some("end") => self.progress.remove(&token),
                    _ => return,
                };
            }
            Some("experimental/serverStatus") => self.quiescent = msg.pointer("/params/quiescent").and_then(Value::as_bool).unwrap_or(true),
            _ => return,
        }
        let busy = self.busy();
        if matches!(*self.state.lock().unwrap(), LspState::Running { busy: b } if b != busy) {
            self.set_state(LspState::Running { busy });
        }
    }

    /// No process, none coming by itself: requests fail at once.
    fn failed(&self) -> bool {
        matches!(*self.state.lock().unwrap(), LspState::Failed { .. } | LspState::Restricted)
    }

    /// Whether the project is not trusted now (reads the disk: links are resolved).
    /// Whether the project is not trusted now, and the folder the process runs in: the root on disk, so a process
    /// started through a link does not look up the configuration (`.cargo`, `rust-toolchain.toml`) along the link's
    /// path. Reads the disk, off the async threads.
    fn place(&self) -> impl Future<Output = (bool, PathBuf)> + Send + 'static {
        let (trusted, root) = (self.shared.trusted.clone(), self.key.root.clone());
        let fallback = root.clone();
        async move { tokio::task::spawn_blocking(move || (!trusted(&root), absinthe_core::trust::canonical(&root))).await.unwrap_or((true, fallback)) }
    }

    /// `languages.toml`'s settings, the user's over them, then restricted mode's over everything (nothing undoes it).
    fn settings(&self) -> Value {
        let mut settings = self.cfg.settings.clone();
        if let Some(sdk) = self.tsdk.as_ref().filter(|_| !self.restricted) {
            settings["typescript"]["tsdk"] = json!(sdk.display().to_string());
        }
        if let Some(user) = self.shared.overrides.lock().unwrap().get(&self.cfg.id) {
            settings = merge(&settings, user);
        }
        match self.cfg.restricted.as_ref().filter(|r| self.restricted && !r.settings.is_null()) {
            Some(r) => merge(&settings, &r.settings),
            None => settings,
        }
    }

    fn init_options(&self) -> Value {
        match self.cfg.restricted.as_ref().filter(|r| self.restricted && !r.init_options.is_null()) {
            Some(r) => merge(&self.cfg.init_options, &r.init_options),
            None => self.cfg.init_options.clone(),
        }
    }

    async fn route(&mut self, routes: Vec<Route>) {
        for r in routes {
            match r {
                Route::Server(msg) => {
                    // A write error means the process is gone: its reader reports the exit.
                    if let Some(stdin) = self.stdin.as_mut() {
                        let _ = write_message(stdin, &msg).await;
                    }
                }
                Route::Client(c, message) => Lsp(self.shared.clone()).answer(&c, &self.key, message),
                Route::AllClients(message) if message["method"] == "textDocument/publishDiagnostics" => self.store_diagnostics(&message),
                Route::AllClients(message) => {
                    let lsp = Lsp(self.shared.clone());
                    for c in &self.clients {
                        for server in lsp.names_for(c, &self.key) {
                            self.shared.sink.to_window(c, CoreEvent::LspMessage { server, message: message.clone() });
                        }
                    }
                }
                Route::Log(text) => self.log.push(&format!("{text}\n")),
                Route::CoreReply { id, result } => {
                    if let Some(reply) = self.core_replies.remove(&id) {
                        let _ = reply.send(result);
                    }
                }
                Route::Schema { id, uri } => {
                    let (dir, root, tx, launch_no) = (self.shared.registry.schemas_dir().map(Path::to_path_buf), self.key.root.clone(), self.tx.clone(), self.launch_no);
                    tokio::spawn(async move {
                        let text = tokio::task::spawn_blocking(move || schema_text(dir.as_deref(), &root, &uri)).await.unwrap_or_else(|_| "{}".into());
                        let _ = tx.send(Cmd::Answer { launch_no, msg: json!({ "jsonrpc": "2.0", "id": id, "result": text }) });
                    });
                }
                Route::ApplyEdit { id, edit } => {
                    // Applying takes the core's locks and posts the documents' changes to this task: not awaited here.
                    let (applying, tx, launch_no) = (self.shared.edits.apply(edit), self.tx.clone(), self.launch_no);
                    tokio::spawn(async move {
                        let applied = applying.await;
                        let _ = tx.send(Cmd::Answer { launch_no, msg: json!({ "jsonrpc": "2.0", "id": id, "result": { "applied": applied } }) });
                    });
                }
            }
        }
    }

    async fn launch(&mut self) {
        self.restart_at = None;
        self.ran = false;
        self.progress.clear();
        self.quiescent = true;
        let (restricted, cwd) = self.place().await;
        self.restricted = restricted;
        self.mux.set_settings(self.settings());
        self.mux.set_init_options(self.init_options());
        if self.restricted && self.cfg.restricted.is_none() {
            // Kept with its documents: trusting the project starts it (`Retrust`).
            self.kill();
            let routes = self.mux.abort();
            self.route(routes).await;
            self.set_state(LspState::Restricted);
            return;
        }
        self.set_state(LspState::Starting);
        let (program, args) = match self.shared.launcher.prepare(&self.cfg, &cwd).await {
            Ok(command) => command,
            Err((message, install)) => {
                self.log.push(&format!("{message}\n"));
                self.give_up(message, install).await;
                return;
            }
        };
        let p = match self.shared.launcher.launch(&program, &args, &cwd, &self.cfg.env) {
            Ok(p) => p,
            Err(e) => {
                let message = if e.kind() == io::ErrorKind::NotFound {
                    tr!("rs.lsp.supervisor.was_not_found_the_server", program = program, a0 = self.cfg.id)
                } else {
                    tr!("rs.lsp.supervisor.could_not_start", program = program, e = e)
                };
                self.log.push(&format!("{message}\n"));
                self.give_up(message, self.cfg.install.clone()).await;
                return;
            }
        };
        self.launch_no += 1;
        let (launch_no, tx) = (self.launch_no, self.tx.clone());
        tokio::spawn(async move {
            let mut out = BufReader::new(p.stdout);
            let error = loop {
                match read_message(&mut out).await {
                    Ok(Some(msg)) => {
                        if tx.send(Cmd::FromServer { launch_no, msg }).is_err() {
                            return;
                        }
                    }
                    Ok(None) => break None,
                    Err(e) => break Some(e.to_string()),
                }
            };
            let _ = tx.send(Cmd::Exited { launch_no, error });
        });
        let log = self.log.clone();
        let mut err = p.stderr;
        self.stderr_task = Some(tokio::spawn(async move {
            let mut buf = vec![0; 8192];
            while let Ok(n) = err.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                log.push(&String::from_utf8_lossy(&buf[..n]));
            }
        }));
        self.stdin = Some(p.stdin);
        *self.pid.lock().unwrap() = p.pid;
        self.guard = Some(p.guard);
        self.init_by = Some(Instant::now() + INIT_LIMIT);
        let routes = self.mux.start();
        self.route(routes).await;
    }

    /// The end of the server's stderr and log: its own words, shown with a failure (why a Tailwind that does not start
    /// on macOS stops, for instance).
    fn last_words(&self) -> String {
        let log = self.log.text();
        log.chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect::<String>().trim().to_string()
    }

    async fn give_up(&mut self, message: String, install: Option<String>) {
        self.kill();
        let routes = self.mux.abort();
        self.route(routes).await;
        self.set_state(LspState::Failed { message, install });
    }

    fn kill(&mut self) {
        self.stdin = None;
        *self.pid.lock().unwrap() = None;
        self.guard = None;
    }

    async fn on_exit(&mut self, error: Option<String>) {
        self.kill();
        if let Some(task) = self.stderr_task.take() {
            // The pipe closes with the process: its last words explain the exit.
            let _ = tokio::time::timeout(Duration::from_millis(500), task).await;
        }
        if let Some(e) = &error {
            self.log.push(&tr!("rs.lsp.supervisor.unreadable_server_stream", e = e));
        }
        let tail = self.last_words();
        if !self.ran {
            let headline = tr!("rs.lsp.supervisor.stopped_before_being_ready", a0 = self.cfg.command);
            self.log.push(&format!("{headline}\n"));
            let message = format!("{headline}\n{tail}");
            self.give_up(message, self.cfg.install.clone()).await;
            return;
        }
        let now = Instant::now();
        while self.crashes.front().is_some_and(|t| now.duration_since(*t) > RESTART_WINDOW) {
            self.crashes.pop_front();
        }
        self.crashes.push_back(now);
        if self.crashes.len() > MAX_RESTARTS {
            let message = tr!("rs.lsp.supervisor.stopped_times_in_min_it", a0 = self.cfg.id, a1 = self.crashes.len(), a2 = RESTART_WINDOW.as_secs() / 60);
            self.log.push(&format!("{message}\n"));
            self.give_up(format!("{message}\n{tail}"), None).await;
            return;
        }
        let routes = self.mux.abort();
        self.route(routes).await;
        self.set_state(LspState::Restarting { attempt: self.crashes.len() as u32 });
        self.restart_at = Some(now + BACKOFF);
    }

    /// « Redémarrer », or a change of mode (`Retrust`): stopped, then launched again.
    async fn relaunch(&mut self) {
        self.crashes.clear();
        self.stop_process().await;
        // Asked to shut down meanwhile: not relaunched (the backlog's `Shutdown` comes next).
        if !self.backlog.iter().any(|c| matches!(c, Cmd::Shutdown(_))) {
            self.launch().await;
        }
    }

    /// `shutdown`, then `exit`, then kill: at most 2 × 2 s.
    async fn stop_process(&mut self) {
        if self.stdin.is_some() && self.mux.is_initialized() {
            let shutdown = json!({ "jsonrpc": "2.0", "id": SHUTDOWN_ID, "method": "shutdown" });
            let exit = json!({ "jsonrpc": "2.0", "method": "exit" });
            self.route(vec![Route::Server(shutdown)]).await;
            let launch_no = self.launch_no;
            let _ = tokio::time::timeout(GRACE, async {
                while let Some(cmd) = self.rx.recv().await {
                    match cmd {
                        Cmd::FromServer { launch_no: g, msg } if g == launch_no && msg.get("id") == Some(&json!(SHUTDOWN_ID)) => return,
                        Cmd::Exited { launch_no: g, .. } if g == launch_no => return,
                        Cmd::FromServer { .. } | Cmd::Exited { .. } | Cmd::Answer { .. } => {}
                        cmd => self.backlog.push_back(cmd),
                    }
                }
            })
            .await;
            self.route(vec![Route::Server(exit)]).await;
            let _ = tokio::time::timeout(GRACE, async {
                while let Some(cmd) = self.rx.recv().await {
                    match cmd {
                        Cmd::Exited { launch_no: g, .. } if g == launch_no => return,
                        Cmd::FromServer { .. } | Cmd::Exited { .. } | Cmd::Answer { .. } => {}
                        cmd => self.backlog.push_back(cmd),
                    }
                }
            })
            .await;
        }
        self.kill();
        let routes = self.mux.abort();
        self.route(routes).await;
    }

    /// Idle for long enough: leave the map (unless a command is already on its way) and stop.
    fn retire(&mut self) -> bool {
        let mut servers = self.shared.servers.lock().unwrap();
        if !self.rx.is_empty() {
            return false;
        }
        servers.remove(&self.key);
        true
    }

    async fn run(mut self) {
        self.launch().await;
        loop {
            let idle_at = self.idle_since.filter(|_| self.mux.open_documents() == 0).map(|t| t + IDLE);
            let cmd = if let Some(cmd) = self.backlog.pop_front() { Some(cmd) } else { tokio::select! {
                cmd = self.rx.recv() => cmd,
                _ = tokio::time::sleep_until(idle_at.unwrap_or_else(Instant::now)), if idle_at.is_some() => {
                    if self.retire() {
                        self.stop_process().await;
                        self.set_state(LspState::Stopped);
                        return;
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(self.restart_at.unwrap_or_else(Instant::now)), if self.restart_at.is_some() => {
                    self.launch().await;
                    continue;
                }
                // Alive but silent: given up with what it wrote, rather than « starting » for ever.
                _ = tokio::time::sleep_until(self.init_by.unwrap_or_else(Instant::now)), if self.init_by.is_some() && self.mux.is_initializing() => {
                    let message = tr!("rs.lsp.supervisor.no_answer_to_initialize", a0 = self.cfg.id, a1 = INIT_LIMIT.as_secs());
                    let tail = self.last_words(); // before the headline goes to the log: shown once
                    self.log.push(&format!("{message}\n"));
                    self.give_up(format!("{message}\n{tail}"), self.cfg.install.clone()).await;
                    continue;
                }
            } };
            let Some(cmd) = cmd else { return };
            match cmd {
                Cmd::Open { uri, language_id, version, text } => {
                    self.idle_since = None;
                    let routes = self.mux.did_open(&uri, &language_id, version, text);
                    self.route(routes).await;
                }
                Cmd::Change { uri, version, changes, after } => {
                    let routes = self.mux.did_change(&uri, version, &changes, &after);
                    self.route(routes).await;
                }
                Cmd::Save { uri } => {
                    let routes = self.mux.did_save(&uri);
                    self.route(routes).await;
                }
                Cmd::Close { uri } => {
                    let routes = self.mux.did_close(&uri);
                    self.route(routes).await;
                    if self.mux.open_documents() == 0 {
                        self.idle_since = Some(Instant::now());
                    }
                }
                Cmd::Client { client, msg } => {
                    self.clients.insert(client.clone());
                    let mut routes = self.mux.client_message(&client, msg);
                    if self.failed() {
                        routes.extend(self.mux.abort());
                    }
                    self.route(routes).await;
                }
                Cmd::Request { id, method, params, reply } => match self.mux.core_request(id.clone(), &method, params) {
                    Some(routes) => {
                        self.core_replies.insert(id, reply);
                        self.route(routes).await;
                    }
                    None => {
                        let _ = reply.send(Err(tr!("rs.lsp.supervisor.the_server_is_starting").into()));
                    }
                },
                Cmd::CancelCore(id) => {
                    self.core_replies.remove(&id);
                    let routes = self.mux.cancel_core(&id);
                    self.route(routes).await;
                }
                Cmd::ClientGone(client) => {
                    self.clients.remove(&client);
                    let routes = self.mux.client_gone(&client);
                    self.route(routes).await;
                }
                Cmd::Settings => {
                    // The user's settings are in `overrides` already: merged where they belong (`settings`).
                    let settings = self.settings();
                    self.mux.set_settings(settings.clone());
                    // rust-analyzer ignores `settings` and asks `workspace/configuration` again: answered from the new ones.
                    if self.mux.is_initialized() {
                        let change = json!({ "jsonrpc": "2.0", "method": "workspace/didChangeConfiguration", "params": { "settings": settings } });
                        self.route(vec![Route::Server(change)]).await;
                    }
                }
                Cmd::Retrust => {
                    let restricted = self.place().await.0;
                    // Only a server whose mode changes starts again; one that stopped idling starts in it later.
                    if restricted != self.restricted && !matches!(*self.state.lock().unwrap(), LspState::Stopped) {
                        self.relaunch().await;
                    }
                }
                Cmd::Restart => self.relaunch().await,
                Cmd::Stop(ack) => {
                    self.restart_at = None;
                    self.stop_process().await;
                    self.set_state(LspState::Stopped);
                    let _ = ack.send(());
                }
                Cmd::Trim if !self.idle_since.is_some_and(|t| t.elapsed() >= TRIM_GRACE) => {}
                Cmd::StopIfIdle | Cmd::Trim => {
                    if self.mux.open_documents() == 0 && self.retire() {
                        self.stop_process().await;
                        self.set_state(LspState::Stopped);
                        return;
                    }
                }
                Cmd::Shutdown(ack) => {
                    self.stop_process().await;
                    self.set_state(LspState::Stopped);
                    let _ = ack.send(());
                    return;
                }
                Cmd::FromServer { launch_no, msg } if launch_no == self.launch_no => {
                    let was = self.mux.is_initialized();
                    self.track_progress(&msg);
                    let routes = self.mux.server_message(msg);
                    self.route(routes).await;
                    if !was && self.mux.is_initialized() {
                        self.ran = true;
                        self.set_state(LspState::Running { busy: self.busy() });
                    } else if !was && !self.mux.is_initializing() && self.stdin.is_some() {
                        let message = tr!("rs.lsp.supervisor.refused_initialization_see_output", a0 = self.cfg.id);
                        self.give_up(format!("{message}\n{}", self.last_words()), None).await;
                    }
                }
                Cmd::Exited { launch_no, error } if launch_no == self.launch_no && self.stdin.is_some() => self.on_exit(error).await,
                Cmd::Answer { launch_no, msg } if launch_no == self.launch_no => self.route(vec![Route::Server(msg)]).await,
                Cmd::FromServer { .. } | Cmd::Exited { .. } | Cmd::Answer { .. } => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::Process;
    use absinthe_core::events::RecordingSink;
    use absinthe_core::fs::LocalFs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncWriteExt, duplex, split};

    #[derive(Clone, Copy, PartialEq)]
    enum Behavior {
        Normal,
        /// Crashes right after answering `initialize`, on the first `n` launches.
        CrashAfterInit(usize),
        /// Prints an error and exits at once (rustup's proxy without the component).
        ExitAtOnce,
        Missing,
        /// What the server needs is not on the machine (the Rust toolchain for rust-analyzer).
        NoToolchain,
    }

    struct Fake {
        behavior: Behavior,
        launches: AtomicUsize,
        /// (launch number, message received)
        received: Arc<Mutex<Vec<(usize, Value)>>>,
        /// The environment given to each launch.
        envs: Mutex<Vec<std::collections::BTreeMap<String, String>>>,
    }

    impl Fake {
        fn new(behavior: Behavior) -> Arc<Self> {
            Arc::new(Fake { behavior, launches: AtomicUsize::new(0), received: Arc::default(), envs: Mutex::default() })
        }
        fn launches(&self) -> usize {
            self.launches.load(Ordering::SeqCst)
        }
        fn received(&self, launch: usize) -> Vec<Value> {
            self.received.lock().unwrap().iter().filter(|(n, _)| *n == launch).map(|(_, v)| v.clone()).collect()
        }
    }

    impl Launcher for Fake {
        fn prepare<'a>(&'a self, cfg: &'a ServerConfig, _cwd: &'a Path) -> BoxFuture<'a, Result<(String, Vec<String>), crate::process::Missing>> {
            let toolchain = self.behavior == Behavior::NoToolchain;
            Box::pin(async move {
                if toolchain {
                    return Err(("La chaîne Rust n'est pas installée".into(), Some("rustup-init".into())));
                }
                Ok((cfg.command.clone(), cfg.args.clone()))
            })
        }

        fn launch(&self, _command: &str, _args: &[String], cwd: &Path, env: &std::collections::BTreeMap<String, String>) -> io::Result<Process> {
            self.envs.lock().unwrap().push(env.clone());
            // `workspace/symbol`: a server rooted in `…/silent` never answers, one in `…/failing` answers an error.
            let (silent, failing) = (cwd.ends_with("silent"), cwd.ends_with("failing"));
            let inside = path_to_uri(&cwd.join("a.rs"));
            let outside = path_to_uri(&std::env::temp_dir().join("elsewhere").join("b.rs"));
            let n = self.launches.fetch_add(1, Ordering::SeqCst) + 1;
            if self.behavior == Behavior::Missing {
                return Err(io::ErrorKind::NotFound.into());
            }
            let (core, server) = duplex(1 << 20);
            let (core_err, mut server_err) = duplex(4096);
            let (core_out, core_in) = split(core);
            let (kill_tx, mut kill_rx) = oneshot::channel::<()>();
            let (behavior, received) = (self.behavior, self.received.clone());
            tokio::spawn(async move {
                if behavior == Behavior::ExitAtOnce {
                    let _ = server_err.write_all(b"error: Unknown binary 'rust-analyzer.exe' in official toolchain").await;
                    return;
                }
                let (r, mut w) = split(server);
                let mut r = BufReader::new(r);
                loop {
                    let msg = tokio::select! {
                        m = read_message(&mut r) => m,
                        _ = &mut kill_rx => return,
                    };
                    let Ok(Some(msg)) = msg else { return };
                    received.lock().unwrap().push((n, msg.clone()));
                    let answer = match msg["method"].as_str() {
                        Some("initialize") => Some(json!({ "capabilities": { "textDocumentSync": 2, "hoverProvider": true, "completionProvider": {} } })),
                        Some("textDocument/completion") => Some(json!([{ "label": format!("item{n}") }])),
                        Some("shutdown") => Some(Value::Null),
                        Some("textDocument/hover") => Some(json!({ "contents": "doc" })),
                        Some("workspace/symbol") if silent => None,
                        Some("workspace/symbol") if failing => {
                            let _ = write_message(&mut w, &json!({ "jsonrpc": "2.0", "id": msg["id"], "error": { "code": -32603, "message": "panne" } })).await;
                            None
                        }
                        Some("workspace/symbol") => Some(json!([
                            { "name": msg["params"]["query"], "kind": 12, "containerName": "m", "location": { "uri": inside, "range": { "start": { "line": 3, "character": 4 }, "end": { "line": 3, "character": 8 } } } },
                            { "name": "ailleurs", "kind": 12, "location": { "uri": outside, "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } } } },
                        ])),
                        Some("exit") => return,
                        _ => None,
                    };
                    if let Some(result) = answer {
                        let _ = write_message(&mut w, &json!({ "jsonrpc": "2.0", "id": msg["id"], "result": result })).await;
                    }
                    // Tests make the server send any message (progress, logs) through the core.
                    if msg["method"] == "test/emit" {
                        let _ = write_message(&mut w, &msg["params"]).await;
                    }
                    if msg["method"] == "workspace/executeCommand" {
                        let edit = json!({ "jsonrpc": "2.0", "id": "edit-1", "method": "workspace/applyEdit", "params": { "edit": { "changes": {} } } });
                        let _ = write_message(&mut w, &edit).await;
                    }
                    if msg["method"] == "textDocument/didOpen" {
                        let uri = msg["params"]["textDocument"]["uri"].clone();
                        let d = json!({ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } }, "message": "erreur", "severity": 1 });
                        let publish = json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": [d] } });
                        let _ = write_message(&mut w, &publish).await;
                    }
                    if matches!(behavior, Behavior::CrashAfterInit(k) if n <= k) && msg["method"] == "initialize" {
                        return;
                    }
                }
            });
            Ok(Process { stdin: Box::new(core_in), stdout: Box::new(core_out), stderr: Box::new(core_err), guard: Box::new(kill_tx), pid: None })
        }
    }

    fn key() -> ServerKey {
        ServerKey { server: "rust-analyzer".into(), root: std::env::temp_dir().join("p") }
    }

    fn file() -> PathBuf {
        key().root.join("src").join("main.rs")
    }

    /// Records the edits it is asked to apply, and says they were applied.
    #[derive(Default)]
    struct Edits(Mutex<Vec<Value>>);

    impl EditHandler for Edits {
        fn apply(&self, edit: Value) -> BoxFuture<'static, bool> {
            self.0.lock().unwrap().push(edit);
            Box::pin(async { true })
        }
    }

    fn lsp(fake: &Arc<Fake>) -> (Lsp, Arc<RecordingSink>) {
        lsp_with(fake, Arc::new(Edits::default()))
    }

    fn lsp_with(fake: &Arc<Fake>, edits: Arc<Edits>) -> (Lsp, Arc<RecordingSink>) {
        lsp_trusting(fake, edits, Arc::new(|_: &Path| true))
    }

    fn lsp_trusting(fake: &Arc<Fake>, edits: Arc<Edits>, trusted: Trusted) -> (Lsp, Arc<RecordingSink>) {
        let sink = Arc::new(RecordingSink::default());
        // As the user would declare it, with the command that installs it.
        let user = r#"
            [[server]]
            id = "rust-analyzer"
            command = "rust-analyzer"
            languages = ["rust"]
            root_markers = ["Cargo.toml"]
            install = "rustup component add rust-analyzer"
            env = { HTTPS_PROXY = "http://127.0.0.1:9" }
        "#;
        let (registry, _) = Registry::load(Some(user));
        (Lsp::new(registry, Arc::new(LocalFs), sink.clone(), fake.clone(), edits, trusted), sink)
    }

    #[tokio::test(start_paused = true)]
    async fn apply_edit_answer_reaches_server() {
        let fake = Fake::new(Behavior::Normal);
        let edits = Arc::new(Edits::default());
        let (lsp, _sink) = lsp_with(&fake, edits.clone());
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        // A code action's command: the server asks the core to apply its edit.
        lsp.client_message(&key(), &WindowId::from("w1"), json!({ "jsonrpc": "2.0", "id": 1, "method": "workspace/executeCommand", "params": { "command": "importer" } }));
        until("réponse au serveur", || fake.received(1).iter().any(|m| m["id"] == "edit-1")).await;
        assert_eq!(*edits.0.lock().unwrap(), [json!({ "changes": {} })]);
        let answer = fake.received(1).into_iter().find(|m| m["id"] == "edit-1").unwrap();
        assert_eq!(answer, json!({ "jsonrpc": "2.0", "id": "edit-1", "result": { "applied": true } }));
    }

    #[tokio::test(start_paused = true)]
    async fn the_servers_environment_reaches_its_launcher() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("lancé", || fake.launches() == 1).await;
        assert_eq!(fake.envs.lock().unwrap()[0].get("HTTPS_PROXY").map(String::as_str), Some("http://127.0.0.1:9"));
    }

    fn states(sink: &RecordingSink) -> Vec<LspState> {
        sink.0.lock().unwrap().iter().filter_map(|(_, e)| if let CoreEvent::LspStatus { state, .. } = e { Some(state.clone()) } else { None }).collect()
    }

    fn messages_to(sink: &RecordingSink, window: &str) -> Vec<Value> {
        sink.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(w, e)| match e {
                CoreEvent::LspMessage { message, .. } if w.as_ref().is_some_and(|w| w.0 == window) => Some(message.clone()),
                _ => None,
            })
            .collect()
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
    async fn client_messages_reach_server_and_back() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        let w1 = WindowId::from("w1");
        lsp.client_message(&key(), &w1, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        until("initialize répondu", || !messages_to(&sink, "w1").is_empty()).await;
        assert_eq!(messages_to(&sink, "w1")[0]["result"]["capabilities"]["hoverProvider"], true);
        let hover = json!({ "jsonrpc": "2.0", "id": 2, "method": "textDocument/hover", "params": { "textDocument": { "uri": path_to_uri(&file()) }, "position": { "line": 0, "character": 3 } } });
        lsp.client_message(&key(), &w1, hover);
        until("survol répondu", || messages_to(&sink, "w1").len() == 2).await;
        assert_eq!(messages_to(&sink, "w1")[1], json!({ "jsonrpc": "2.0", "id": 2, "result": { "contents": "doc" } }));
        assert_eq!(lsp.state(&key()), Some(LspState::Running { busy: false }));
        let methods: Vec<Value> = fake.received(1).iter().map(|m| m["method"].clone()).collect();
        assert_eq!(methods, [json!("initialize"), json!("initialized"), json!("textDocument/didOpen"), json!("textDocument/hover")], "one initialize: the window's is answered by the core");
    }

    #[tokio::test(start_paused = true)]
    async fn core_request_reaches_running_servers_only() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        let root = key().root;
        let ask = |k: ServerKey| { let lsp = lsp.clone(); async move { lsp.ask(&k, "workspace/symbol", json!({ "query": "main" }), Duration::from_secs(2)).await } };
        assert!(ask(key()).await.is_err(), "not started for it");
        assert!(lsp.running_under(&root).is_empty());
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        until("serveur prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        assert_eq!(lsp.running_under(&root), [key()]);
        let answer = ask(key()).await.unwrap();
        assert_eq!(answer[0]["name"], "main");
        assert!(sink.0.lock().unwrap().iter().all(|(_, e)| !matches!(e, CoreEvent::LspMessage { .. })), "no window hears it");
    }

    #[tokio::test(start_paused = true)]
    async fn workspace_symbols_merge_and_leave_out_late_and_failing_servers() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _) = lsp(&fake);
        let root = std::env::temp_dir().join("wsym");
        let at = |dir: &str| ServerKey { server: "rust-analyzer".into(), root: if dir.is_empty() { root.clone() } else { root.join(dir) } };
        let keys = [at(""), at("silent"), at("failing")];
        for k in &keys {
            lsp.open(k, &file(), 1, Rope::from_str("fn main() {}"));
        }
        until("serveurs prêts", || keys.iter().all(|k| lsp.state(k) == Some(LspState::Running { busy: false }))).await;
        let start = Instant::now();
        let symbols = lsp.workspace_symbols(&root, "main", Duration::from_secs(2)).await;
        assert!(start.elapsed() >= Duration::from_secs(2) && start.elapsed() < Duration::from_secs(3), "the silent one is waited for 2 s, no more");
        // The answering server's symbol in the project; its symbol elsewhere, the failing and the silent servers: out.
        assert_eq!(symbols.len(), 1, "{symbols:?}");
        assert_eq!((symbols[0].name.as_str(), symbols[0].container.as_deref(), symbols[0].path.clone()), ("main", Some("m"), root.join("a.rs")));
        assert_eq!(symbols[0].range["start"]["line"], 3);
        // The silent server is told to stop.
        until("annulation envoyée", || {
            fake.received.lock().unwrap().iter().any(|(_, m)| m["method"] == "$/cancelRequest" && m["params"]["id"].as_str().is_some_and(|id| id.starts_with("absinthe-core:")))
        }).await;
    }

    #[tokio::test(start_paused = true)]
    async fn channel_merges_the_servers_of_a_file() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        let keys = [key(), ServerKey { server: "rust-analyzer".into(), root: std::env::temp_dir().join("q") }];
        for k in &keys {
            lsp.open(k, &file(), 1, Rope::from_str("fn main() {}"));
        }
        let name = lsp.channel(&keys).unwrap();
        assert_eq!(lsp.channel(&keys[..1]).unwrap(), keys[0].to_string(), "one server: its own key");
        let w1 = WindowId::from("w1");
        let on_channel = || -> Vec<Value> {
            sink.0.lock().unwrap().iter().filter_map(|(_, e)| match e {
                CoreEvent::LspMessage { server, message } if *server == name => Some(message.clone()),
                _ => None,
            }).collect()
        };
        lsp.channel_message(&name, &w1, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).unwrap();
        until("initialize répondu", || !on_channel().is_empty()).await;
        assert_eq!(on_channel()[0]["result"]["capabilities"]["hoverProvider"], true);
        let completion = json!({ "jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": { "textDocument": { "uri": path_to_uri(&file()) }, "position": { "line": 0, "character": 3 } } });
        lsp.channel_message(&name, &w1, completion).unwrap();
        until("complétion répondue", || on_channel().len() == 2).await;
        let labels: Vec<Value> = on_channel()[1]["result"]["items"].as_array().unwrap().iter().map(|i| i["label"].clone()).collect();
        assert_eq!(labels.len(), 2, "one item from each server: {labels:?}");
        assert_eq!(on_channel()[1]["id"], 2);
        assert!(lsp.channel_message("inconnu", &w1, json!({})).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn commands_sent_during_restart_reach_the_new_process() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        // Both queued before the actor runs: the open arrives while it waits for the old process to stop.
        lsp.restart(&key());
        let other = key().root.join("src").join("lib.rs");
        lsp.open(&key(), &other, 1, Rope::from_str("pub fn f() {}"));
        until("relancé", || fake.launches() == 2 && lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        let uri = json!(path_to_uri(&other));
        until("ouvert dans le nouveau processus", || fake.received(2).iter().any(|m| m["method"] == "textDocument/didOpen" && m["params"]["textDocument"]["uri"] == uri)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopped_server_has_no_process_until_restarted() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        lsp.stop(&key()).await;
        assert_eq!((lsp.state(&key()), lsp.processes().len(), fake.launches()), (Some(LspState::Stopped), 0, 1));
        lsp.restart(&key());
        until("relancé", || fake.launches() == 2 && lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_during_restart_is_not_lost() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        lsp.restart(&key());
        lsp.shutdown_all().await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(fake.launches(), 1, "not relaunched after the shutdown");
        assert_eq!(states(&sink).last(), Some(&LspState::Stopped));
    }

    #[tokio::test(start_paused = true)]
    async fn supervisor_gives_up_after_three_crashes() {
        let fake = Fake::new(Behavior::CrashAfterInit(usize::MAX));
        let (lsp, sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        until("en échec", || matches!(lsp.state(&key()), Some(LspState::Failed { .. }))).await;
        assert_eq!(fake.launches(), 4, "the first launch and 3 relaunches");
        let restarts: Vec<LspState> = states(&sink).into_iter().filter(|s| matches!(s, LspState::Restarting { .. })).collect();
        assert_eq!(restarts, [LspState::Restarting { attempt: 1 }, LspState::Restarting { attempt: 2 }, LspState::Restarting { attempt: 3 }]);
        let Some(LspState::Failed { message, install }) = lsp.state(&key()) else { unreachable!() };
        assert!(message.contains("4 fois en 3 min"), "{message}");
        assert_eq!(install, None, "installed: nothing to propose");
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!(fake.launches(), 4, "no more relaunches");
        // « Redémarrer » tries again.
        lsp.restart(&key());
        until("relancé", || fake.launches() == 5).await;
    }

    #[tokio::test(start_paused = true)]
    async fn restart_replays_open_documents() {
        let fake = Fake::new(Behavior::CrashAfterInit(1));
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("fn main() {}"));
        lsp.change(&key(), &file(), 2, vec![json!([12, [0, "\n"]])], Rope::from_str("fn main() {}\n"));
        until("relancé et prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        assert_eq!(fake.launches(), 2);
        until("didOpen renvoyé", || fake.received(2).iter().any(|m| m["method"] == "textDocument/didOpen")).await;
        let open = fake.received(2).into_iter().find(|m| m["method"] == "textDocument/didOpen").unwrap();
        assert_eq!(open["params"]["textDocument"]["text"], "fn main() {}\n");
        assert_eq!(open["params"]["textDocument"]["version"], 2);
    }

    #[tokio::test(start_paused = true)]
    async fn idle_server_is_stopped() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        lsp.close(&key(), &file());
        tokio::time::sleep(IDLE - Duration::from_secs(5)).await;
        assert_eq!(lsp.state(&key()), Some(LspState::Running { busy: false }), "not before 10 minutes");
        until("arrêté", || lsp.state(&key()).is_none()).await;
        let methods: Vec<Value> = fake.received(1).iter().map(|m| m["method"].clone()).collect();
        assert!(methods.ends_with(&[json!("textDocument/didClose"), json!("shutdown"), json!("exit")]), "{methods:?}");
        // The next document starts it again.
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("relancé", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        assert_eq!(fake.launches(), 2);
    }

    /// Over the memory budget (`stop_idle`), a server with no open document stops only after `TRIM_GRACE`: closing the
    /// last tab before opening the next does not throw its index away.
    #[tokio::test(start_paused = true)]
    async fn over_budget_an_idle_server_stops_after_its_grace() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        lsp.stop_idle();
        lsp.close(&key(), &file());
        tokio::time::sleep(Duration::from_secs(1)).await;
        lsp.stop_idle();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(lsp.state(&key()), Some(LspState::Running { busy: false }), "not right after the last tab closes");
        tokio::time::sleep(TRIM_GRACE).await;
        lsp.stop_idle();
        until("arrêté", || lsp.state(&key()).is_none()).await;
    }

    /// A trust change starts no server that stopped idling (Task 14 M10): the next document starts it, in the mode
    /// of that moment.
    #[tokio::test(start_paused = true)]
    async fn retrust_does_not_start_an_idle_stopped_server() {
        let trusted = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let flag = trusted.clone();
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp_trusting(&fake, Arc::new(Edits::default()), Arc::new(move |_: &Path| flag.load(Ordering::SeqCst)));
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        lsp.close(&key(), &file());
        until("arrêté", || lsp.state(&key()).is_none()).await;
        for now in [false, true] {
            trusted.store(now, Ordering::SeqCst);
            lsp.retrust();
            tokio::time::sleep(Duration::from_secs(60)).await;
            assert_eq!((fake.launches(), lsp.state(&key())), (1, None), "trusted: {now}");
        }
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("relancé", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        assert_eq!(fake.launches(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_server_reports_install_command() {
        let fake = Fake::new(Behavior::Missing);
        let (lsp, sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("en échec", || matches!(lsp.state(&key()), Some(LspState::Failed { .. }))).await;
        let Some(LspState::Failed { message, install }) = lsp.state(&key()) else { unreachable!() };
        assert!(message.contains("introuvable"), "{message}");
        assert_eq!(install.as_deref(), Some("rustup component add rust-analyzer"));
        // A window asking meanwhile gets an answer, not a timeout.
        lsp.client_message(&key(), &WindowId::from("w1"), json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        until("réponse", || !messages_to(&sink, "w1").is_empty()).await;
        assert!(messages_to(&sink, "w1")[0].get("error").is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn missing_toolchain_fails_before_launching() {
        let fake = Fake::new(Behavior::NoToolchain);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("en échec", || matches!(lsp.state(&key()), Some(LspState::Failed { .. }))).await;
        assert_eq!(fake.launches(), 0);
        let Some(LspState::Failed { message, install }) = lsp.state(&key()) else { unreachable!() };
        assert_eq!((message.as_str(), install.as_deref()), ("La chaîne Rust n'est pas installée", Some("rustup-init")));
        assert!(lsp.log(&key()).contains("La chaîne Rust"), "in « Sortie » too");
    }

    #[tokio::test(start_paused = true)]
    async fn server_that_exits_before_initialize_is_not_restarted() {
        let fake = Fake::new(Behavior::ExitAtOnce);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("en échec", || matches!(lsp.state(&key()), Some(LspState::Failed { .. }))).await;
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!(fake.launches(), 1);
        let Some(LspState::Failed { message, install }) = lsp.state(&key()) else { unreachable!() };
        assert!(message.contains("Unknown binary"), "stderr explains why: {message}");
        assert_eq!(install.as_deref(), Some("rustup component add rust-analyzer"));
        assert!(lsp.log(&key()).contains("Unknown binary"));
        assert!(lsp.log(&key()).ends_with("s'est arrêté avant d'être prêt.\n"), "the headline is in « Sortie » too");
    }

    fn diagnostics_events(sink: &RecordingSink) -> Vec<(Option<WindowId>, String, Value)> {
        sink.0.lock().unwrap().iter().filter_map(|(w, e)| if let CoreEvent::Diagnostics { uri, diagnostics, .. } = e { Some((w.clone(), uri.clone(), diagnostics.clone())) } else { None }).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn diagnostics_are_stored_and_emitted() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        let w1 = WindowId::from("w1");
        lsp.client_message(&key(), &w1, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("diagnostics", || !diagnostics_events(&sink).is_empty()).await;
        let (to, uri, d) = diagnostics_events(&sink).remove(0);
        assert_eq!((to, uri.as_str()), (None, path_to_uri(&file()).as_str()), "to every window");
        assert_eq!(d[0]["message"], "erreur");
        assert_eq!(lsp.diagnostics(), [(key().to_string(), uri.clone(), d)], "kept for windows that open later");
        assert!(messages_to(&sink, "w1").iter().all(|m| m["method"] != "textDocument/publishDiagnostics"), "not through the LSP client");
        // A stopped server's diagnostics are cleared.
        lsp.close(&key(), &file());
        lsp.stop_under(&key().root);
        until("arrêté", || lsp.state(&key()).is_none()).await;
        assert!(lsp.diagnostics().is_empty());
        assert_eq!(diagnostics_events(&sink).last().map(|(_, _, d)| d.clone()), Some(json!([])));
    }

    #[tokio::test(start_paused = true)]
    async fn stop_under_root_stops_its_servers() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        let other = ServerKey { server: "rust-analyzer".into(), root: std::env::temp_dir().join("q") };
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        lsp.open(&other, &other.root.join("a.rs"), 1, Rope::from_str("x"));
        until("prêts", || lsp.state(&key()) == Some(LspState::Running { busy: false }) && lsp.state(&other) == Some(LspState::Running { busy: false })).await;
        // Still used by an open document (another project with a nested root): kept.
        lsp.stop_under(&key().root);
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(lsp.state(&key()), Some(LspState::Running { busy: false }));
        lsp.close(&key(), &file());
        lsp.stop_under(&key().root);
        until("arrêté", || lsp.state(&key()).is_none()).await;
        assert_eq!(lsp.state(&other), Some(LspState::Running { busy: false }), "another root is left alone");
    }

    /// The fake server sends `msg` (a window's notification reaches it once it is initialized).
    fn emit(lsp: &Lsp, msg: Value) {
        lsp.client_message(&key(), &WindowId::from("w1"), json!({ "jsonrpc": "2.0", "method": "test/emit", "params": msg }));
    }

    fn notification(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "method": method, "params": params })
    }

    #[tokio::test(start_paused = true)]
    async fn progress_marks_server_busy() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        let progress = |kind: &str| notification("$/progress", json!({ "token": "rustAnalyzer/Indexing", "value": { "kind": kind, "title": "Indexing" } }));
        emit(&lsp, progress("begin"));
        until("occupé", || lsp.state(&key()) == Some(LspState::Running { busy: true })).await;
        emit(&lsp, progress("report"));
        emit(&lsp, progress("end"));
        until("libre", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        // rust-analyzer also says when it is loading the workspace.
        emit(&lsp, notification("experimental/serverStatus", json!({ "health": "ok", "quiescent": false })));
        until("occupé (serverStatus)", || lsp.state(&key()) == Some(LspState::Running { busy: true })).await;
        emit(&lsp, notification("experimental/serverStatus", json!({ "health": "ok", "quiescent": true })));
        until("libre (serverStatus)", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
    }

    fn log_events(sink: &RecordingSink) -> Vec<String> {
        sink.0.lock().unwrap().iter().filter_map(|(_, e)| if let CoreEvent::LspLog { text, .. } = e { Some(text.clone()) } else { None }).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn log_events_are_batched() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || matches!(lsp.state(&key()), Some(LspState::Running { .. }))).await;
        for m in ["un", "deux", "trois"] {
            emit(&lsp, notification("window/logMessage", json!({ "type": 3, "message": m })));
        }
        until("journal", || lsp.log(&key()).contains("trois")).await;
        assert!(log_events(&sink).is_empty(), "not before 200 ms");
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(log_events(&sink), ["un\ndeux\ntrois\n"], "one event for the burst");
        emit(&lsp, notification("window/logMessage", json!({ "type": 3, "message": "quatre" })));
        until("deuxième lot", || log_events(&sink).len() == 2).await;
        assert_eq!(log_events(&sink).concat(), lsp.log(&key()), "the events add up to the log");
    }

    #[tokio::test(start_paused = true)]
    async fn settings_change_notifies_server() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("prêt", || lsp.state(&key()) == Some(LspState::Running { busy: false })).await;
        let clippy = json!({ "rust-analyzer": { "check": { "command": "clippy" } } });
        lsp.set_settings("rust-analyzer", clippy.clone());
        until("didChangeConfiguration", || fake.received(1).iter().any(|m| m["method"] == "workspace/didChangeConfiguration")).await;
        let change = fake.received(1).into_iter().find(|m| m["method"] == "workspace/didChangeConfiguration").unwrap();
        assert_eq!(change["params"]["settings"], clippy);
        // rust-analyzer then asks for its section: the core answers with the new value.
        emit(&lsp, json!({ "jsonrpc": "2.0", "id": "cfg-1", "method": "workspace/configuration", "params": { "items": [{ "section": "rust-analyzer.check.command" }] } }));
        until("réponse", || fake.received(1).iter().any(|m| m["id"] == "cfg-1")).await;
        let answer = fake.received(1).into_iter().find(|m| m["id"] == "cfg-1").unwrap();
        assert_eq!(answer["result"], json!(["clippy"]));
        // A server started later gets it from the start.
        let other = ServerKey { server: "rust-analyzer".into(), root: std::env::temp_dir().join("q") };
        lsp.open(&other, &other.root.join("a.rs"), 1, Rope::from_str("x"));
        until("deuxième prêt", || lsp.state(&other) == Some(LspState::Running { busy: false })).await;
        lsp.client_message(&other, &WindowId::from("w1"), json!({ "jsonrpc": "2.0", "method": "test/emit", "params": { "jsonrpc": "2.0", "id": "cfg-2", "method": "workspace/configuration", "params": { "items": [{ "section": "rust-analyzer.check.command" }] } } }));
        until("réponse du deuxième", || fake.received(2).iter().any(|m| m["id"] == "cfg-2")).await;
        assert_eq!(fake.received(2).into_iter().find(|m| m["id"] == "cfg-2").unwrap()["result"], json!(["clippy"]));
    }

    #[tokio::test]
    async fn published_diagnostics_are_kept_and_cleared() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        let d = json!([{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } }, "message": "E0308", "source": "cargo" }]);
        lsp.publish_diagnostics("cargo@/p", "file:///p/a.rs", d.clone());
        assert_eq!(lsp.diagnostics(), [("cargo@/p".to_string(), "file:///p/a.rs".to_string(), d)]);
        lsp.clear_diagnostics("cargo@/p");
        assert!(lsp.diagnostics().is_empty());
        assert_eq!(diagnostics_events(&sink).last().map(|(_, _, d)| d.clone()), Some(json!([])), "windows are told");
    }

    fn cargo_diagnostic(message: &str, line: u64) -> Value {
        json!({ "range": { "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 1 } }, "message": message, "severity": 1, "source": "cargo" })
    }

    fn stored(lsp: &Lsp, server: &str) -> Option<Value> {
        lsp.diagnostics().into_iter().find(|(s, _, _)| s == server).map(|(_, _, d)| d)
    }

    #[tokio::test(start_paused = true)]
    async fn rust_analyzer_replaces_cargo_diagnostics_of_its_file() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp(&fake);
        let uri = path_to_uri(&file());
        lsp.publish_diagnostics("cargo@/p", &uri, json!([cargo_diagnostic("E0308", 3)]));
        lsp.publish_diagnostics("cargo@/p", "file:///p/other.rs", json!([cargo_diagnostic("E0308", 3)]));
        // Opening the file makes the (fake) rust-analyzer publish for it.
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("diagnostics du serveur", || stored(&lsp, &key().to_string()).is_some()).await;
        assert_eq!(lsp.diagnostics().iter().filter(|(s, _, _)| s == "cargo@/p").map(|(_, u, _)| u.as_str()).collect::<Vec<_>>(), ["file:///p/other.rs"], "only that file's");
        assert!(diagnostics_events(&sink).iter().any(|(_, u, d)| *u == uri && *d == json!([])), "windows are told");
    }

    #[tokio::test(start_paused = true)]
    async fn cargo_copies_of_server_diagnostics_are_left_out() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.open(&key(), &file(), 1, Rope::from_str("x"));
        until("diagnostics du serveur", || stored(&lsp, &key().to_string()).is_some()).await;
        // The fake server shows « erreur » at 0:0–0:1: the same one from Cargo (another source) is not shown twice.
        let uri = path_to_uri(&file());
        lsp.publish_diagnostics("cargo@/p", &uri, json!([cargo_diagnostic("erreur", 0), cargo_diagnostic("autre", 4)]));
        assert_eq!(stored(&lsp, "cargo@/p"), Some(json!([cargo_diagnostic("autre", 4)])));
        lsp.publish_diagnostics("cargo@/p", &uri, json!([cargo_diagnostic("erreur", 0)]));
        assert_eq!(stored(&lsp, "cargo@/p"), None, "nothing left: nothing stored");
    }

    #[tokio::test]
    async fn changed_file_forgets_its_cargo_diagnostics() {
        let fake = Fake::new(Behavior::Normal);
        let (lsp, _sink) = lsp(&fake);
        lsp.publish_diagnostics("cargo@/p", &path_to_uri(&file()), json!([cargo_diagnostic("E0308", 3)]));
        lsp.publish_diagnostics("cargo@/p", "file:///p/other.rs", json!([cargo_diagnostic("E0308", 3)]));
        lsp.forget_cargo_diagnostics(&file());
        assert_eq!(lsp.diagnostics().into_iter().map(|(_, u, _)| u).collect::<Vec<_>>(), ["file:///p/other.rs"]);
    }

    #[test]
    fn monorepo_package_typescript_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join("ui").join("src").join("a.ts");
        let lib = root.join("ui").join("node_modules").join("typescript").join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(lib.join("tsserver.js"), "").unwrap();
        let wants = json!({ "vtsls": { "autoUseWorkspaceTsdk": true } });
        assert_eq!(workspace_tsdk(&wants, root, &file), Some(lib.clone()), "the package's TypeScript");
        // A root script opened first (no package around it): the package's TypeScript all the same, `packages/*` too.
        assert_eq!(workspace_tsdk(&wants, root, &root.join("scripts").join("build.mjs")), Some(lib.clone()));
        let nested = tempfile::tempdir().unwrap();
        let deep = nested.path().join("packages").join("web").join("node_modules").join("typescript").join("lib");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("tsserver.js"), "").unwrap();
        assert_eq!(workspace_tsdk(&wants, nested.path(), &nested.path().join("x.mjs")), Some(deep));
        assert_eq!(workspace_tsdk(&json!({}), root, &file), None, "only for a server that asks for it");
        let set = json!({ "vtsls": { "autoUseWorkspaceTsdk": true }, "typescript": { "tsdk": "x" } });
        assert_eq!(workspace_tsdk(&set, root, &file), None, "the user's own wins");
        let top = root.join("node_modules").join("typescript").join("lib");
        std::fs::create_dir_all(&top).unwrap();
        std::fs::write(top.join("tsserver.js"), "").unwrap();
        assert_eq!(workspace_tsdk(&wants, root, &file), None, "vtsls finds the root's itself");
    }

    #[test]
    fn schemas_are_read_from_the_shipped_folder_and_the_project_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tsconfig.json"), r#"{"title":"tsconfig"}"#).unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        std::fs::create_dir(root.join("schemas")).unwrap();
        std::fs::write(root.join("schemas").join("mine.json"), r#"{"title":"mine"}"#).unwrap();
        let d = Some(dir.path());
        let schema = |uri: &str| schema_text(d, root, uri);
        assert_eq!(schema("https://json.schemastore.org/tsconfig"), r#"{"title":"tsconfig"}"#, "named without .json");
        assert_eq!(schema("https://www.schemastore.org/tsconfig.json#/definitions/x"), r#"{"title":"tsconfig"}"#);
        assert_eq!(schema("https://json.schemastore.org/ava.json"), "{}", "not shipped: an empty schema, no download");
        assert_eq!(schema_text(None, root, "https://json.schemastore.org/tsconfig.json"), "{}");
        assert_eq!(schema(r"https://x/..\..\secret.json"), "{}", "a file name, never a path");
        // `"$schema": "./schemas/mine.json"`: the project's own file.
        assert_eq!(schema(&path_to_uri(&root.join("schemas").join("mine.json"))), r#"{"title":"mine"}"#);
        // Never a share (an SMB connection from Windows), nor a file outside the project, nor another scheme.
        assert_eq!(schema("file://attacker.example/share/x.json"), "{}");
        assert_eq!(schema(&path_to_uri(&dir.path().join("tsconfig.json"))), "{}", "outside the project");
        assert_eq!(schema(&format!("{}/schemas/../../x.json", path_to_uri(root))), "{}");
        assert_eq!(schema("ftp://example/x.json"), "{}");
        #[cfg(windows)]
        assert!(!inside_locally(Path::new(r"\\host\share\p\a.json"), Path::new(r"\\host\share\p")), "a project on a share is not read");
    }

    /// Restricted mode (conception phase 3 §12): no server runs the project's code; trusting the project, then no
    /// longer, relaunches the servers whose mode changes, and only them.
    #[tokio::test(start_paused = true)]
    async fn restricted_settings_never_use_project_code() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, pkg) = (tmp.path().join("clone"), tmp.path().join("clone").join("app"));
        // The package's own TypeScript and Prettier, which vtsls and « Formater » would run.
        let typescript = pkg.join("node_modules").join("typescript").join("lib");
        let prettier = pkg.join("node_modules").join("prettier").join("bin").join("prettier.cjs");
        for f in [typescript.join("tsserver.js"), prettier.clone(), pkg.join(".prettierrc")] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "{}").unwrap();
        }
        let trusted = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = trusted.clone();
        // `other` was trusted all along: its server never restarts.
        let fake = Fake::new(Behavior::Normal);
        let (lsp, sink) = lsp_trusting(&fake, Arc::new(Edits::default()), Arc::new(move |p: &Path| flag.load(Ordering::SeqCst) || p.ends_with("other")));
        // Kept for when the project is trusted.
        lsp.set_settings("rust-analyzer", json!({ "rust-analyzer": { "cargo": { "buildScripts": { "enable": true } } } }));
        let at = |server: &str, root: &Path| ServerKey { server: server.into(), root: root.to_path_buf() };
        let other = tmp.path().join("other");
        lsp.open(&at("rust-analyzer", &other), &other.join("o.rs"), 1, Rope::from_str("x"));
        lsp.open(&at("rust-analyzer", &root), &root.join("main.rs"), 1, Rope::from_str("x"));
        lsp.open(&at("vtsls", &root), &pkg.join("a.ts"), 1, Rope::from_str("x"));
        for s in ["eslint", "tailwindcss"] {
            lsp.open(&at(s, &root), &pkg.join("a.tsx"), 1, Rope::from_str("x"));
        }
        let running = |k: &ServerKey| lsp.state(k) == Some(LspState::Running { busy: false });
        until("prêts", || running(&at("vtsls", &root)) && running(&at("rust-analyzer", &other))).await;
        // rust-analyzer runs Cargo and rustc (the project's `.cargo/config.toml`, `rust-toolchain.toml`); ESLint and
        // Tailwind load its JavaScript: none starts, the launcher's toolchain probe included.
        for s in ["rust-analyzer", "eslint", "tailwindcss"] {
            until("restreint", || lsp.state(&at(s, &root)) == Some(LspState::Restricted)).await;
        }
        assert_eq!(fake.launches(), 2, "vtsls and `other`'s rust-analyzer only");
        // A launch's messages, found by the document it opened.
        let launches_of = |file: &Path| -> Vec<usize> {
            let uri = path_to_uri(file);
            (1..=fake.launches()).filter(|n| fake.received(*n).iter().any(|m| m["params"]["textDocument"]["uri"] == uri.as_str())).collect()
        };
        let launch = |file: &Path, nth: usize| fake.received(launches_of(file)[nth]);
        let first = |msgs: &[Value], method: &str| msgs.iter().find(|m| m["method"] == method).cloned().unwrap_or_default();
        let ts = first(&launch(&pkg.join("a.ts"), 0), "workspace/didChangeConfiguration")["params"]["settings"].clone();
        assert_eq!((ts["vtsls"]["autoUseWorkspaceTsdk"].clone(), ts["typescript"]["tsdk"].clone()), (json!(false), Value::Null), "the TypeScript shipped with the IDE");
        assert_eq!(crate::prettier::find(&root, &pkg.join("a.ts"), false), None, "the project's Prettier never runs");
        assert_eq!(crate::prettier::find(&root, &pkg.join("a.ts"), true), Some(prettier));

        // Trusted: the four servers of the project start (vtsls again), not `other`'s.
        trusted.store(true, Ordering::SeqCst);
        lsp.retrust();
        until("relancés", || fake.launches() == 6).await;
        until("prêts", || ["rust-analyzer", "vtsls", "eslint", "tailwindcss"].iter().all(|s| running(&at(s, &root)))).await;
        let enabled = first(&launch(&root.join("main.rs"), 0), "workspace/didChangeConfiguration")["params"]["settings"]["rust-analyzer"]["cargo"]["buildScripts"]["enable"].clone();
        assert_eq!(enabled, json!(true), "the user's settings");
        let ts = first(&launch(&pkg.join("a.ts"), 1), "workspace/didChangeConfiguration")["params"]["settings"].clone();
        assert_eq!((ts["vtsls"]["autoUseWorkspaceTsdk"].clone(), ts["typescript"]["tsdk"].clone()), (json!(true), json!(typescript.display().to_string())));
        assert_eq!(launches_of(&other.join("o.rs")).len(), 1, "`other` was not relaunched");

        // No longer trusted: restricted again; vtsls relaunched with the shipped TypeScript, the others stopped.
        trusted.store(false, Ordering::SeqCst);
        lsp.retrust();
        for s in ["rust-analyzer", "eslint", "tailwindcss"] {
            until("restreint", || lsp.state(&at(s, &root)) == Some(LspState::Restricted)).await;
        }
        until("relancé restreint", || fake.launches() == 7).await;
        let ts = first(&launch(&pkg.join("a.ts"), 2), "workspace/didChangeConfiguration")["params"]["settings"].clone();
        assert_eq!(ts["vtsls"]["autoUseWorkspaceTsdk"], json!(false));
        assert!(states(&sink).contains(&LspState::Restricted));
    }

    #[test]
    fn settings_know_the_root() {
        let root = std::env::temp_dir().join("p");
        let v = with_root(&json!({ "workspaceFolder": { "uri": "{root_uri}", "name": "{root}" }, "n": [1, "x"] }), &root);
        assert_eq!(v, json!({ "workspaceFolder": { "uri": path_to_uri(&root), "name": root.display().to_string() }, "n": [1, "x"] }));
    }

    #[test]
    fn server_key_roundtrips_as_text() {
        let k = ServerKey { server: "vtsls".into(), root: PathBuf::from("/p/a@b") };
        assert_eq!(k.to_string().parse::<ServerKey>(), Ok(k));
    }
}
