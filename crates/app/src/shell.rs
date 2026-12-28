//! What the interface shares: the core's state and the async runtime its file access needs.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use absinthe_core::app::App;
use absinthe_core::changeset::diff;
use absinthe_core::document::{DocId, DocSnapshot, Update};
use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::fs::{DirEntry, Fs};
use absinthe_core::host::{split_virtual, Hosts, ProjectUri, RoutingFs};
use absinthe_core::ids::{TermId, WindowId};
use absinthe_core::terminal::Terminals;
use absinthe_core::ids::WorkspaceId;
use absinthe_core::persist::{RecentProject, Store};
use absinthe_core::settings::Settings;
use absinthe_core::trust::Trust;
use absinthe_lsp::config::Registry;
use absinthe_search::{FileMatches, Query, Summary};
use tokio_util::sync::CancellationToken;
use absinthe_lsp::process::LocalLauncher;
use absinthe_lsp::resolve::{Dirs, PLATFORM};
use absinthe_lsp::{BoxFuture, EditHandler, Lsp, ServerKey};
use futures::FutureExt as _;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde_json::Value;
use std::collections::HashMap;

mod debug;
pub use debug::{project_path, DebugStart, LaunchState};
mod agents;
pub use agents::{mcp_project_scope, specs as agent_specs_of, AgentEvent, AgentsError, Answer};
pub mod db;
mod cargo;
mod ssh;
mod outside;
pub mod update;
mod watch;
mod memory;
mod background;
pub(crate) mod governor;
pub mod plugins;
pub use watch::{is_dep_file, is_manifest, Watching};
pub use ssh::{ssh_alias, HostState, Inspect as SshInspect, SshAsk};
pub use cargo::{cargo_dir, command_line as cargo_line, push_capped as push_cargo_output, CargoEvent};

/// What the core reports: the servers' diagnostics are kept by file and the panels that show them are told; the rest
/// (a terminal's shell marks…) is read from the core directly when a panel needs it.
#[derive(Default)]
struct Events {
    /// `(server, file URI)` to the latest LSP `Diagnostic[]` (an empty one clears).
    diagnostics: Mutex<HashMap<(String, String), Value>>,
    /// Each running server's state (`id@root`); a stopped one leaves.
    servers: Mutex<std::collections::BTreeMap<String, absinthe_core::events::LspState>>,
    listeners: Mutex<Vec<UnboundedSender<()>>>,
    /// Told the key of each server whose log grew (`lspLog`), « Git » when a project's Git output did.
    log_listeners: Mutex<Vec<UnboundedSender<String>>>,
    /// « Sortie › Git » of each workspace: each write's command and git's answer, without passwords.
    git_logs: Mutex<HashMap<WorkspaceId, String>>,
    /// Told every `debug*` event (the windows' debugging views).
    debug_listeners: Mutex<Vec<UnboundedSender<CoreEvent>>>,
}

/// « Sortie › Git » keeps its last 1 MB (`push_capped`).
const GIT_LOG_CAP: usize = 1 << 20;

impl Events {
    /// An operation in « Sortie › Git »: its command, then git's output (`logged`), redacted.
    fn git_log(&self, ws: WorkspaceId, command: &str, text: &str) {
        let line = absinthe_git::refs::redact(&format!("$ {command}\n{text}{}", if text.ends_with('\n') || text.is_empty() { "" } else { "\n" }));
        {
            let mut logs = self.git_logs.lock().unwrap();
            let log = logs.entry(ws).or_default();
            log.push_str(&line);
            if log.len() > GIT_LOG_CAP {
                let mut cut = log.len() - GIT_LOG_CAP;
                while !log.is_char_boundary(cut) {
                    cut += 1;
                }
                log.drain(..cut);
            }
        }
        self.log_listeners.lock().unwrap().retain(|l| l.unbounded_send("Git".into()).is_ok());
    }
}

impl EventSink for Events {
    fn to_window(&self, _: &WindowId, ev: CoreEvent) {
        self.to_all(ev);
    }

    fn to_all(&self, ev: CoreEvent) {
        match ev {
            CoreEvent::Diagnostics { server, uri, diagnostics } => {
                self.diagnostics.lock().unwrap().insert((server, uri), diagnostics);
            }
            CoreEvent::LspStatus { server, state } => {
                let mut all = self.servers.lock().unwrap();
                if matches!(state, absinthe_core::events::LspState::Stopped) {
                    all.remove(&server);
                } else {
                    all.insert(server, state);
                }
            }
            CoreEvent::DebugStarted { .. } | CoreEvent::DebugStopped { .. } | CoreEvent::DebugContinued { .. } | CoreEvent::DebugOutput { .. } | CoreEvent::DebugVerified { .. } | CoreEvent::DebugBreakpoints { .. } | CoreEvent::DebugTerminated { .. } => {
                self.debug_listeners.lock().unwrap().retain(|l| l.unbounded_send(ev.clone()).is_ok());
                return;
            }
            CoreEvent::LspLog { server, .. } => {
                self.log_listeners.lock().unwrap().retain(|l| l.unbounded_send(server.clone()).is_ok());
                return;
            }
            _ => return,
        }
        self.listeners.lock().unwrap().retain(|l| l.unbounded_send(()).is_ok());
    }
}

/// A server asking the editor to apply an edit: not supported yet (code actions come with the completion client).
struct NoEdits;

/// Starts a server where its project is: on this machine, or on the SSH host of a remote project.
struct HostLauncher {
    local: LocalLauncher,
    data: PathBuf,
    /// Servers that come from plugins: their permission is read again at each launch.
    plugin_servers: Arc<std::collections::BTreeMap<String, String>>,
    /// Set once the shell exists: it knows where the plugins' tools are.
    shell: Arc<std::sync::OnceLock<std::sync::Weak<Shell>>>,
}

fn remote_launcher(cwd: &Path) -> Option<Result<absinthe_remote::lsp::RemoteLauncher, String>> {
    let (alias, _) = split_virtual(cwd)?;
    Some(absinthe_remote::host::connection(&alias).map(|conn| absinthe_remote::lsp::RemoteLauncher { conn }).ok_or_else(|| absinthe_i18n::tr!("rs.app.lsp.the_host_is_not_connected", alias = alias)))
}

impl absinthe_lsp::process::Launcher for HostLauncher {
    fn prepare<'a>(&'a self, cfg: &'a absinthe_lsp::config::ServerConfig, cwd: &'a Path) -> BoxFuture<'a, Result<(String, Vec<String>), absinthe_lsp::process::Missing>> {
        if self.plugin_servers.get(&cfg.id).is_some_and(|owner| !plugins::may_run(&self.data, cwd, owner, cfg)) {
            let refused = absinthe_i18n::tr!("rs.app.plugins.permission_removed_run", program = cfg.command.as_str()).to_string();
            return Box::pin(async move { Err((refused, None)) });
        }
        if let Some((plugin, tool)) = absinthe_plugins::contributions::tool_ref(&cfg.command) {
            let (plugin, tool, cwd) = (plugin.to_string(), tool.to_string(), cwd.to_path_buf());
            let shell = self.shell.get().and_then(std::sync::Weak::upgrade);
            return Box::pin(async move {
                let missing = absinthe_i18n::tr!("rs.app.plugins.tool_not_installed", tool = tool.as_str()).to_string();
                // A tool is on this machine, never on an SSH host.
                let Some(shell) = shell.filter(|_| split_virtual(&cwd).is_none()) else { return Err((missing, None)) };
                let (program, wanted) = shell.server_tool(&plugin, &tool, Some(&cwd));
                if wanted {
                    // Asked beside the launch: once it is there, the servers of the tool start again.
                    let key = absinthe_lsp::ServerKey { server: cfg.id.clone(), root: cwd.clone() };
                    tokio::task::spawn_blocking(move || match shell.need_tool(&plugin, &tool, false, None, Some(&cwd)) {
                        // One that started while the files were being put in place missed it.
                        Ok(()) => shell.restart_failed(&key),
                        Err(e) => tracing::info!("plugin {plugin} : {e}"),
                    });
                }
                match program {
                    Some(program) => Ok((program.display().to_string(), cfg.args.clone())),
                    None => Err((missing, None)),
                }
            });
        }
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

impl EditHandler for NoEdits {
    fn apply(&self, _: Value) -> BoxFuture<'static, bool> {
        Box::pin(async { false })
    }
}

/// The app's shared state: the core's runtime, files, saved state and open projects.
pub struct Shell {
    rt: tokio::runtime::Runtime,
    pub fs: Arc<dyn Fs>,
    /// What `fs` wrote lately (`outside.rs`): the rest, an agent or another program did.
    written: Arc<outside::Written>,
    /// This machine and the SSH hosts connected so far: `fs` sends each path to its own.
    hosts: Arc<Hosts>,
    pub store: Store,
    pub terminals: Arc<Terminals>,
    /// The projects' running tasks (▶ of the title row).
    tasks: Arc<absinthe_project::tasks::Tasks>,
    app: Mutex<App>,
    trust: Arc<Mutex<Trust>>,
    events: Arc<Events>,
    lsp: Lsp,
    /// Where the language and debug servers live (shipped, updated).
    pub dirs: Dirs,
    /// The servers of each open document, in priority order.
    doc_servers: Mutex<HashMap<(WorkspaceId, DocId), Vec<ServerKey>>>,
    /// The debugging sessions (`debug.rs`); they outlive the windows.
    dap: absinthe_dap::Dap,
    /// Each open project's breakpoints. Lock order: `app`, then this.
    breakpoints: Mutex<HashMap<WorkspaceId, absinthe_dap::Breakpoints>>,
    /// The agents' sessions (`agents.rs`), started when a window first needs them.
    agents: std::sync::OnceLock<Arc<agents::Agents>>,
    /// The database connections (`db.rs`), shared by the windows.
    db: db::Dbs,
    /// Each project's Cargo run (`cargo.rs`).
    cargo: cargo::CargoJobs,
    /// The SSH hosts' links, errors and forwarded ports (`ssh.rs`).
    ssh: ssh::Ssh,
    /// The plugins' code and contributions (`plugins.rs`).
    plugins: plugins::Plugins,
    /// The system's credential store: agents' API keys, MCP servers' values, database passwords, plugins' secrets.
    pub secrets: Arc<crate::secrets::Secrets>,
    /// The open projects' file watchers (`watch.rs`).
    watches: watch::Watches,
    /// The IDE's own updates (`update.rs`).
    updates: update::Updates,
    /// The language servers' memory budget (`governor.rs`), read every 3 s.
    memory: Mutex<governor::Governor>,
    /// Which projects are in the background, and their stopped servers (`background.rs`).
    background: Mutex<background::Background>,
    /// Language servers that come from plugins (`HostLauncher`).
    plugin_servers: Arc<std::collections::BTreeMap<String, String>>,
}

/// Every 3 s while the shell lives: the servers' memory measured, then held to « Mémoire des serveurs de langage »
/// (`governor.rs`). The lock is never held across an await.
async fn govern(shell: std::sync::Weak<Shell>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let Some(me) = shell.upgrade() else { return };
        let servers = me.lsp.processes();
        let pids: Vec<u32> = servers.iter().map(|s| s.1).collect();
        let Ok(bytes) = tokio::task::spawn_blocking(move || crate::status::trees_memory(&pids)).await else { continue };
        let readings: Vec<_> = servers.into_iter().map(|s| s.0).zip(bytes).collect();
        let settings = me.store.load_settings();
        let step = me.memory.lock().unwrap().step(settings.lsp_memory_mb, &readings);
        if step.stop_idle {
            me.lsp.stop_idle();
        }
        if step.brake.is_some() {
            me.apply_to_servers(&settings);
        }
        me.stop_background_servers(settings.lsp_background_minutes).await;
    }
}

/// `existing` (a `.gitignore`, any bytes) with `line` appended, in the file's line ending, and nothing else changed.
fn with_line(existing: &[u8], line: &str) -> Vec<u8> {
    let eol: &[u8] = if existing.windows(2).any(|w| w == b"\r\n") { b"\r\n" } else { b"\n" };
    let mut out = existing.to_vec();
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.extend_from_slice(eol);
    }
    out.extend_from_slice(line.as_bytes());
    out.extend_from_slice(eol);
    out
}

/// `path` as a `.gitignore` line matching only it: anchored at the root, its special characters escaped.
fn ignore_line(path: &str) -> String {
    let escaped: String = path.chars().flat_map(|c| if "\\*?[]!#".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
    format!("/{escaped}")
}

/// `TaskOutcome`: the task's terminal and name, or a `run.toml` configuration to show before it runs.
pub enum Started {
    Term(TermId, String),
    Approve { hash: String, command: absinthe_project::tasks::TaskCommand },
}

/// One open folder: what a project window works on.
#[derive(Clone)]
pub struct Project {
    shell: Arc<Shell>,
    pub workspace: WorkspaceId,
    pub root: PathBuf,
    pub name: String,
}

/// One diagnostic of a file of the project, as the problems list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub path: PathBuf,
    /// 0-based, as the servers say it.
    pub line: u32,
    pub column: u32,
    /// LSP severity: 1 error, 2 warning, 3 information, 4 hint.
    pub severity: u8,
    pub message: String,
    pub source: String,
    /// The diagnostic's code (`E0308`, `unused_variables`…), empty when none.
    pub code: String,
}

/// What a search reports as it runs.
pub enum SearchEvent {
    /// A file with matches (found in no particular order).
    File(FileMatches),
    Done(Summary),
    Failed(String),
}

/// A failure to show, already worded for the user.
pub type Failure = String;

impl Shell {
    pub fn new(data_dir: PathBuf) -> Arc<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        // The shells' integration scripts live beside the settings.
        let events = Arc::new(Events::default());
        let terminals = Arc::new(Terminals::new(events.clone(), data_dir.join("shell")));
        let store = Store::new(data_dir.clone());
        let trust = Arc::new(Mutex::new(Trust::load(&store)));
        let hosts = Hosts::new();
        let written = Arc::new(outside::Written::default());
        let fs: Arc<dyn Fs> = Arc::new(outside::RecordingFs { inner: RoutingFs(hosts.clone()), written: written.clone() });
        // The servers the installer ships live beside the executable (a macOS bundle's are in `Contents/Resources`);
        // without them the ones on PATH are used.
        let bundled = std::env::var_os("ABSINTHE_SERVERS_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok()?.parent().map(|d| d.join(if cfg!(target_os = "macos") { "../Resources/servers" } else { "servers" }).join(PLATFORM)))
            .filter(|d| d.exists());
        let dirs = Dirs { updated: Some(data_dir.join("servers")), bundled };
        let (mut registry, _) = Registry::load(std::fs::read_to_string(data_dir.join("languages.toml")).ok().as_deref());
        if let Some(updated) = &dirs.updated {
            registry.set_servers_dir(updated);
            // Before any server starts: an old update must not hide the newer server this version ships.
            for module in absinthe_lsp::resolve::retire_outdated(&registry, &dirs) {
                tracing::info!("module {module} : la version livrée avec l'IDE reprend la place de la mise à jour");
            }
        }
        if let Some(b) = &dirs.bundled {
            registry.set_schemas_dir(&b.join("schemas"));
        }
        // What the active plugins declare (read once, like the user's file: a change applies at the next start).
        let plugin_servers = Arc::new(plugins::register_servers(&mut registry, &data_dir));
        let (snippets, langs) = plugins::coloring_at(&data_dir);
        crate::plugins::set_coloring(snippets, langs);
        // Asked at each server launch, off the async threads (`Place::of` reads the disk): a restricted project runs no server.
        let asked = trust.clone();
        let trusted = Arc::new(move |root: &Path| asked.lock().unwrap().covers(&absinthe_core::trust::Place::of(root)));
        let _inside = rt.enter();
        let launcher_shell = Arc::new(std::sync::OnceLock::new());
        let lsp = Lsp::new(registry, fs.clone(), events.clone(), Arc::new(HostLauncher { local: LocalLauncher { dirs: dirs.clone() }, data: data_dir.clone(), plugin_servers: plugin_servers.clone(), shell: launcher_shell.clone() }), Arc::new(NoEdits), trusted);
        let dap = absinthe_dap::Dap::new(events.clone(), Arc::new(LocalLauncher { dirs: dirs.clone() }));
        let (service, legacy) = secrets_service();
        let shell = Arc::new(Self { rt, fs, written, hosts, trust, store, terminals, tasks: Arc::default(), events, lsp, dirs, doc_servers: Mutex::new(HashMap::new()), app: Mutex::new(App::default()), dap, breakpoints: Mutex::default(), agents: std::sync::OnceLock::new(), db: db::Dbs::default(), cargo: cargo::CargoJobs::default(), ssh: ssh::Ssh::default(), plugins: plugins::Plugins::default(), secrets: Arc::new(crate::secrets::Secrets::system(service, legacy)), watches: Default::default(), updates: Default::default(), memory: Mutex::default(), background: Mutex::default(), plugin_servers });
        let _ = launcher_shell.set(Arc::downgrade(&shell));
        shell.apply_to_servers(&shell.store.load_settings());
        shell.rt.spawn(govern(Arc::downgrade(&shell)));
        // The saved folders are resolved on disk off the UI: until then each covers nothing (a restricted project, never the reverse).
        let resolving = shell.clone();
        shell.rt.spawn_blocking(move || Trust::resolve_pending(&resolving.trust));
        shell
    }

    /// Opens `root` as a project (the same folder twice is the same project) and files it among the recent ones.
    pub fn open_project(self: &Arc<Self>, root: PathBuf) -> Project {
        let workspace = self.app.lock().unwrap().open_workspace(root.clone());
        let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
        let opened_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // A failure to remember the project must not stop it from opening. Its windows watch its files (`Project::watch`).
        // A remote project is remembered by its address (`ssh://alias/path`), not its core path.
        let _ = self.store.push_recent(RecentProject { path: ProjectUri::from_path(&root).to_string(), name: name.clone(), opened_at, folder: None });
        Project { shell: self.clone(), workspace, root, name }
    }

    /// The core's path of the project at `uri` (`ssh://alias/path`): its host must be connected and the folder readable
    /// there.
    pub fn remote_root(&self, uri: String) -> impl std::future::Future<Output = Result<PathBuf, String>> + use<> {
        let fs = self.fs.clone();
        let checking = self.spawn(async move {
            let root = ProjectUri::parse(&uri)?.to_path()?;
            fs.read_dir(&root).await.map_err(|e| format!("{uri} : {e}"))?;
            Ok(root)
        });
        async move { checking.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// Changes the settings: written, then sent to the servers when they read it. A
    /// file that cannot be written keeps the change for this run only.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Settings {
        let before = self.store.load_settings();
        let mut after = before.clone();
        change(&mut after);
        if let Err(e) = self.store.save_settings(&after) {
            eprintln!("settings not saved: {e}");
        }
        if memory::reconfigures(&before, &after) {
            self.apply_to_servers(&after);
        }
        self.plugins_settings_changed(None);
        after
    }

    /// « Réglages › Modules » (`lsp_modules`): the language servers, the debug adapters, MinGit and the agents' adapters,
    /// as installed now. Reads the disk.
    pub fn modules(&self) -> Vec<absinthe_lsp::resolve::Module> {
        use absinthe_lsp::resolve::{self, Module, Source};
        let dirs = &self.dirs;
        // The folders set aside by earlier changes, once their servers have let go of them (else next time).
        for e in dirs.updated.iter().flat_map(std::fs::read_dir).flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(".ancien-") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let mut all = resolve::modules(self.lsp.registry(), dirs);
        all.extend(absinthe_dap::launch::modules(dirs));
        if cfg!(windows) {
            let dir = dirs.updated.as_ref().map(|d| d.join("git")).filter(|d| d.join("cmd").join("git.exe").is_file());
            all.push(Module {
                id: "git".into(),
                servers: vec!["git".into()],
                version: dir.as_ref().and_then(|d| Some(std::fs::read_to_string(d.join("version")).ok()?.trim().to_string())),
                source: if dir.is_some() { Source::Updated } else { Source::Missing },
                size: dir.as_ref().map_or(0, |d| resolve::dir_size(d)),
                shipped: false,
            });
        }
        all.extend(agent_modules().into_iter().map(|(id, package)| {
            let dir = dirs.updated.as_ref().map(|d| d.join(&id)).filter(|d| d.join("node_modules").join(&package).join("package.json").is_file());
            let version = dir.as_ref().and_then(|d| {
                let json: Value = serde_json::from_slice(&std::fs::read(d.join("node_modules").join(&package).join("package.json")).ok()?).ok()?;
                json["version"].as_str().map(str::to_string)
            });
            Module { id, servers: Vec::new(), version, source: if dir.is_some() { Source::Updated } else { Source::Missing }, size: dir.as_ref().map_or(0, |d| resolve::dir_size(d)), shipped: false }
        }));
        all.extend(plugins::tool_modules(&self.plugin_store()));
        all
    }

    /// Once per version of the IDE (`check_modules_after_update`): an updated module now older than the shipped one is
    /// set aside, and an optional one older than the pinned version is mentioned (downloading it stays the user's
    /// click). What to tell the user, if anything. Reads the disk.
    pub fn check_modules_after_update(&self) -> Vec<String> {
        use absinthe_lsp::bundled_update::{older, pinned_version};
        use absinthe_lsp::resolve::{self, Source};
        let version = env!("CARGO_PKG_VERSION");
        let Some(updated) = self.dirs.updated.clone().filter(|d| d.is_dir()) else { return Vec::new() };
        let marker = updated.join(".checked-version");
        if std::fs::read_to_string(&marker).is_ok_and(|v| v == version) {
            return Vec::new();
        }
        let only = Dirs { updated: None, bundled: self.dirs.bundled.clone() };
        let shipped: Vec<_> = resolve::modules(self.lsp.registry(), &only).into_iter().chain(absinthe_dap::launch::modules(&only)).filter(|m| m.source == Source::Bundled).collect();
        let manifest = only.bundled.as_ref().and_then(|b| std::fs::read_to_string(b.join("manifest.toml")).ok()).unwrap_or_default();
        let (mut notes, mut failed) = (Vec::new(), false);
        for m in self.modules().into_iter().filter(|m| m.source == Source::Updated) {
            let Some(mine) = &m.version else { continue };
            let note = match shipped.iter().find(|s| s.id == m.id).and_then(|s| s.version.clone()) {
                Some(new) if older(mine, &new) => match replace_module(&updated, &m.id, None) {
                    Ok(()) => absinthe_i18n::tr!("rs.app.lsp.replaced_by_version_shipped_with", a0 = m.id, mine = mine, new = new),
                    Err(e) => {
                        failed = true;
                        absinthe_i18n::tr!("rs.app.lsp.is_older_than_the_shipped", a0 = m.id, mine = mine, new = new, e = e)
                    }
                },
                Some(_) => continue,
                None => match pinned_version(&manifest, &m.id) {
                    Some(new) if older(mine, &new) => absinthe_i18n::tr!("rs.app.lsp.is_available_installed_settings_modules", a0 = m.id, new = new, mine = mine),
                    _ => continue,
                },
            };
            tracing::info!("module : {note}");
            notes.push(note);
        }
        // A module that could not be moved is tried again at the next start.
        if !failed {
            let _ = std::fs::write(marker, version);
        }
        notes
    }

    /// « Mettre à jour » / « Installer » (`change_module`; the click is the consent): the shipped `fetch-servers.mjs`
    /// puts module `id` into `<data>/servers/<id>`, then its running servers start again. A module the installer does
    /// not ship (codelldb, MinGit, an agent's adapter) stays at the version the IDE pins, checked against its SHA-256.
    /// Blocks: run it off the UI thread.
    pub fn change_module(&self, id: &str) -> Result<(), String> {
        use absinthe_i18n::tr;
        let servers = self.module_servers(id)?;
        let _one = MODULE_CHANGE.lock().unwrap();
        let pinned = absinthe_dap::launch::ADAPTERS.iter().any(|a| a.module == id && !a.shipped) || id == "git";
        let (Some(updated), Some(bundled), Some(node)) = (self.dirs.updated.clone(), self.dirs.bundled.clone(), self.dirs.node()) else {
            return Err(tr!("rs.app.lsp.the_servers_shipped_with_the").into());
        };
        let staging = updated.join(format!(".nouveau-{id}"));
        std::fs::create_dir_all(&updated).map_err(|e| format!("{} : {e}", updated.display()))?;
        let package = servers.first().and_then(|s| s.package.clone()).or_else(|| agent_modules().into_iter().find(|(m, _)| m == id).map(|(_, p)| p));
        let mut script = std::process::Command::new(node);
        script.arg(bundled.join("fetch-servers.mjs")).arg(if pinned { "install" } else { "update" }).arg(&staging).arg(id).args(package);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut script, 0x0800_0000); // CREATE_NO_WINDOW
        let out = script.output().map_err(|e| tr!("rs.app.lsp.shipped_node", e = e))?;
        if !out.status.success() {
            let _ = std::fs::remove_dir_all(&staging);
            let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            let tail: Vec<&str> = text.lines().rev().take(12).collect();
            return Err(tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
        }
        replace_module(&updated, id, Some(&staging)).map_err(|e| format!("{id} : {e}"))?;
        self.restart_module_servers(&servers);
        Ok(())
    }

    /// « Revenir à la version livrée » / « Désinstaller »: the update set aside (deleted later), the servers relaunched.
    pub fn reset_module(&self, id: &str) -> Result<(), String> {
        if let Some((plugin, tool)) = plugins::tool_ref_of_module(id) {
            return self.uninstall_tool(plugin, tool);
        }
        let servers = self.module_servers(id)?;
        let _one = MODULE_CHANGE.lock().unwrap();
        let updated = self.dirs.updated.clone().ok_or(absinthe_i18n::tr!("rs.app.lsp.data_folder_not_found"))?;
        replace_module(&updated, id, None).map_err(|e| format!("{id} : {e}"))?;
        self.restart_module_servers(&servers);
        Ok(())
    }

    /// The servers of module `id` (none for a debug adapter, MinGit or an agent's adapter), or why it is unknown.
    fn module_servers(&self, id: &str) -> Result<Vec<absinthe_lsp::config::ServerConfig>, String> {
        let servers: Vec<_> = self.lsp.registry().servers().iter().filter(|s| s.module.as_deref() == Some(id)).cloned().collect();
        let known = absinthe_dap::launch::ADAPTERS.iter().any(|a| a.module == id) || (cfg!(windows) && id == "git") || agent_modules().iter().any(|(m, _)| m == id);
        if servers.is_empty() && !known { Err(absinthe_i18n::tr!("rs.app.lsp.unknown_module", module = id)) } else { Ok(servers) }
    }

    /// Relaunches the running servers of a module that changed: they resolve their command again.
    fn restart_module_servers(&self, servers: &[absinthe_lsp::config::ServerConfig]) {
        for (key, _) in self.lsp.servers() {
            if let Ok(k) = key.parse::<absinthe_lsp::ServerKey>()
                && servers.iter().any(|s| s.id == k.server) {
                    self.lsp.restart(&k);
                }
        }
    }

    fn restart_failed(&self, key: &absinthe_lsp::ServerKey) {
        let failed = |(k, state): &(String, absinthe_core::events::LspState)| *k == key.to_string() && matches!(state, absinthe_core::events::LspState::Failed { .. });
        if self.lsp.servers().iter().any(failed) {
            self.lsp.restart(key);
        }
    }

    /// The servers started on tool `command` (`tool:<plugin>/<id>`).
    fn tool_servers(&self, command: &str) -> Vec<absinthe_lsp::ServerKey> {
        let keys = self.lsp.servers().into_iter().filter_map(|(key, _)| key.parse::<absinthe_lsp::ServerKey>().ok());
        keys.filter(|k| self.lsp.registry().server(&k.server).is_some_and(|s| s.command == command)).collect()
    }

    /// Runs `change` on the files of tool `command` with its servers stopped, then starts them again. Blocking, off the
    /// async threads.
    fn replacing_tool<T>(&self, command: &str, change: impl Fn() -> Result<T, String>) -> Result<T, String> {
        let servers = self.tool_servers(command);
        for k in &servers {
            self.rt.handle().block_on(self.lsp.stop(k));
        }
        // Windows lets go of an ended program's files a moment later.
        let mut done = change();
        for _ in 0..10 {
            if done.is_ok() || servers.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            done = change();
        }
        for k in &servers {
            self.lsp.restart(k);
        }
        done
    }

    /// The documents of a project with no window left: closed in their servers, then dropped from memory.
    fn close_documents(&self, ws: WorkspaceId) {
        let mut app = self.app.lock().unwrap();
        let Some(docs) = app.workspace_mut(ws).map(|w| &mut w.docs) else { return };
        let mut servers = self.doc_servers.lock().unwrap();
        let open: Vec<(DocId, PathBuf)> = docs.iter().map(|d| (d.id, d.path.clone())).collect();
        for (id, path) in open {
            for key in servers.remove(&(ws, id)).into_iter().flatten() {
                self.lsp.close(&key, &path);
            }
            docs.close(id);
        }
    }

    /// Every running server (`id@root`) and its state.
    pub fn server_states(&self) -> Vec<(String, absinthe_core::events::LspState)> {
        self.events.servers.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// The language servers past their budget, with `cargo check` already slowed (the status bar's notice).
    pub(crate) fn server_memory_notice(&self) -> Option<governor::Notice> {
        self.memory.lock().unwrap().notice()
    }

    /// The language servers' memory, averaged over the last readings, in MiB.
    pub fn server_memory_mb(&self) -> u64 {
        self.memory.lock().unwrap().used_mb()
    }

    /// « Vérifier avec Clippy » is rust-analyzer's check command.
    fn apply_to_servers(&self, settings: &Settings) {
        let command = if settings.clippy_check { "clippy" } else { "check" };
        let mut ra = memory::rust_analyzer(settings.lsp_memory_mb, self.memory.lock().unwrap().brake());
        ra["check"]["command"] = command.into();
        self.lsp.set_settings("rust-analyzer", serde_json::json!({ "rust-analyzer": ra }));
        self.lsp.set_settings("vtsls", memory::vtsls(settings.lsp_memory_mb));
    }

    /// « Réglages › Sécurité »: the trusted folders.
    pub fn trusted_folders(&self) -> Vec<PathBuf> {
        self.trust.lock().unwrap().list().to_vec()
    }

    /// `project_trust_grant` / `project_trust_revoke`: a copy changed and saved, then put in place; the servers whose mode
    /// changes start again.
    pub fn change_trust(&self, path: &Path, grant: bool) -> std::io::Result<()> {
        let mut after = self.trust.lock().unwrap().clone();
        let changed = if grant { after.grant(path) } else { after.revoke(path) };
        if !changed {
            return Ok(());
        }
        after.save(&self.store)?;
        let before = std::mem::replace(&mut *self.trust.lock().unwrap(), after.clone());
        // The plugins of a project whose trust changed start again in its new mode.
        self.plugins_trust_changed(|root| after.is_trusted(root));
        // The running agents of a project no longer trusted stop; the windows read
        // Git again themselves when their project's trust changes.
        if let Some(agents) = self.agents.get() {
            let manager = agents.manager();
            self.rt.spawn(async move {
                let mut projects: Vec<PathBuf> = manager.list().into_iter().filter(|i| i.pid.is_some()).map(|i| i.project).collect();
                projects.dedup();
                for p in projects.into_iter().filter(|p| before.is_trusted(p) && !after.is_trusted(p)) {
                    manager.stop_project(&p, absinthe_i18n::tr!("rs.app.agents.the_project_is_no_longer")).await;
                }
            });
        }
        self.lsp.retrust();
        Ok(())
    }

    /// The git the projects run (« Réglages › Git »): the set path, the `PATH`'s, then the IDE's MinGit.
    pub fn locate_git(&self) -> impl std::future::Future<Output = Option<Result<absinthe_git::locate::Located, absinthe_git::locate::GitMissing>>> + use<> {
        let user = self.store.load_settings().git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
        let modules = self.store.data_dir().join("servers");
        self.spawn(async move { absinthe_git::locate::find_git(user.as_deref(), &modules).await })
    }

    /// Runs `fut` on the core's runtime (its file access is tokio's); awaiting the result works from any executor.
    /// The project at `root`: the built-in detectors and the stacks of the plugins active there. The only call of
    /// `detect` in the app. The plugins are read when the future runs, not when it is made.
    pub fn detect_profile(self: &Arc<Self>, root: PathBuf) -> impl std::future::Future<Output = absinthe_project::detect::ProjectProfile> + Send + use<> {
        let shell = self.clone();
        async move {
            let plugins = shell.plugins_merged(Some(&root));
            absinthe_project::detect::detect(shell.fs.as_ref(), &root, &plugins.stacks).await
        }
    }

    pub fn spawn<T: Send + 'static, F: std::future::Future<Output = T> + Send + 'static>(&self, fut: F) -> impl std::future::Future<Output = Option<T>> + use<T, F> {
        let handle = self.rt.spawn(fut);
        async move { handle.await.ok() }
    }
}

/// What the home shows of a project's repository.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct GitInfo {
    pub branch: String,
    /// `None` in restricted mode or without git: only the branch is read.
    pub state: Option<GitState>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct GitState {
    pub changed: usize,
    pub ahead: u32,
    pub behind: u32,
    /// The last commit's subject and Unix time.
    pub commit: Option<(String, i64)>,
}

/// UNC, device and NT paths (`\\host`, `//host`, `\\?\UNC`, `\??\`).
fn is_network_path(path: &str) -> bool {
    let b = path.as_bytes();
    let sep = |i: usize| matches!(b.get(i), Some(b'/' | b'\\'));
    (sep(0) && sep(1)) || path.starts_with(r"\??\")
}

/// The checked-out branch of the repository holding `root`, from `.git/HEAD` (a worktree's `.git` file points to its
/// own folder). Runs no program.
fn head_branch(root: &Path) -> Option<String> {
    let mut dir = Some(root);
    while let Some(d) = dir {
        let dot = d.join(".git");
        let git_dir = if dot.is_dir() {
            dot
        } else if let Ok(text) = std::fs::read_to_string(&dot) {
            let to = text.strip_prefix("gitdir:")?.trim();
            // This runs before any trust question, and only reading a network path sends the user's credentials there.
            if is_network_path(to) {
                return None;
            }
            d.join(to)
        } else {
            dir = d.parent();
            continue;
        };
        let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
        return Some(match head.trim().strip_prefix("ref: refs/heads/") {
            Some(branch) => branch.to_string(),
            None => head.trim().chars().take(7).collect(),
        });
    }
    None
}

impl Shell {
    /// The processes started for a project (terminals, language servers, agents), by process id: the project's name.
    /// What they start counts with them. Reads the disk (agents' canonical paths): off the interface.
    pub fn process_owners(&self) -> HashMap<u32, String> {
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let open: Vec<(WorkspaceId, PathBuf, String)> = self.app.lock().unwrap().workspaces().map(|w| (w.id, w.root.clone(), w.name.clone())).collect();
        // The innermost open project holding `root`.
        let holding = |root: &Path| open.iter().filter(|(_, r, _)| root.starts_with(r)).max_by_key(|(_, r, _)| r.as_os_str().len()).map(|(.., n)| n.clone());
        let mut out = HashMap::new();
        for (ws, pid) in self.terminals.processes() {
            out.extend(open.iter().find(|(id, ..)| *id == ws).map(|(.., n)| (pid, n.clone())));
        }
        for (key, pid) in self.lsp.processes() {
            out.extend(holding(&key.root).map(|n| (pid, n)));
        }
        if let Some(agents) = self.agents.get() {
            for (project, pid) in agents.manager().processes() {
                let project = real(&project);
                out.extend(open.iter().find(|(_, r, _)| real(r) == project).map(|(.., n)| (pid, n.clone())));
            }
        }
        out
    }

    /// Whether the project may run its own code; `false` is restricted mode.
    pub fn is_trusted(&self, root: &Path) -> bool {
        self.trust.lock().unwrap().is_trusted(root)
    }

    /// Git itself only runs on a trusted project: a repository's config can name programs.
    async fn trusted_repo(&self, root: &Path) -> Option<absinthe_git::Repo> {
        if !self.is_trusted(root) {
            return None;
        }
        let user = self.store.load_settings().git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
        let found = absinthe_git::locate::find_git(user.as_deref(), &self.store.data_dir().join("servers")).await.ok()?;
        absinthe_git::Repo::discover(Arc::new(absinthe_git::LocalGit { program: found.program }), root).await.ok()?
    }

    /// When each commit of the last four weeks was made, for the home's activity.
    pub fn git_commit_times(self: &Arc<Self>, root: PathBuf) -> impl std::future::Future<Output = Option<Vec<i64>>> + Send + use<> {
        let shell = self.clone();
        async move { shell.trusted_repo(&root).await?.commit_times(29).await.ok() }
    }

    /// A local project's repository for the home. Git itself only runs on a trusted project (a repository's config can
    /// name programs), and never fetches.
    pub fn git_overview(self: &Arc<Self>, root: PathBuf) -> impl std::future::Future<Output = Option<GitInfo>> + Send + use<> {
        let shell = self.clone();
        async move {
            let branch = head_branch(&root)?;
            let state = async {
                let repo = shell.trusted_repo(&root).await?;
                let status = repo.summary().await.ok()?;
                let log = repo.log(absinthe_git::log::LogQuery { skip: 0, limit: 1, all: false, path: None }).await.ok().unwrap_or_default();
                Some(GitState { changed: status.entries.len(), ahead: status.ahead, behind: status.behind, commit: log.into_iter().next().map(|c| (c.subject, c.time)) })
            }
            .await;
            Some(GitInfo { branch, state })
        }
    }
}

impl Project {
    /// Whether the project may run its own code (language servers, tasks…): `false` is restricted mode.
    pub fn is_trusted(&self) -> bool {
        // Reads the disk for this folder only; the answer is asked once per window.
        self.shell.trust.lock().unwrap().is_trusted(&self.root)
    }

    /// Trusts the project, or every project in its parent folder; whether the choice was written (it holds for this run either way).
    pub fn trust(&self, parent: bool) -> bool {
        let target = if parent { self.root.parent().unwrap_or(&self.root) } else { &self.root };
        let mut trust = self.shell.trust.lock().unwrap();
        trust.grant(target);
        let saved = trust.save(&self.shell.store).is_ok();
        let after = trust.clone();
        drop(trust);
        // The plugins that ran restricted start again.
        self.shell.plugins_trust_changed(|root| after.is_trusted(root));
        // Servers that waited for the trust start now.
        self.shell.lsp.retrust();
        saved
    }

    /// The trusted folders that cover the project (itself or a parent): what « Retirer la confiance » removes.
    pub fn covering(&self) -> Vec<PathBuf> {
        let place = absinthe_core::trust::Place::of(&self.root);
        self.shell.trust.lock().unwrap().covering(&place)
    }

    /// The folder "trust the parent" would cover, when there is one.
    pub fn parent(&self) -> Option<String> {
        self.root.parent().filter(|p| p.file_name().is_some()).map(|p| p.display().to_string())
    }

    /// A receiver that gets `()` each time some diagnostics changed.
    pub fn diagnostics_changed(&self) -> UnboundedReceiver<()> {
        let (tx, rx) = unbounded();
        self.shell.events.listeners.lock().unwrap().push(tx);
        rx
    }

    /// The project's servers (`projectServers`): key (`id@root`) and state, roots inside the project, in key order.
    pub fn servers(&self) -> Vec<(String, absinthe_core::events::LspState)> {
        let all = self.shell.events.servers.lock().unwrap();
        all.iter().filter(|(k, _)| k.split_once('@').is_some_and(|(_, root)| Path::new(root).starts_with(&self.root))).map(|(k, s)| (k.clone(), s.clone())).collect()
    }

    /// A server's log as the core keeps it (`lsp_log`, its last 256 KiB).
    /// « Sortie › Git » of the project so far.
    pub fn git_output(&self) -> String {
        self.shell.events.git_logs.lock().unwrap().get(&self.workspace).cloned().unwrap_or_default()
    }

    pub fn server_log(&self, key: &str) -> String {
        key.parse().map(|k| self.shell.lsp.log(&k)).unwrap_or_default()
    }

    /// A receiver that gets the key of each server whose log grew.
    pub fn logs_changed(&self) -> UnboundedReceiver<String> {
        let (tx, rx) = unbounded();
        self.shell.events.log_listeners.lock().unwrap().push(tx);
        rx
    }

    /// « Redémarrer » a server (its key, `id@root`).
    pub fn restart_server(&self, key: &str) {
        if let Ok(key) = key.parse() {
            self.shell.lsp.restart(&key);
        }
    }

    /// The diagnostics of the servers of `path` (LSP `Diagnostic[]`, UTF-16 positions), the servers' in priority order.
    pub fn diagnostics_of(&self, path: &Path) -> Vec<Value> {
        let uri = absinthe_lsp::uri::path_to_uri(path);
        let all = self.shell.events.diagnostics.lock().unwrap();
        all.iter().filter(|((_, u), _)| *u == uri).flat_map(|(_, d)| d.as_array().cloned().unwrap_or_default()).collect()
    }

    /// The version of the open document of `path` (what a server's `WorkspaceEdit` names), `None` when it is not open.
    pub fn doc_version(&self, path: &Path) -> Option<u64> {
        let app = self.shell.app.lock().unwrap();
        let w = app.workspace(self.workspace)?;
        w.docs.get(w.docs.id_for(path)?).map(|d| d.version())
    }

    /// Searches the project's files for `query` (the open documents' unsaved text instead of their file); results arrive on the
    /// channel as they are found. `cancel` stops it (a newer search replaces this one).
    pub fn search(&self, query: Query, cancel: CancellationToken) -> UnboundedReceiver<SearchEvent> {
        let (tx, rx) = unbounded();
        let (root, workspace, shell) = (self.root.clone(), self.workspace, self.shell.clone());
        // A remote project is searched on its host (`grep` there), its results at once; unsaved text is not seen.
        if let Some((alias, posix)) = split_virtual(&root) {
            self.shell.rt.spawn(async move {
                let run = async {
                    let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| absinthe_i18n::tr!("rs.app.search.the_host_is_not_connected", alias = alias.as_str()))?;
                    if query.pattern.is_empty() { Ok(Default::default()) } else { absinthe_remote::search::search(&conn, &alias, &posix, &query).await }
                };
                let end = tokio::select! {
                    r = run => match r {
                        Ok((files, summary)) => {
                            for f in files {
                                let _ = tx.unbounded_send(SearchEvent::File(f));
                            }
                            SearchEvent::Done(summary)
                        }
                        Err(e) => SearchEvent::Failed(e),
                    },
                    () = cancel.cancelled() => return,
                };
                let _ = tx.unbounded_send(end);
            });
            return rx;
        }
        self.shell.rt.spawn_blocking(move || {
            let modified: HashMap<PathBuf, String> = {
                let app = shell.app.lock().unwrap();
                app.workspace(workspace).map(|w| w.docs.iter().filter(|d| d.is_dirty()).map(|d| (d.path.clone(), d.rope().to_string())).collect()).unwrap_or_default()
            };
            let overlay = |p: &Path| modified.get(p).cloned();
            let found = tx.clone();
            let end = match absinthe_search::search(&root, &query, &overlay, cancel, move |f| {
                let _ = found.unbounded_send(SearchEvent::File(f));
            }) {
                Ok(summary) => SearchEvent::Done(summary),
                Err(e) => SearchEvent::Failed(e.to_string()),
            };
            let _ = tx.unbounded_send(end);
        });
        rx
    }

    /// The document has a language server.
    pub fn doc_has_servers(&self, doc: DocId) -> bool {
        self.shell.doc_servers.lock().unwrap().get(&(self.workspace, doc)).is_some_and(|k| !k.is_empty())
    }

    /// A request to each server of the document, the answers of those that gave one (in priority order).
    pub fn ask(&self, doc: DocId, method: &'static str, params: Value) -> impl std::future::Future<Output = Vec<Value>> + use<> {
        let keys = self.shell.doc_servers.lock().unwrap().get(&(self.workspace, doc)).cloned().unwrap_or_default();
        let shell = self.shell.clone();
        self.shell.spawn(async move {
            let mut answers = Vec::new();
            for k in keys {
                if let Ok(a) = shell.lsp.ask(&k, method, params.clone(), std::time::Duration::from_secs(10)).await {
                    answers.push(a);
                }
            }
            answers
        })
        .map(|a| a.unwrap_or_default())
    }

    /// The formatting of `path` (its document's text: `text`), answered as `ask` does: by the project's Prettier when it
    /// is configured (a trusted project only, on this computer), else by the file's language server.
    pub fn format(&self, doc: DocId, path: &Path, text: String, params: Value) -> impl std::future::Future<Output = Vec<Value>> + use<> {
        let server = self.ask(doc, "textDocument/formatting", params);
        let (root, path, trusted, shell) = (self.root.clone(), path.to_path_buf(), self.is_trusted(), self.shell.clone());
        let prettier = self.shell.spawn(async move {
            // A host's `/@ssh/…` path would be read, and run, on this disk.
            if split_virtual(&root).is_some() {
                return None;
            }
            let (r, p, s) = (root.clone(), path.clone(), shell.clone());
            let script = tokio::task::spawn_blocking(move || {
                let script = absinthe_lsp::prettier::find(&r, &p, trusted)?;
                really_trusted(&s.trust.lock().unwrap(), &script, &p).then_some(script)
            })
            .await
            .ok()??;
            let node = shell.dirs.node().or_else(|| absinthe_project::detect::which("node"));
            // A Prettier that fails (a syntax error) changes nothing: the server would format it another way.
            Some(match run_prettier(node, &script, &root, &path, &text).await {
                Ok(new) => vec![Value::Array(absinthe_lsp::prettier::edits(&text, &new))],
                Err(e) => {
                    tracing::warn!("Prettier : {e}");
                    Vec::new()
                }
            })
        });
        async move {
            match prettier.await.flatten() {
                Some(answers) => answers,
                None => server.await,
            }
        }
    }

    /// The palette's « @ »: `workspace/symbol` of every server running for the project, merged (2 s at most each, none
    /// started for it).
    pub fn workspace_symbols(&self, query: String) -> impl std::future::Future<Output = Vec<absinthe_lsp::symbols::Symbol>> + use<> {
        let (shell, root) = (self.shell.clone(), self.root.clone());
        self.shell.spawn(async move { shell.lsp.workspace_symbols(&root, &query, std::time::Duration::from_secs(2)).await }).map(|s| s.unwrap_or_default())
    }

    /// An open file's own symbols (`textDocument/documentSymbol`, flattened): « @ » when the project gives none.
    pub fn document_symbols(&self, path: &Path) -> impl std::future::Future<Output = Vec<absinthe_lsp::symbols::Symbol>> + use<> {
        let doc = self.shell.app.lock().unwrap().workspace(self.workspace).and_then(|w| w.docs.id_for(path));
        let asking = doc.map(|d| self.ask(d, "textDocument/documentSymbol", serde_json::json!({ "textDocument": { "uri": absinthe_lsp::uri::path_to_uri(path) } })));
        let path = path.to_path_buf();
        async move {
            let Some(asking) = asking else { return Vec::new() };
            asking.await.iter().flat_map(|a| absinthe_lsp::symbols::document_symbols(a, &path, "")).collect()
        }
    }

    /// Every diagnostic of the project's files, errors first, then by file and line.
    pub fn problems(&self) -> Vec<Problem> {
        let all = self.shell.events.diagnostics.lock().unwrap();
        let mut out: Vec<Problem> = all
            .iter()
            .filter_map(|((_, uri), list)| Some((absinthe_lsp::uri::uri_to_path(uri).filter(|p| absinthe_core::project::is_within(&self.root, p))?, list.as_array()?)))
            .flat_map(|(path, list)| {
                list.iter().filter_map(move |d| {
                    let start = d.get("range")?.get("start")?;
                    Some(Problem {
                        path: path.clone(),
                        line: start.get("line")?.as_u64()? as u32,
                        column: start.get("character")?.as_u64()? as u32,
                        // `severityOf`: none is an error.
                        severity: d.get("severity").and_then(Value::as_u64).unwrap_or(1) as u8,
                        message: d.get("message")?.as_str()?.to_string(),
                        source: d.get("source").and_then(Value::as_str).unwrap_or_default().to_string(),
                        code: d.get("code").map(|c| c.as_str().map_or_else(|| c.to_string(), str::to_string)).unwrap_or_default(),
                    })
                })
            })
            .collect();
        // `projectFiles`: by file, each file's problems by position.
        out.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
        out
    }

    pub fn shell(&self) -> &Arc<Shell> {
        &self.shell
    }

    /// What the project is made of (technologies, scripts…): the « Projet détecté » block and the run configuration.
    pub fn detect(&self) -> impl std::future::Future<Output = Option<absinthe_project::detect::ProjectProfile>> + use<> {
        self.shell.spawn(self.shell.detect_profile(self.root.clone()))
    }

    /// `.absinthe/run.toml`'s configurations (`project_profile`'s `runs`), a name written twice listed once.
    /// shortcut: an unreadable file lists nothing, until that block shows it.
    pub fn run_configs(&self) -> impl std::future::Future<Output = Vec<absinthe_project::run_config::RunConfig>> + use<> {
        let (fs, root) = (self.shell.fs.clone(), self.root.clone());
        let loading = self.shell.spawn(async move { absinthe_project::run_config::RunConfigs::load(fs.as_ref(), &root).await });
        async move {
            let mut runs = loading.await.and_then(Result::ok).map(|r| r.runs).unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
            runs.retain(|r| seen.insert(r.name.clone()));
            runs
        }
    }

    /// `task_approve`: the user saw the command of the configuration whose fingerprint is `hash` and allowed it here.
    pub fn approve_run(&self, hash: &str) -> Result<(), String> {
        absinthe_project::run_config::approve(&self.shell.store, &self.root, hash)
    }

    /// `run_config_save` (« Enregistrer comme configuration… »): `config` added to `.absinthe/run.toml`, allowed at once.
    pub fn save_run_config(&self, config: absinthe_project::run_config::RunConfig) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let (shell, root) = (self.shell.clone(), self.root.clone());
        let saving = self.shell.spawn(async move {
            absinthe_project::run_config::RunConfigs::save(shell.fs.as_ref(), &root, &config).await?;
            absinthe_project::run_config::approve(&shell.store, &root, &config.fingerprint())
        });
        async move { saving.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// « Exécuter » (`task_run`): the task `id` (a detected script, or `run:<name>`) in a new terminal of the core; one
    /// already running is stopped first (the window asked). A `run.toml` configuration not allowed yet comes back to be shown.
    pub fn run_task(&self, profile: absinthe_project::detect::ProjectProfile, id: String) -> impl std::future::Future<Output = Result<Started, String>> + use<> {
        use absinthe_project::tasks::{prepare, Prepared};
        let (shell, ws, root) = (self.shell.clone(), self.workspace, self.root.clone());
        let running = self.shell.spawn(async move {
            let runs = if id.starts_with("run:") { absinthe_project::run_config::RunConfigs::load(shell.fs.as_ref(), &root).await?.runs } else { Vec::new() };
            let trust = shell.trust.lock().unwrap().clone();
            let cmd = match prepare(&shell.store, &trust, &root, &profile, &runs, &id)? {
                Prepared::Confirm { hash, command } => return Ok(Started::Approve { hash, command }),
                Prepared::Run(c) => c,
            };
            if let Some(term) = shell.tasks.running(ws, &cmd.id) {
                let _ = shell.terminals.stop(term);
            }
            let term = shell.tasks.run(&shell.terminals, shell.events.clone(), ws, &cmd)?;
            Ok(Started::Term(term, cmd.name))
        });
        async move { running.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The task's terminal while its process runs (an ended one is marked so, as `watch_exit` does).
    pub fn task_running(&self, id: &str) -> Option<TermId> {
        let term = self.shell.tasks.running(self.workspace, id)?;
        if matches!(self.shell.terminals.exit_status(term), Ok(None)) {
            return Some(term);
        }
        self.shell.tasks.ended(&*self.shell.events, self.workspace, id, term);
        None
    }

    /// The local address the task printed (a dev server's), once its output showed one (`find_local_url`).
    pub fn task_url(&self, id: &str) -> Option<String> {
        self.shell.tasks.of(self.workspace).into_iter().find(|t| t.task == id).and_then(|t| t.url)
    }

    /// « Arrêter » (`Ctrl+F2`): the task and every process it started; its terminal stays.
    pub fn stop_task(&self, id: &str) {
        if let Some(term) = self.task_running(id) {
            let terminals = self.shell.terminals.clone();
            drop(self.shell.spawn(async move { tokio::task::spawn_blocking(move || terminals.stop(term)).await }));
        }
    }

    /// The checked-out branch, from `.git/HEAD`.
    pub fn branch(&self) -> Option<String> {
        head_branch(&self.root)
    }

    /// The repository's status (`git status`): none in restricted mode (a repository's config
    /// can name programs), without git or outside a repository.
    /// The project's repository, through the user's Git (`git_path`) or the shipped one; none in restricted mode.
    fn git_repo(&self) -> impl std::future::Future<Output = Option<absinthe_git::Repo>> + Send + use<> {
        let (root, trusted) = (self.root.clone(), self.is_trusted());
        let user = self.shell.store.load_settings().git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
        let modules = self.shell.store.data_dir().join("servers");
        async move {
            if !trusted {
                return None;
            }
            // A remote repository's git runs on its own machine (`git` of the remote PATH).
            if let Some((host, _)) = split_virtual(&root) {
                let conn = absinthe_remote::host::connection(&host)?;
                return absinthe_git::Repo::discover(Arc::new(absinthe_remote::git::RemoteGit { host, conn }), &root).await.ok()?;
            }
            let found = absinthe_git::locate::find_git(user.as_deref(), &modules).await.ok()?;
            absinthe_git::Repo::discover(Arc::new(absinthe_git::LocalGit { program: found.program }), &root).await.ok()?
        }
    }

    /// `path` (from the repository root) at `rev` (`HEAD`, `INDEX`, `:1`…`:3`, a commit): `None` when it is not there.
    pub fn git_file_at(&self, rev: String, path: String) -> impl std::future::Future<Output = Result<Option<Vec<u8>>, String>> + use<> {
        use absinthe_git::refs::Rev;
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("gitPanel.git_is_disabled_in_restricted").to_string())?;
            let rev = match rev.as_str() {
                "HEAD" => Rev::Head,
                "INDEX" => Rev::Index,
                ":1" => Rev::Stage(1),
                ":2" => Rev::Stage(2),
                ":3" => Rev::Stage(3),
                other => Rev::Commit(other.to_string()),
            };
            repo.file_at(rev, &path).await.map_err(describe)
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The repository's status, its branches (local and remote) and its work tree (the status's paths are relative to it).
    pub fn git_status(&self) -> impl std::future::Future<Output = Option<(absinthe_git::status::Status, Vec<absinthe_git::refs::Branch>, PathBuf)>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await?;
            let status = repo.status().await.ok()?;
            Some((status, repo.branches().await.unwrap_or_default(), repo.root.clone()))
        });
        async move { reading.await.flatten() }
    }

    /// Git's names, for the terminal's suggestions: none outside a repository or in restricted mode.
    pub fn git_names(&self) -> impl std::future::Future<Output = Option<absinthe_project::complete::GitNames>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await?;
            let (branches, remotes, tags, status) = tokio::join!(repo.branches(), repo.remotes(), repo.tags(), repo.status());
            Some(absinthe_project::complete::GitNames {
                branches: branches.unwrap_or_default().into_iter().map(|b| b.name).collect(),
                remotes: remotes.unwrap_or_default().into_iter().map(|r| r.name).collect(),
                tags: tags.unwrap_or_default(),
                changed: status.map(|s| s.entries.iter().map(|e| repo.root.join(&e.path)).collect()).unwrap_or_default(),
            })
        });
        async move { reading.await.flatten() }
    }

    /// The project's dependencies (`deps_list`, no network): refused in restricted mode (listing runs the managers).
    pub fn deps_list(&self) -> impl std::future::Future<Output = Result<Vec<absinthe_project::deps::Section>, String>> + use<> {
        let (fs, root, trusted) = (self.shell.fs.clone(), self.root.clone(), self.is_trusted());
        let detecting = self.shell.detect_profile(self.root.clone());
        let listing = self.shell.spawn(async move {
            if !trusted {
                return Err(absinthe_i18n::tr!("projectStore.trust_the_project_to_run").to_string());
            }
            let profile = detecting.await;
            Ok(absinthe_project::deps::list(fs.as_ref(), &root, &profile).await)
        });
        async move { listing.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// « Vérifier les mises à jour » (network): the registries' latest versions and the audits' problems.
    pub fn deps_check(&self, sections: Vec<absinthe_project::deps::Section>, crates: Arc<absinthe_project::deps::registry::Crates>) -> impl std::future::Future<Output = Option<absinthe_project::deps::Checked>> + use<> {
        let (root, trusted) = (self.root.clone(), self.is_trusted());
        let checking = self.shell.spawn(async move { if trusted { Some(absinthe_project::deps::check(&root, &sections, crates).await) } else { None } });
        async move { checking.await.flatten() }
    }

    /// A page of history (`git_log`): `pages` keeps where the graph stands between pages (taken by the caller while it
    /// runs, given back with the answer). 5000 commits at most per call.
    pub fn git_log(&self, mut pages: absinthe_git::log::LogPages, mut query: absinthe_git::log::LogQuery) -> impl std::future::Future<Output = (absinthe_git::log::LogPages, Result<absinthe_git::log::LogPage, String>)> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let Some(repo) = repo.await else { return (pages, Err(absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())) };
            query.limit = query.limit.clamp(1, 5000);
            let page = pages.page(&repo, query).await.map_err(describe);
            (pages, page)
        });
        async move { reading.await.unwrap_or_else(|| (Default::default(), Err("cancelled".into()))) }
    }

    /// A commit's message body and changed files (`git_show`).
    pub fn git_show(&self, oid: String) -> impl std::future::Future<Output = Result<absinthe_git::log::CommitDetail, String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            if oid.starts_with('-') {
                return Err(absinthe_i18n::tr!("rs.app.git.invalid_revision", oid = oid).to_string());
            }
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            repo.show(&oid).await.map_err(describe)
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The files that differ between `rev` and the working tree (`git_changed_from`).
    pub fn git_changed_from(&self, rev: String) -> impl std::future::Future<Output = Result<Vec<String>, String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            repo.changed_from(&rev).await.map_err(describe)
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The web page of the remote a pull request would go to (`git_web_url`): never a user or password.
    pub fn git_web_url(&self) -> impl std::future::Future<Output = Option<String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move { repo.await?.forge_remote().await.ok()?.and_then(|r| absinthe_git::forge::remote_web_url(&r.fetch_url)) });
        async move { reading.await.flatten() }
    }

    /// The current branch's pull request through the user's `gh` (`git_pr`): its lookup (`None`: gh is not installed),
    /// the remote's web page and the default base branch.
    pub fn git_pr(&self) -> impl std::future::Future<Output = Result<(Option<absinthe_git::forge::PrLookup>, Option<String>, String), String>> + use<> {
        use absinthe_git::forge;
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            let remote = repo.forge_remote().await.map_err(describe)?;
            let web = remote.as_ref().and_then(|r| forge::remote_web_url(&r.fetch_url));
            let base = repo.default_base(remote.as_ref().map_or("origin", |r| r.name.as_str())).await;
            let lookup = match forge::find_gh() {
                Some(gh) => Some(forge::pr_view(&gh, &repo.root).await),
                None => None,
            };
            Ok((lookup, web, base))
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// « Créer une pull request » (`git_pr_create`): `gh pr create`, the description on its input; the new URL.
    pub fn git_pr_create(&self, title: String, body: String, base: String, draft: bool) -> impl std::future::Future<Output = Result<String, String>> + use<> {
        use absinthe_git::forge;
        let repo = self.git_repo();
        let creating = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            if title.trim().is_empty() || base.trim().is_empty() {
                return Err(absinthe_i18n::tr!("rs.app.git.the_title_and_the_base").to_string());
            }
            let gh = forge::find_gh().ok_or_else(|| absinthe_i18n::tr!("rs.app.git.github_cli_gh_was_not").to_string())?;
            forge::pr_create(&gh, &repo.root, title.trim(), &body, base.trim(), draft).await
        });
        async move { creating.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// « Remotes… » (`git_remotes`): each remote, its URLs without credentials.
    pub fn git_remotes(&self) -> impl std::future::Future<Output = Result<Vec<absinthe_git::refs::Remote>, String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            repo.remotes().await.map_err(describe)
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The repository's stashes and worktrees (the Git panel's lists), empty when Git cannot read them.
    pub fn git_lists(&self) -> impl std::future::Future<Output = (Vec<absinthe_git::refs::Stash>, Vec<absinthe_git::refs::Worktree>)> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let Some(repo) = repo.await else { return (Vec::new(), Vec::new()) };
            (repo.stashes().await.unwrap_or_default(), repo.worktrees().await.unwrap_or_default())
        });
        async move { reading.await.unwrap_or_default() }
    }

    /// « Ajouter au .gitignore » (`git_ignore`): `path` at the end of the `.gitignore` of the repository at `root`.
    pub fn git_ignore(&self, root: PathBuf, path: String) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let fs = self.shell.fs.clone();
        let running = self.shell.spawn(async move {
            let file = root.join(".gitignore");
            let existing = match fs.read(&file).await {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(e) => return Err(format!(".gitignore : {e}")),
            };
            fs.write_atomic(&file, &with_line(&existing, &ignore_line(&path))).await.map_err(|e| format!(".gitignore : {e}"))
        });
        async move { running.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// « Initialiser un dépôt Git » (`git_init`): `git init` in the project's folder, trusted only.
    pub fn git_init(&self) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let (root, trusted) = (self.root.clone(), self.is_trusted());
        let user = self.shell.store.load_settings().git_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from);
        let modules = self.shell.store.data_dir().join("servers");
        let running = self.shell.spawn(async move {
            if !trusted {
                return Err(absinthe_i18n::tr!("gitPanel.git_is_disabled_in_restricted").to_string());
            }
            let found = absinthe_git::locate::find_git(user.as_deref(), &modules).await.map_err(|_| absinthe_i18n::tr!("rs.app.git.git_is_not_installed").to_string())?;
            let out = absinthe_core::process::command(&found.program).args(["init", "-q"]).current_dir(&root).output().await.map_err(|e| e.to_string())?;
            if out.status.success() {
                return Ok(());
            }
            let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if why.is_empty() { absinthe_i18n::tr!("rs.app.git.git_init_failed_code", a0 = out.status.code().unwrap_or(-1)).to_string() } else { why })
        });
        async move { running.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// What `op` would lose (`git_loss`), `None` when nothing; then, confirmed, `git_apply`.
    pub fn git_loss(&self, op: absinthe_git::write::GitOp) -> impl std::future::Future<Output = Result<Option<absinthe_git::write::Loss>, String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            repo.loss(&op).await.map_err(describe)
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The write, its failure typed (the Git panel's banner says what fixes it) and without a password.
    pub fn git_apply(&self, op: absinthe_git::write::GitOp, cancel: CancellationToken) -> impl std::future::Future<Output = Result<String, absinthe_git::errors::GitError>> + use<> {
        use absinthe_git::errors::GitError;
        let repo = self.git_repo();
        let (events, ws) = (self.shell.events.clone(), self.workspace);
        let running = self.shell.spawn(async move {
            let repo = repo.await.ok_or(GitError::NotARepo)?;
            let command = repo.command_line(&op).await.unwrap_or_else(|_| "git".into());
            let result = repo.apply(op, cancel).await.map_err(GitError::redacted);
            let text = match &result {
                Ok(out) => out.clone(),
                Err(e) => describe(e.clone()),
            };
            events.git_log(ws, &command, &text);
            result
        });
        async move { running.await.unwrap_or(Err(GitError::Cancelled)) }
    }

    /// « Réessayer dans un terminal »: the command `op` runs, typed as is in a visible terminal.
    pub fn git_command_line(&self, op: absinthe_git::write::GitOp) -> impl std::future::Future<Output = Result<String, String>> + use<> {
        let repo = self.git_repo();
        let reading = self.shell.spawn(async move {
            let repo = repo.await.ok_or_else(|| absinthe_i18n::tr!("rs.app.git.this_folder_is_not_in").to_string())?;
            repo.command_line(&op).await
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// A new shell in `cwd` (a folder of the project), and the tab's name when it is not the default shell's: `program`,
    /// else « Réglages › Terminal »'s; on a remote project, the host's login shell (`ssh alias`).
    pub fn spawn_shell(&self, cwd: &Path, program: Option<&Path>) -> Result<(TermId, Option<String>), String> {
        let terminals = &self.shell.terminals;
        let Some((alias, posix)) = split_virtual(cwd) else {
            let settings = self.shell.store.load_settings();
            let program = program.map(PathBuf::from).or_else(|| settings.terminal_shell.map(PathBuf::from)).unwrap_or_else(absinthe_core::terminal::default_shell_path);
            let id = terminals.spawn(self.workspace, Some(&program), settings.shell_integration, cwd, 80, 24)?;
            let title = (program != absinthe_core::terminal::default_shell_path()).then(|| absinthe_core::terminal::shell_name(&program));
            return Ok((id, title));
        };
        let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| absinthe_i18n::tr!("rs.app.terminals.the_host_is_not_connected", alias = alias.as_str()))?;
        let env = terminals.env_of(self.workspace);
        // shortcut: the window waits for the host to open the channel (one round trip); open the
        // tab first and attach the shell after if a slow link makes it felt.
        let pty = self.shell.rt.block_on(async move { absinthe_remote::pty::open(&conn, &posix, &env, 80, 24).await })?;
        Ok((terminals.spawn_remote(self.workspace, pty, cwd)?, Some(format!("ssh {alias}"))))
    }

    pub fn read_dir(&self, dir: &Path) -> impl std::future::Future<Output = Option<std::io::Result<Vec<DirEntry>>>> + use<> {
        let (fs, dir) = (self.shell.fs.clone(), dir.to_path_buf());
        self.shell.spawn(async move { fs.read_dir(&dir).await })
    }

    /// « Nouveau fichier » / « Nouveau dossier »: `path` must be in the project (`confined`).
    pub fn create(&self, path: &Path, dir: bool) -> impl std::future::Future<Output = Option<std::io::Result<()>>> + use<> {
        let (fs, path, inside) = (self.shell.fs.clone(), path.to_path_buf(), path.starts_with(&self.root) && path != self.root);
        self.shell.spawn(async move {
            if !inside {
                return Err(std::io::Error::other("outside the project"));
            }
            if dir { fs.create_dir(&path).await } else { fs.create_file(&path).await }
        })
    }

    /// « Renommer » (`rename_path`): both paths in the project, not its root, and no open document under `from`.
    pub fn rename(&self, from: &Path, to: &Path) -> impl std::future::Future<Output = Option<Result<(), String>>> + use<> {
        let movable = |p: &Path| p.starts_with(&self.root) && p != self.root;
        let refused = if !movable(from) || !movable(to) {
            Some(absinthe_i18n::tr!("rs.app.projects.cannot_rename_or_delete_the").to_string())
        } else {
            let app = self.shell.app.lock().unwrap();
            app.workspace(self.workspace).filter(|w| w.docs.iter().any(|d| d.path.starts_with(from))).map(|_| {
                let name = from.file_name().map_or_else(|| from.display().to_string(), |n| n.to_string_lossy().into_owned());
                absinthe_i18n::tr!("rs.app.projects.first_close_the_open_files", name = name)
            })
        };
        let (fs, from, to) = (self.shell.fs.clone(), from.to_path_buf(), to.to_path_buf());
        self.shell.spawn(async move {
            if let Some(why) = refused {
                return Err(why);
            }
            fs.rename(&from, &to).await.map_err(|e| format!("{} : {e}", to.display()))
        })
    }

    /// « Mettre à la corbeille »: a path of the project, to the system's trash.
    pub fn trash(&self, path: &Path) -> impl std::future::Future<Output = Option<std::io::Result<()>>> + use<> {
        let (fs, path, inside) = (self.shell.fs.clone(), path.to_path_buf(), path.starts_with(&self.root) && path != self.root);
        self.shell.spawn(async move {
            if !inside {
                return Err(std::io::Error::other("outside the project"));
            }
            fs.remove_to_trash(&path).await
        })
    }

    /// A file's text as a document would read it (BOM dropped, CRLF → LF); `None`: unreadable or not text.
    pub fn read_text(&self, path: PathBuf) -> impl std::future::Future<Output = Option<String>> + use<> {
        let fs = self.shell.fs.clone();
        let reading = self.shell.spawn(async move { fs.read(&path).await.ok().and_then(|b| absinthe_core::document::decode(&b).ok()).map(|(text, ..)| text) });
        async move { reading.await.flatten() }
    }

    /// Opens (or finds) the project's document for `path`; its text as the core holds it.
    pub fn open_doc(&self, path: PathBuf) -> impl std::future::Future<Output = Option<Result<DocSnapshot, Failure>>> + use<> {
        let this = self.clone();
        self.shell.spawn(async move {
            let bytes = this.shell.fs.read(&path).await.map_err(|e| e.to_string())?;
            let (id, snapshot) = {
                let mut app = this.shell.app.lock().unwrap();
                let docs = &mut app.workspace_mut(this.workspace).ok_or("no project")?.docs;
                let shown = path.display().to_string();
                let id = docs.open(path.clone(), &bytes).map_err(|_| format!("{} {shown}", absinthe_i18n::tr!("diffPanel.binary_file")))?;
                (id, docs.get(id).expect("just opened").snapshot())
            };
            this.attach(id, &path).await;
            Ok(snapshot)
        })
    }

    /// The document was opened in the core: finds its servers and opens it in each (starting them, when the project is trusted).
    /// Reads marker files, so it runs once per document, not per keystroke.
    async fn attach(&self, doc: DocId, path: &Path) {
        let keys = self.shell.lsp.servers_for(&self.root, path).await;
        let app = self.shell.app.lock().unwrap();
        let Some(d) = app.workspace(self.workspace).and_then(|w| w.docs.get(doc)) else { return };
        let mut servers = self.shell.doc_servers.lock().unwrap();
        if servers.contains_key(&(self.workspace, doc)) {
            return; // opened twice at once
        }
        for k in &keys {
            self.shell.lsp.open(k, &d.path, d.version(), d.rope().clone());
        }
        servers.insert((self.workspace, doc), keys);
    }

    /// The editor's text becomes the core document's, as one change; whether the document differs from disk.
    /// shortcut: a full-text diff per change (O(n)); the editor's own incremental edits replace it when typing latency asks.
    pub fn set_text(&self, doc: DocId, text: &str) -> bool {
        let mut app = self.shell.app.lock().unwrap();
        let Some(d) = app.workspace_mut(self.workspace).and_then(|w| w.docs.get_mut(doc)) else { return false };
        let old = d.rope().to_string();
        if old != text {
            let changes = diff(&old, text);
            let base = d.version();
            let before = self.breakpoints_before(&d.path, d.rope());
            let _ = d.push(base, vec![Update { client_id: "gpui".into(), changes }]);
            self.followed(doc, d, base, before);
        }
        d.is_dirty()
    }

    /// The document took changes since version `since` (typed, or its file's): its breakpoints follow, its servers are
    /// told, Cargo's diagnostics of the older text go. Called under the lock that accepted them: servers get changes in
    /// the order the document took them.
    fn followed(&self, doc: DocId, d: &absinthe_core::document::Document, since: u64, before: Option<absinthe_core::changeset::Rope>) {
        let changes: Vec<Value> = d.pull(since).unwrap_or_default().into_iter().map(|u| u.changes).collect();
        if let Some(before) = before {
            self.breakpoints_follow(&d.path, before, &changes);
        }
        if let Some(keys) = self.shell.doc_servers.lock().unwrap().get(&(self.workspace, doc)) {
            for k in keys {
                self.shell.lsp.change(k, &d.path, d.version(), changes.clone(), d.rope().clone());
            }
        }
        self.shell.lsp.forget_cargo_diagnostics(&d.path);
    }

    /// Writes the document to its file, unless the file changed on disk meanwhile. `Ok(false)`: refused (conflict).
    pub fn save(&self, doc: DocId) -> impl std::future::Future<Output = Option<Result<bool, Failure>>> + use<> {
        let this = self.clone();
        self.shell.spawn(async move {
            let path = this.shell.app.lock().unwrap().workspace(this.workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or("no document")?;
            let disk = this.shell.fs.read(&path).await.ok();
            let snapshot = {
                let mut app = this.shell.app.lock().unwrap();
                let d = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)).ok_or("no document")?;
                match d.prepare_save(disk.as_deref()) {
                    Ok(s) => s,
                    Err(_) => return Ok(false),
                }
            };
            this.shell.fs.write_atomic(&path, &snapshot.bytes).await.map_err(|e| e.to_string())?;
            let mut app = this.shell.app.lock().unwrap();
            if let Some(d) = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)) {
                d.mark_saved(&snapshot);
            }
            this.shell.lsp.forget_cargo_diagnostics(&path);
            for k in this.shell.doc_servers.lock().unwrap().get(&(this.workspace, doc)).into_iter().flatten() {
                this.shell.lsp.save(k, &path);
            }
            Ok(true)
        })
    }
}

/// Whether the Prettier found may run: a link in a trusted project can lead anywhere, so what runs (`script`) and the
/// folder whose configuration it loads (`file`'s) must be trusted where they really are. Reads the disk.
fn really_trusted(trust: &absinthe_core::trust::Trust, script: &Path, file: &Path) -> bool {
    use absinthe_core::trust::canonical;
    trust.is_trusted(&canonical(script)) && file.parent().is_some_and(|d| trust.is_trusted(&canonical(d)))
}

/// `node <script> --stdin-filepath <file>`: the formatted text.
async fn run_prettier(node: Option<PathBuf>, script: &Path, root: &Path, file: &Path, text: &str) -> Result<String, String> {
    use tokio::io::AsyncWriteExt as _;
    let mut command = absinthe_core::process::command(&node.ok_or("node: not found")?);
    command.arg(script).arg("--stdin-filepath").arg(file).current_dir(root);
    command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let run = async move {
        // Written while the output is read: a long file fills both pipes.
        let write = async move { stdin.write_all(text.as_bytes()).await };
        let (_, out) = tokio::join!(write, child.wait_with_output());
        out.map_err(|e| e.to_string())
    };
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), run).await.map_err(|_| "no answer in 10 s".to_string())??;
    // Not its error output: it quotes the file, which must not reach the logs.
    if !out.status.success() {
        return Err(out.status.to_string());
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

#[cfg(test)]
mod prettier_tests {
    #[test]
    fn a_link_out_of_the_trusted_folder_does_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let (project, outside) = (dir.path().join("project"), dir.path().join("outside"));
        for d in [&project, &outside] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("prettier.cjs"), "").unwrap();
        }
        let link = project.join("link");
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&outside).output().unwrap().status.success());
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let mut trust = absinthe_core::trust::Trust::default();
        trust.grant(&project);
        let inside = project.join("prettier.cjs");
        assert!(super::really_trusted(&trust, &inside, &project.join("a.ts")));
        assert!(!super::really_trusted(&trust, &link.join("prettier.cjs"), &project.join("a.ts")));
        assert!(!super::really_trusted(&trust, &inside, &link.join("a.ts")));
    }

    #[test]
    fn the_projects_prettier_formats_what_it_reads() {
        let Some(node) = absinthe_project::detect::which("node") else { return };
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake.cjs");
        std::fs::write(&script, "process.stdout.write(require('fs').readFileSync(0, 'utf8').toUpperCase())").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        // Larger than a pipe's buffer.
        let text = "a\n".repeat(100_000);
        let out = rt.block_on(super::run_prettier(Some(node), &script, dir.path(), &dir.path().join("a.ts"), &text));
        assert_eq!(out, Ok("A\n".repeat(100_000)));
    }
}

/// A Git failure as the user reads it, without any password a URL in it holds.
fn describe(e: absinthe_git::errors::GitError) -> String {
    use absinthe_git::errors::GitError;
    use absinthe_i18n::tr;
    match e.redacted() {
        GitError::NotARepo => tr!("rs.app.git.this_folder_is_not_in").into(),
        GitError::Missing => tr!("rs.app.git.git_was_not_found").into(),
        GitError::Locked { output } => tr!("rs.app.git.another_git_operation_is_running", output = output),
        GitError::AuthRequired { output, .. } | GitError::Conflict { output } => output,
        GitError::Rejected { reason } => reason,
        GitError::Diverged => tr!("rs.app.git.the_branches_have_diverged_merge").into(),
        GitError::NoUpstream => tr!("rs.app.git.the_branch_has_no_remote").into(),
        GitError::Failed { stderr, .. } => stderr,
        GitError::Cancelled => tr!("rs.app.git.cancelled").into(),
    }
}

/// One module change at a time (two would share the staging folder).
static MODULE_CHANGE: Mutex<()> = Mutex::new(());

/// The agents' ACP adapters: optional npm modules `(id, package)`, from the shipped agents table.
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

/// Makes `new` (`None`: nothing, back to the shipped version) the module `id` in `updated`. The current folder is
/// moved aside, not deleted: a running server's files can be renamed but not deleted (Windows).
fn replace_module(updated: &Path, id: &str, new: Option<&Path>) -> std::io::Result<()> {
    let current = updated.join(id);
    if current.exists() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
        std::fs::rename(&current, updated.join(format!(".ancien-{id}-{stamp}")))?;
    }
    if let Some(new) = new {
        std::fs::rename(new, &current)?;
    }
    Ok(())
}

/// The credential store's service, and the one before it (read when the first has no such secret). A run on another folder
/// (`ABSINTHE_DATA_DIR`, the verification runs) has its own, so it never touches the user's entries (preflight F14).
fn secrets_service() -> (&'static str, Option<&'static str>) {
    use absinthe_core::migrate::{IDENTIFIER, OLD_IDENTIFIER};
    if std::env::var_os("ABSINTHE_DATA_DIR").is_some() { ("com.seoloon.absinthe.test", None) } else { (IDENTIFIER, Some(OLD_IDENTIFIER)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T>(fut: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(fut)
    }

    #[test]
    fn a_remote_project_is_remembered_by_its_address_and_never_read_from_this_disk() {
        let data = tempfile::tempdir().unwrap();
        let shell = Shell::new(data.path().to_path_buf());
        let root = ProjectUri::parse("ssh://vps/srv/app").unwrap().to_path().unwrap();
        let project = shell.open_project(root.clone());
        assert_eq!(shell.store.load_recent()[0].path, "ssh://vps/srv/app");
        assert_eq!(project.name, "app");
        // The host is not connected: its files and shells fail, nothing falls back to this machine.
        assert_eq!(wait(project.read_dir(&root)).unwrap().unwrap_err().kind(), std::io::ErrorKind::NotConnected);
        assert!(wait(shell.remote_root("ssh://vps/srv/app".into())).is_err());
        assert!(project.spawn_shell(&root, None).is_err());
    }

    #[test]
    fn the_last_window_closes_the_projects_documents() {
        let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        let shell = Shell::new(data.path().to_path_buf());
        let project = shell.open_project(dir.path().to_path_buf());
        let (first, second) = (project.watch().0, project.watch().0);
        let doc = wait(project.open_doc(dir.path().join("a.txt"))).unwrap().unwrap();
        drop(first);
        assert!(project.doc_snapshot(doc.id).is_some(), "a window is left");
        drop(second);
        assert!(project.doc_snapshot(doc.id).is_none());
    }

    #[test]
    fn an_edit_is_saved_keeping_bom_and_line_endings_and_a_changed_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"\xEF\xBB\xBFone\r\ntwo\r\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let shell = Shell::new(data.path().to_path_buf());
        let project = shell.open_project(dir.path().to_path_buf());
        assert_eq!(shell.store.load_recent().len(), 1, "the project is filed among the recent ones");

        let doc = wait(project.open_doc(file.clone())).unwrap().unwrap();
        assert_eq!(doc.text, "one\ntwo\n");
        assert!(!project.set_text(doc.id, "one\ntwo\n"), "same text: clean");
        assert!(project.set_text(doc.id, "one\n2\n"), "edited: dirty");
        assert!(wait(project.save(doc.id)).unwrap().unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFone\r\n2\r\n");
        assert!(!project.set_text(doc.id, "one\n2\n"), "saved: clean");

        project.set_text(doc.id, "one\n3\n");
        std::fs::write(&file, "changed elsewhere\n").unwrap();
        assert!(!wait(project.save(doc.id)).unwrap().unwrap(), "refused: the file changed meanwhile");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed elsewhere\n");
    }
}

#[cfg(test)]
mod git_pointer_tests {
    #[test]
    fn a_git_file_cannot_point_to_the_network() {
        for p in [r"\\host\share", "//host/share", r"\/host", r"\\?\UNC\host\x", r"\??\UNC\host\x"] {
            assert!(super::is_network_path(p), "{p}");
        }
        for p in ["../main/.git/worktrees/a", r"D:\repo\.git", "/home/me/repo/.git"] {
            assert!(!super::is_network_path(p), "{p}");
        }
    }
}
