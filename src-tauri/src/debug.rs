//! Debugging for the windows (conception §9): the project's breakpoints (kept by the core, saved with the project's
//! state, moved with the text of every change the core accepts), `.absinthe/launch.toml`, and the sessions of
//! `absinthe_dap::Dap`, which outlive the windows.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::changeset::{apply, Rope};
use absinthe_core::document::Document;
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::persist::Store;
use absinthe_core::project::is_within;
use absinthe_dap::breakpoints::STATE;
use absinthe_dap::launch::{self, LaunchConfig};
use absinthe_dap::{Breakpoint, Breakpoints, SessionInfo, Start};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use crate::state::Core;

/// Each open project's breakpoints. Lock order: `Core::app`, then this.
pub struct ProjectBreakpoints {
    projects: Mutex<HashMap<WorkspaceId, (PathBuf, Breakpoints)>>,
    /// Projects with a save already scheduled (a burst of Enter keys writes once).
    pending: Mutex<HashSet<WorkspaceId>>,
    /// Held from reading the state to writing it: an older state never lands after a newer one.
    saving: Mutex<()>,
    store: Arc<Store>,
}

impl ProjectBreakpoints {
    pub fn new(store: Arc<Store>) -> Arc<Self> {
        Arc::new(Self { projects: Mutex::default(), pending: Mutex::default(), saving: Mutex::default(), store })
    }

    /// The project opened: its saved breakpoints (blocking: reads the disk).
    pub fn load(&self, ws: WorkspaceId, root: &Path) {
        let saved = self.store.load_project::<Breakpoints>(root, STATE).unwrap_or_default();
        self.projects.lock().unwrap().insert(ws, (root.to_path_buf(), saved));
    }

    /// The project closed: saved now (blocking), then forgotten.
    pub fn close(&self, ws: WorkspaceId) {
        let _one = self.saving.lock().unwrap();
        if let Some((root, b)) = self.projects.lock().unwrap().remove(&ws) {
            let _ = self.store.save_project(&root, STATE, &b);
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

/// The file's breakpoints changed: running sessions, the project's windows (gutters) and the saved state learn it.
fn changed_list(core: &Core, ws: WorkspaceId, path: &Path, list: Vec<Breakpoint>) {
    core.dap.set_breakpoints(ws, path, &list);
    core.sink.to_all(CoreEvent::DebugBreakpoints { workspace: ws, path: path.display().to_string(), breakpoints: serde_json::to_value(&list).unwrap_or_default() });
    core.breakpoints.schedule_save(ws);
}

/// Before a document of `ws` changes: its text, when it has breakpoints (they will follow the change).
pub fn before(core: &Core, ws: WorkspaceId, d: &Document) -> Option<Rope> {
    core.breakpoints.has(ws, &d.path).then(|| d.rope().clone())
}

/// After the core accepted changes to `d` (since version `since`; `before`: its text then): its breakpoints follow.
/// Called under the `app` lock, like `lsp::changed`.
pub fn changed(core: &Core, ws: WorkspaceId, d: &Document, before: Option<Rope>, since: u64) {
    let Some(before) = before else { return };
    let changes: Vec<Value> = d.pull(since).unwrap_or_default().into_iter().map(|u| u.changes).collect();
    let old = core.breakpoints.of(ws).of(&d.path).to_vec();
    if let Some(list) = core.breakpoints.update(ws, &d.path, |b| {
        shift_all(b, &d.path, &before, &changes);
        b.of(&d.path) != old.as_slice()
    }) {
        changed_list(core, ws, &d.path, list);
    }
}

fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or("fenêtre sans projet")?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or("projet fermé")?))
}

fn in_project(root: &Path, path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if is_within(root, &path) { Ok(path) } else { Err(format!("{} est hors du projet", path.display())) }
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
    let file = root.join(launch::FILE).is_file();
    let (configurations, error) = match blocking(move || launch::load(&root)).await? {
        Ok(c) => (c, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let sessions = core.dap.sessions().into_iter().filter(|s| s.workspace == ws).collect();
    Ok(DebugState { configurations, error, file, sessions, breakpoints: core.breakpoints.of(ws) })
}

/// « Déboguer » (`F5`), or « Lancer » without the debugger (`no_debug`): the configuration `name` of the project.
#[tauri::command]
pub async fn debug_start(core: State<'_, Core>, window: WindowId, name: String, no_debug: bool) -> Result<u64, String> {
    let (ws, root) = project(&core, &window)?;
    let at = root.clone();
    let configs = blocking(move || launch::load(&at)).await??;
    let config = configs.into_iter().find(|c| c.name == name).ok_or_else(|| format!("Aucune configuration « {name} » dans {}.", launch::FILE))?;
    let adapter = launch::adapter(&config.kind, &core.servers)?;
    let mut arguments = launch::arguments(&config, &root);
    launch::default_runtime(&mut arguments, core.servers.node().as_deref());
    if no_debug {
        arguments["noDebug"] = true.into();
    }
    let start = Start { workspace: ws, name: config.name, cwd: root, adapter, request: config.request, arguments, breakpoints: core.breakpoints.of(ws) };
    Ok(core.dap.start(start))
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
        changed_list(&core, ws, &path, list);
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
        changed_list(&core, ws, &path, list);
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

/// The `cargo` arguments that build `target` without running it, with JSON messages.
fn build_args(args: &[String]) -> Result<Vec<String>, String> {
    let (sub, rest) = args.split_first().ok_or("commande Cargo vide")?;
    let mut out: Vec<String> = match sub.as_str() {
        "run" => vec!["build".into()],
        "test" | "bench" => vec![sub.clone(), "--no-run".into()],
        _ => return Err(format!("« cargo {sub} » ne produit pas de programme à déboguer.")),
    };
    out.extend(rest.iter().cloned());
    out.push("--message-format=json".into());
    Ok(out)
}

/// Builds `target` (blocking the caller until cargo ends): the executable it produced, or the compiler's errors.
async fn cargo_build(dir: &Path, args: &[String]) -> Result<PathBuf, String> {
    let mut cargo = tokio::process::Command::new("cargo");
    cargo.args(build_args(args)?).current_dir(dir).env("RUSTUP_AUTO_INSTALL", "0").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cargo.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = cargo.output().await.map_err(|e| format!("cargo n'a pas pu démarrer : {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if out.status.success()
        && let Some((_, exe)) = launch::cargo_executables(&stdout).pop()
    {
        return Ok(exe);
    }
    let errors: Vec<String> = stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["reason"] == "compiler-message" && v["message"]["level"] == "error")
        .filter_map(|v| v["message"]["rendered"].as_str().map(str::to_string))
        .take(3)
        .collect();
    let detail = if errors.is_empty() { String::from_utf8_lossy(&out.stderr).lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n") } else { errors.join("\n") };
    Err(format!("La compilation pour le débogage a échoué.\n{detail}"))
}

/// The configuration that debugs a file (`path`: a Node script) or a rust-analyzer runnable (`cargo`, built first),
/// and the text `debug_add_configuration` would add.
#[tauri::command]
pub async fn debug_propose(core: State<'_, Core>, window: WindowId, path: Option<String>, cargo: Option<CargoTarget>) -> Result<Proposal, String> {
    let (_, root) = project(&core, &window)?;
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
            let exe = cargo_build(&dir, &target.args).await?;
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
        (None, None) => return Err("rien à déboguer".into()),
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
    blocking(move || launch::add(&root, &config)).await?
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
        state.load(WorkspaceId(3), &root);
        assert_eq!(state.of(WorkspaceId(3)).of(&path), [Breakpoint { line: 4, condition: None }]);
    }

    #[test]
    fn runnables_build_without_running() {
        let args = |a: &[&str]| build_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(args(&["run", "--package", "app", "--bin", "app"]).unwrap(), ["build", "--package", "app", "--bin", "app", "--message-format=json"]);
        assert_eq!(args(&["test", "--package", "app", "--lib"]).unwrap(), ["test", "--no-run", "--package", "app", "--lib", "--message-format=json"]);
        assert!(args(&["fmt"]).is_err());
    }
}
