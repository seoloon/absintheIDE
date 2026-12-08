//! Language servers (ADR 0007): the core's `absinthe_lsp::Lsp`, the commands windows use to reach it,
//! and the hooks that tell servers about the core's documents (open, change, save, close).
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use absinthe_core::document::{DocSnapshot, Document};
use absinthe_core::events::{CoreEvent, EventSink, LspState};
use absinthe_core::fs::Fs;
use absinthe_core::ids::{DocId, WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_core::trust::Trust;
use absinthe_lsp::config::Registry;
use absinthe_lsp::process::LocalLauncher;
use absinthe_lsp::resolve::{self, Dirs, Module};
use absinthe_core::project::is_within;
use absinthe_dap::launch::ADAPTERS;
use absinthe_lsp::uri::uri_to_path;
use absinthe_lsp::{BoxFuture, EditHandler, Lsp, ServerKey};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;

/// Servers of each open document, in priority order (the editor's channel talks to them all: `Lsp::channel`).
pub type DocServers = HashMap<(WorkspaceId, DocId), Vec<ServerKey>>;

/// Where the user's `languages.toml` lives: `ABSINTHE_CONFIG_DIR` (tests) or the app's config folder.
pub fn config_dir(app_config: PathBuf) -> PathBuf {
    std::env::var_os("ABSINTHE_CONFIG_DIR").map(PathBuf::from).unwrap_or(app_config)
}

/// The defaults plus `<config>/languages.toml`; an unreadable or invalid file keeps the defaults and returns
/// why (shown in « Sortie »). Read once at startup (small file, before any window).
pub fn create(app: AppHandle, config: &Path, servers: &Dirs, fs: Arc<dyn Fs>, sink: Arc<dyn EventSink>, trust: Arc<std::sync::Mutex<Trust>>) -> (Lsp, Option<String>) {
    let file = config.join("languages.toml");
    let (user, unreadable) = match std::fs::read_to_string(&file) {
        Ok(text) => (Some(text), None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, None),
        Err(e) => (None, Some(tr!("rs.app.lsp.unreadable_languages_toml", e = e))),
    };
    let (mut registry, invalid) = Registry::load(user.as_deref());
    for module in absinthe_lsp::resolve::retire_outdated(&registry, servers) {
        tracing::warn!("module {module} : la version livrée remplace la mise à jour plus ancienne");
    }
    if let Some(updated) = &servers.updated {
        registry.set_servers_dir(updated);
    }
    if let Some(bundled) = &servers.bundled {
        registry.set_schemas_dir(&bundled.join("schemas"));
    }
    // What the active plugins declare (read once, like the user's file: a change applies at the next start).
    if let Ok(data) = app.path().app_data_dir() {
        let languages: Vec<String> = crate::plugins::merged(&data).languages.into_iter().map(|l| l.item).collect();
        registry.add_plugins(&languages);
    }
    let error = unreadable.or(invalid).map(|e| tr!("rs.app.lsp.the_default_settings_are_used", a0 = file.display(), e = e));
    // Asked at each server launch; the list is copied, not locked while links are resolved.
    // Called off the async threads (`Place::of` reads the disk); the list is only compared.
    let trusted = Arc::new(move |root: &Path| {
        let place = absinthe_core::trust::Place::of(root);
        trust.lock().unwrap().covers(&place)
    });
    (Lsp::new(registry, fs, sink, Arc::new(HostLauncher { local: LocalLauncher { dirs: servers.clone() } }), Arc::new(ServerEdits(app)), trusted), error)
}

/// Starts a server where its project is: on this machine, or on the SSH host of a remote project.
struct HostLauncher {
    local: LocalLauncher,
}

fn remote_launcher(cwd: &Path) -> Option<Result<absinthe_remote::lsp::RemoteLauncher, String>> {
    let (alias, _) = absinthe_core::host::split_virtual(cwd)?;
    Some(absinthe_remote::host::connection(&alias).map(|conn| absinthe_remote::lsp::RemoteLauncher { conn }).ok_or_else(|| tr!("rs.app.lsp.the_host_is_not_connected", alias = alias)))
}

impl absinthe_lsp::process::Launcher for HostLauncher {
    fn prepare<'a>(&'a self, cfg: &'a absinthe_lsp::config::ServerConfig, cwd: &'a Path) -> absinthe_lsp::BoxFuture<'a, Result<(String, Vec<String>), absinthe_lsp::process::Missing>> {
        match remote_launcher(cwd) {
            None => self.local.prepare(cfg, cwd),
            Some(Ok(r)) => Box::pin(async move { absinthe_lsp::process::Launcher::prepare(&r, cfg, cwd).await }),
            Some(Err(e)) => Box::pin(async move { Err((e, None)) }),
        }
    }

    fn launch(&self, command: &str, args: &[String], cwd: &Path, env: &std::collections::BTreeMap<String, String>) -> std::io::Result<absinthe_lsp::process::Process> {
        match remote_launcher(cwd) {
            None => self.local.launch(command, args, cwd, env),
            Some(Ok(r)) => r.launch(command, args, cwd, env),
            Some(Err(e)) => Err(std::io::Error::new(std::io::ErrorKind::NotConnected, e)),
        }
    }
}

/// `workspace/applyEdit` from a server: applied in the project holding its files (the innermost one).
struct ServerEdits(AppHandle);

impl EditHandler for ServerEdits {
    fn apply(&self, edit: Value) -> BoxFuture<'static, bool> {
        let app = self.0.clone();
        Box::pin(async move {
            let core = app.state::<Core>();
            let first = edit
                .pointer("/documentChanges/0/textDocument/uri")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| edit.get("changes")?.as_object()?.keys().next().cloned())
                .and_then(|uri| uri_to_path(&uri));
            let ws = first.and_then(|path| {
                let a = core.app.lock().unwrap();
                a.workspaces().filter(|w| is_within(&w.root, &path)).max_by_key(|w| w.root.as_os_str().len()).map(|w| w.id)
            });
            match ws {
                // The documents changed even if some file could not be written (it is left open, modified).
                Some(ws) => crate::documents::apply_workspace_edit(&core, ws, None, &edit, &[]).await.is_ok(),
                None => false,
            }
        })
    }
}

/// A document was just opened in the core: finds its servers and opens it in each (starting them).
/// Reads marker files, so it runs once per document, not per keystroke.
pub async fn attach(core: &Core, ws: WorkspaceId, doc: DocId) {
    let found = {
        let a = core.app.lock().unwrap();
        a.workspace(ws).and_then(|w| Some((w.root.clone(), w.docs.get(doc)?.path.clone())))
    };
    let Some((root, path)) = found else { return };
    let keys = core.lsp.servers_for(&root, &path).await;
    // Under the lock that accepts edits: no change can slip between the text sent here and the next `change`.
    let a = core.app.lock().unwrap();
    let Some(d) = a.workspace(ws).and_then(|w| w.docs.get(doc)) else { return };
    let mut servers = core.doc_servers.lock().unwrap();
    if servers.contains_key(&(ws, doc)) {
        return; // opened twice concurrently
    }
    for k in &keys {
        core.lsp.open(k, &d.path, d.version(), d.rope().clone());
    }
    servers.insert((ws, doc), keys);
}

/// The document accepted the updates made since version `since`. Call it under the `core.app` lock that
/// accepted them, so servers get changes in the order the document took them (posting never blocks).
/// Returns the document's path: give it to `forget_cargo` once the lock is released.
#[must_use]
pub fn changed(core: &Core, ws: WorkspaceId, d: &Document, since: u64) -> PathBuf {
    let servers = core.doc_servers.lock().unwrap();
    if let Some(keys) = servers.get(&(ws, d.id)).filter(|k| !k.is_empty()) {
        // No longer in the log (cannot happen right after accepting): no changes = the whole text is resent.
        let changes: Vec<serde_json::Value> = d.pull(since).unwrap_or_default().into_iter().map(|u| u.changes).collect();
        for k in keys {
            core.lsp.change(k, &d.path, d.version(), changes.clone(), d.rope().clone());
        }
    }
    d.path.clone()
}

/// Cargo's diagnostics of files that changed describe an older text: they go. It notifies windows, so never under
/// a `Core` lock (the `changed` / `forget_cargo` pair, like `debug::changed` / `debug::notify`).
pub fn forget_cargo(core: &Core, paths: impl IntoIterator<Item = PathBuf>) {
    for p in paths {
        core.lsp.forget_cargo_diagnostics(&p);
    }
}

pub fn saved(core: &Core, ws: WorkspaceId, doc: DocId, path: &Path) {
    core.lsp.forget_cargo_diagnostics(path);
    for k in core.doc_servers.lock().unwrap().get(&(ws, doc)).into_iter().flatten() {
        core.lsp.save(k, path);
    }
}

/// The core closed the document (its last editor went away).
pub fn closed(core: &Core, ws: WorkspaceId, doc: DocId, path: &Path) {
    for k in core.doc_servers.lock().unwrap().remove(&(ws, doc)).into_iter().flatten() {
        core.lsp.close(&k, path);
    }
}

/// What an editor opens: the document, its channel (`lsp`: what its LSP client talks to, opaque), the servers
/// behind it (`id@root`, in priority order: their diagnostics are the editor's) and the URI servers know it by.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedDoc {
    #[serde(flatten)]
    pub snapshot: DocSnapshot,
    pub lsp: Option<String>,
    pub servers: Vec<String>,
    pub uri: String,
}

pub fn opened(core: &Core, ws: WorkspaceId, snapshot: DocSnapshot, path: &Path) -> OpenedDoc {
    let keys = core.doc_servers.lock().unwrap().get(&(ws, snapshot.id)).cloned().unwrap_or_default();
    OpenedDoc { snapshot, lsp: core.lsp.channel(&keys), servers: keys.iter().map(ToString::to_string).collect(), uri: absinthe_lsp::uri::path_to_uri(path) }
}

/// A message from `window`'s LSP client of channel `server`. Sent one at a time by the window (order matters).
#[tauri::command]
pub async fn lsp_send(app: AppHandle, core: State<'_, Core>, window: WindowId, server: String, message: String) -> Result<(), String> {
    let msg: Value = serde_json::from_str(&message).map_err(|e| tr!("rs.app.lsp.unreadable_lsp_message", e = e))?;
    if msg["method"] == "textDocument/formatting"
        && let Some(job) = prettier_job(&core, &window, &msg).await
    {
        tauri::async_runtime::spawn(async move {
            let message = job.run(&app).await;
            app.state::<Core>().sink.to_window(&window, CoreEvent::LspMessage { server, message });
        });
        return Ok(());
    }
    core.lsp.channel_message(&server, &window, msg)
}

/// « Formater » a file of the window's project that has a Prettier configuration: the project's Prettier.
struct PrettierJob {
    id: Value,
    ws: WorkspaceId,
    path: PathBuf,
    prettier: PathBuf,
    node: PathBuf,
    text: String,
    version: u64,
}

async fn prettier_job(core: &Core, window: &WindowId, msg: &Value) -> Option<PrettierJob> {
    let path = uri_to_path(msg.pointer("/params/textDocument/uri")?.as_str()?)?;
    let (ws, root, text, version) = {
        let a = core.app.lock().unwrap();
        let w = a.workspace_of(window).and_then(|ws| a.workspace(ws))?;
        let d = w.docs.get(w.docs.id_for(&path)?)?;
        (w.id, w.root.clone(), d.rope().to_string(), d.version())
    };
    let file = path.clone();
    // Restricted mode: the server's formatter, never the project's Prettier.
    let trusted = crate::project::trusted(core, &root).await;
    let prettier = tauri::async_runtime::spawn_blocking(move || absinthe_lsp::prettier::find(&root, &file, trusted)).await.ok()??;
    // The shipped Node, as for the servers; `node` of the PATH when running without it.
    let node = core.servers.node().unwrap_or_else(|| "node".into());
    Some(PrettierJob { id: msg.get("id").cloned().unwrap_or_default(), ws, path, prettier, node, text, version })
}

impl PrettierJob {
    /// The answer to the window's request: the edits, or why Prettier failed.
    async fn run(self, app: &AppHandle) -> Value {
        let reply = |r: Result<Value, (i64, String)>| match r {
            Ok(result) => serde_json::json!({ "jsonrpc": "2.0", "id": self.id, "result": result }),
            Err((code, message)) => serde_json::json!({ "jsonrpc": "2.0", "id": self.id, "error": { "code": code, "message": message } }),
        };
        let formatted = match self.prettier_output().await {
            Ok(text) => text,
            Err(e) => return reply(Err((-32803, e))),
        };
        let core = app.state::<Core>();
        let now = {
            let a = core.app.lock().unwrap();
            a.workspace(self.ws).and_then(|w| w.docs.get(w.docs.id_for(&self.path)?)).map(|d| d.version())
        };
        if now != Some(self.version) {
            return reply(Err((-32801, tr!("rs.app.lsp.the_document_changed_during_formatting").into())));
        }
        reply(Ok(Value::Array(absinthe_lsp::prettier::edits(&self.text, &formatted))))
    }

    /// Prettier's output for the document's text (a process of its own: no shell, arguments as given).
    async fn prettier_output(&self) -> Result<String, String> {
        use tokio::io::AsyncWriteExt;
        let mut cmd = tokio::process::Command::new(&self.node);
        cmd.arg(&self.prettier).arg("--stdin-filepath").arg(&self.path).current_dir(self.path.parent().unwrap_or(Path::new(".")));
        cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn().map_err(|e| tr!("rs.app.lsp.prettier_could_not_start", a0 = self.node.display(), e = e))?;
        let mut stdin = child.stdin.take().ok_or(tr!("rs.app.lsp.prettier_input_unavailable"))?;
        let text = self.text.clone();
        // Written while the output is read: a big file would fill both pipes otherwise.
        let writing = tokio::spawn(async move { stdin.write_all(text.as_bytes()).await });
        // Under the editor's 10 s request timeout: the window gets Prettier's error, not a bare timeout (and a save
        // waiting for « Formater à l'enregistrement » goes on with the text as it is).
        let out = tokio::time::timeout(std::time::Duration::from_secs(8), child.wait_with_output())
            .await
            .map_err(|_| tr!("rs.app.lsp.prettier_did_not_answer_within").to_string())?
            .map_err(|e| tr!("rs.prettier.error", e = e))?;
        let _ = writing.await;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(tr!("rs.prettier.error", e = err.trim().lines().take(8).collect::<Vec<_>>().join("\n")));
        }
        String::from_utf8(out.stdout).map_err(|_| tr!("rs.app.lsp.prettier_unreadable_output_not_utf").into())
    }
}

#[derive(Serialize)]
pub struct Diagnostics {
    server: String,
    uri: String,
    diagnostics: serde_json::Value,
}

/// Every server's latest diagnostics (a window's initial state; then `diagnostics` events).
#[tauri::command]
pub async fn lsp_diagnostics(core: State<'_, Core>) -> Result<Vec<Diagnostics>, String> {
    Ok(core.lsp.diagnostics().into_iter().map(|(server, uri, diagnostics)| Diagnostics { server, uri, diagnostics }).collect())
}

/// Lines (0-based) of a project file, for the references list: the core's text when the document is open
/// (servers answer about it), the disk otherwise. A line past the end is empty.
#[tauri::command]
pub async fn lsp_lines(core: State<'_, Core>, window: WindowId, path: PathBuf, lines: Vec<usize>) -> Result<Vec<String>, String> {
    let (root, open) = {
        let a = core.app.lock().unwrap();
        let w = a.workspace_of(&window).and_then(|ws| a.workspace(ws)).ok_or(tr!("rs.app.lsp.window_without_a_project"))?;
        (w.root.clone(), w.docs.id_for(&path).and_then(|id| w.docs.get(id)).map(|d| d.rope().to_string()))
    };
    if !absinthe_core::project::is_within(&root, &path) {
        return Err(tr!("rs.app.lsp.is_outside_the_project", a0 = path.display()));
    }
    let text = match open {
        Some(text) => text,
        None => String::from_utf8_lossy(&core.fs.read(&path).await.map_err(|e| format!("{} : {e}", path.display()))?).into_owned(),
    };
    let all: Vec<&str> = text.lines().collect();
    Ok(lines.iter().map(|&l| all.get(l).copied().unwrap_or_default().to_string()).collect())
}

/// How long the palette waits for each server's symbols.
const SYMBOLS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// The palette's « @ »: `workspace/symbol` of every server running for `window`'s project, merged
/// (`Lsp::workspace_symbols`: 2 s at most per server, none started for it, symbols outside the project left out).
#[tauri::command]
pub async fn lsp_workspace_symbols(core: State<'_, Core>, window: WindowId, query: String) -> Result<Vec<absinthe_lsp::symbols::Symbol>, String> {
    let root = {
        let a = core.app.lock().unwrap();
        a.workspace_of(&window).and_then(|ws| a.workspace(ws)).map(|w| w.root.clone()).ok_or(tr!("rs.app.lsp.window_without_a_project"))?
    };
    Ok(core.lsp.workspace_symbols(&root, &query, SYMBOLS_TIMEOUT).await)
}

#[derive(Serialize)]
pub struct ServerState {
    server: String,
    state: LspState,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Servers {
    servers: Vec<ServerState>,
    /// Why the user's `languages.toml` was ignored, if it was.
    config_error: Option<String>,
}

/// Every running server's state and the `languages.toml` error (a window's initial state; then `lspStatus` events).
#[tauri::command]
pub async fn lsp_servers(core: State<'_, Core>) -> Result<Servers, String> {
    let servers = core.lsp.servers().into_iter().map(|(server, state)| ServerState { server, state }).collect();
    Ok(Servers { servers, config_error: core.lsp_config_error.clone() })
}

fn key(server: &str) -> Result<ServerKey, String> {
    server.parse().map_err(|_| tr!("rs.app.lsp.unknown_server", server = server))
}

/// The server's log so far (« Sortie »); then `lspLog` events.
#[tauri::command]
pub async fn lsp_log(core: State<'_, Core>, server: String) -> Result<String, String> {
    Ok(core.lsp.log(&key(&server)?))
}

/// « Redémarrer » / « Réessayer ».
#[tauri::command]
pub async fn lsp_restart(core: State<'_, Core>, server: String) -> Result<(), String> {
    core.lsp.restart(&key(&server)?);
    Ok(())
}

/// What « Installer… » types: exactly the command the banner shows (the server's `Failed` state, made by the core:
/// `languages.toml`'s `install`, or what `LocalLauncher::prepare` found missing, e.g. the Rust toolchain).
/// `shown`: the command the user confirmed; a state changed meanwhile is refused (the user must see what runs).
fn install_command(state: Option<LspState>, shown: &str) -> Result<String, String> {
    match state {
        Some(LspState::Failed { install: Some(cmd), .. }) if cmd == shown => Ok(cmd),
        Some(LspState::Failed { install: Some(_), .. }) => Err(tr!("rs.app.lsp.the_install_command_changed_read").into()),
        _ => Err(tr!("rs.app.lsp.nothing_to_install_for_this").into()),
    }
}

/// « Installer… », after the user confirmed `command`: typed in a new terminal of `window`, in the server's root (where
/// it was probed: a `rust-toolchain.toml` there picks the toolchain), confined to the window's project. Resolves once
/// it is typed (the window focuses the terminal then); an error is the window's to show.
#[tauri::command]
pub async fn lsp_install(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, server: String, command: String) -> Result<PanelInfo, String> {
    let key = key(&server)?;
    let command = install_command(core.lsp.state(&key), &command)?;
    // Typed in the project folder (`cargo`, `rustup`, `npm` follow its configuration there), as `tool_install`.
    crate::project::require_trust(&core, &key.root).await?;
    let info = crate::terminals::open_in(app.clone(), core, terms, window, Some(key.root.display().to_string()), false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, command).await.map_err(|e| {
            tracing::warn!("installation de {} : commande non tapée : {e}", key.server);
            tr!("rs.app.lsp.the_install_command_could_not", e = e)
        })?;
    }
    Ok(info)
}

/// One module change at a time (two windows clicking at once would share the download folder).
static MODULE_CHANGE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const ASIDE: &str = ".ancien-";

/// The agents' ACP adapters (conception phase 4 §2.3): optional npm modules `(id, package)`, from the shipped agents
/// table (preflight F13: installed into `<data>/servers/<id>` like the other modules).
fn agent_modules() -> Vec<(String, String)> {
    let specs = absinthe_agents::spec::load_specs(absinthe_agents::spec::BUILTIN, None).unwrap_or_default();
    let mut all: Vec<(String, String)> = specs
        .into_iter()
        .filter_map(|s| match s.launch {
            absinthe_agents::spec::Launch::Adapter { module, package, .. } => Some((module, package)),
            _ => None,
        })
        .collect();
    all.dedup();
    all
}

/// An agent adapter module, as installed in `<data>/servers/<id>` (the version of its npm package).
fn agent_module(dirs: &Dirs, id: &str, package: &str) -> Module {
    let dir = dirs.updated.as_ref().map(|d| d.join(id)).filter(|d| d.join("node_modules").join(package).join("package.json").is_file());
    let version = dir.as_ref().and_then(|d| {
        let json: Value = serde_json::from_slice(&std::fs::read(d.join("node_modules").join(package).join("package.json")).ok()?).ok()?;
        json["version"].as_str().map(str::to_string)
    });
    Module {
        id: id.into(),
        servers: Vec::new(),
        version,
        source: if dir.is_some() { resolve::Source::Updated } else { resolve::Source::Missing },
        size: dir.as_ref().map_or(0, |d| resolve::dir_size(d)),
        shipped: false,
    }
}

/// The servers of `module` in the default `languages.toml` (none for a debug adapter); an unknown id (from a window)
/// is refused.
fn module_servers(module: &str) -> Result<Vec<absinthe_lsp::config::ServerConfig>, String> {
    let servers: Vec<_> = Registry::load(None).0.servers().iter().filter(|s| s.module.as_deref() == Some(module)).cloned().collect();
    let known = ADAPTERS.iter().any(|a| a.module == module) || (cfg!(windows) && module == crate::git::MODULE) || agent_modules().iter().any(|(id, _)| id == module);
    if servers.is_empty() && !known { Err(tr!("rs.app.lsp.unknown_module", module = module)) } else { Ok(servers) }
}

/// Makes `new` (`None`: nothing, back to the shipped version) the module `id` in `updated`. The current folder
/// is moved aside, not deleted: a running server's files can be renamed but not deleted (Windows).
fn replace_module(updated: &Path, id: &str, new: Option<&Path>) -> std::io::Result<()> {
    let current = updated.join(id);
    if current.exists() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
        std::fs::rename(&current, updated.join(format!("{ASIDE}{id}-{stamp}")))?;
    }
    if let Some(new) = new {
        std::fs::rename(new, &current)?;
    }
    Ok(())
}

/// Deletes the folders moved aside by earlier changes, once their servers have let go of them (else next time).
fn forget_old_modules(updated: &Path) {
    for e in std::fs::read_dir(updated).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(ASIDE) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Relaunches the running servers of a module that changed: they resolve their command again.
fn restart_servers(core: &Core, servers: &[absinthe_lsp::config::ServerConfig]) {
    for (key, _) in core.lsp.servers() {
        if let Ok(k) = key.parse::<ServerKey>()
            && servers.iter().any(|s| s.id == k.server)
        {
            core.lsp.restart(&k);
        }
    }
}

/// « Réglages › Modules »: the servers and debug adapters shipped with the IDE, as installed now (version, source, size).
#[tauri::command]
pub async fn lsp_modules(core: State<'_, Core>) -> Result<Vec<Module>, String> {
    let (registry, dirs) = (core.lsp.registry().clone(), core.servers.clone());
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(updated) = &dirs.updated {
            forget_old_modules(updated);
        }
        let mut all = resolve::modules(&registry, &dirs);
        all.extend(absinthe_dap::launch::modules(&dirs));
        all.extend(git_module(&dirs));
        all.extend(agent_modules().iter().map(|(id, package)| agent_module(&dirs, id, package)));
        all
    })
    .await
    .map_err(|e| e.to_string())
}

/// MinGit (Windows), when the IDE installs it (« Installer Git pour AbsintheIDE »): never shipped, pinned version.
fn git_module(dirs: &Dirs) -> Option<Module> {
    if !cfg!(windows) {
        return None;
    }
    let dir = dirs.updated.as_ref().map(|d| d.join(crate::git::MODULE)).filter(|d| d.join("cmd").join("git.exe").is_file());
    Some(Module {
        id: crate::git::MODULE.into(),
        servers: vec![crate::git::MODULE.into()],
        version: dir.as_ref().and_then(|d| Some(std::fs::read_to_string(d.join("version")).ok()?.trim().to_string())),
        source: if dir.is_some() { resolve::Source::Updated } else { resolve::Source::Missing },
        size: dir.as_ref().map_or(0, |d| resolve::dir_size(d)),
        shipped: false,
    })
}

/// « Ouvrir le dossier du module »: the folder is found here from the id (a path sent by a window is not trusted).
#[tauri::command]
pub async fn lsp_open_module_dir(core: State<'_, Core>, id: String) -> Result<(), String> {
    let (cfg, dirs) = (module_servers(&id)?.into_iter().next(), core.servers.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let agent = agent_modules().into_iter().find(|(m, _)| *m == id);
        let found = match &cfg {
            None if id == crate::git::MODULE => dirs.updated.as_ref().map(|d| d.join(&id)).filter(|d| d.is_dir()),
            None if agent.is_some() => dirs.updated.as_ref().map(|d| d.join(&id)).filter(|d| d.is_dir()),
            Some(cfg) => resolve::installed(cfg, &dirs).map(|(dir, _, _)| dir),
            None => ADAPTERS.iter().find(|a| a.module == id).and_then(|a| absinthe_dap::launch::module_dir(a, &dirs)).map(|(dir, _)| dir),
        };
        let dir = found.ok_or_else(|| tr!("rs.app.lsp.is_not_installed_in_an", id = id))?;
        // The shipped npm servers share one prefix: the package's own folder.
        let dir = cfg.and_then(|c| c.package).or(agent.map(|(_, p)| p)).map_or(dir.clone(), |p| dir.join("node_modules").join(p));
        tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// « Mettre à jour » (the user's click is the consent): the shipped Node runs the shipped `fetch-servers.mjs`,
/// which installs the module's latest version (npm, or the publisher's release, checked against its published
/// SHA-256 when there is one) into `<data>/servers/<id>`; it then wins over the shipped one and its running
/// servers relaunch. Resolves with the error to show, the end of the script's output.
#[tauri::command]
pub async fn lsp_update_module(app: AppHandle, core: State<'_, Core>, id: String) -> Result<(), String> {
    // A module the installer does not ship (codelldb, MinGit) stays at the version this IDE pins, checked against its SHA-256.
    let pinned = ADAPTERS.iter().any(|a| a.module == id && !a.shipped) || id == crate::git::MODULE;
    change_module(&core, id.clone(), if pinned { "install" } else { "update" }).await?;
    git_changed(&app, &id);
    Ok(())
}

/// MinGit installed or removed: each project finds its git again.
fn git_changed(app: &AppHandle, id: &str) {
    if id == crate::git::MODULE {
        crate::git::reopen_all(app);
    }
}

/// « Installer » (the user's click is the consent): a module the installer does not ship (codelldb), at the version
/// of the shipped manifest, checked against its SHA-256, into `<data>/servers/<id>`.
#[tauri::command]
pub async fn lsp_install_module(app: AppHandle, core: State<'_, Core>, id: String) -> Result<(), String> {
    change_module(&core, id.clone(), "install").await?;
    git_changed(&app, &id);
    Ok(())
}

/// `fetch-servers.mjs <mode>` installs module `id` into `<data>/servers/<id>`.
pub(crate) async fn change_module(core: &Core, id: String, mode: &str) -> Result<(), String> {
    let servers = module_servers(&id)?;
    let _one = MODULE_CHANGE.lock().await;
    let (Some(updated), Some(bundled), Some(node)) = (core.servers.updated.clone(), core.servers.bundled.clone(), core.servers.node()) else {
        return Err(tr!("rs.app.lsp.the_servers_shipped_with_the").into());
    };
    let staging = updated.join(format!(".nouveau-{id}"));
    tokio::fs::create_dir_all(&updated).await.map_err(|e| format!("{} : {e}", updated.display()))?;
    let mut script = tokio::process::Command::new(node);
    let package = servers.first().and_then(|s| s.package.clone()).or_else(|| agent_modules().into_iter().find(|(m, _)| *m == id).map(|(_, p)| p));
    script.arg(bundled.join("fetch-servers.mjs")).arg(mode).arg(&staging).arg(&id).args(package).kill_on_drop(true);
    #[cfg(windows)]
    script.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = script.output().await.map_err(|e| tr!("rs.app.lsp.shipped_node", e = e))?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&staging);
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let tail: Vec<&str> = text.lines().rev().take(12).collect();
        return Err(tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
    }
    let moved = (updated.clone(), id.clone());
    tauri::async_runtime::spawn_blocking(move || replace_module(&moved.0, &moved.1, Some(&staging)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{id} : {e}"))?;
    restart_servers(core, &servers);
    Ok(())
}

/// « Revenir à la version livrée »: the update is set aside (deleted later) and the module's servers relaunch.
#[tauri::command]
pub async fn lsp_reset_module(app: AppHandle, core: State<'_, Core>, id: String) -> Result<(), String> {
    let servers = module_servers(&id)?;
    let _one = MODULE_CHANGE.lock().await;
    let updated = core.servers.updated.clone().ok_or(tr!("rs.app.lsp.data_folder_not_found"))?;
    let module = id.clone();
    tauri::async_runtime::spawn_blocking(move || replace_module(&updated, &module, None))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{id} : {e}"))?;
    restart_servers(&core, &servers);
    git_changed(&app, &id);
    Ok(())
}

/// What the first launch of a new version did to the modules, shown once.
static NOTICES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn all_modules(registry: &Registry, dirs: &Dirs) -> Vec<Module> {
    resolve::modules(registry, dirs).into_iter().chain(absinthe_dap::launch::modules(dirs)).chain(git_module(dirs)).collect()
}

/// One line per module (version, where it comes from), for the diagnostic bundle.
pub fn module_list(app: &AppHandle) -> String {
    let core = app.state::<Core>();
    let registry = core.lsp.registry().clone();
    all_modules(&registry, &core.servers).iter().map(|m| format!("{} {} : {:?}\n", m.id, m.version.as_deref().unwrap_or("-"), m.source)).collect()
}

/// Once per version of the IDE: an updated module now older than the shipped one is set aside, and an optional one
/// older than the pinned version is mentioned (downloading it stays the user's click).
pub fn check_modules_after_update(app: &AppHandle) {
    let (core, version) = (app.state::<Core>(), app.package_info().version.to_string());
    let (registry, dirs) = (core.lsp.registry().clone(), core.servers.clone());
    let Some(updated) = dirs.updated.clone() else { return };
    let marker = updated.join(".checked-version");
    if !updated.is_dir() || std::fs::read_to_string(&marker).is_ok_and(|v| v == version) {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        use absinthe_lsp::bundled_update::{older, pinned_version};
        let all = |d: &Dirs| all_modules(&registry, d);
        let shipped = all(&Dirs { updated: None, bundled: dirs.bundled.clone() });
        let manifest = dirs.bundled.as_ref().and_then(|b| std::fs::read_to_string(b.join("manifest.toml")).ok()).unwrap_or_default();
        let mut failed = false;
        for m in all(&dirs).into_iter().filter(|m| m.source == resolve::Source::Updated) {
            let Some(mine) = &m.version else { continue };
            let bundled = shipped.iter().find(|s| s.id == m.id && s.source == resolve::Source::Bundled).and_then(|s| s.version.clone());
            let note = match bundled {
                Some(new) if older(mine, &new) => match replace_module(&updated, &m.id, None) {
                    Ok(()) => tr!("rs.app.lsp.replaced_by_version_shipped_with", a0 = m.id, mine = mine, new = new),
                    Err(e) => { failed = true; tr!("rs.app.lsp.is_older_than_the_shipped", a0 = m.id, mine = mine, new = new, e = e) }
                },
                Some(_) => continue,
                None => match pinned_version(&manifest, &m.id) {
                    Some(new) if older(mine, &new) => tr!("rs.app.lsp.is_available_installed_settings_modules", a0 = m.id, new = new, mine = mine),
                    _ => continue,
                },
            };
            tracing::info!("module : {note}");
            NOTICES.lock().unwrap().push(note);
        }
        // A module that could not be moved is tried again at the next start.
        if !failed {
            let _ = std::fs::write(marker, version);
        }
    });
}

#[tauri::command]
pub fn take_module_notices() -> Vec<String> {
    std::mem::take(&mut NOTICES.lock().unwrap())
}

/// Rename and code actions: `window`'s project takes the edit, whole or not at all. `local`: URIs of the
/// documents the window has an editor for; their changes come back for the window to apply (undoable).
#[tauri::command]
pub async fn lsp_apply_edit(core: State<'_, Core>, window: WindowId, edit: Value, local: Vec<String>) -> Result<crate::documents::EditOutcome, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or(tr!("rs.app.lsp.window_without_a_project"))?;
    crate::documents::apply_workspace_edit(&core, ws, Some(&window), &edit, &local).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// « Installer… » types in the project folder: refused in restricted mode before any terminal opens, as
    /// `tool_install` (the gate itself: `project::tests::gate_refuses_restricted_and_gives_the_folder_on_disk`).
    #[test]
    fn install_is_gated_by_trust() {
        let src = include_str!("lsp.rs").split("#[cfg(test)]").next().unwrap();
        let body = &src[src.find("fn lsp_install(").unwrap()..];
        let body = &body[..body.find("\n}").unwrap()];
        let gate = body.find("require_trust(&core, &key.root).await?");
        assert!(gate.is_some() && gate < body.find("open_in("), "{body}");
    }

    /// The app's launcher gives a server the variables of its `languages.toml` entry: taplo's refusing proxy.
    #[tokio::test]
    async fn the_app_launcher_passes_the_servers_environment() {
        use absinthe_lsp::process::Launcher;
        use tokio::io::AsyncReadExt;
        let env = Registry::load(None).0.server("taplo").unwrap().env.clone();
        assert_eq!(env.get("HTTPS_PROXY").map(String::as_str), Some("http://127.0.0.1:9"));
        let (program, args): (&str, Vec<String>) =
            if cfg!(windows) { ("cmd.exe", vec!["/C".into(), "echo %HTTPS_PROXY%".into()]) } else { ("sh", vec!["-c".into(), "echo $HTTPS_PROXY".into()]) };
        let launcher = HostLauncher { local: LocalLauncher::default() };
        let mut p = launcher.launch(program, &args, &std::env::temp_dir(), &env).unwrap();
        let mut out = String::new();
        p.stdout.read_to_string(&mut out).await.unwrap();
        assert_eq!(out.trim(), "http://127.0.0.1:9");
    }

    #[test]
    fn install_types_the_command_the_banner_shows() {
        // rust-analyzer has no `install` in languages.toml: the command comes from the toolchain probe's `Failed` state.
        assert!(Registry::load(None).0.server("rust-analyzer").is_some_and(|s| s.install.is_none()));
        let failed = |install: &str| Some(LspState::Failed { message: "La chaîne Rust du projet n'est pas installée".into(), install: Some(install.into()) });
        assert_eq!(install_command(failed("rustup toolchain install"), "rustup toolchain install").unwrap(), "rustup toolchain install");
        assert!(install_command(failed("rustup component add rust-src"), "rustup toolchain install").is_err(), "changed since shown");
        assert!(install_command(Some(LspState::Failed { message: "x".into(), install: None }), "").is_err());
        assert!(install_command(Some(LspState::Running { busy: false }), "rustup toolchain install").is_err());
        assert!(install_command(None, "rustup toolchain install").is_err(), "server not running");
    }

    #[test]
    fn module_update_and_reset_swap_folders() {
        let dir = std::env::temp_dir().join(format!("absinthe-modules-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let updated = dir.as_path();
        let staging = updated.join(".nouveau-taplo");
        std::fs::create_dir(&staging).unwrap();
        std::fs::write(staging.join("version"), "0.11.0").unwrap();
        replace_module(updated, "taplo", Some(&staging)).unwrap();
        assert_eq!(std::fs::read_to_string(updated.join("taplo").join("version")).unwrap(), "0.11.0");
        assert!(!staging.exists());
        // « Revenir à la version livrée »: set aside, then deleted.
        replace_module(updated, "taplo", None).unwrap();
        assert!(!updated.join("taplo").exists());
        assert_eq!(std::fs::read_dir(updated).unwrap().count(), 1, "one folder set aside");
        forget_old_modules(updated);
        assert_eq!(std::fs::read_dir(updated).unwrap().count(), 0);
        assert!(module_servers("../taplo").is_err(), "only modules of languages.toml");
        assert_eq!(module_servers("vscode-langservers-extracted").unwrap().len(), 4);
        assert_eq!(module_servers("codelldb").unwrap().len(), 0, "a debug adapter: a module without server");
        assert_eq!(agent_modules(), [("claude-agent-acp".into(), "@agentclientprotocol/claude-agent-acp".into()), ("codex-acp".into(), "@agentclientprotocol/codex-acp".into())]);
        assert!(module_servers("claude-agent-acp").is_ok_and(|s| s.is_empty()), "an agent's adapter");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
