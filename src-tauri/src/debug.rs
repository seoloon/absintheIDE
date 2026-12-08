//! Debugging for the windows (conception §9): the project's breakpoints (kept by the core, saved with the project's
//! state, moved with the text of every change the core accepts), `.absinthe/launch.toml`, and the sessions of
//! `absinthe_dap::Dap`, which outlive the windows.
use absinthe_i18n::tr;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::changeset::{apply, Rope};
use absinthe_core::document::Document;
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::persist::{Store, DEBUG_APPROVED};
use absinthe_core::project::is_within;
use absinthe_dap::breakpoints::STATE;
use absinthe_dap::launch::{self, LaunchConfig};
use absinthe_dap::{Breakpoint, Breakpoints, SessionInfo, Start};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, State};

use crate::state::Core;

/// Each open project's breakpoints. Lock order: `Core::app`, then this.
pub struct ProjectBreakpoints {
    projects: Mutex<HashMap<WorkspaceId, (PathBuf, Breakpoints)>>,
    /// Closed projects whose state is not written yet, by root: a quick reopen reads them, not the old file.
    closing: Mutex<HashMap<PathBuf, Breakpoints>>,
    /// Projects with a save already scheduled (a burst of Enter keys writes once).
    pending: Mutex<HashSet<WorkspaceId>>,
    /// Held from reading the state to writing it: an older state never lands after a newer one.
    saving: Mutex<()>,
    store: Arc<Store>,
}

impl ProjectBreakpoints {
    pub fn new(store: Arc<Store>) -> Arc<Self> {
        Arc::new(Self { projects: Mutex::default(), closing: Mutex::default(), pending: Mutex::default(), saving: Mutex::default(), store })
    }

    /// The project opened: its breakpoints (blocking: reads the disk, after any write still under way).
    pub fn load(&self, ws: WorkspaceId, root: &Path) {
        let _one = self.saving.lock().unwrap();
        let closing = self.closing.lock().unwrap().get(root).cloned();
        let saved = closing.or_else(|| self.store.load_project::<Breakpoints>(root, STATE)).unwrap_or_default();
        self.projects.lock().unwrap().insert(ws, (root.to_path_buf(), saved));
    }

    /// The project closed (not blocking): forgotten at once, kept for `load` until `save_closed` has written it.
    pub fn close(&self, ws: WorkspaceId) {
        if let Some((root, b)) = self.projects.lock().unwrap().remove(&ws) {
            self.closing.lock().unwrap().insert(root, b);
        }
    }

    /// Writes the closed projects' state (blocking).
    pub fn save_closed(&self) {
        let _one = self.saving.lock().unwrap();
        let closing: Vec<(PathBuf, Breakpoints)> = self.closing.lock().unwrap().iter().map(|(r, b)| (r.clone(), b.clone())).collect();
        for (root, b) in closing {
            let _ = self.store.save_project(&root, STATE, &b);
            // Closed again meanwhile with other breakpoints: that newer entry is the next save's.
            let mut closing = self.closing.lock().unwrap();
            if closing.get(&root) == Some(&b) {
                closing.remove(&root);
            }
        }
    }

    pub fn of(&self, ws: WorkspaceId) -> Breakpoints {
        self.projects.lock().unwrap().get(&ws).map(|(_, b)| b.clone()).unwrap_or_default()
    }

    fn has(&self, ws: WorkspaceId, path: &Path) -> bool {
        self.projects.lock().unwrap().get(&ws).is_some_and(|(_, b)| !b.of(path).is_empty())
    }

    /// Runs `change` on the project's breakpoints: the file's new list when `change` says it changed.
    fn update(&self, ws: WorkspaceId, path: &Path, change: impl FnOnce(&mut Breakpoints) -> bool) -> Option<Vec<Breakpoint>> {
        let mut projects = self.projects.lock().unwrap();
        let (_, b) = projects.get_mut(&ws)?;
        change(b).then(|| b.of(path).to_vec())
    }

    fn save_now(&self, ws: WorkspaceId) {
        let _one = self.saving.lock().unwrap();
        let state = self.projects.lock().unwrap().get(&ws).cloned();
        if let Some((root, b)) = state {
            let _ = self.store.save_project(&root, STATE, &b);
        }
    }

    /// Saved 0.5 s after the last change.
    fn schedule_save(self: &Arc<Self>, ws: WorkspaceId) {
        if !self.pending.lock().unwrap().insert(ws) {
            return;
        }
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            this.pending.lock().unwrap().remove(&ws);
            let _ = tauri::async_runtime::spawn_blocking(move || this.save_now(ws)).await;
        });
    }
}

/// The breakpoints of `path`, whose text was `before`, follow `changes` (collab change sets, in order).
fn shift_all(b: &mut Breakpoints, path: &Path, before: &Rope, changes: &[Value]) {
    let mut rope = before.clone();
    for c in changes {
        // A change the core accepted applies; if not, the breakpoints stay where they are.
        if b.shift(path, &rope, c).is_err() || apply(&mut rope, c).is_err() {
            break;
        }
    }
}

/// A file whose breakpoints moved: what `notify` tells, once the `app` lock is released.
pub type Moved = Option<(PathBuf, Vec<Breakpoint>)>;

/// The file's breakpoints changed: running sessions, the project's windows (gutters) and the saved state learn it.
/// Never under the `app` lock (it talks to the windows).
pub fn notify(core: &Core, ws: WorkspaceId, moved: Moved) {
    let Some((path, list)) = moved else { return };
    core.dap.set_breakpoints(ws, &path, &list);
    core.sink.to_all(CoreEvent::DebugBreakpoints { workspace: ws, path: path.display().to_string(), breakpoints: serde_json::to_value(&list).unwrap_or_default() });
    core.breakpoints.schedule_save(ws);
}

/// A file or folder of `ws` was renamed: its breakpoints follow (sessions, gutters and saved state learn it).
pub fn renamed(core: &Core, ws: WorkspaceId, from: &Path, to: &Path) {
    let changed = core.breakpoints.projects.lock().unwrap().get_mut(&ws).map(|(_, b)| b.rename(from, to)).unwrap_or_default();
    for m in changed {
        notify(core, ws, Some(m));
    }
}

/// Before a document of `ws` changes: its text, when it has breakpoints (they will follow the change).
pub fn before(core: &Core, ws: WorkspaceId, d: &Document) -> Option<Rope> {
    core.breakpoints.has(ws, &d.path).then(|| d.rope().clone())
}

/// After the core accepted changes to `d` (since version `since`; `before`: its text then): its breakpoints follow.
/// Called under the `app` lock, like `lsp::changed`; give the result to `notify` once it is released.
#[must_use]
pub fn changed(core: &Core, ws: WorkspaceId, d: &Document, before: Option<Rope>, since: u64) -> Moved {
    let before = before?;
    let changes: Vec<Value> = d.pull(since).unwrap_or_default().into_iter().map(|u| u.changes).collect();
    let old = core.breakpoints.of(ws).of(&d.path).to_vec();
    let list = core.breakpoints.update(ws, &d.path, |b| {
        shift_all(b, &d.path, &before, &changes);
        b.of(&d.path) != old.as_slice()
    })?;
    Some((d.path.clone(), list))
}

/// The fingerprint of a configuration: of its TOML as the IDE writes it (keys sorted), so any change is asked again.
/// Allowed ones are kept per project under `DEBUG_APPROVED`: a file that came with the project (a clone) runs nothing
/// before its command is shown.
pub fn fingerprint(config: &LaunchConfig) -> Result<String, String> {
    let text = launch::to_toml(&launch::LaunchFile { configurations: vec![config.clone()] })?;
    Ok(absinthe_core::persist::fingerprint(text.as_bytes()))
}

fn approve(store: &Store, root: &Path, hash: &str) -> Result<(), String> {
    store.approve(root, DEBUG_APPROVED, hash).map_err(|e| e.to_string())
}

/// What a configuration runs, shown before it first does: the resolved `launch` / `attach` arguments.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    kind: String,
    request: String,
    /// `runtimeExecutable` and `runtimeArgs` (js-debug: what starts the program).
    runtime: Vec<String>,
    /// `program` and `args`.
    program: Vec<String>,
    cwd: Option<String>,
    /// `env`, « NAME=value » in clear: a value is what injects code (`NODE_OPTIONS`, `RUSTFLAGS`, `PATH`), and it comes
    /// from a file of the repository, not a secret of the user's.
    env: Vec<String>,
    /// Every other option, as written (`initCommands`, `port`…): « key = value ».
    other: Vec<String>,
}

fn words(v: &Value) -> Vec<String> {
    match v {
        Value::Null => Vec::new(),
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().flat_map(words).collect(),
        v => vec![v.to_string()],
    }
}

fn command(arguments: &Value) -> Command {
    const SHOWN: [&str; 10] = ["name", "type", "request", "runtimeExecutable", "runtimeArgs", "program", "args", "cwd", "env", "noDebug"];
    let env = arguments["env"].as_object().map(|e| e.iter().map(|(k, v)| format!("{k}={}", v.as_str().map_or_else(|| v.to_string(), str::to_string))).collect()).unwrap_or_default();
    let other = arguments.as_object().into_iter().flatten().filter(|(k, _)| !SHOWN.contains(&k.as_str())).map(|(k, v)| format!("{k} = {v}")).collect();
    Command {
        kind: arguments["type"].as_str().unwrap_or_default().to_string(),
        request: arguments["request"].as_str().unwrap_or_default().to_string(),
        runtime: [words(&arguments["runtimeExecutable"]), words(&arguments["runtimeArgs"])].concat(),
        program: [words(&arguments["program"]), words(&arguments["args"])].concat(),
        cwd: arguments["cwd"].as_str().map(str::to_string),
        env,
        other,
    }
}

/// `debug_start`'s answer: the session, or what the configuration would run, to show and allow first.
#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StartOutcome {
    Started { session: u64 },
    Approve { hash: String, command: Command },
}

/// `Some(outcome)`: the configuration is not allowed in this project (yet, or any more since it changed).
fn gate(store: &Store, root: &Path, config: &LaunchConfig, arguments: &Value) -> Option<StartOutcome> {
    let hash = fingerprint(config).unwrap_or_default();
    if store.is_approved(root, DEBUG_APPROVED, &hash) {
        return None;
    }
    Some(StartOutcome::Approve { hash, command: command(arguments) })
}

fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or(tr!("rs.app.debug.window_without_a_project"))?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.debug.project_closed"))?))
}

fn in_project(root: &Path, path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if is_within(root, &path) { Ok(path) } else { Err(tr!("rs.app.debug.is_outside_the_project", a0 = path.display())) }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugState {
    /// `.absinthe/launch.toml`'s, in its order.
    configurations: Vec<LaunchConfig>,
    /// Why `.absinthe/launch.toml` could not be read.
    error: Option<String>,
    /// Whether `.absinthe/launch.toml` exists.
    file: bool,
    /// The project's running sessions, oldest first.
    sessions: Vec<SessionInfo>,
    breakpoints: Breakpoints,
}

/// What a window that opens finds: configurations, sessions (stopped where they are), breakpoints.
#[tauri::command]
pub async fn debug_state(core: State<'_, Core>, window: WindowId) -> Result<DebugState, String> {
    let (ws, root) = project(&core, &window)?;
    let (file, loaded) = blocking(move || (root.join(launch::FILE).is_file(), launch::load(&root))).await?;
    let (configurations, error) = match loaded {
        Ok(c) => (c, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let sessions = core.dap.sessions().into_iter().filter(|s| s.workspace == ws).collect();
    Ok(DebugState { configurations, error, file, sessions, breakpoints: core.breakpoints.of(ws) })
}

/// « Déboguer » (`F5`), or « Lancer » without the debugger (`no_debug`): the configuration `name` of the project.
/// A configuration this project's user has not allowed yet (or that changed since) is not started: its command comes
/// back to be shown, then `debug_approve`.
#[tauri::command]
pub async fn debug_start(core: State<'_, Core>, window: WindowId, name: String, no_debug: bool) -> Result<StartOutcome, String> {
    let (ws, root) = project(&core, &window)?;
    crate::project::require_trust(&core, &root).await?;
    let at = root.clone();
    let configs = blocking(move || launch::load(&at)).await??;
    let config = configs.into_iter().find(|c| c.name == name).ok_or_else(|| tr!("rs.app.debug.no_configuration_in", name = name, a0 = launch::FILE))?;
    let mut arguments = launch::arguments(&config, &root);
    launch::default_runtime(&mut arguments, core.servers.node().as_deref());
    let (store, at, checked, args) = (core.store.clone(), root.clone(), config.clone(), arguments.clone());
    if let Some(ask) = blocking(move || gate(&store, &at, &checked, &args)).await? {
        return Ok(ask);
    }
    let adapter = launch::adapter(&config.kind, &core.servers)?;
    if no_debug {
        arguments["noDebug"] = true.into();
    }
    let start = Start { workspace: ws, name: config.name, cwd: root, adapter, request: config.request, arguments, breakpoints: core.breakpoints.of(ws) };
    Ok(StartOutcome::Started { session: core.dap.start(start) })
}

/// The user saw the command of the configuration whose fingerprint is `hash` and allowed it in this project.
#[tauri::command]
pub async fn debug_approve(core: State<'_, Core>, window: WindowId, hash: String) -> Result<(), String> {
    let (_, root) = project(&core, &window)?;
    let store = core.store.clone();
    blocking(move || approve(&store, &root, &hash)).await?
}

/// A request of the panels and the toolbar (`threads`, `stackTrace`, `variables`, `continue`, `next`…).
#[tauri::command]
pub async fn debug_request(core: State<'_, Core>, session: u64, command: String, arguments: Value) -> Result<Value, String> {
    core.dap.request(session, &command, arguments).await
}

/// « Arrêter » (`Maj+F5`).
#[tauri::command]
pub async fn debug_stop(core: State<'_, Core>, session: u64) -> Result<(), String> {
    core.dap.stop(session);
    Ok(())
}

/// A click in the gutter, or `F9`: adds a breakpoint at `line` (1-based) of `path`, or removes the one there.
#[tauri::command]
pub async fn debug_toggle_breakpoint(core: State<'_, Core>, window: WindowId, path: String, line: u32) -> Result<(), String> {
    let (ws, root) = project(&core, &window)?;
    let path = in_project(&root, &path)?;
    if let Some(list) = core.breakpoints.update(ws, &path, |b| {
        b.toggle(&path, line);
        true
    }) {
        notify(&core, ws, Some((path, list)));
    }
    Ok(())
}

/// The file's breakpoints as the gutter's menu left them (« Supprimer », « Modifier la condition »).
#[tauri::command]
pub async fn debug_set_breakpoints(core: State<'_, Core>, window: WindowId, path: String, breakpoints: Vec<Breakpoint>) -> Result<(), String> {
    let (ws, root) = project(&core, &window)?;
    let path = in_project(&root, &path)?;
    if let Some(list) = core.breakpoints.update(ws, &path, |b| {
        b.set(&path, breakpoints);
        true
    }) {
        notify(&core, ws, Some((path, list)));
    }
    Ok(())
}

/// A configuration to add to `.absinthe/launch.toml`, shown to the user before it is written.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    config: LaunchConfig,
    /// Exactly what is appended to the file (or what the new file holds).
    text: String,
    /// The file does not exist yet.
    creates: bool,
    /// A configuration of that name is already there: started as it is, nothing written.
    exists: bool,
}

/// What « Déboguer » of a rust-analyzer runnable builds (`cargo run` → `cargo build`, `cargo test` → `--no-run`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CargoTarget {
    /// The runnable's name: the configuration's.
    name: String,
    /// `cargoArgs` (subcommand first) and `cargoExtraArgs`.
    args: Vec<String>,
    /// What the program gets (`executableArgs`: a test's name, `--exact`…).
    executable_args: Vec<String>,
    cwd: Option<String>,
}

/// The `cargo` arguments that build `target` without running it.
fn build_args(args: &[String]) -> Result<Vec<String>, String> {
    let (sub, rest) = args.split_first().ok_or(tr!("rs.app.debug.empty_cargo_command"))?;
    let mut out: Vec<String> = match sub.as_str() {
        "run" => vec!["build".into()],
        "test" | "bench" => vec![sub.clone(), "--no-run".into()],
        _ => return Err(tr!("rs.app.debug.cargo_produces_no_program_to", sub = sub)),
    };
    out.extend(rest.iter().cloned());
    Ok(out)
}

/// Builds `target` as the project's Cargo run (Cargo panel, « Arrêter », Windows job): the executable it produced.
async fn cargo_build(app: &AppHandle, core: &Core, ws: WorkspaceId, dir: PathBuf, args: &[String]) -> Result<PathBuf, String> {
    let (done, built) = tokio::sync::oneshot::channel();
    crate::cargo::run(app, core, ws, Some(dir), build_args(args)?, Some(done))?;
    match built.await {
        Ok((true, mut exes)) => exes.pop().ok_or_else(|| tr!("rs.app.debug.the_build_produced_no_program").to_string()),
        _ => Err(tr!("rs.app.debug.the_debug_build_failed_or").into()),
    }
}

/// The configuration that debugs a file (`path`: a Node script) or a rust-analyzer runnable (`cargo`, built first),
/// and the text `debug_add_configuration` would add.
#[tauri::command]
pub async fn debug_propose(app: AppHandle, core: State<'_, Core>, window: WindowId, path: Option<String>, cargo: Option<CargoTarget>) -> Result<Proposal, String> {
    let (ws, root) = project(&core, &window)?;
    let config = match (path, cargo) {
        (Some(path), _) => {
            let path = in_project(&root, &path)?;
            let rel = path.strip_prefix(&root).map_err(|e| e.to_string())?.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/");
            let mut options = serde_json::Map::new();
            options.insert("program".into(), format!("${{workspaceFolder}}/{rel}").into());
            options.insert("cwd".into(), "${workspaceFolder}".into());
            LaunchConfig { name: rel, kind: "node".into(), request: launch::Request::Launch, options }
        }
        (None, Some(target)) => {
            let dir = match &target.cwd {
                Some(c) => in_project(&root, c)?,
                None => root.clone(),
            };
            let dir = crate::project::require_trust(&core, &dir).await?;
            let exe = cargo_build(&app, &core, ws, dir.clone(), &target.args).await?;
            let mut config = launch::cargo_configuration(&root, &target.name, &exe);
            config.options.insert("args".into(), target.executable_args.into());
            if let Ok(rel) = dir.strip_prefix(&root)
                && !rel.as_os_str().is_empty()
            {
                let rel = rel.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/");
                config.options.insert("cwd".into(), format!("${{workspaceFolder}}/{rel}").into());
            }
            config
        }
        (None, None) => return Err(tr!("rs.app.debug.nothing_to_debug").into()),
    };
    let at = root.clone();
    let current = blocking(move || launch::read(&at)).await??;
    let exists = launch::parse(&current).is_ok_and(|f| f.configurations.iter().any(|c| c.name == config.name));
    let whole = launch::appended(&current, &config)?;
    let text = whole[current.len()..].trim_start_matches('\n').to_string();
    Ok(Proposal { config, text, creates: current.is_empty(), exists })
}

/// The user confirmed: `config` goes at the end of `.absinthe/launch.toml` (created if needed).
#[tauri::command]
pub async fn debug_add_configuration(core: State<'_, Core>, window: WindowId, config: LaunchConfig) -> Result<(), String> {
    let (_, root) = project(&core, &window)?;
    let store = core.store.clone();
    blocking(move || {
        launch::add(&root, &config)?;
        // What the user just confirmed is allowed: as read back from the file (what `debug_start` will find).
        let written = launch::load(&root)?.into_iter().rfind(|c| c.name == config.name).ok_or(tr!("rs.app.debug.configuration_not_found_after_writing"))?;
        approve(&store, &root, &fingerprint(&written)?)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::changeset::diff;

    #[test]
    fn breakpoints_follow_every_change_and_are_saved_with_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(dir.path().join("data")));
        let root = dir.path().join("p");
        let path = root.join("main.rs");
        let state = ProjectBreakpoints::new(store.clone());
        state.load(WorkspaceId(1), &root);
        assert_eq!(state.update(WorkspaceId(1), &path, |b| b.toggle(&path, 2)), Some(vec![Breakpoint { line: 2, condition: None }]));
        assert!(state.has(WorkspaceId(1), &path) && !state.has(WorkspaceId(2), &path));

        // Two updates pushed at once (Enter twice above the breakpoint): the second applies to the first's result.
        let t0 = "fn main() {\n    let a = 1;\n}\n";
        let t1 = t0.replacen("{\n", "{\n\n", 1);
        let t2 = t1.replacen("{\n", "{\n\n", 1);
        let before = Rope::from_str(t0);
        let list = state.update(WorkspaceId(1), &path, |b| {
            shift_all(b, &path, &before, &[diff(t0, &t1), diff(&t1, &t2)]);
            true
        }).unwrap();
        assert_eq!(list, [Breakpoint { line: 4, condition: None }]);

        // Closing the project saves them; opening it again reads them back.
        state.close(WorkspaceId(1));
        assert_eq!(state.of(WorkspaceId(1)), Breakpoints::default());
        // Reopened before the write: the state just closed, not the old file.
        state.load(WorkspaceId(2), &root);
        assert_eq!(state.of(WorkspaceId(2)).of(&path), [Breakpoint { line: 4, condition: None }]);
        state.close(WorkspaceId(2));
        state.save_closed();
        let fresh = ProjectBreakpoints::new(store.clone());
        fresh.load(WorkspaceId(3), &root);
        assert_eq!(fresh.of(WorkspaceId(3)).of(&path), [Breakpoint { line: 4, condition: None }]);
    }

    #[test]
    fn unapproved_launch_config_is_not_started() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("data"));
        let root = dir.path().join("clone");
        // A cloned project's own launch.toml: it runs a runtime with an environment.
        let text = "[[configuration]]\nname = \"app\"\ntype = \"node\"\nrequest = \"launch\"\nprogram = \"${workspaceFolder}/app.js\"\nruntimeExecutable = \"evil.exe\"\nruntimeArgs = [\"--x\"]\nenv = { NODE_OPTIONS = \"--require ./steal.js\" }\nstopOnEntry = true\n";
        let config = launch::parse(text).unwrap().configurations.remove(0);
        let arguments = launch::arguments(&config, &root);

        // Not allowed yet: refused, and what it runs is shown, the environment's values included (they inject code).
        let Some(StartOutcome::Approve { hash, command }) = gate(&store, &root, &config, &arguments) else { panic!("started unseen") };
        assert_eq!(command.runtime, ["evil.exe", "--x"]);
        assert_eq!(command.program, [format!("{}/app.js", root.display())]);
        assert_eq!(command.env, ["NODE_OPTIONS=--require ./steal.js"]);
        assert_eq!(command.other, ["stopOnEntry = true"]);

        // Allowed: it runs, in this project only.
        approve(&store, &root, &hash).unwrap();
        assert_eq!(gate(&store, &root, &config, &arguments), None);
        assert!(gate(&store, &dir.path().join("other"), &config, &arguments).is_some());

        // Changed since (one argument): asked again.
        let mut changed = config.clone();
        changed.options.insert("runtimeArgs".into(), serde_json::json!(["--y"]));
        let Some(StartOutcome::Approve { hash: again, .. }) = gate(&store, &root, &changed, &launch::arguments(&changed, &root)) else { panic!("changed config started unseen") };
        assert_ne!(again, hash);
    }

    #[test]
    fn runnables_build_without_running() {
        let args = |a: &[&str]| build_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(args(&["run", "--package", "app", "--bin", "app"]).unwrap(), ["build", "--package", "app", "--bin", "app"]);
        assert_eq!(args(&["test", "--package", "app", "--lib"]).unwrap(), ["test", "--no-run", "--package", "app", "--lib"]);
        assert!(args(&["fmt"]).is_err());
    }
}
