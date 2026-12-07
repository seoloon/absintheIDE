//! « Cargo » (design §2c): `build`, `check` and `clippy` run by the core through pipes, their JSON messages turned
//! into diagnostics (« Problèmes », source `cargo@<dossier>`, replaced at each run) and their coloured text into the
//! project's Cargo panels; `run`, `test`, `bench` and `fmt` are typed in a terminal, like the user would.
//! A run never outlives its project or the app: `stop_project` / `stop_all`, and on Windows a job object that ends
//! the whole tree when the app goes, even if it crashes.
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use absinthe_core::events::{CargoRun, CoreEvent};
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_lsp::cargo::{parse_line, to_lsp, CargoMessage, CARGO};
use absinthe_lsp::config::shell_quote;
use absinthe_lsp::uri::path_to_uri;
use serde::Serialize;
use serde_json::Value;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;

use crate::state::Core;

/// Like a language server's log (« Sortie »).
const OUTPUT_CAP: usize = 256 * 1024;
/// Run by the core (pipes, diagnostics); the others go to a terminal.
const PIPED: [&str; 3] = ["build", "check", "clippy"];
const IN_TERMINAL: [&str; 4] = ["run", "test", "bench", "fmt"];
/// How long a stopped run gets to end before the app goes on (closing a project, quitting).
const STOP_GRACE: Duration = Duration::from_secs(10);
fn already_running() -> &'static str {
    tr!("rs.app.cargo.a_cargo_command_is_already")
}

struct Job {
    run: CargoRun,
    output: String,
    /// From the start of the run to its `finish`, also while « Arrêter » ends it: one run at a time.
    running: bool,
    /// « Arrêter » (taken when sent).
    stop: Option<oneshot::Sender<()>>,
    /// The task that reads the run: awaited once stopped, so its tree is gone before the app moves on.
    task: Option<JoinHandle<()>>,
    /// Its diagnostics' key (`cargo@<dossier>`), cleared when the project closes.
    source: Option<String>,
}

/// Each project's latest Cargo run.
#[derive(Default)]
pub struct CargoJobs(Mutex<HashMap<WorkspaceId, Job>>);

pub(crate) fn push_capped(log: &mut String, text: &str) {
    log.push_str(text);
    if log.len() > OUTPUT_CAP {
        let mut cut = log.len() - OUTPUT_CAP;
        while !log.is_char_boundary(cut) {
            cut += 1;
        }
        log.drain(..cut);
    }
}

/// Where Cargo runs: the project root when it has a `Cargo.toml`, else the first folder just under it that has one
/// (`src-tauri` of a Tauri app).
fn cargo_dir(root: &Path) -> Option<PathBuf> {
    if root.join("Cargo.toml").is_file() {
        return Some(root.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).filter(|p| p.join("Cargo.toml").is_file()).collect();
    dirs.sort();
    dirs.into_iter().next()
}

/// rustc names files from the workspace root, which may be above `dir`: the first ancestor where the file exists.
async fn locate(dir: &Path, file: &str) -> Option<PathBuf> {
    for p in dir.ancestors().map(|a| a.join(file)) {
        if tokio::fs::metadata(&p).await.is_ok_and(|m| m.is_file()) {
            return Some(p);
        }
    }
    None
}

/// `cargo_dir` off the async threads (it lists the project root).
async fn find_cargo_dir(root: PathBuf) -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(move || cargo_dir(&root)).await.map_err(|e| e.to_string())
}

/// The line typed in the terminal: `cargo` and each argument quoted for its shell (a control character is refused).
fn command_line(args: &[String]) -> Result<String, String> {
    let quoted = args.iter().map(|a| shell_quote(a)).collect::<Result<Vec<_>, _>>()?;
    Ok(std::iter::once("cargo".to_string()).chain(quoted).collect::<Vec<_>>().join(" "))
}

/// The line `cargo_terminal` types: a known subcommand, and only in a trusted project (restricted mode). `cargo fmt`
/// too: the project's `.cargo/config.toml` can alias it, its `rust-toolchain.toml` can name the cargo that runs.
fn terminal_line(args: &[String], trusted: bool) -> Result<String, String> {
    if !args.first().is_some_and(|a| IN_TERMINAL.contains(&a.as_str())) {
        return Err(tr!("rs.app.cargo.cargo_command_refused", a0 = args.join(" ")));
    }
    if !trusted {
        return Err(absinthe_core::trust::restricted_reason().into());
    }
    command_line(args)
}

/// Output of run `id` (dropped if the project has moved on to another run).
fn emit_output(core: &Core, ws: WorkspaceId, id: u64, text: &str) {
    {
        let mut jobs = core.cargo.0.lock().unwrap();
        let Some(job) = jobs.get_mut(&ws).filter(|j| j.run.id == id) else { return };
        push_capped(&mut job.output, text);
    }
    core.sink.to_all(CoreEvent::CargoOutput { workspace: ws, text: text.to_string() });
}

fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or(tr!("rs.app.cargo.window_without_a_project"))?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.cargo.project_closed"))?))
}

/// `cargo <command>` for `window`'s project (« Build » `Ctrl+F9`, « Clippy »): one run at a time per project.
#[tauri::command]
pub async fn cargo_run(app: AppHandle, core: State<'_, Core>, window: WindowId, command: String) -> Result<(), String> {
    if !PIPED.contains(&command.as_str()) {
        return Err(tr!("rs.app.cargo.unknown_cargo_command", command = command));
    }
    let (ws, root) = project(&core, &window)?;
    crate::project::require_trust(&core, &root).await?;
    let dir = match find_cargo_dir(root).await? {
        Some(d) => Some(crate::project::require_trust(&core, &d).await?),
        None => None,
    };
    run(&app, &core, ws, dir, vec![command], None)
}

/// How a run ended: whether it succeeded, and the executables it built (`cargo build`, `cargo test --no-run`).
pub type Built = (bool, Vec<PathBuf>);

/// `cargo <args>` in `dir` (`None`: the project has no `Cargo.toml`), as the project's one Cargo run: piped, its
/// output in the Cargo panels, its diagnostics in « Problèmes », stopped by « Arrêter » or with the project or the
/// app (Windows job). `done` learns how it ended (dropped if it could not start).
pub fn run(app: &AppHandle, core: &Core, ws: WorkspaceId, dir: Option<PathBuf>, args: Vec<String>, done: Option<oneshot::Sender<Built>>) -> Result<(), String> {
    let command = args.join(" ");
    let (stop_tx, stop_rx) = oneshot::channel();
    let run = {
        let mut jobs = core.cargo.0.lock().unwrap();
        if jobs.get(&ws).is_some_and(|j| j.running) {
            return Err(already_running().into());
        }
        let id = jobs.get(&ws).map_or(1, |j| j.run.id + 1);
        let run = CargoRun { id, command: format!("cargo {command}"), success: None, errors: 0, warnings: 0 };
        jobs.insert(ws, Job { run: run.clone(), output: String::new(), running: true, stop: Some(stop_tx), task: None, source: None });
        run
    };
    let id = run.id;
    core.sink.to_all(CoreEvent::CargoRun { workspace: ws, run });
    // From here on, a failure is the run's: shown in the Cargo panels.
    let fail = |why: String| {
        emit_output(core, ws, id, &format!("{why}\n"));
        finish(core, ws, id, false);
        Ok(())
    };
    let Some(dir) = dir else { return fail(tr!("rs.app.cargo.no_cargo_toml_in_the").into()) };
    let source = format!("{CARGO}{}", dir.display());
    core.lsp.clear_diagnostics(&source);
    emit_output(core, ws, id, &format!("\x1b[1m> cargo {command}\x1b[0m  \x1b[2m{}\x1b[0m\n", dir.display()));
    let mut cargo = tokio::process::Command::new("cargo");
    cargo
        .args(&args)
        .arg("--message-format=json-diagnostic-rendered-ansi")
        .current_dir(&dir)
        .env("CARGO_TERM_COLOR", "always")
        // Its progress bar rewrites a line sized for 80 columns: garbled in a narrower panel, and not in the design.
        .env("CARGO_TERM_PROGRESS_WHEN", "never")
        // rustup would otherwise install the toolchain of the project's rust-toolchain.toml, unasked.
        .env("RUSTUP_AUTO_INSTALL", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cargo.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let child = match cargo.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return fail(tr!("rs.app.cargo.cargo_was_not_found_the").into()),
        Err(e) => return fail(tr!("rs.app.cargo.cargo_could_not_start", e = e)),
    };
    let tree = Tree::of(child);
    let task = tauri::async_runtime::spawn(watch(app.clone(), ws, id, dir, source.clone(), tree, stop_rx, done));
    if let Some(job) = core.cargo.0.lock().unwrap().get_mut(&ws).filter(|j| j.run.id == id) {
        job.task = Some(task);
        job.source = Some(source);
    }
    Ok(())
}

/// Cargo and the compilers it starts.
struct Tree {
    child: tokio::process::Child,
    /// Windows: a job object holding the tree. Closing it (also when the app exits or crashes) ends every process
    /// in it; `None` if it could not be set up (then `taskkill /T` ends the tree on « Arrêter »).
    #[cfg(windows)]
    job: Option<absinthe_core::process::KillOnClose>,
}

impl Tree {
    fn of(child: tokio::process::Child) -> Self {
        #[cfg(windows)]
        {
            // shortcut: assigned just after the spawn; a compiler cargo started in between (it reads its manifests
            // first, tens of ms) would be outside the job, still reached by `taskkill /T`. Spawn suspended to close it.
            let job = absinthe_core::process::hold(&child);
            Tree { child, job }
        }
        #[cfg(not(windows))]
        Tree { child }
    }

    /// Ends the whole tree (on Windows the compilers would outlive cargo).
    async fn kill(&mut self) {
        #[cfg(windows)]
        {
            if let Some(job) = &self.job {
                job.terminate();
            }
            if let Some(pid) = self.child.id() {
                let mut kill = tokio::process::Command::new("taskkill");
                kill.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000);
                let _ = kill.status().await;
            }
        }
        // shortcut: elsewhere only cargo is killed, its rustc finish their unit; use a process group (`process_group(0)`
        // + `killpg`) when macOS is checked (Phase 2 review, Minor 7).
        let _ = self.child.kill().await;
    }
}

/// Reads the run's output until cargo exits (or « Arrêter »), then reports how it ended.
#[allow(clippy::too_many_arguments)]
async fn watch(app: AppHandle, ws: WorkspaceId, id: u64, dir: PathBuf, source: String, mut tree: Tree, mut stop: oneshot::Receiver<()>, done: Option<oneshot::Sender<Built>>) {
    let core = app.state::<Core>();
    let (Some(out), Some(err)) = (tree.child.stdout.take(), tree.child.stderr.take()) else { return };
    let (mut out, mut err) = (BufReader::new(out).lines(), BufReader::new(err).lines());
    let (mut out_open, mut err_open) = (true, true);
    // This run's diagnostics by file (published whole at each new one), and the files' text (columns → UTF-16).
    let mut found: HashMap<String, Vec<Value>> = HashMap::new();
    let mut texts: HashMap<PathBuf, String> = HashMap::new();
    let mut finished = None;
    let mut stopped = false;
    let mut built = Vec::new();
    while out_open || err_open {
        tokio::select! {
            line = out.next_line(), if out_open => match line {
                Ok(Some(line)) => match parse_line(&line) {
                    Some(CargoMessage::Compiler { rendered, located }) => {
                        if let Some(r) = rendered {
                            emit_output(&core, ws, id, &r);
                        }
                        let Some((span, d)) = located else { continue };
                        let Some(path) = locate(&dir, &span.file).await else { continue };
                        if !texts.contains_key(&path) {
                            let text = core.fs.read(&path).await.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                            texts.insert(path.clone(), text);
                        }
                        let lsp = to_lsp(&span, &d, &texts[&path]);
                        count(&core, ws, id, lsp["severity"].as_u64());
                        let uri = path_to_uri(&path);
                        let list = found.entry(uri.clone()).or_default();
                        list.push(lsp);
                        core.lsp.publish_diagnostics(&source, &uri, Value::Array(list.clone()));
                    }
                    Some(CargoMessage::Finished { success }) => finished = Some(success),
                    Some(CargoMessage::Executable { path, .. }) => built.push(PathBuf::from(path)),
                    None => {}
                },
                _ => out_open = false,
            },
            line = err.next_line(), if err_open => match line {
                Ok(Some(line)) => emit_output(&core, ws, id, &format!("{line}\n")),
                _ => err_open = false,
            },
            _ = &mut stop, if !stopped => {
                stopped = true;
                tree.kill().await;
            }
        }
    }
    let status = tree.child.wait().await;
    if stopped {
        emit_output(&core, ws, id, tr!("rs.app.cargo.stopped"));
    }
    let success = !stopped && finished.unwrap_or_else(|| status.is_ok_and(|s| s.success()));
    finish(&core, ws, id, success);
    if let Some(done) = done {
        let _ = done.send((success, built));
    }
}

fn count(core: &Core, ws: WorkspaceId, id: u64, severity: Option<u64>) {
    if let Some(job) = core.cargo.0.lock().unwrap().get_mut(&ws).filter(|j| j.run.id == id) {
        match severity {
            Some(1) => job.run.errors += 1,
            Some(2) => job.run.warnings += 1,
            _ => {}
        }
    }
}

/// Emitted after the lock: a next run may start in between, windows drop an older run's event (`CargoPanel`).
fn finish(core: &Core, ws: WorkspaceId, id: u64, success: bool) {
    let run = {
        let mut jobs = core.cargo.0.lock().unwrap();
        let Some(job) = jobs.get_mut(&ws).filter(|j| j.run.id == id) else { return };
        job.running = false;
        job.stop = None;
        job.run.success = Some(success);
        job.run.clone()
    };
    core.sink.to_all(CoreEvent::CargoRun { workspace: ws, run });
}

/// Asks the project's run to stop; its task, to await (it ends once the tree is gone).
fn request_stop(core: &Core, ws: WorkspaceId) -> Option<JoinHandle<()>> {
    let mut jobs = core.cargo.0.lock().unwrap();
    let job = jobs.get_mut(&ws).filter(|j| j.running)?;
    if let Some(stop) = job.stop.take() {
        let _ = stop.send(());
    }
    job.task.take()
}

/// The project closed: its run is ended (awaited, at most 10 s) and forgotten, with its diagnostics.
pub async fn stop_project(app: AppHandle, ws: WorkspaceId) {
    let core = app.state::<Core>();
    if let Some(task) = request_stop(&core, ws) {
        let _ = tokio::time::timeout(STOP_GRACE, task).await;
    }
    let source = core.cargo.0.lock().unwrap().remove(&ws).and_then(|j| j.source);
    if let Some(source) = source {
        core.lsp.clear_diagnostics(&source);
    }
}

/// Quitting: every running Cargo command is ended, the trees gone before the app exits (at most 10 s).
pub async fn stop_all(app: &AppHandle) {
    let core = app.state::<Core>();
    let wss: Vec<WorkspaceId> = core.cargo.0.lock().unwrap().keys().copied().collect();
    let tasks: Vec<_> = wss.into_iter().filter_map(|ws| request_stop(&core, ws)).collect();
    for task in tasks {
        let _ = tokio::time::timeout(STOP_GRACE, task).await;
    }
}

/// The command of the project's running Cargo run, for the close confirmation (« en cours »).
pub fn running(core: &Core, ws: WorkspaceId) -> Option<String> {
    core.cargo.0.lock().unwrap().get(&ws).filter(|j| j.running).map(|j| j.run.command.clone())
}

/// « Arrêter »: ends the project's running Cargo command (and the compilers it started). The run stays « running »
/// until its task has seen the tree end, so a new one cannot mix with its last lines.
#[tauri::command]
pub async fn cargo_stop(core: State<'_, Core>, window: WindowId) -> Result<(), String> {
    let (ws, _) = project(&core, &window)?;
    let mut jobs = core.cargo.0.lock().unwrap();
    if let Some(stop) = jobs.get_mut(&ws).and_then(|j| j.stop.take()) {
        let _ = stop.send(());
    }
    Ok(())
}

#[derive(Serialize)]
pub struct CargoState {
    run: CargoRun,
    output: String,
}

/// The project's latest run and its output so far (a panel's initial state; then `cargoRun` / `cargoOutput` events).
#[tauri::command]
pub async fn cargo_state(core: State<'_, Core>, window: WindowId) -> Result<Option<CargoState>, String> {
    let (ws, _) = project(&core, &window)?;
    Ok(core.cargo.0.lock().unwrap().get(&ws).map(|j| CargoState { run: j.run.clone(), output: j.output.clone() }))
}

/// `cargo run | test | bench | fmt …` typed in a new terminal of `window`, in `cwd` (a folder of the project; default:
/// where Cargo runs). `args` come from the toolbar or rust-analyzer's runnables: each one quoted for the shell, and
/// refused if it holds a control character (the line is typed as keystrokes).
#[tauri::command]
pub async fn cargo_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, args: Vec<String>, cwd: Option<String>) -> Result<PanelInfo, String> {
    let root = project(&core, &window)?.1;
    terminal_line(&args, crate::project::trusted(&core, &root).await)?;
    let cwd = match cwd {
        Some(c) => PathBuf::from(c),
        None => find_cargo_dir(root).await?.ok_or(tr!("rs.app.cargo.no_cargo_toml_in_the"))?,
    };
    // The folder too (a link of the project may lead elsewhere), as it is on disk.
    let (trusted, cwd) = crate::project::place(&core, &cwd).await;
    let line = terminal_line(&args, trusted)?;
    let cwd = Some(cwd.display().to_string());
    let info = crate::terminals::open_in(app.clone(), core, terms, window, cwd, false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, line).await?;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(args: &[&str]) -> Result<String, String> {
        command_line(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn restricted_project_types_no_cargo_command() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // `cargo fmt` too: the project's `.cargo/config.toml` can alias `fmt`, its `rust-toolchain.toml` name the cargo.
        for sub in IN_TERMINAL {
            assert_eq!(terminal_line(&args(&[sub]), false), Err(absinthe_core::trust::restricted_reason().to_string()), "{sub}");
            assert_eq!(terminal_line(&args(&[sub]), true), Ok(format!("cargo {sub}")));
        }
        assert!(terminal_line(&args(&["install", "x"]), true).is_err(), "an unknown subcommand");
    }

    #[test]
    fn terminal_arguments_are_quoted() {
        assert_eq!(line(&["test", "tests::parses_line", "--exact"]).unwrap(), "cargo test tests::parses_line --exact");
        assert_eq!(line(&["test", "a b; rm -rf /"]).unwrap(), "cargo test 'a b; rm -rf /'");
        let quoted = line(&["test", "l'été"]).unwrap();
        assert!(quoted == "cargo test 'l''été'" || quoted == r"cargo test 'l'\''été'", "{quoted}");
        assert_eq!(line(&["test", ""]).unwrap(), "cargo test ''");
        // PowerShell also closes a quoted word on ‘ ’ ‚ ‛ : doubled there, so `x’; calc; ’` stays one argument.
        let typographic = line(&["test", "x\u{2019}; calc; \u{2018}y\u{201A}\u{201B}"]).unwrap();
        if cfg!(windows) {
            assert_eq!(typographic, "cargo test 'x\u{2019}\u{2019}; calc; \u{2018}\u{2018}y\u{201A}\u{201A}\u{201B}\u{201B}'");
        } else {
            assert_eq!(typographic, "cargo test 'x\u{2019}; calc; \u{2018}y\u{201A}\u{201B}'", "plain characters for a POSIX shell");
        }
        // Typed as keystrokes: ESC [1;5H (Ctrl+Home) would wipe the line, Ctrl+C would cancel it.
        for bad in ["a\u{1b}[1;5Hcalc", "a\u{3}b", "a\rcalc", "a\u{7f}"] {
            let e = line(&["test", bad]).unwrap_err();
            assert!(e.contains("caractère de contrôle"), "{e}");
        }
    }

    #[test]
    fn cargo_runs_where_the_manifest_is() {
        let path = std::env::temp_dir().join(format!("absinthe-cargo-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        struct Dir(PathBuf);
        impl Dir {
            fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = Dir(path);
        assert_eq!(cargo_dir(dir.path()), None);
        std::fs::create_dir_all(dir.path().join("src-tauri").join("src")).unwrap();
        std::fs::write(dir.path().join("src-tauri").join("Cargo.toml"), "").unwrap();
        assert_eq!(cargo_dir(dir.path()), Some(dir.path().join("src-tauri")), "a Tauri app");
        std::fs::write(dir.path().join("src-tauri").join("src").join("main.rs"), "").unwrap();
        // rustc names files from the workspace root, here the folder itself.
        assert_eq!(tauri::async_runtime::block_on(locate(&dir.path().join("src-tauri"), "src/main.rs")), Some(dir.path().join("src-tauri").join("src/main.rs")));
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(cargo_dir(dir.path()), Some(dir.path().to_path_buf()));
    }
}
