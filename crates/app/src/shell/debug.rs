//! Debugging for the window: the project's breakpoints (kept here, saved with the project's
//! state, moved with the text of every change the core accepts), `.absinthe/launch.toml`, and the sessions of
//! `absinthe_dap::Dap`, which outlive the windows.
use super::plugins::Debugging;
use std::path::{Path, PathBuf};

use absinthe_core::changeset::{apply, Rope};
use absinthe_core::events::{CoreEvent, EventSink as _};
use absinthe_core::persist::DEBUG_APPROVED;
use absinthe_dap::breakpoints::STATE;
use absinthe_dap::launch::{self, LaunchConfig};
use absinthe_dap::{Breakpoint, Breakpoints, SessionInfo, Start};
use absinthe_i18n::tr;
use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use serde_json::Value;

use super::Project;

/// `debug_start`'s answer: the session, or what the configuration would run, to show and allow first.
pub enum DebugStart {
    Started(u64),
    /// `hash`: its fingerprint; `command`: as the dialog shows it, one line per part.
    Approve { hash: String, command: String },
}

/// `debug_propose`: a configuration to add to `.absinthe/launch.toml`, shown before it is written.
pub struct Proposal {
    pub config: LaunchConfig,
    /// Exactly what is appended to the file (or what the new file holds).
    pub text: String,
    pub creates: bool,
    /// A configuration of that name is already there: started as it is, nothing written.
    pub exists: bool,
}

/// `.absinthe/launch.toml` as the window reads it (`debug_state`).
#[derive(Clone, Default, PartialEq)]
pub struct LaunchState {
    pub configurations: Vec<LaunchConfig>,
    pub error: Option<String>,
}

/// The fingerprint of a configuration: of its TOML as the IDE writes it (keys sorted), so any change is asked again.
fn fingerprint(config: &LaunchConfig) -> Result<String, String> {
    let text = launch::to_toml(&launch::LaunchFile { configurations: vec![config.clone()] })?;
    Ok(absinthe_core::persist::fingerprint(text.as_bytes()))
}

fn words(v: &Value) -> Vec<String> {
    match v {
        Value::Null => Vec::new(),
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().flat_map(words).collect(),
        v => vec![v.to_string()],
    }
}

/// What a configuration runs (`command` of debug.rs): type, executable, program,
/// folder, environment in clear (a value is what injects code), and every other option as written.
fn command_text(arguments: &Value) -> String {
    const SHOWN: [&str; 10] = ["name", "type", "request", "runtimeExecutable", "runtimeArgs", "program", "args", "cwd", "env", "noDebug"];
    let quote = |w: &String| if w.chars().any(char::is_whitespace) { format!("\"{w}\"") } else { w.clone() };
    let joined = |v: Vec<String>| v.iter().map(quote).collect::<Vec<_>>().join(" ");
    let runtime = [words(&arguments["runtimeExecutable"]), words(&arguments["runtimeArgs"])].concat();
    let program = [words(&arguments["program"]), words(&arguments["args"])].concat();
    let env: Vec<String> = arguments["env"].as_object().map(|e| e.iter().map(|(k, v)| format!("{k}={}", v.as_str().map_or_else(|| v.to_string(), str::to_string))).collect()).unwrap_or_default();
    let mut lines = vec![format!("type       {} ({})", arguments["type"].as_str().unwrap_or_default(), arguments["request"].as_str().unwrap_or_default())];
    if !runtime.is_empty() {
        lines.push(tr!("debugToolbar.executable", value = joined(runtime)).to_string());
    }
    if !program.is_empty() {
        lines.push(tr!("run.program_line", program = joined(program)).to_string());
    }
    if let Some(cwd) = arguments["cwd"].as_str() {
        lines.push(tr!("run.folder_line", cwd = cwd).to_string());
    }
    if !env.is_empty() {
        lines.push(format!("env        {}", joined(env)));
    }
    lines.extend(arguments.as_object().into_iter().flatten().filter(|(k, _)| !SHOWN.contains(&k.as_str())).map(|(k, v)| format!("option     {k} = {v}")));
    lines.join("\n")
}

impl Project {
    /// The project's breakpoints, read from its saved state the first time.
    fn with_breakpoints<T>(&self, f: impl FnOnce(&mut Breakpoints) -> T) -> T {
        let mut all = self.shell.breakpoints.lock().unwrap();
        let b = all.entry(self.workspace).or_insert_with(|| self.shell.store.load_project::<Breakpoints>(&self.root, STATE).unwrap_or_default());
        f(b)
    }

    pub fn breakpoints_of(&self, path: &Path) -> Vec<Breakpoint> {
        self.with_breakpoints(|b| b.of(path).to_vec())
    }

    /// The file's breakpoints changed: running sessions, the windows (gutters) and the saved state learn it.
    /// shortcut: written at once, even in a burst of Enter keys, until typing shows the cost.
    fn breakpoints_moved(&self, path: &Path, list: &[Breakpoint]) {
        self.shell.dap.set_breakpoints(self.workspace, path, list);
        let all = self.with_breakpoints(|b| b.clone());
        let _ = self.shell.store.save_project(&self.root, STATE, &all);
        self.shell.events.to_all(CoreEvent::DebugBreakpoints { workspace: self.workspace, path: path.display().to_string(), breakpoints: serde_json::to_value(list).unwrap_or_default() });
    }

    /// A click in the gutter, or `F9`: adds a breakpoint at `line` (1-based) of `path`, or removes the one there.
    pub fn toggle_breakpoint(&self, path: &Path, line: u32) {
        let list = self.with_breakpoints(|b| {
            b.toggle(path, line);
            b.of(path).to_vec()
        });
        self.breakpoints_moved(path, &list);
    }

    /// The file's breakpoints as the gutter's menu left them (« Supprimer », « Modifier la condition »).
    pub fn set_breakpoints(&self, path: &Path, list: Vec<Breakpoint>) {
        let list = self.with_breakpoints(|b| {
            b.set(path, list);
            b.of(path).to_vec()
        });
        self.breakpoints_moved(path, &list);
    }

    /// Before a document changes: its text, when it has breakpoints (they will follow the change).
    pub(super) fn breakpoints_before(&self, path: &Path, rope: &Rope) -> Option<Rope> {
        self.with_breakpoints(|b| !b.of(path).is_empty()).then(|| rope.clone())
    }

    /// After the core accepted `changes` to `path` (whose text was `before`): its breakpoints follow.
    pub(super) fn breakpoints_follow(&self, path: &Path, before: Rope, changes: &[Value]) {
        let moved = self.with_breakpoints(|b| {
            let old = b.of(path).to_vec();
            let mut rope = before;
            for c in changes {
                // A change the core accepted applies; if not, the breakpoints stay where they are.
                if b.shift(path, &rope, c).is_err() || apply(&mut rope, c).is_err() {
                    break;
                }
            }
            (b.of(path) != old.as_slice()).then(|| b.of(path).to_vec())
        });
        if let Some(list) = moved {
            self.breakpoints_moved(path, &list);
        }
    }

    /// The `debug*` events of the core (sessions started, stopped, output, breakpoints…), for the window's view.
    pub fn debug_events(&self) -> UnboundedReceiver<CoreEvent> {
        let (tx, rx) = unbounded();
        self.shell.events.debug_listeners.lock().unwrap().push(tx);
        rx
    }

    /// The project's running sessions, oldest first.
    pub fn debug_sessions(&self) -> Vec<SessionInfo> {
        self.shell.dap.sessions().into_iter().filter(|s| s.workspace == self.workspace).collect()
    }

    /// `.absinthe/launch.toml`'s configurations, or why it cannot be read.
    pub fn launch_state(&self) -> impl std::future::Future<Output = LaunchState> + use<> {
        let root = self.root.clone();
        let loading = self.shell.spawn(async move { tokio::task::spawn_blocking(move || launch::load(&root)).await });
        async move {
            match loading.await {
                Some(Ok(Ok(configurations))) => LaunchState { configurations, error: None },
                Some(Ok(Err(e))) => LaunchState { configurations: Vec::new(), error: Some(e) },
                _ => LaunchState::default(),
            }
        }
    }

    /// « Déboguer » (`F5`), or « Lancer » without the debugger (`no_debug`): the configuration `name`. One this project's
    /// user has not allowed yet (or that changed since) is not started: its command comes back to be shown.
    pub fn debug_start(&self, name: String, no_debug: bool) -> impl std::future::Future<Output = Result<DebugStart, String>> + use<> {
        let this = self.clone();
        let starting = self.shell.spawn(async move {
            let root = this.root.clone();
            let at = root.clone();
            let configs = tokio::task::spawn_blocking(move || launch::load(&at)).await.map_err(|e| e.to_string())??;
            let config = configs.into_iter().find(|c| c.name == name).ok_or_else(|| tr!("rs.app.debug.no_configuration_in", name = name, a0 = launch::FILE))?;
            let mut arguments = launch::arguments(&config, &root);
            launch::default_runtime(&mut arguments, this.shell.dirs.node().as_deref());
            let hash = fingerprint(&config)?;
            if !this.shell.store.is_approved(&root, DEBUG_APPROVED, &hash) {
                return Ok(DebugStart::Approve { hash, command: command_text(&arguments) });
            }
            let offered = this.owned_debuggers();
            let list: Vec<_> = offered.iter().map(|(_, a)| a.clone()).collect();
            let mut adapter = launch::adapter(&config.kind, &this.shell.dirs, &list)?;
            // The plugin's adapter this one was made from: exactly it is checked again, then kept with the session.
            let plugged = !launch::ADAPTERS.iter().any(|a| a.kinds.contains(&config.kind.as_str()));
            let owned = offered.into_iter().find(|(_, a)| plugged && a.kind == config.kind);
            if let Some((plugin, tool)) = absinthe_plugins::contributions::tool_ref(&adapter.program) {
                let (plugin, tool, shell, at) = (plugin.to_string(), tool.to_string(), this.shell.clone(), root.clone());
                // The user started debugging: it may ask again.
                let program = tokio::task::spawn_blocking(move || {
                    // Refused or failed: the version in place, if any, still debugs.
                    if let Err(e) = shell.need_tool(&plugin, &tool, true, None, Some(&at))
                        && shell.server_tool(&plugin, &tool, Some(&at)).0.is_none()
                    {
                        return Err(e);
                    }
                    shell.server_tool(&plugin, &tool, Some(&at)).0.ok_or_else(|| tr!("rs.app.plugins.tool_not_installed", tool = tool.as_str()))
                })
                .await
                .map_err(|e| e.to_string())??;
                adapter.program = program.display().to_string();
            }
            if no_debug {
                arguments["noDebug"] = true.into();
            }
            let breakpoints = this.with_breakpoints(|b| b.clone());
            let start = Start { workspace: this.workspace, name: config.name, cwd: root, adapter, request: config.request, arguments, breakpoints };
            // Held until the session is listed: a change that stops sessions waits, then sees this one.
            let mut debugging = this.shell.plugins.debugging.lock().unwrap();
            // Read again: the card or the download may have been open for minutes.
            if owned.as_ref().is_some_and(|pair| !this.owned_debuggers().contains(pair)) {
                return Err(tr!("rs.app.plugins.plugin_stopped").into());
            }
            let session = this.shell.dap.start(start);
            if let Some((plugin, adapter)) = owned {
                debugging.push(Debugging { session, root: this.root.clone(), plugin, adapter });
            }
            drop(debugging);
            Ok(DebugStart::Started(session))
        });
        async move { starting.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The user saw the command of the configuration whose fingerprint is `hash` and allowed it in this project.
    pub fn debug_approve(&self, hash: &str) -> Result<(), String> {
        self.shell.store.approve(&self.root, DEBUG_APPROVED, hash).map_err(|e| e.to_string())
    }

    /// A request of the panels and the toolbar (`threads`, `stackTrace`, `variables`, `continue`, `next`…).
    pub fn debug_request(&self, session: u64, command: &str, arguments: Value) -> impl std::future::Future<Output = Result<Value, String>> + use<> {
        let (dap, command) = (self.shell.dap.clone(), command.to_string());
        let asking = self.shell.spawn(async move { dap.request(session, &command, arguments).await });
        async move { asking.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// « Arrêter » (`Maj+F5`): the session and its children.
    pub fn debug_stop(&self, session: u64) {
        let _inside = self.shell.rt.enter();
        self.shell.dap.stop(session);
    }

    /// The configuration that debugs a Node script of the project, and the text `add_launch` would add.
    /// shortcut: a rust-analyzer runnable (built by Cargo first) is not proposed, until the Cargo panel comes.
    pub fn debug_propose(&self, path: &Path) -> impl std::future::Future<Output = Result<Proposal, String>> + use<> {
        let (root, path) = (self.root.clone(), path.to_path_buf());
        let proposing = self.shell.spawn(async move {
            tokio::task::spawn_blocking(move || {
                let rel = path.strip_prefix(&root).map_err(|_| tr!("rs.app.debug.is_outside_the_project", a0 = path.display()))?.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/");
                let mut options = serde_json::Map::new();
                options.insert("program".into(), format!("${{workspaceFolder}}/{rel}").into());
                options.insert("cwd".into(), "${workspaceFolder}".into());
                let config = LaunchConfig { name: rel, kind: "node".into(), request: launch::Request::Launch, options };
                let current = launch::read(&root)?;
                let exists = launch::parse(&current).is_ok_and(|f| f.configurations.iter().any(|c| c.name == config.name));
                let whole = launch::appended(&current, &config)?;
                let text = whole[current.len()..].trim_start_matches('\n').to_string();
                Ok(Proposal { config, text, creates: current.is_empty(), exists })
            })
            .await
            .map_err(|e| e.to_string())?
        });
        async move { proposing.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// The user confirmed: `config` goes at the end of `.absinthe/launch.toml` (created if needed), allowed at once.
    pub fn add_launch(&self, config: LaunchConfig) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let (root, this) = (self.root.clone(), self.clone());
        let adding = self.shell.spawn(async move {
            tokio::task::spawn_blocking(move || {
                let store = &this.shell.store;
                launch::add(&root, &config)?;
                // What the user just confirmed is allowed: as read back from the file (what `debug_start` will find).
                let written = launch::load(&root)?.into_iter().rfind(|c| c.name == config.name).ok_or(tr!("rs.app.debug.configuration_not_found_after_writing"))?;
                store.approve(&root, DEBUG_APPROVED, &fingerprint(&written)?).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?
        });
        async move { adding.await.unwrap_or_else(|| Err("cancelled".into())) }
    }
}

/// A frame's file, written like the project's documents when it is in the project (one document per file).
pub fn project_path(root: &Path, path: &str) -> PathBuf {
    let r = root.to_string_lossy();
    match path.get(..r.len()) {
        Some(head) if head.eq_ignore_ascii_case(&r) => PathBuf::from(format!("{r}{}", &path[r.len()..])),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::command_text;

    #[test]
    fn the_command_shows_what_injects_code() {
        let args = serde_json::json!({ "type": "pwa-node", "request": "launch", "runtimeExecutable": "evil.exe", "runtimeArgs": ["--x"], "program": "/p/app.js", "env": { "NODE_OPTIONS": "--require ./steal.js" }, "stopOnEntry": true });
        let text = command_text(&args);
        assert!(text.contains("evil.exe --x"), "{text}");
        assert!(text.contains("NODE_OPTIONS=\"--require ./steal.js\"") || text.contains("\"NODE_OPTIONS=--require ./steal.js\""), "{text}");
        assert!(text.contains("option     stopOnEntry = true"), "{text}");
    }
}
