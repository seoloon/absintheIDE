//! The plugins: the store in `<data>/plugins`, their contributions, their WebAssembly run
//! per project, and what that code asks its windows to do (`Action`).
use absinthe_core::terminal::launch::ShellKind;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use absinthe_core::ids::{TermId, WorkspaceId};
use absinthe_i18n::tr;
use absinthe_plugins::media::{self, Logo};
use absinthe_plugins::contributions::{merge, tool_ref, Merged, Problem};
use absinthe_plugins::host::{append_log, Diagnostic, Host, Plugin, PluginError, Runtime, Severity, StatusItem, TextEdit};
use absinthe_plugins::index::{self, Index};
use absinthe_plugins::inbox::Inbox;
use absinthe_plugins::manifest::{is_id, wanted, CommandDecl, Manifest, SettingDecl, API_VERSION};
use absinthe_plugins::resolve::{resolve, Status};
use absinthe_plugins::store::{Installed, Plan, Store};
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde::{Deserialize, Serialize};

use super::{Project, Shell};

/// A running plugin: its code (one call at a time), its host, and its box, reachable while it is busy.
struct Loaded {
    plugin: Mutex<Plugin>,
    host: Arc<AppHost>,
    inbox: Inbox,
    /// Its manifest's: which events it is told (`wanted`).
    activation: Vec<String>,
    api: semver::VersionReq,
}

impl Loaded {
    fn wants(&self, event: &str) -> bool {
        wanted(&self.activation, &self.api, event, None, "")
    }
}

type Instance = Arc<Loaded>;

/// Texts of one plugin in a project's status bar.
const STATUS_ITEMS: usize = 8;

mod tools;
pub(super) use tools::tool_modules;
pub(crate) use tools::tool_ref_of_module;

/// What a plugin asks its window to do.
pub enum Action {
    Notice { plugin: String, message: String },
    /// `path` relative to the project: an open editor's text changed as the user's own edit.
    Edit { path: String, edits: Vec<TextEdit> },
    /// At the cursor of the editor last worked in.
    Insert { text: String },
    Panel { plugin: String, panel: String, message: String },
    /// The user chooses; `answer` gets the index, `None` when the list is closed.
    Pick { plugin: String, title: String, items: Vec<String>, answer: SyncSender<Option<u32>> },
    /// The texts of the extensions in the status bar changed (`Shell::plugin_status`).
    Status,
    Open { path: PathBuf, line: u32, character: u32 },
    /// At most two buttons; none: « OK ». `answer` gets the button's index, `None` when closed. Dead, `waiting` says that
    /// nobody waits for the answer any more.
    Ask { plugin: String, message: String, buttons: Vec<String>, answer: SyncSender<Option<u32>>, waiting: Weak<()> },
    Prompt { plugin: String, title: String, placeholder: String, value: String, answer: SyncSender<Option<String>>, waiting: Weak<()> },
    /// « The plugin wants to install a tool »: `answer` gets the choice.
    InstallTool { plugin: String, message: String, answer: SyncSender<bool>, waiting: Weak<()> },
    /// Nobody waits any more for an `Ask` or a `Prompt`: it leaves the screen.
    Stale,
    Clipboard(String),
    /// Shows `path` in the Explorer, or with `system` in the system's file manager.
    Reveal { path: PathBuf, system: bool },
    /// A line typed in a new terminal at the project's root; `opened` gets its id once the line is typed.
    Terminal { line: String, opened: Option<SyncSender<TermId>> },
    /// The user chooses a program file for the plugin; `None` when they cancel.
    PickProgram { plugin: String, title: String, answer: SyncSender<Option<PathBuf>> },
}

pub(super) struct Debugging {
    pub session: u64,
    pub root: PathBuf,
    pub plugin: String,
    /// As the plugin declares it: its program may be `tool:<plugin>/<id>`.
    pub adapter: absinthe_dap::launch::PluginAdapter,
}

/// The plugins of the app: shared by the windows.
#[derive(Default)]
pub(super) struct Plugins {
    /// Created at the first call that needs WebAssembly.
    runtime: OnceLock<Result<Runtime, String>>,
    /// One instance per plugin and project root, until the project's last window closes or the plugin changes.
    loaded: Mutex<HashMap<(String, PathBuf), Instance>>,
    /// The extensions' texts in the status bar, by project root, plugin and id.
    status: Mutex<BTreeMap<(PathBuf, String, String), StatusItem>>,
    /// The counts on the panels' tool bar icons, by project root, plugin and panel.
    badges: Mutex<BTreeMap<(PathBuf, String, String), u32>>,
    /// Stopped by a failure: not loaded again before « Réactiver » or the next start.
    failed: Mutex<BTreeMap<String, String>>,
    /// Each window's project, and where its actions go.
    windows: Mutex<HashMap<u64, (Project, UnboundedSender<Action>)>>,
    /// Each held while its plugin loads for its project: two calls never load the same one twice.
    loading: Mutex<HashMap<(String, PathBuf), Arc<Mutex<()>>>>,
    /// The instances being loaded: a change stops them too. Locked after `loaded`.
    starting: Mutex<HashMap<(String, PathBuf), Arc<AppHost>>>,
    next_window: AtomicU64,
    installs: tools::Installs,
    /// The tools being downloaded, by plugin and tool: bytes read and expected.
    downloads: Mutex<BTreeMap<(String, String), (u64, u64)>>,
    download_listeners: Mutex<Vec<UnboundedSender<()>>>,
    /// The debug sessions started with a plugin's adapter: they stop when it may no longer run.
    pub(super) debugging: Mutex<Vec<Debugging>>,
    /// Bumped by each change: the windows read their contributions again.
    generation: AtomicU64,
    /// The contributions by project (`None`: active everywhere), as of a generation.
    merged: Mutex<HashMap<Option<String>, (u64, Arc<Merged>)>>,
    /// The `activation` and `api` of the active plugins with code, by project, as of a generation: read at each keystroke.
    activations: Mutex<HashMap<PathBuf, (u64, Arc<Vec<(String, Vec<String>, semver::VersionReq)>>)>>,
}

/// One installed plugin, as « Réglages › Plugins » lists it (`PluginInfo`).
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: String,
    pub logo: Option<Logo>,
    pub readme: String,
    pub repository: Option<String>,
    pub enabled: bool,
    pub enabled_here: bool,
    pub dev: bool,
    pub can_roll_back: bool,
    pub origin: Option<String>,
    pub revoked: Option<String>,
    pub failed: Option<String>,
    pub granted: Vec<String>,
    /// Asked for and not granted: grantable later.
    pub refused: Vec<String>,
    /// It asks for full access.
    pub full: bool,
    /// Programs the user picked for it: it may start them.
    pub programs: Vec<String>,
    /// Its own settings, with their value now.
    pub settings: Vec<(SettingDecl, String)>,
    pub status: Status,
    pub theme: bool,
}

/// Where a plugin is installed from (`Source`).
pub enum Source {
    Path(PathBuf),
    Git(String),
    Index { index: String, id: String },
}

/// What installing would do (`Planned`): the folder or downloaded package, its origin, its plan.
pub struct Planned {
    pub source: PathBuf,
    pub origin: Option<String>,
    pub plan: Plan,
}

/// `Change`, as « Réglages › Plugins » asks it.
pub enum Change {
    /// `shown`: the new permissions the user was asked about; `accepted`: those ticked.
    Install { source: PathBuf, shown: Vec<String>, accepted: Vec<String>, origin: Option<String> },
    Enable { id: String, enabled: bool },
    EnableHere { id: String, enabled: bool },
    Revoke { id: String, permission: String },
    Grant { id: String, permission: String },
    /// A program picked for it, taken back.
    ForgetProgram { id: String, path: String },
    /// One of its own settings (`SettingDecl`): it keeps running.
    Setting { id: String, key: String, value: String },
    Rollback { id: String },
    Uninstall { id: String },
    Retry { id: String },
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct IndexSource {
    pub url: String,
    /// The index's minisign public key.
    pub key: String,
}

/// The signed catalogue shipped with Absinthe. Its key is deliberately pinned
/// in the application; user indexes are kept alongside it, not instead of it.
pub const OFFICIAL_INDEX_URL: &str = "https://raw.githubusercontent.com/seoloon/absinthe-plugins/main/index.json";
pub const OFFICIAL_INDEX_KEY: &str = "RWSCE2UWhTWIq8dWmsMOnBD1/UCpY/j8vUo1uWXGjONuV+ZKdbbHLzuG";

fn official_index() -> IndexSource {
    IndexSource { url: OFFICIAL_INDEX_URL.into(), key: OFFICIAL_INDEX_KEY.into() }
}

fn with_official_index(stored: Vec<IndexSource>) -> Vec<IndexSource> {
    std::iter::once(official_index()).chain(stored.into_iter().filter(|source| source.url != OFFICIAL_INDEX_URL)).collect()
}

/// A catalogue entry (`Entry` of `plugins_browse`).
pub struct Entry {
    pub index: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub publisher: String,
    pub version: String,
    pub installed: Option<String>,
    pub logo: Option<Logo>,
    pub theme: bool,
    pub readme: String,
    pub repository: Option<String>,
    pub permissions: Vec<String>,
    /// What the index still serves, newest first.
    pub versions: Vec<String>,
}

#[derive(Default)]
pub struct Browse {
    pub entries: Vec<Entry>,
    pub updates: Vec<(String, index::Update)>,
    pub errors: Vec<String>,
}

fn statuses(installed: &[Installed], project: Option<&str>) -> BTreeMap<String, Status> {
    let manifests: Vec<Manifest> = installed.iter().map(|i| i.manifest.clone()).collect();
    let disabled = installed.iter().filter(|i| !i.enabled_for(project)).map(|i| i.manifest.id.clone()).collect();
    resolve(&manifests, &disabled, &API_VERSION)
}

fn active(installed: Vec<Installed>, project: Option<&str>) -> Vec<Installed> {
    let status = statuses(&installed, project);
    installed.into_iter().filter(|i| status.get(&i.manifest.id) == Some(&Status::Active)).collect()
}

fn merge_active(active: &[Installed]) -> Merged {
    // With what the user granted, not what is asked: a revoked program starts no server.
    let effective: Vec<(Manifest, &Path)> = active.iter().map(|i| (i.effective(), i.dir.as_path())).collect();
    let mut merged = merge(&effective.iter().map(|(m, dir)| (m, *dir)).collect::<Vec<_>>());
    // Ids the IDE already has: what a plugin declares under them is not used, and Réglages › Plugins says so.
    let builtin = absinthe_lsp::config::Registry::load(None).0;
    for file in &merged.languages {
        for what in builtin.taken(&file.item) {
            merged.problems.push(Problem { plugin: file.plugin.clone(), message: tr!("rs.app.plugins.already_provided_by_absinthe_ignored", what = what) });
        }
    }
    merged
}

pub fn store_at(data: &Path) -> Store {
    Store::new(data.join("plugins"))
}

/// Turned off in a project that holds `root`.
pub(super) fn off_at(installed: &Installed, root: &Path) -> bool {
    installed.disabled_in.iter().any(|project| root.starts_with(project))
}

/// Adds the plugins' languages and servers to `registry`; the plugin of each server it took from them.
pub fn register_servers(registry: &mut absinthe_lsp::config::Registry, data: &Path) -> BTreeMap<String, String> {
    let mut owners = BTreeMap::new();
    for file in merge_active(&active(store_at(data).list(), None)).languages {
        let before: HashSet<String> = registry.servers().iter().map(|s| s.id.clone()).collect();
        registry.add_plugins(std::slice::from_ref(&file.item));
        let added = registry.servers().iter().filter(|s| !before.contains(&s.id));
        owners.extend(added.map(|s| (s.id.clone(), file.plugin.clone())));
    }
    owners
}

/// Whether plugin `owner` may run `server` at `root` now: still declared by it as it is registered (program, arguments,
/// environment), its permissions read again.
pub fn may_run(data: &Path, root: &Path, owner: &str, server: &absinthe_lsp::config::ServerConfig) -> bool {
    let mut installed = store_at(data).list();
    for i in &mut installed {
        i.enabled &= !off_at(i, root);
    }
    let languages = merge_active(&active(installed, None)).languages;
    languages.iter().filter(|file| file.plugin == owner).any(|file| absinthe_plugins::contributions::declares_server(&file.item, &server.id, &server.command, &server.args, &server.env))
}

/// The snippets and languages' editor side of the plugins active everywhere (read once, like the languages).
pub fn coloring_at(data: &Path) -> (Vec<absinthe_plugins::contributions::Snippet>, Vec<absinthe_plugins::contributions::Lang>) {
    let merged = merge_active(&active(store_at(data).list(), None));
    (merged.snippets, merged.langs)
}

fn project_key(root: Option<&Path>) -> Option<String> {
    root.map(|r| r.display().to_string())
}

/// `file` as a plugin names it: relative to the project, with `/`. Outside the project: not told.
fn relative(root: &Path, file: Option<&Path>) -> Option<String> {
    Some(file?.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

#[derive(Default, Clone)]
struct Context {
    file: Option<String>,
    selection: Option<String>,
}

impl Context {
    /// A file outside the project is not told, and neither is the text selected in it.
    fn new(root: &Path, file: Option<&Path>, selection: Option<String>) -> Self {
        let file = relative(root, file);
        let selection = selection.filter(|_| file.is_some());
        Self { file, selection }
    }
}

struct AppHost {
    shell: Arc<Shell>,
    workspace: WorkspaceId,
    /// The window of the last call: where its actions go while it is open.
    window: Mutex<u64>,
    root: PathBuf,
    trusted: bool,
    /// The active document and selection of the current call.
    context: Mutex<Context>,
    /// A delivery of what reached the plugin is on its way.
    scheduled: Arc<AtomicBool>,
    /// The user turned the plugin off or changed what it may do, or it failed: the call it is in ends.
    withdrawn: AtomicBool,
    /// Its instance no longer runs: a call it is still in shows nothing more. Held while it shows something.
    ended: Mutex<bool>,
}

/// `last` while it is open, otherwise another window of the project at `root`.
fn route(windows: &HashMap<u64, PathBuf>, last: u64, root: &Path) -> Option<u64> {
    if windows.contains_key(&last) {
        return Some(last);
    }
    windows.iter().filter(|(_, r)| *r == root).map(|(id, _)| *id).min()
}

/// Whether `plugin`'s instances live on after a change to `only` (to all plugins when `None`).
fn kept(plugin: &str, only: Option<&str>) -> bool {
    only.is_some_and(|o| o != plugin)
}

impl AppHost {
    fn emit(&self, action: Action) -> bool {
        let windows = self.shell.plugins.windows.lock().unwrap();
        let open: HashMap<u64, PathBuf> = windows.iter().filter(|(_, (_, w))| !w.is_closed()).map(|(id, (p, _))| (*id, p.root.clone())).collect();
        route(&open, *self.window.lock().unwrap(), &self.root).and_then(|id| windows.get(&id)).is_some_and(|(_, w)| w.unbounded_send(action).is_ok())
    }

    /// To every window of the project.
    fn emit_status(&self) {
        for (_, window) in self.shell.plugins.windows.lock().unwrap().values().filter(|(p, _)| p.root == self.root) {
            let _ = window.unbounded_send(Action::Status);
        }
    }

    /// The source of its problems, beside the servers' `id@root`.
    fn source(&self, plugin: &str) -> String {
        format!("{plugin}@{}", self.root.display())
    }

    /// The instance stopped: what it showed goes. Before another one loads, whose own must stay.
    fn end(&self, plugin: &str) {
        let mut ended = self.ended.lock().unwrap();
        if std::mem::replace(&mut *ended, true) {
            return;
        }
        self.shell.lsp.clear_diagnostics(&self.source(plugin));
        let mut status = self.shell.plugins.status.lock().unwrap();
        let before = status.len();
        status.retain(|(root, p, _), _| root != &self.root || p != plugin);
        let mut changed = status.len() != before;
        drop(status);
        let mut badges = self.shell.plugins.badges.lock().unwrap();
        let before = badges.len();
        badges.retain(|(root, p, _), _| root != &self.root || p != plugin);
        changed |= badges.len() != before;
        drop(badges);
        if changed {
            self.emit_status();
        }
    }

    /// What the user answers to `action`, for 5 minutes at most. The question leaves the screen once its `Weak` is dead.
    fn asked<T>(&self, action: impl FnOnce(SyncSender<Option<T>>, Weak<()>) -> Action) -> Option<T> {
        let (answer, wait) = std::sync::mpsc::sync_channel(1);
        let waiting = Arc::new(());
        if self.withdrawn() || !self.emit(action(answer, Arc::downgrade(&waiting))) {
            return None;
        }
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            match wait.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Timeout) if !self.withdrawn() && Instant::now() < end => {}
                Err(_) => break,
            }
        }
        drop(waiting);
        self.emit(Action::Stale);
        None
    }

    fn document(&self, path: &Path) -> Result<String, String> {
        let app = self.shell.app.lock().unwrap();
        let w = app.workspace(self.workspace).ok_or(tr!("rs.app.plugins.window_without_a_project"))?;
        let doc = w.docs.id_for(path).and_then(|id| w.docs.get(id)).ok_or(tr!("rs.plugins.document_not_open"))?;
        Ok(doc.rope().to_string())
    }
}

/// The most an index, a package or a `fetch` answers.
const ANSWER: u64 = 50 << 20;

/// The first word of a terminal line: a bare name as written; a tool's path quoted, and called in PowerShell.
fn program_word(shell: ShellKind, program: &str) -> Result<String, String> {
    if !Path::new(program).is_absolute() {
        return Ok(program.into());
    }
    let quoted = absinthe_core::quote::shell_quote_for(shell, program)?;
    Ok(if shell == ShellKind::PowerShell { format!("& {quoted}") } else { quoted })
}

/// `argv` as a terminal line: `argv[0]` a bare program name or an absolute path, the rest quoted.
fn terminal_line(argv: &[String]) -> Result<String, String> {
    // PowerShell 5.1 does not escape `"` when it passes an argument to a program: it would split it.
    if cfg!(windows) && argv.iter().skip(1).any(|a| a.contains('"')) {
        return Err(tr!("rs.app.plugins.an_argument_contains_a_quote").into());
    }
    let program = argv.first().ok_or(tr!("rs.app.plugins.empty_command"))?;
    let shell = ShellKind::of(&absinthe_core::terminal::default_shell_path());
    let mut line = program_word(shell, program)?;
    for arg in &argv[1..] {
        line.push(' ');
        line.push_str(&absinthe_core::process::shell_quote(arg)?);
    }
    Ok(line)
}

async fn read(request: reqwest::RequestBuilder, max: u64) -> Result<(u16, Vec<u8>), String> {
    read_with(request, max, |_| {}).await
}

/// `read`, `progress` told the bytes so far at each chunk.
async fn read_with(request: reqwest::RequestBuilder, max: u64, mut progress: impl FnMut(u64)) -> Result<(u16, Vec<u8>), String> {
    let mut response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        out.extend_from_slice(&chunk);
        if out.len() as u64 > max {
            return Err(tr!("rs.app.plugins.answer_too_large").into());
        }
        progress(out.len() as u64);
    }
    Ok((status, out))
}

/// An index or a package: HTTPS (or this machine, to try an index), following the redirects of a download host.
async fn download(url: String) -> Result<Vec<u8>, String> {
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    if !(url.starts_with("https://") || local) {
        return Err(tr!("rs.app.plugins.address_refused_https_expected", url = url));
    }
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 5 || (!local && attempt.url().scheme() != "https") { attempt.error(tr!("rs.app.plugins.redirect_refused")) } else { attempt.follow() }
    });
    let client = reqwest::Client::builder().redirect(policy).timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    match read(client.get(&url), ANSWER).await? {
        (200, body) => Ok(body),
        (status, _) => Err(tr!("rs.app.plugins.answer", url = url, status = status)),
    }
}

async fn read_index(source: &IndexSource) -> Result<Index, String> {
    let json = download(source.url.clone()).await?;
    let signature = download(format!("{}.minisig", source.url)).await?;
    index::verify(&json, &String::from_utf8_lossy(&signature), &source.key)
}

impl Host for AppHost {
    fn project_root(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }

    /// Read again at each call: an instance stopped by a change of trust may still be in one.
    fn trusted(&self) -> bool {
        self.trusted && self.shell.trust.lock().unwrap().is_trusted(&self.root)
    }

    fn withdrawn(&self) -> bool {
        self.withdrawn.load(Ordering::Acquire)
    }

    fn log(&self, plugin: &str, message: &str) {
        tracing::info!("plugin {plugin} : {message}");
    }

    fn notify(&self, plugin: &str, message: &str) {
        self.emit(Action::Notice { plugin: plugin.into(), message: message.into() });
    }

    fn document_text(&self, path: &Path) -> Result<String, String> {
        self.document(path)
    }

    fn active_document(&self) -> Option<String> {
        self.context.lock().unwrap().file.clone()
    }

    fn selection(&self) -> Option<String> {
        self.context.lock().unwrap().selection.clone()
    }

    fn apply_edits(&self, path: &str, edits: Vec<TextEdit>) -> Result<(), String> {
        // Only an open document: the window applies the change as a local, undoable one.
        self.document(&self.root.join(path))?;
        self.emit(Action::Edit { path: path.into(), edits });
        Ok(())
    }

    fn insert_text(&self, text: &str) -> Result<(), String> {
        // The window says it when no editor is open.
        self.emit(Action::Insert { text: text.into() });
        Ok(())
    }

    fn open_terminal(&self, program: &str, args: &[String]) -> Result<(), String> {
        let argv: Vec<String> = std::iter::once(program.to_string()).chain(args.iter().cloned()).collect();
        self.emit(Action::Terminal { line: terminal_line(&argv)?, opened: None });
        Ok(())
    }

    fn git_program(&self) -> Option<PathBuf> {
        futures::executor::block_on(self.shell.locate_git())?.ok().map(|l| l.program)
    }

    fn terminal_open(&self, _plugin: &str, program: &str, args: &[String]) -> Result<u32, String> {
        let argv: Vec<String> = std::iter::once(program.to_string()).chain(args.iter().cloned()).collect();
        let (opened, wait) = std::sync::mpsc::sync_channel(1);
        self.emit(Action::Terminal { line: terminal_line(&argv)?, opened: Some(opened) });
        // The shell has 15 s to be ready (`open_typed`). No answer: it did not open, and the user was told why.
        wait.recv_timeout(Duration::from_secs(20)).map(|id| id.0).map_err(|_| tr!("rs.plugins.host.terminal_unavailable").into())
    }

    fn terminal_running(&self, terminal: u32) -> bool {
        self.shell.terminals.bytes(TermId(terminal)).is_ok()
    }

    fn terminal_send(&self, terminal: u32, text: &str) -> Result<(), String> {
        // The Enter key is a carriage return.
        self.shell.terminals.write(TermId(terminal), text.replace("\r\n", "\r").replace('\n', "\r").as_bytes())
    }

    fn pick(&self, plugin: &str, title: &str, items: &[String]) -> Option<u32> {
        self.asked(|answer, _| Action::Pick { plugin: plugin.into(), title: title.into(), items: items.to_vec(), answer })
    }

    fn open_file(&self, _plugin: &str, path: &Path, line: u32, character: u32) -> Result<(), String> {
        self.emit(Action::Open { path: path.into(), line, character });
        Ok(())
    }

    fn publish_diagnostics(&self, plugin: &str, path: &Path, list: Vec<Diagnostic>) {
        let ended = self.ended.lock().unwrap();
        if *ended {
            return;
        }
        let list = list.into_iter().map(|d| {
            let mut json = serde_json::json!({
                "range": { "start": { "line": d.start_line, "character": d.start_character }, "end": { "line": d.end_line, "character": d.end_character } },
                "severity": match d.severity { Severity::Error => 1, Severity::Warning => 2, Severity::Information => 3, Severity::Hint => 4 },
                "message": d.message,
                "source": plugin,
            });
            if let Some(code) = d.code {
                json["code"] = code.into();
            }
            json
        });
        self.shell.lsp.publish_diagnostics(&self.source(plugin), &absinthe_lsp::uri::path_to_uri(path), list.collect());
    }

    fn clear_diagnostics(&self, plugin: &str) {
        let ended = self.ended.lock().unwrap();
        if !*ended {
            self.shell.lsp.clear_diagnostics(&self.source(plugin));
        }
    }

    fn set_status(&self, plugin: &str, item: StatusItem) -> Result<(), String> {
        let ended = self.ended.lock().unwrap();
        if *ended {
            return Ok(());
        }
        let mut status = self.shell.plugins.status.lock().unwrap();
        let key = (self.root.clone(), plugin.to_string(), item.id.clone());
        if !status.contains_key(&key) && status.keys().filter(|(root, p, _)| *root == self.root && p == plugin).count() >= STATUS_ITEMS {
            return Err(tr!("rs.app.plugins.too_many_status_items", n = STATUS_ITEMS));
        }
        status.insert(key, item);
        drop(status);
        self.emit_status();
        Ok(())
    }

    fn clear_status(&self, plugin: &str, id: &str) {
        let ended = self.ended.lock().unwrap();
        if !*ended && self.shell.plugins.status.lock().unwrap().remove(&(self.root.clone(), plugin.to_string(), id.to_string())).is_some() {
            self.emit_status();
        }
    }

    fn clipboard_write(&self, text: &str) {
        self.emit(Action::Clipboard(text.into()));
    }

    fn reveal(&self, path: &Path, system: bool) {
        self.emit(Action::Reveal { path: path.into(), system });
    }

    fn set_badge(&self, plugin: &str, panel: &str, count: u32) {
        let ended = self.ended.lock().unwrap();
        if *ended {
            return;
        }
        let key = (self.root.clone(), plugin.to_string(), panel.to_string());
        let mut badges = self.shell.plugins.badges.lock().unwrap();
        let before = match count {
            0 => badges.remove(&key),
            // shortcut: 64 panels' counts at most, whatever a plugin names.
            _ if badges.len() >= 64 && !badges.contains_key(&key) => return,
            _ => badges.insert(key, count),
        };
        drop(badges);
        if before.unwrap_or(0) != count {
            self.emit_status();
        }
    }

    fn ask(&self, plugin: &str, message: &str, buttons: &[String]) -> Option<u32> {
        self.asked(|answer, waiting| Action::Ask { plugin: plugin.into(), message: message.into(), buttons: buttons.to_vec(), answer, waiting })
    }

    fn prompt(&self, plugin: &str, title: &str, placeholder: &str, value: &str) -> Option<String> {
        self.asked(|answer, waiting| Action::Prompt { plugin: plugin.into(), title: title.into(), placeholder: placeholder.into(), value: value.into(), answer, waiting })
    }

    fn setting(&self, plugin: &str, id: &str) -> Option<String> {
        let installed = self.shell.plugin_store().list().into_iter().find(|i| i.manifest.id == plugin)?;
        installed.manifest.setting_value(&installed.settings, id)
    }

    fn tool_program(&self, plugin: &str, id: &str) -> Option<Result<PathBuf, String>> {
        self.shell.declared_tool(plugin, id, Some(&self.root))?;
        Some(self.shell.tool_program(plugin, id, Some(&self.root)).ok_or_else(|| tr!("rs.app.plugins.tool_not_installed", tool = id)))
    }

    fn install_tool(&self, plugin: &str, id: &str, asked: bool) -> Result<(), String> {
        let window = *self.window.lock().unwrap();
        self.shell.need_tool(plugin, id, asked, Some(window), Some(&self.root))
    }

    /// The choice is the user's consent: remembered for the plugin, removable on its page.
    fn pick_program(&self, plugin: &str, title: &str) -> Option<PathBuf> {
        let path = self.asked(|answer, _| Action::PickProgram { plugin: plugin.into(), title: title.into(), answer })?;
        if let Err(e) = self.shell.plugin_store().add_program(plugin, &path.display().to_string()) {
            tracing::warn!("plugin {plugin} : {e}");
            return None;
        }
        Some(path)
    }

    fn picked_programs(&self, plugin: &str) -> Vec<PathBuf> {
        self.shell.plugin_store().list().into_iter().find(|i| i.manifest.id == plugin).map(|i| i.programs.iter().map(PathBuf::from).collect()).unwrap_or_default()
    }

    fn post_to_panel(&self, plugin: &str, panel: &str, message: &str) {
        self.emit(Action::Panel { plugin: plugin.into(), panel: panel.into(), message: message.into() });
    }

    fn fetch(&self, method: &str, url: &str, headers: &[(String, String)], body: Option<Vec<u8>>) -> Result<(u16, Vec<u8>), String> {
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
        // No redirect followed: the host that was checked is the one reached.
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
        let mut request = client.request(method, url);
        // `Host` would name another site than the one that was allowed.
        for (name, value) in headers.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("host")) {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        // Called from a blocking thread of the runtime.
        self.shell.rt.handle().block_on(read(request, ANSWER))
    }

    /// A plugin's secret, under its own service (the plugin's), never another's. Called from a blocking thread.
    fn secret(&self, service: &str, name: &str) -> Result<Option<String>, String> {
        crate::secrets::Secrets::system(service, None).get(name)
    }

    fn set_secret(&self, service: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        let secrets = crate::secrets::Secrets::system(service, None);
        match value {
            Some(v) => secrets.set(name, v),
            None => secrets.delete(name),
        }
    }

    /// What reached the plugin (its programs' output, its timers, events) is delivered on a blocking thread; what comes
    /// meanwhile waits for the next delivery, merged.
    fn wake(&self, plugin: &str) {
        if self.scheduled.swap(true, Ordering::AcqRel) {
            return;
        }
        let (shell, key, scheduled) = (self.shell.clone(), (plugin.to_string(), self.root.clone()), self.scheduled.clone());
        drop(self.shell.rt.spawn_blocking(move || {
            let instance = shell.plugins.loaded.lock().unwrap().get(&key).cloned();
            match instance {
                Some(instance) => shell.plugin_deliver(&key, &instance),
                None => scheduled.store(false, Ordering::Release),
            }
        }));
    }
}

impl Shell {
    pub fn plugin_store(&self) -> Store {
        store_at(self.store.data_dir())
    }

    /// The plugins' texts in the status bar of `root`'s windows, with whose they are.
    pub fn plugin_status(&self, root: &Path) -> Vec<(String, StatusItem)> {
        self.plugins.status.lock().unwrap().iter().filter(|((r, ..), _)| r == root).map(|((_, plugin, _), item)| (plugin.clone(), item.clone())).collect()
    }

    /// Stops the instances `stop` names, running or being loaded: what they show goes. `withdraw`: the call they are in
    /// ends too. The running ones are returned (dropped, their programs end).
    fn plugins_stop(&self, withdraw: bool, stop: impl Fn(&(String, PathBuf), &AppHost) -> bool) -> Vec<Instance> {
        let mut loaded = self.plugins.loaded.lock().unwrap();
        let end = |plugin: &str, host: &AppHost| {
            host.withdrawn.fetch_or(withdraw, Ordering::AcqRel);
            host.end(plugin);
        };
        self.plugins.starting.lock().unwrap().iter().filter(|(key, host)| stop(key, host)).for_each(|((plugin, _), host)| end(plugin, host));
        let stopped = loaded.extract_if(|key, i| stop(key, &i.host));
        stopped
            .map(|((plugin, _), i)| {
                end(&plugin, &i.host);
                i
            })
            .collect()
    }

    /// Bumped by each change to the installed plugins.
    pub fn plugins_generation(&self) -> u64 {
        self.plugins.generation.load(Ordering::Relaxed)
    }

    /// Running instances of `only` (of all plugins when `None`) hold the permissions of before: they stop, their
    /// programs with them. The windows read the contributions again.
    /// Those no longer active in their project (a dependency turned off) stop too.
    fn plugins_changed(&self, only: Option<&str>) {
        let mut roots: HashSet<PathBuf> = self.plugins.loaded.lock().unwrap().keys().map(|(_, r)| r.clone()).collect();
        roots.extend(self.plugins.starting.lock().unwrap().keys().map(|(_, r)| r.clone()));
        let on: HashMap<PathBuf, Vec<String>> = roots.into_iter().map(|r| (active(self.plugin_store().list(), project_key(Some(&r)).as_deref()).into_iter().map(|i| i.manifest.id).collect(), r)).map(|(ids, r)| (r, ids)).collect();
        // One whose project is not in `on` started since: it read the plugins after the change.
        self.plugins_stop(true, |(plugin, root), _| !(kept(plugin, only) && on.get(root).is_none_or(|ids| ids.contains(plugin))));
        self.plugins.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// The trust of projects changed: their plugins start again in their new mode.
    pub(super) fn plugins_trust_changed(&self, trusted: impl Fn(&Path) -> bool) {
        self.stop_debugging(|d| !trusted(&d.root));
        self.plugins_stop(true, |(_, root), host| trusted(root) != host.trusted);
        self.plugins_restart();
    }

    /// The plugins that start with their project, started again in each open one where they stopped (after a change,
    /// « Réactiver », a change of trust).
    fn plugins_restart(&self) {
        let mut open: Vec<(u64, Project)> = self.plugins.windows.lock().unwrap().iter().filter(|(_, (_, w))| !w.is_closed()).map(|(id, (p, _))| (*id, p.clone())).collect();
        open.sort_by_key(|(id, _)| *id);
        open.dedup_by(|a, b| a.1.root == b.1.root);
        for (window, project) in open {
            project.plugins_project_opened(window);
        }
    }

    /// The project's last window closed: its plugins are told, then stop with their programs and timers.
    pub fn plugins_project_closed(&self, root: &Path) {
        let closing = self.plugins_stop(false, |(_, r), _| r == root);
        if !closing.is_empty() {
            drop(self.rt.spawn_blocking(move || {
                for instance in closing.into_iter().filter(|i| i.wants("project-closed")) {
                    if let Ok(mut plugin) = instance.plugin.lock() {
                        let _ = plugin.on_event("project-closed", "");
                    }
                }
            }));
        }
    }

    /// What the plugins active in `project` (everywhere when `None`) declare; read again after a change.
    pub fn plugins_merged(&self, project: Option<&Path>) -> Arc<Merged> {
        let key = project_key(project);
        let generation = self.plugins_generation();
        if let Some((g, m)) = self.plugins.merged.lock().unwrap().get(&key)
            && *g == generation
        {
            return m.clone();
        }
        let merged = Arc::new(merge_active(&active(self.plugin_store().list(), key.as_deref())));
        self.plugins.merged.lock().unwrap().insert(key, (generation, merged.clone()));
        merged
    }

    /// « Réglages › Plugins » (`plugins_list`); `project` for « Actif dans ce projet ».
    pub fn plugins_list(&self, project: Option<&Path>) -> Vec<PluginInfo> {
        let project = project_key(project);
        let failed = self.plugins.failed.lock().unwrap().clone();
        let installed = self.plugin_store().list();
        let status = statuses(&installed, project.as_deref());
        installed
            .iter()
            .map(|i| PluginInfo {
                id: i.manifest.id.clone(),
                name: i.manifest.name.clone(),
                version: i.manifest.version.to_string(),
                publisher: i.manifest.publisher.clone(),
                description: i.manifest.description.clone(),
                logo: media::icon(&i.dir, &i.manifest),
                readme: media::readme(&i.dir),
                repository: i.manifest.repository.clone(),
                enabled: i.enabled,
                enabled_here: project.as_ref().is_none_or(|p| !i.disabled_in.contains(p)),
                dev: i.dev,
                can_roll_back: i.can_roll_back,
                origin: i.origin.clone(),
                revoked: i.revoked.clone(),
                failed: failed.get(&i.manifest.id).cloned(),
                granted: i.granted().list(),
                refused: i.refused(),
                full: i.manifest.permissions.full,
                programs: i.programs.iter().cloned().collect(),
                settings: i.manifest.settings.iter().filter_map(|s| Some((s.clone(), i.manifest.setting_value(&i.settings, &s.id)?))).collect(),
                status: status[&i.manifest.id].clone(),
                theme: i.manifest.is_theme(),
            })
            .collect()
    }

    /// One line per installed plugin, for the diagnostic bundle.
    pub fn plugins_summary(&self) -> String {
        self.plugins_list(None).iter().map(|p| format!("{} {} : {:?}{}\n", p.id, p.version, p.status, p.failed.as_ref().map(|f| tr!("rs.app.plugins.stopped", f = f)).unwrap_or_default())).collect()
    }

    /// The plugin's journal (`plugin_log`).
    pub fn plugin_log(&self, id: &str) -> Result<String, String> {
        let store = self.plugin_store();
        // Only an installed id names a folder.
        let id = store.list().into_iter().map(|i| i.manifest.id).find(|i| i == id).ok_or(tr!("rs.app.plugins.plugin_not_installed"))?;
        Ok(std::fs::read_to_string(store.root().join(id).join("data").join("plugin.log")).unwrap_or_default())
    }

    fn indexes_file(&self) -> PathBuf {
        self.store.data_dir().join("plugin-indexes.json")
    }

    pub fn plugin_indexes(&self) -> Result<Vec<IndexSource>, String> {
        let stored = match std::fs::read(self.indexes_file()) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("plugin-indexes.json : {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.to_string()),
        };
        Ok(with_official_index(stored))
    }

    pub fn set_plugin_indexes(&self, indexes: &[IndexSource]) -> Result<(), String> {
        let user_indexes: Vec<_> = indexes.iter().filter(|source| source.url != OFFICIAL_INDEX_URL).cloned().collect();
        std::fs::write(self.indexes_file(), serde_json::to_vec_pretty(&user_indexes).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    /// Reads every index (`plugins_browse`): what can be installed or updated. Versions an index withdrew are turned off.
    pub fn plugins_browse(self: &Arc<Self>) -> impl std::future::Future<Output = Option<Result<Browse, String>>> + use<> {
        let this = self.clone();
        self.spawn(async move {
            let store = this.plugin_store();
            let mut out = Browse::default();
            for source in this.plugin_indexes()? {
                let all = match read_index(&source).await {
                    Ok(all) => all,
                    Err(e) => {
                        out.errors.push(format!("{} : {e}", source.url));
                        continue;
                    }
                };
                let installed = store.list();
                for (id, reason) in all.revoked(&installed) {
                    store.set_revoked(&id, Some(reason))?;
                    this.plugins_changed(Some(&id));
                    this.plugin_programs_changed().await;
                }
                out.updates.extend(all.updates(&installed, &source.url).into_iter().map(|u| (source.url.clone(), u)));
                for p in &all.plugins {
                    if let Some(best) = p.best(&semver::VersionReq::STAR) {
                        out.entries.push(Entry {
                            index: source.url.clone(),
                            id: p.id.clone(),
                            name: p.name.clone(),
                            description: p.description.clone(),
                            publisher: p.publisher.clone(),
                            version: best.version.to_string(),
                            installed: installed.iter().find(|i| i.manifest.id == p.id).map(|i| i.manifest.version.to_string()),
                            logo: p.icon.clone(),
                            theme: p.theme,
                            readme: media::cut(&p.readme),
                            repository: p.repository.clone(),
                            permissions: best.permissions.clone(),
                            versions: {
                                let mut all: Vec<_> = p.versions.iter().filter(|v| v.revoked.is_none()).map(|v| &v.version).collect();
                                all.sort_by(|a, b| b.cmp(a));
                                all.iter().map(ToString::to_string).collect()
                            },
                        });
                    }
                }
            }
            Ok(out)
        })
    }

    /// Downloads what is needed and says what installing it would do, dependencies first (`plugin_plan`).
    pub fn plugin_plan(self: &Arc<Self>, source: Source) -> impl std::future::Future<Output = Option<Result<Vec<Planned>, String>>> + use<> {
        let this = self.clone();
        self.spawn(async move {
            let store = this.plugin_store();
            match source {
                Source::Path(path) => tokio::task::spawn_blocking(move || Ok(vec![Planned { plan: store.plan(&path)?, source: path, origin: None }])).await.map_err(|e| e.to_string())?,
                Source::Git(url) => tokio::task::spawn_blocking(move || {
                    let package = store.download_git(&url)?;
                    Ok(vec![Planned { plan: store.plan(&package)?, source: package, origin: Some(format!("git:{url}")) }])
                })
                .await
                .map_err(|e| e.to_string())?,
                Source::Index { index: url, id } => {
                    let from = this.plugin_indexes()?.into_iter().find(|s| s.url == url).ok_or(tr!("rs.app.plugins.unknown_index"))?;
                    let all = read_index(&from).await?;
                    let installed = store.list();
                    let mut out = Vec::new();
                    for (id, version) in all.install_order(&id)? {
                        if installed.iter().any(|i| i.manifest.id == id && i.manifest.version >= version.version) {
                            continue;
                        }
                        // The id comes from the index: only what a manifest accepts becomes a file name.
                        if !is_id(&id) {
                            return Err(tr!("rs.app.plugins.invalid_identifier", id = id));
                        }
                        let data = download(version.url.clone()).await?;
                        index::check(&data, &version.sha256)?;
                        std::fs::create_dir_all(store.root()).map_err(|e| e.to_string())?;
                        let package = store.download_path();
                        std::fs::write(&package, data).map_err(|e| e.to_string())?;
                        let plan = store.plan(&package)?;
                        if plan.id != id {
                            return Err(tr!("rs.app.plugins.the_package_is_not_the").into());
                        }
                        out.push(Planned { plan, source: package, origin: Some(url.clone()) });
                    }
                    Ok(out)
                }
            }
        })
    }

    /// `plugin_change`: applied off the UI, then every window reads the contributions again.
    pub fn plugin_change(self: &Arc<Self>, project: Option<&Path>, change: Change) -> impl std::future::Future<Output = Option<Result<(), String>>> + use<> {
        let (this, project) = (self.clone(), project_key(project));
        self.spawn(async move {
            let store = this.plugin_store();
            if let Change::Setting { id, key, value } = change {
                let saved = id.clone();
                tokio::task::spawn_blocking(move || store.set_setting(&saved, &key, value)).await.map_err(|e| e.to_string())??;
                this.plugins_settings_changed(Some(&id));
                return Ok(());
            }
            // Dependents turned off with it stop too (`plugins_changed`); those turned on start when needed.
            let only = match &change {
                Change::Revoke { id, .. } | Change::Grant { id, .. } | Change::ForgetProgram { id, .. } | Change::Rollback { id } | Change::Retry { id } => Some(id.clone()),
                Change::Enable { id, .. } | Change::EnableHere { id, .. } | Change::Uninstall { id } => Some(id.clone()),
                Change::Install { source, .. } => store.plan(source).ok().map(|p| p.id),
                Change::Setting { .. } => unreachable!("saved above"),
            };
            let uninstalling = matches!(change, Change::Uninstall { .. });
            this.plugins_changed(only.as_deref());
            if let Change::Retry { id } = &change {
                this.plugins.failed.lock().unwrap().remove(id);
            }
            let changing = this.clone();
            let done = tokio::task::spawn_blocking(move || match change {
                Change::Install { source, shown, accepted, origin } => {
                    let id = store.plan(&source)?.id;
                    changing.plugins.failed.lock().unwrap().remove(&id);
                    store.install(&source, &shown, &accepted)?;
                    if source.starts_with(store.root()) && source.extension().is_some_and(|e| e == "absplugin") {
                        let _ = std::fs::remove_file(&source);
                    }
                    store.set_origin(&id, origin)
                }
                Change::Enable { id, enabled } => store.set_enabled(&id, enabled),
                Change::EnableHere { id, enabled } => store.set_enabled_in(&id, project.as_deref().ok_or(tr!("rs.app.plugins.no_project"))?, enabled),
                Change::Revoke { id, permission } => store.revoke(&id, &permission),
                Change::Grant { id, permission } => store.grant(&id, &permission),
                Change::ForgetProgram { id, path } => store.remove_program(&id, &path),
                Change::Rollback { id } => store.rollback(&id),
                Change::Uninstall { id } => store.uninstall(&id, true),
                Change::Retry { .. } | Change::Setting { .. } => Ok(()),
            })
            .await
            .map_err(|e| e.to_string())?;
            // Again: a call made during the change may have loaded the permissions of before.
            this.plugins_changed(only.as_deref());
            this.plugins_restart();
            if let Some(id) = only.filter(|_| uninstalling) {
                // Windows keeps the files of a program still stopping: tried for a few seconds.
                let tools = this.plugin_store().tools().of(&id);
                drop(tokio::task::spawn(async move {
                    for _ in 0..20 {
                        if !tools.exists() || std::fs::remove_dir_all(&tools).is_ok() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }));
            }
            this.plugin_programs_changed().await;
            done
        })
    }

    /// What a plugin may no longer run stops now, and what it may again starts: its language servers (a refused launch
    /// says why, `HostLauncher`) and its debug sessions.
    pub(super) async fn plugin_programs_changed(self: &Arc<Self>) {
        let this = self.clone();
        let _ = tokio::task::spawn_blocking(move || {
            use absinthe_core::events::LspState;
            for (key, state) in this.lsp.servers() {
                let Ok(key) = key.parse::<absinthe_lsp::ServerKey>() else { continue };
                let Some(owner) = this.plugin_servers.get(&key.server) else { continue };
                let allowed = this.lsp.registry().server(&key.server).is_some_and(|s| may_run(this.store.data_dir(), &key.root, owner, s));
                let up = matches!(state, LspState::Starting | LspState::Running { .. } | LspState::Restarting { .. });
                if (!allowed && up) || (allowed && matches!(state, LspState::Failed { .. })) {
                    this.lsp.restart(&key);
                }
            }
            this.stop_debugging(|d| {
                let trusted = this.trust.lock().unwrap().is_trusted(&d.root);
                !trusted || !this.debuggers_at(&d.root).contains(&(d.plugin.clone(), d.adapter.clone()))
            });
        })
        .await;
    }

    /// Stops the debug sessions of plugins' adapters that `gone` names.
    pub(super) fn stop_debugging(&self, gone: impl Fn(&Debugging) -> bool) {
        let mut debugging = self.plugins.debugging.lock().unwrap();
        debugging.extract_if(.., |d| gone(d)).for_each(|d| self.dap.stop(d.session));
    }

    /// The debug adapters the plugins may run for the project at `root`.
    fn debuggers_at(&self, root: &Path) -> Vec<(String, absinthe_dap::launch::PluginAdapter)> {
        let installed = active(self.plugin_store().list(), project_key(Some(root)).as_deref());
        self.plugins_merged(Some(root))
            .debuggers
            .iter()
            .filter(|d| installed.iter().any(|i| i.manifest.id == d.plugin && match tool_ref(&d.command) {
                Some(_) => i.granted().allows_tools(),
                None => i.granted().allows_process(&d.command),
            }))
            .map(|d| (d.plugin.clone(), absinthe_dap::launch::PluginAdapter { kind: d.kind.clone(), program: d.command.clone(), args: d.args.clone(), tcp: d.tcp, extensions: d.extensions.clone() }))
            .collect()
    }

    /// The plugin failed: its instances stop in every project (with their programs), it is not loaded again before
    /// « Réactiver », the user is told.
    fn plugin_failed(&self, key: &(String, PathBuf), host: &AppHost, e: PluginError) -> String {
        let plugin = &key.0;
        // Turned off, or changed, in the middle of a call: not a failure.
        if host.withdrawn() {
            return tr!("rs.app.plugins.plugin_stopped").into();
        }
        tracing::warn!("plugin {plugin} : {e}");
        self.plugins_stop(true, |(p, _), _| p == plugin);
        // One loaded for a project that closed is in no list.
        host.withdrawn.store(true, Ordering::Release);
        host.end(plugin);
        self.plugins.failed.lock().unwrap().insert(plugin.clone(), e.to_string());
        let message = tr!("rs.app.plugins.the_plugin_stopped", plugin = plugin, e = e);
        append_log(&self.plugin_store().root().join(plugin).join("data"), &message);
        host.emit(Action::Notice { plugin: plugin.clone(), message: message.clone() });
        message
    }

    /// Absinthe's settings changed: the running plugins that asked are told. Those of the plugin `only`: it is.
    pub fn plugins_settings_changed(&self, only: Option<&str>) {
        let loaded = self.plugins.loaded.lock().unwrap();
        for (_, instance) in loaded.iter().filter(|((plugin, _), i)| only.map_or_else(|| i.wants("settings-changed"), |o| o == plugin)) {
            instance.inbox.event("settings-changed", "");
        }
    }

    /// Hands `instance` what reached it, unless it was replaced or stopped meanwhile. Blocking.
    fn plugin_deliver(&self, key: &(String, PathBuf), instance: &Instance) {
        let Ok(mut plugin) = instance.plugin.lock() else { return };
        instance.host.scheduled.store(false, Ordering::Release);
        if !self.plugin_current(key, instance) {
            return;
        }
        if let Err(e) = plugin.deliver() {
            self.plugin_failed(key, &instance.host, e);
        }
    }

    /// Whether `instance` is still the one running: a failure elsewhere may have stopped it.
    fn plugin_current(&self, key: &(String, PathBuf), instance: &Instance) -> bool {
        self.plugins.loaded.lock().unwrap().get(key).is_some_and(|i| Arc::ptr_eq(i, instance))
    }

    /// The `activation` of the plugins with code active in `root`, read again after a change.
    fn plugins_activations(&self, root: &Path) -> Arc<Vec<(String, Vec<String>, semver::VersionReq)>> {
        let generation = self.plugins_generation();
        if let Some((g, a)) = self.plugins.activations.lock().unwrap().get(root)
            && *g == generation
        {
            return a.clone();
        }
        let all: Vec<_> = active(self.plugin_store().list(), project_key(Some(root)).as_deref()).into_iter().filter(|i| i.manifest.wasm.is_some()).map(|i| (i.manifest.id, i.manifest.activation, i.manifest.api)).collect();
        let all = Arc::new(all);
        self.plugins.activations.lock().unwrap().insert(root.to_path_buf(), (generation, all.clone()));
        all
    }

    /// `plugin`'s running instance for `project`, loaded when there is none. Kept only while a window of the project is
    /// open. Blocking.
    fn plugin_instance(self: &Arc<Self>, project: &Project, window: u64, plugin: &str, context: &Context) -> Result<Instance, String> {
        let key = (plugin.to_string(), project.root.clone());
        // A change of trust stops those of before.
        let running = || self.plugins.loaded.lock().unwrap().get(&key).cloned();
        if let Some(i) = running() {
            return Ok(i);
        }
        // One lock per plugin and project: starting may take long (a question to the user, a program).
        let loading = self.plugins.loading.lock().unwrap().entry(key.clone()).or_default().clone();
        let _loading = loading.lock().unwrap();
        if let Some(why) = self.plugins.failed.lock().unwrap().get(plugin) {
            return Err(tr!("rs.app.plugins.the_plugin_is_stopped_re", plugin = plugin, why = why));
        }
        if let Some(i) = running() {
            return Ok(i);
        }
        let trusted = project.is_trusted();
        let host = Arc::new(AppHost {
            shell: self.clone(),
            workspace: project.workspace,
            window: Mutex::new(window),
            root: project.root.clone(),
            trusted,
            context: Mutex::new(context.clone()),
            scheduled: Arc::default(),
            withdrawn: AtomicBool::default(),
            ended: Mutex::default(),
        });
        // Listed before its permissions are read: a change made from now on finds it, and stops it.
        self.plugins.starting.lock().unwrap().insert(key.clone(), host.clone());
        let loaded = self.plugin_load(&key, &host);
        let mut running = self.plugins.loaded.lock().unwrap();
        self.plugins.starting.lock().unwrap().remove(&key);
        let instance = loaded?;
        if host.withdrawn() {
            return Err(tr!("rs.app.plugins.plugin_stopped").into());
        }
        // Its project closed while it loaded: it serves this call, then stops. Trust is read with the map held:
        // `change_trust` records the new trust first, then stops the plugins.
        let open = self.plugins.windows.lock().unwrap().values().any(|(p, w)| p.root == project.root && !w.is_closed());
        if open && !*host.ended.lock().unwrap() && project.is_trusted() == trusted {
            running.insert(key, instance.clone());
            drop(running);
            // What arrived while it activated.
            host.wake(plugin);
        } else {
            host.end(plugin);
        }
        Ok(instance)
    }

    /// Loads the code of the plugin `key` with the permissions it has now, and activates it. Blocking.
    fn plugin_load(&self, key: &(String, PathBuf), host: &Arc<AppHost>) -> Result<Instance, String> {
        let (plugin, root) = key;
        let store = self.plugin_store();
        let installed = active(store.list(), project_key(Some(root)).as_deref()).into_iter().find(|i| i.manifest.id == *plugin).ok_or(tr!("rs.app.plugins.plugin_inactive_or_absent"))?;
        let wasm = installed.manifest.wasm.as_ref().ok_or(tr!("rs.app.plugins.this_plugin_has_no_code"))?;
        let cache = self.store.data_dir().join("plugin-code");
        // Without its cache (folder not writable), the code is compiled at each start.
        let runtime = self.plugins.runtime.get_or_init(|| Runtime::cached(&cache).or_else(|_| Runtime::new()).map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)?;
        let data = store.root().join(plugin).join("data");
        // One that cannot load is stopped like one that failed: not tried again at each key.
        let loaded = runtime.load(plugin, &installed.dir.join(wasm), installed.granted(), &data, host.clone()).map_err(|e| self.plugin_failed(key, host, e))?;
        let manifest = installed.manifest;
        Ok(Arc::new(Loaded { inbox: loaded.inbox(), plugin: Mutex::new(loaded), host: host.clone(), activation: manifest.activation, api: manifest.api }))
    }

    /// Loads (or reuses) `plugin`'s code for `project` and runs `call` on it, from `window`. Blocking.
    fn with_plugin<T>(self: &Arc<Self>, project: &Project, window: u64, plugin: &str, context: Context, call: impl FnOnce(&mut Plugin) -> Result<T, PluginError>) -> Result<T, String> {
        let instance = self.plugin_instance(project, window, plugin, &context)?;
        let key = (plugin.to_string(), project.root.clone());
        let mut code = instance.plugin.lock().map_err(|_| tr!("rs.app.plugins.plugin_stopped"))?;
        // Stopped while this call waited (a failure was told already).
        if instance.host.withdrawn() {
            return Err(tr!("rs.app.plugins.plugin_stopped").into());
        }
        *instance.host.context.lock().unwrap() = context;
        *instance.host.window.lock().unwrap() = window;
        call(&mut code).map_err(|e| self.plugin_failed(&key, &instance.host, e))
    }
}

impl Project {
    /// A window's link to the plugins: its id, and what their code asks it to do. The project's first window starts
    /// the plugins whose `activation` asks for `project-opened` (or `*`).
    pub fn plugin_window(&self) -> (u64, UnboundedReceiver<Action>) {
        let (tx, rx) = unbounded();
        let plugins = &self.shell.plugins;
        let id = plugins.next_window.fetch_add(1, Ordering::Relaxed);
        let mut windows = plugins.windows.lock().unwrap();
        windows.retain(|_, (_, w)| !w.is_closed());
        let first = !windows.values().any(|(p, _)| p.root == self.root);
        windows.insert(id, (self.clone(), tx));
        drop(windows);
        if first {
            self.plugins_project_opened(id);
        }
        (id, rx)
    }

    /// Those already running are left alone.
    fn plugins_project_opened(&self, window: u64) {
        let this = self.clone();
        drop(self.shell.rt.spawn_blocking(move || {
            for i in active(this.shell.plugin_store().list(), project_key(Some(&this.root)).as_deref()) {
                let running = this.shell.plugins.loaded.lock().unwrap().contains_key(&(i.manifest.id.clone(), this.root.clone()));
                if i.manifest.wasm.is_some() && !running && wanted(&i.manifest.activation, &i.manifest.api, "project-opened", None, "") {
                    let this = this.clone();
                    // Each on its own: one that asks a question first does not hold the others.
                    drop(this.shell.clone().rt.spawn_blocking(move || {
                        // A failure is logged and shown by `with_plugin`.
                        let _ = this.shell.with_plugin(&this, window, &i.manifest.id, Context::default(), |p| p.on_event("project-opened", ""));
                    }));
                }
            }
        }));
    }

    /// A command handled by the plugin's WebAssembly (`plugin_run_command`): given the active `file` and the selection;
    /// its answer to show.
    pub fn plugin_run_command(&self, window: u64, plugin: String, command: String, file: Option<PathBuf>, selection: Option<String>) -> impl std::future::Future<Output = Option<Result<String, String>>> + use<> {
        let this = self.clone();
        let context = Context::new(&self.root, file.as_deref(), selection);
        self.shell.spawn(async move {
            let args = serde_json::json!({ "file": context.file, "selection": context.selection }).to_string();
            let shell = this.shell.clone();
            tokio::task::spawn_blocking(move || shell.with_plugin(&this, window, &plugin, context, |p| p.run_command(&command, &args))?)
                .await
                .map_err(|e| e.to_string())?
        })
    }

    /// A `terminal` command (`plugin_run_terminal`): the line to type, `${file}`, `${projectRoot}` and `${selection}` each
    /// one argument. A trusted project only.
    pub fn plugin_terminal_line(&self, plugin: &str, command: &CommandDecl, file: Option<&Path>, selection: Option<&str>) -> Result<String, String> {
        if !self.is_trusted() {
            return Err(tr!("rs.plugins.host.untrusted_project").into());
        }
        let installed = active(self.shell.plugin_store().list(), project_key(Some(&self.root)).as_deref()).into_iter().find(|i| i.manifest.id == plugin).ok_or(tr!("rs.app.plugins.plugin_inactive_or_absent"))?;
        let argv = installed.manifest.contributes.commands.iter().find(|c| c.id == command.id).and_then(|c| c.terminal.clone()).ok_or(tr!("rs.app.plugins.unknown_command"))?;
        let program = argv.first().ok_or(tr!("rs.app.plugins.empty_command"))?;
        if !installed.granted().allows_process(program) {
            return Err(tr!("rs.app.plugins.permission_removed_run", program = program));
        }
        let values = [("${projectRoot}", self.root.display().to_string()), ("${file}", file.map(|f| f.display().to_string()).unwrap_or_default()), ("${selection}", selection.unwrap_or_default().to_string())];
        let argv: Vec<String> = argv.into_iter().map(|a| values.iter().fold(a, |a, (name, value)| a.replace(name, value))).collect();
        let mut argv = argv;
        // A program that is one of the plugin's installed tools runs from there; else the `PATH`'s.
        if let Some(tool) = installed.manifest.tools.iter().find(|t| t.id == argv[0] && installed.granted().allows_tools())
            && let Some(path) = self.shell.plugin_store().tools().program(plugin, &installed.dir, tool) {
                argv[0] = path.display().to_string();
            }
        terminal_line(&argv)
    }

    /// The debug adapters of the plugins active in this project now, with the permission to run their program still
    /// granted; none in a project that is not trusted.
    pub fn plugin_debuggers(&self) -> Vec<absinthe_dap::launch::PluginAdapter> {
        if !self.is_trusted() {
            return Vec::new();
        }
        self.shell.debuggers_at(&self.root).into_iter().map(|(_, adapter)| adapter).collect()
    }

    /// The same with the plugin of each: what a session keeps to be stopped.
    pub(super) fn owned_debuggers(&self) -> Vec<(String, absinthe_dap::launch::PluginAdapter)> {
        if !self.is_trusted() {
            return Vec::new();
        }
        self.shell.debuggers_at(&self.root)
    }

    /// A message to the plugin's code for one of its panels (`plugin_panel_message`): its answer, if any.
    pub fn plugin_panel_message(&self, window: u64, plugin: String, panel: String, message: String, by_user: bool, file: Option<PathBuf>, selection: Option<String>) -> impl std::future::Future<Output = Option<Result<Option<String>, String>>> + use<> {
        let this = self.clone();
        let context = Context::new(&self.root, file.as_deref(), selection);
        self.shell.spawn(async move {
            if message.len() > 1 << 20 {
                return Err(tr!("rs.app.plugins.message_too_large").into());
            }
            let shell = this.shell.clone();
            tokio::task::spawn_blocking(move || {
                // A panel without code: nobody answers.
                if !shell.plugin_store().list().iter().any(|i| i.manifest.id == plugin && i.manifest.wasm.is_some()) {
                    return Ok(None);
                }
                shell.with_plugin(&this, window, &plugin, context, |p| p.panel_message(&panel, &message, by_user))
            })
            .await
            .map_err(|e| e.to_string())?
        })
    }

    pub fn plugin_badge(&self, plugin: &str, panel: &str) -> u32 {
        self.shell.plugins.badges.lock().unwrap().get(&(self.root.clone(), plugin.to_string(), panel.to_string())).copied().unwrap_or(0)
    }

    /// An editor event about `file` (`plugin_event`): left for the plugins whose `activation` asks for it, delivered when
    /// they are free (the same event waiting is merged). `selection` is what `selection()` gives for `selection-changed`.
    pub fn plugin_event(&self, window: u64, event: &'static str, file: &Path, language: String, selection: Option<String>) {
        // `files-changed` names no file: the plugin reads again what it shows.
        let file = if event == "files-changed" { Some(String::new()) } else { relative(&self.root, Some(file)) };
        let Some(file) = file else { return };
        let wanting: Vec<String> = self.shell.plugins_activations(&self.root).iter().filter(|(_, a, api)| wanted(a, api, event, Some(&language), &file)).map(|(id, ..)| id.clone()).collect();
        for id in wanting {
            let leave = {
                let file = file.clone();
                let selection = selection.clone();
                move |i: &Instance| {
                    let mut context = i.host.context.lock().unwrap();
                    context.file = Some(file.clone());
                    if event == "selection-changed" {
                        context.selection = selection;
                    }
                    drop(context);
                    *i.host.window.lock().unwrap() = window;
                    i.inbox.event(event, &file);
                }
            };
            // A running one has the project's trust: a change of trust stops it (`change_trust`).
            let running = self.shell.plugins.loaded.lock().unwrap().get(&(id.clone(), self.root.clone())).cloned();
            match running {
                Some(i) => leave(&i),
                None => {
                    let this = self.clone();
                    // Loading compiles its code (and trust reads the disk): off the UI. One that cannot load misses the event.
                    drop(self.shell.rt.spawn_blocking(move || {
                        if let Ok(i) = this.shell.plugin_instance(&this, window, &id, &Context::default()) {
                            leave(&i);
                        }
                    }));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{kept, relative, route, terminal_line, wanted, with_official_index, IndexSource, OFFICIAL_INDEX_KEY, OFFICIAL_INDEX_URL};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    #[test]
    fn nothing_of_a_file_outside_the_project_is_told() {
        let root = std::path::Path::new("project");
        let inside = super::Context::new(root, Some(&root.join("src").join("a.rs")), Some("text".into()));
        assert_eq!((inside.file.as_deref(), inside.selection.as_deref()), (Some("src/a.rs"), Some("text")));
        let outside = super::Context::new(root, Some(std::path::Path::new("elsewhere/.env")), Some("secret".into()));
        assert_eq!((outside.file, outside.selection), (None, None));
    }

    #[test]
    fn a_tools_path_is_quoted_and_called() {
        use absinthe_core::terminal::launch::ShellKind;
        let path = if cfg!(windows) { r"C:\Users\John Doe\ls.exe" } else { "/home/john doe/ls" };
        assert_eq!(super::program_word(ShellKind::PowerShell, path).unwrap(), format!("& '{path}'"));
        assert_eq!(super::program_word(ShellKind::Bash, path).unwrap(), format!("'{path}'"));
        assert_eq!(super::program_word(ShellKind::PowerShell, "lua").unwrap(), "lua", "a name stays as written");
    }

    #[test]
    fn a_document_event_follows_activation() {
        let api: semver::VersionReq = "^1.2".parse().unwrap();
        let lua = ["file:*.lua".to_string()];
        assert!(wanted(&lua, &api, "document-changed", Some("lua"), "a.lua"));
        assert!(!wanted(&lua, &api, "document-changed", Some("rust"), "a.rs"));
        assert!(!wanted(&lua, &api, "project-opened", None, ""));
        let changed = ["files-changed".to_string()];
        assert!(wanted(&changed, &api, "files-changed", None, "") && !wanted(&changed, &api, "document-saved", None, "a"));
        // Only who names it: a plugin that asked for `startup` or `*` before 1.8 does not meet a new event.
        assert!(!["language:rust", "startup", "*"].iter().any(|a| wanted(&[a.to_string()], &api, "files-changed", None, "")));
        let all = ["*".to_string()];
        assert!(wanted(&all, &api, "selection-changed", Some("rust"), "a.rs") && wanted(&all, &api, "project-opened", None, ""));
        let opened = ["project-opened".to_string()];
        assert!(wanted(&opened, &api, "project-closed", None, "") && !wanted(&opened, &api, "document-changed", Some("rust"), "a.rs"));
        assert!(wanted(&["language:rust".to_string()], &api, "active-editor-changed", Some("rust"), "src/a.rs"));
        // Built for 1.0 or 1.1: opened and saved, as before.
        let old: semver::VersionReq = "^1.0".parse().unwrap();
        assert!(wanted(&lua, &old, "document-saved", Some("lua"), "a.lua"));
        assert!(!wanted(&lua, &old, "document-changed", Some("lua"), "a.lua"));
    }

    mod running {
        use super::super::{Change, Context, Instance};
        use crate::shell::Shell;
        use absinthe_plugins::host::{Diagnostic, Host, Severity, StatusItem};
        use std::path::{Path, PathBuf};
        use std::sync::{Arc, Barrier};
        use std::time::{Duration, Instant};

        const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../plugins/tests/fixture/plugin-1.0.wasm");

        /// The current test component (`crates/plugins/tests/fixture`), built once.
        fn fixture() -> &'static [u8] {
            static BUILT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
            BUILT.get_or_init(|| {
                let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/tests/fixture");
                let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| dir.join("target"), |t| PathBuf::from(t).join("wasm-fixture"));
                let built = std::process::Command::new(env!("CARGO")).args(["build", "--release", "--target", "wasm32-wasip2"]).current_dir(&dir).env("CARGO_TARGET_DIR", &target).status();
                assert!(built.unwrap().success());
                std::fs::read(target.join("wasm32-wasip2/release/fixture.wasm")).unwrap()
            })
        }

        /// A plugin that asks a question before it is ready.
        fn asking(data: &Path, id: &str) {
            plugin(data, id, "", Some(fixture()));
            let own = data.join("plugins").join(id).join("data");
            std::fs::create_dir_all(&own).unwrap();
            std::fs::write(own.join("storage.json"), "{\"ask-first\":\"Ready?\"}").unwrap();
        }

        /// The next question of a plugin, and how to answer it.
        fn question(actions: &mut futures::channel::mpsc::UnboundedReceiver<super::super::Action>) -> std::sync::mpsc::SyncSender<Option<u32>> {
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end {
                if let Ok(super::super::Action::Ask { answer, .. }) = actions.try_recv() {
                    return answer;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("no question");
        }

        /// Installs a plugin made of the 1.0 test component.
        fn plugin(data: &Path, id: &str, activation: &str, wasm: Option<&[u8]>) {
            let dir = data.join("sources").join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let manifest = format!("id=\"{id}\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.2\"\nwasm=\"plugin.wasm\"\nactivation=[{activation}]\n");
            std::fs::write(dir.join("absinthe-plugin.toml"), manifest).unwrap();
            match wasm {
                Some(bytes) => std::fs::write(dir.join("plugin.wasm"), bytes).unwrap(),
                None => drop(std::fs::copy(FIXTURE, dir.join("plugin.wasm")).unwrap()),
            }
            super::super::store_at(data).install(&dir, &[], &[]).unwrap();
        }

        fn loaded(shell: &Shell) -> Vec<String> {
            let mut ids: Vec<String> = shell.plugins.loaded.lock().unwrap().keys().map(|(id, _)| id.clone()).collect();
            ids.sort();
            ids
        }

        fn running(shell: &Shell, id: &str, root: &Path) -> Option<Instance> {
            shell.plugins.loaded.lock().unwrap().get(&(id.to_string(), root.to_path_buf())).cloned()
        }

        fn until(done: impl Fn() -> bool) -> bool {
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end {
                if done() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        }

        fn wait<T>(fut: impl std::future::Future<Output = T>) -> T {
            tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(fut)
        }

        fn crash(shell: &Arc<Shell>, project: &crate::shell::Project, window: u64, id: &str) {
            let got = shell.with_plugin(project, window, id, Context::default(), |p| p.run_command("memory", ""));
            assert!(got.is_err());
        }

        fn setup() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
            let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let root = dir.path().to_path_buf();
            (data, dir, root)
        }

        #[test]
        fn a_plugin_asked_twice_at_once_is_loaded_once() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root);
            let (window, _actions) = project.plugin_window();
            let start = Arc::new(Barrier::new(2));
            let both: Vec<Instance> = (0..2)
                .map(|_| {
                    let (shell, project, start) = (shell.clone(), project.clone(), start.clone());
                    std::thread::spawn(move || {
                        start.wait();
                        shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap()
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|t| t.join().unwrap())
                .collect();
            assert!(Arc::ptr_eq(&both[0], &both[1]));
        }

        #[test]
        fn a_plugin_loaded_once_its_project_closed_does_not_stay() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root);
            drop(project.plugin_window());
            assert!(shell.plugin_instance(&project, 0, "a.a", &Context::default()).is_ok());
            assert!(loaded(&shell).is_empty());
        }

        #[test]
        fn a_plugin_that_cannot_load_is_not_tried_again() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", Some(b"not wasm"));
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root);
            let (window, _actions) = project.plugin_window();
            assert!(shell.plugin_instance(&project, window, "a.a", &Context::default()).is_err());
            assert!(shell.plugins.failed.lock().unwrap().contains_key("a.a"));
        }

        #[test]
        fn a_failed_plugin_stops_in_every_project() {
            let (data, _dir, root) = setup();
            let other = tempfile::tempdir().unwrap();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let (one, two) = (shell.open_project(root), shell.open_project(other.path().to_path_buf()));
            let ((w1, _a1), (w2, _a2)) = (one.plugin_window(), two.plugin_window());
            shell.plugin_instance(&two, w2, "a.a", &Context::default()).unwrap();
            crash(&shell, &one, w1, "a.a");
            assert!(loaded(&shell).is_empty());
        }

        #[test]
        fn changing_one_plugin_keeps_the_others_running() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            plugin(data.path(), "b.b", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, _actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            shell.plugin_instance(&project, window, "b.b", &Context::default()).unwrap();
            wait(shell.plugin_change(Some(&root), Change::Enable { id: "b.b".into(), enabled: false })).unwrap().unwrap();
            assert_eq!(loaded(&shell), ["a.a"]);
            assert!(Arc::ptr_eq(&a, &running(&shell, "a.a", &root).unwrap()));
        }

        #[test]
        fn a_reenabled_plugin_starts_with_its_project_again() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "\"project-opened\"", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, _actions) = project.plugin_window();
            assert!(until(|| loaded(&shell) == ["a.a"]));
            crash(&shell, &project, window, "a.a");
            wait(shell.plugin_change(Some(&root), Change::Retry { id: "a.a".into() })).unwrap().unwrap();
            assert!(until(|| loaded(&shell) == ["a.a"]), "started again");
        }

        #[test]
        fn withdrawing_trust_stops_the_project_s_plugins() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            project.trust(false);
            let (window, _actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            assert!(a.host.trusted());
            shell.change_trust(&root, false).unwrap();
            assert!(loaded(&shell).is_empty());
            assert!(!a.host.trusted(), "a call it was still in starts nothing more");
        }

        #[test]
        fn a_plugin_whose_project_is_trusted_while_it_starts_does_not_stay_restricted() {
            let (data, _dir, root) = setup();
            asking(data.path(), "a.a");
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root);
            let (window, mut actions) = project.plugin_window();
            let starting = {
                let (shell, project) = (shell.clone(), project.clone());
                std::thread::spawn(move || shell.plugin_instance(&project, window, "a.a", &Context::default()).is_ok())
            };
            let _unanswered = question(&mut actions);
            project.trust(false);
            assert!(!starting.join().unwrap());
            assert!(loaded(&shell).is_empty());
        }

        #[test]
        fn trusting_a_project_starts_its_plugins_again() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            plugin(data.path(), "b.b", "\"project-opened\"", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, _actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            a.host.set_status("a.a", item("s")).unwrap();
            assert!(until(|| running(&shell, "b.b", &root).is_some_and(|b| !b.host.trusted())));
            project.trust(false);
            assert!(shell.plugin_status(&root).is_empty(), "the restricted instance is gone, with what it showed");
            assert!(running(&shell, "a.a", &root).is_none());
            assert!(until(|| running(&shell, "b.b", &root).is_some_and(|b| b.host.trusted())));
        }

        #[test]
        fn a_plugin_turned_off_while_it_starts_does_not_stay() {
            let (data, _dir, root) = setup();
            asking(data.path(), "a.a");
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, mut actions) = project.plugin_window();
            let starting = {
                let (shell, project) = (shell.clone(), project.clone());
                std::thread::spawn(move || shell.plugin_instance(&project, window, "a.a", &Context::default()).is_ok())
            };
            let _unanswered = question(&mut actions);
            wait(shell.plugin_change(Some(&root), Change::Enable { id: "a.a".into(), enabled: false })).unwrap().unwrap();
            assert!(until(|| starting.is_finished()), "its question is over");
            assert!(!starting.join().unwrap());
            assert!(loaded(&shell).is_empty());
            assert!(shell.plugins.failed.lock().unwrap().is_empty(), "turned off, not failed");
        }

        #[test]
        fn a_plugin_that_asks_while_it_starts_does_not_hold_the_others() {
            let (data, _dir, root) = setup();
            asking(data.path(), "a.a");
            plugin(data.path(), "b.b", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, mut actions) = project.plugin_window();
            let start = |id: &'static str| {
                let (shell, project) = (shell.clone(), project.clone());
                std::thread::spawn(move || shell.plugin_instance(&project, window, id, &Context::default()).is_ok())
            };
            let first = start("a.a");
            let answer = question(&mut actions);
            let second = start("b.b");
            let ready = until(|| second.is_finished());
            answer.send(Some(0)).unwrap();
            assert!(ready && second.join().unwrap() && first.join().unwrap());
            assert_eq!(loaded(&shell), ["a.a", "b.b"]);
        }

        /// « while ask() is none »: turning it off is the way out.
        #[test]
        fn turning_a_plugin_off_ends_the_call_it_is_in() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", Some(fixture()));
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, mut actions) = project.plugin_window();
            let call = {
                let (shell, project) = (shell.clone(), project.clone());
                std::thread::spawn(move || shell.with_plugin(&project, window, "a.a", Context::default(), |p| p.run_command("nag", "Again?")).is_err())
            };
            question(&mut actions).send(None).unwrap();
            let _unanswered = question(&mut actions);
            wait(shell.plugin_change(Some(&root), Change::Enable { id: "a.a".into(), enabled: false })).unwrap().unwrap();
            assert!(until(|| call.is_finished()));
            assert!(call.join().unwrap());
            assert!(shell.plugins.failed.lock().unwrap().is_empty(), "turned off, not failed");
        }

        /// Closed then opened again in the meantime: the instance that ended would show nothing.
        #[test]
        fn a_plugin_whose_project_closed_while_it_starts_does_not_stay() {
            let (data, _dir, root) = setup();
            asking(data.path(), "a.a");
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, mut actions) = project.plugin_window();
            let starting = {
                let (shell, project) = (shell.clone(), project.clone());
                std::thread::spawn(move || shell.plugin_instance(&project, window, "a.a", &Context::default()).is_ok())
            };
            let answer = question(&mut actions);
            shell.plugins_project_closed(&root);
            answer.send(Some(0)).unwrap();
            assert!(starting.join().unwrap());
            assert!(loaded(&shell).is_empty());
        }

        /// It may still do something when told `project-closed`.
        #[test]
        fn closing_the_project_withdraws_nothing() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, _actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            shell.plugins_project_closed(&root);
            assert!(loaded(&shell).is_empty() && !a.host.withdrawn());
        }

        fn item(id: &str) -> StatusItem {
            StatusItem { id: id.into(), text: id.into(), tooltip: None, command: None }
        }

        fn problem() -> Vec<Diagnostic> {
            vec![Diagnostic { start_line: 2, start_character: 0, end_line: 2, end_character: 4, severity: Severity::Error, message: "boom".into(), code: None }]
        }

        /// A setting of the extension itself: it keeps running, is told, and its page shows the new value.
        #[test]
        fn a_setting_change_keeps_the_plugin_running() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            plugin(data.path(), "b.b", "\"*\"", None);
            let manifest = data.path().join("sources/a.a/absinthe-plugin.toml");
            let declared = std::fs::read_to_string(&manifest).unwrap() + "[[setting]]\nid=\"port\"\ntype=\"number\"\ndefault=3\ntitle=\"Port\"\n";
            std::fs::write(&manifest, declared).unwrap();
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, mut actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            shell.plugin_instance(&project, window, "b.b", &Context::default()).unwrap();
            let value = || shell.plugins_list(Some(&root)).into_iter().find(|p| p.id == "a.a").unwrap().settings[0].1.clone();
            assert_eq!((value().as_str(), a.host.setting("a.a", "port").as_deref()), ("3", Some("3")));
            wait(shell.plugin_change(Some(&root), Change::Setting { id: "a.a".into(), key: "port".into(), value: "8080".into() })).unwrap().unwrap();
            assert_eq!((value().as_str(), a.host.setting("a.a", "port").as_deref()), ("8080", Some("8080")));
            assert!(Arc::ptr_eq(&a, &running(&shell, "a.a", &root).unwrap()));
            let told = std::cell::RefCell::new(Vec::new());
            let actions = std::cell::RefCell::new(&mut actions);
            let told_now = || {
                while let Ok(action) = actions.borrow_mut().try_recv() {
                    if let super::super::Action::Panel { plugin, message, .. } = action
                        && message.starts_with("settings-changed")
                    {
                        told.borrow_mut().push(format!("{plugin} {message}"));
                    }
                }
                !told.borrow().is_empty()
            };
            assert!(until(told_now));
            std::thread::sleep(Duration::from_millis(200));
            told_now();
            assert_eq!(*told.borrow(), ["a.a settings-changed "], "only the extension whose setting it is");
        }

        /// What an extension shows goes with its instance, and an instance that stopped shows nothing more.
        #[test]
        fn a_stopped_instance_leaves_no_status_item_nor_problem() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            plugin(data.path(), "b.b", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, _actions) = project.plugin_window();
            let (_other, mut other_actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            let b = shell.plugin_instance(&project, window, "b.b", &Context::default()).unwrap();
            let file = root.join("x.rs");
            for (id, i) in [("a.a", &a), ("b.b", &b)] {
                i.host.set_status(id, item("s")).unwrap();
                i.host.publish_diagnostics(id, &file, problem());
            }
            assert!(matches!(other_actions.try_recv(), Ok(super::super::Action::Status)), "every window of the project is told");
            let shown = || (shell.plugin_status(&root).into_iter().map(|(p, _)| p).collect::<Vec<_>>(), project.diagnostics_of(&file).iter().map(|d| d["source"].as_str().unwrap().to_string()).collect::<Vec<_>>());
            assert!(until(|| shown().1.len() == 2));
            assert_eq!(shown().0, ["a.a", "b.b"]);
            assert_eq!(project.diagnostics_of(&file)[0]["severity"], 1);
            assert!(project.diagnostics_of(&file)[0].get("code").is_none());

            wait(shell.plugin_change(Some(&root), Change::Enable { id: "b.b".into(), enabled: false })).unwrap().unwrap();
            assert!(until(|| shown() == (vec!["a.a".to_string()], vec!["a.a".to_string()])), "{:?}", shown());
            // A call it was still in.
            b.host.set_status("b.b", item("late")).unwrap();
            b.host.publish_diagnostics("b.b", &file, problem());
            a.host.clear_status("a.a", "s");
            a.host.clear_diagnostics("a.a");
            assert!(until(|| shown() == (vec![], vec![])), "{:?}", shown());

            // It failed: everything it showed goes.
            a.host.set_status("a.a", item("s")).unwrap();
            crash(&shell, &project, window, "a.a");
            assert!(shell.plugin_status(&root).is_empty());
        }

        #[test]
        fn an_extension_shows_eight_status_items_at_most() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, _actions) = project.plugin_window();
            let a = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            for n in 0..8 {
                a.host.set_status("a.a", item(&n.to_string())).unwrap();
            }
            assert!(a.host.set_status("a.a", item("8")).is_err());
            a.host.set_status("a.a", item("7")).unwrap();
            assert_eq!(shell.plugin_status(&root).len(), 8);
        }

        /// A plugin whose server and debug adapter are a program that reads forever and answers nothing.
        fn mute(data: &Path) {
            let dir = data.join("sources").join("a.mute");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("absinthe-plugin.toml"), "id=\"a.mute\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.2\"\n[permissions]\nfull=true\n[contributes]\nlanguages=\"l.toml\"\n").unwrap();
            std::fs::write(dir.join("l.toml"), "[[language]]\nid=\"zz\"\nextensions=[\"zz\"]\n[[server]]\nid=\"x\"\ncommand=\"sort\"\nlanguages=[\"zz\"]\n[[debugger]]\ntype=\"mute\"\ncommand=\"sort\"\n").unwrap();
            super::super::store_at(data).install(&dir, &["full".into()], &["full".into()]).unwrap();
        }

        fn change(shell: &Arc<Shell>, root: &Path, change: Change) {
            wait(shell.plugin_change(Some(root), change)).unwrap().unwrap();
        }

        #[test]
        fn a_plugin_turned_off_in_a_project_or_withdrawn_stops_its_server_there() {
            use absinthe_core::events::LspState;
            let (data, _dir, root) = setup();
            mute(data.path());
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            project.trust(false);
            let key = absinthe_lsp::ServerKey { server: "x".into(), root: root.clone() };
            {
                let _inside = shell.rt.enter();
                shell.lsp.open(&key, &root.join("a.zz"), 1, "x".into());
            }
            let state = || shell.server_states().into_iter().find(|(k, _)| *k == key.to_string()).map(|(_, s)| s);
            let up = || matches!(state(), Some(LspState::Starting | LspState::Running { .. }));
            let refused = || matches!(state(), Some(LspState::Failed { .. }));
            assert!(until(up), "{:?}", state());
            change(&shell, &root, Change::EnableHere { id: "a.mute".into(), enabled: false });
            assert!(until(refused), "off in this project: {:?}", state());
            change(&shell, &root, Change::EnableHere { id: "a.mute".into(), enabled: true });
            assert!(until(up), "on again: {:?}", state());
            // What an index that withdraws the version does.
            super::super::store_at(data.path()).set_revoked("a.mute", Some("bad".into())).unwrap();
            shell.plugins_changed(Some("a.mute"));
            wait(shell.spawn({
                let shell = shell.clone();
                async move { shell.plugin_programs_changed().await }
            }));
            assert!(until(refused), "withdrawn: {:?}", state());
        }

        #[test]
        fn a_plugin_turned_off_stops_its_debug_sessions() {
            use crate::shell::debug::DebugStart;
            let (data, _dir, root) = setup();
            mute(data.path());
            let config = absinthe_dap::launch::LaunchConfig { name: "m".into(), kind: "mute".into(), request: absinthe_dap::launch::Request::Launch, options: Default::default() };
            std::fs::create_dir_all(root.join(".absinthe")).unwrap();
            std::fs::write(root.join(absinthe_dap::launch::FILE), absinthe_dap::launch::appended("", &config).unwrap()).unwrap();
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            project.trust(false);
            let Ok(DebugStart::Approve { hash, .. }) = wait(project.debug_start("m".into(), false)) else { panic!("asked first") };
            project.debug_approve(&hash).unwrap();
            let Ok(DebugStart::Started(id)) = wait(project.debug_start("m".into(), false)) else { panic!("starts") };
            assert!(project.debug_sessions().iter().any(|s| s.id == id));
            change(&shell, &root, Change::Enable { id: "a.mute".into(), enabled: false });
            assert!(until(|| project.debug_sessions().is_empty()));
            // The project loses its trust: the adapter it ran stops too.
            change(&shell, &root, Change::Enable { id: "a.mute".into(), enabled: true });
            let Ok(DebugStart::Started(_)) = wait(project.debug_start("m".into(), false)) else { panic!("starts again") };
            shell.change_trust(&root, false).unwrap();
            assert!(until(|| project.debug_sessions().is_empty()), "no longer trusted");
        }

        /// A delivery scheduled for an instance that was replaced meanwhile does nothing.
        #[test]
        fn a_replaced_instance_is_not_delivered_to() {
            let (data, _dir, root) = setup();
            plugin(data.path(), "a.a", "", None);
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(root.clone());
            let (window, mut actions) = project.plugin_window();
            let old = shell.plugin_instance(&project, window, "a.a", &Context::default()).unwrap();
            shell.plugins.loaded.lock().unwrap().clear();
            old.inbox.event("document-saved", "a.txt");
            shell.plugin_deliver(&("a.a".to_string(), root), &old);
            assert!(actions.try_recv().is_err(), "nothing reached the stale instance's panel");
        }
    }

    #[test]
    fn only_the_changed_plugin_is_reloaded() {
        assert!(kept("a.other", Some("a.changed")));
        assert!(!kept("a.changed", Some("a.changed")));
        assert!(!kept("a.other", None));
    }

    #[test]
    fn a_window_falls_back_to_another_of_its_project() {
        let windows: HashMap<u64, PathBuf> = [(1, "/p".into()), (2, "/q".into()), (3, "/p".into())].into();
        assert_eq!(route(&windows, 1, Path::new("/p")), Some(1));
        assert_eq!(route(&windows, 9, Path::new("/p")), Some(1));
        assert_eq!(route(&windows, 9, Path::new("/r")), None);
        let one: HashMap<u64, PathBuf> = [(2, "/q".into())].into();
        assert_eq!(route(&one, 1, Path::new("/p")), None);
    }

    #[test]
    fn a_withdrawn_permission_takes_the_plugin_server_away() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("srv");
        std::fs::create_dir_all(&dir).unwrap();
        let head = "id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n";
        std::fs::write(dir.join("absinthe-plugin.toml"), format!("{head}[permissions]\nfull=true\n[contributes]\nlanguages=\"l.toml\"\n")).unwrap();
        std::fs::write(dir.join("l.toml"), "[[language]]\nid=\"zz\"\nextensions=[\"zz\"]\n[[server]]\nid=\"x\"\ncommand=\"anything\"\nlanguages=[\"zz\"]\n").unwrap();
        let store = super::store_at(t.path());
        store.install(&dir, &["full".into()], &["full".into()]).unwrap();
        let server = serde_json::from_value(serde_json::json!({ "id": "x", "command": "anything", "languages": ["zz"] })).unwrap();
        assert!(super::may_run(t.path(), t.path(), "a.b", &server));
        store.revoke("a.b", "full").unwrap();
        assert!(!super::may_run(t.path(), t.path(), "a.b", &server));
    }

    #[test]
    fn detect_profile_lists_the_stacks_of_the_project_s_plugins() {
        let (t, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(project.path().join("a.lua"), "").unwrap();
        let dir = t.path().join("lua");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("absinthe-plugin.toml"), "id=\"a.lua\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.9\"\n[contributes]\nlanguages=\"l.toml\"\n").unwrap();
        std::fs::write(dir.join("l.toml"), "[[stack]]\nid=\"lua\"\nlabel=\"Lua\"\nfiles=[\"*.lua\"]\n").unwrap();
        let store = super::store_at(t.path());
        store.install(&dir, &[], &[]).unwrap();
        let shell = crate::shell::Shell::new(t.path().to_path_buf());
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let found = || -> Vec<String> {
            let profile = runtime.block_on(shell.spawn(shell.detect_profile(project.path().to_path_buf()))).unwrap();
            profile.technologies.into_iter().map(|t| t.id).collect()
        };
        assert_eq!(found(), ["lua"]);
        store.set_enabled_in("a.lua", &project.path().display().to_string(), false).unwrap();
        shell.plugins_changed(None);
        assert!(found().is_empty(), "turned off for this project");
    }

    /// Two plugins may give their server the same id, and the same program: only the one whose server was registered
    /// counts, as it declares it now.
    #[test]
    fn a_server_runs_only_as_its_own_plugin_declares_it() {
        let t = tempfile::tempdir().unwrap();
        let store = super::store_at(t.path());
        for (id, flag) in [("a.one", "1"), ("a.two", "2")] {
            let dir = t.path().join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("absinthe-plugin.toml"), format!("id=\"{id}\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n[permissions]\nfull=true\n[contributes]\nlanguages=\"l.toml\"\n")).unwrap();
            std::fs::write(dir.join("l.toml"), format!("[[language]]\nid=\"zz\"\nextensions=[\"zz\"]\n[[server]]\nid=\"x\"\ncommand=\"run\"\nargs=[\"-a\"]\nenv={{F=\"{flag}\"}}\nlanguages=[\"zz\"]\n")).unwrap();
            store.install(&dir, &["full".into()], &["full".into()]).unwrap();
        }
        let owner = || super::register_servers(&mut absinthe_lsp::config::Registry::load(None).0, t.path()).remove("x");
        assert_eq!(owner().as_deref(), Some("a.one"));
        // A server a file turns off is not registered: it owns nothing.
        let off = t.path().join("a.one").join("l.toml");
        let declared = std::fs::read_to_string(&off).unwrap();
        std::fs::write(&off, declared.replace("id=\"x\"", "id=\"x\"\nenabled=false")).unwrap();
        assert_eq!(owner().as_deref(), Some("a.two"));
        assert!(!super::may_run(t.path(), t.path(), "a.one", &serde_json::from_value(serde_json::json!({ "id": "x", "command": "run", "args": ["-a"], "env": { "F": "1" }, "languages": ["zz"] })).unwrap()));
        std::fs::write(&off, declared).unwrap();
        let may = |owner: &str, command: &str, arg: &str, flag: &str| {
            let server = serde_json::json!({ "id": "x", "command": command, "args": [arg], "env": { "F": flag }, "languages": ["zz"] });
            super::may_run(t.path(), t.path(), owner, &serde_json::from_value(server).unwrap())
        };
        assert!(may("a.one", "run", "-a", "1"));
        assert!(!may("a.one", "other", "-a", "1") && !may("a.one", "run", "-b", "1") && !may("a.one", "run", "-a", "2"), "only what it declares");
        store.set_enabled("a.one", false).unwrap();
        assert!(!may("a.one", "run", "-a", "1"), "the other's same id and program allow nothing");
    }

    #[test]
    fn a_plugin_is_told_project_relative_paths_only() {
        let root = Path::new("/p");
        assert_eq!(relative(root, Some(Path::new("/p/src/a.rs"))).as_deref(), Some("src/a.rs"));
        assert_eq!(relative(root, Some(Path::new("/other/a.rs"))), None);
    }

    #[test]
    fn a_terminal_line_quotes_each_argument() {
        let line = terminal_line(&["lua".into(), "my file.lua".into()]).unwrap();
        assert!(line.starts_with("lua ") && line.contains("my file.lua") && line.len() > "lua my file.lua".len(), "{line}");
        assert!(terminal_line(&[]).is_err());
    }

    #[test]
    fn the_official_index_is_always_first_and_cannot_be_shadowed() {
        let indexes = with_official_index(vec![
            IndexSource { url: OFFICIAL_INDEX_URL.into(), key: "wrong-key".into() },
            IndexSource { url: "https://example.test/index.json".into(), key: "other-key".into() },
        ]);
        assert_eq!(indexes[0].url, OFFICIAL_INDEX_URL);
        assert_eq!(indexes[0].key, OFFICIAL_INDEX_KEY);
        assert_eq!(indexes.len(), 2);
        assert_eq!(indexes[1].url, "https://example.test/index.json");
    }
}
