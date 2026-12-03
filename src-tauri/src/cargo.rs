//! « Cargo » (design §2c): `build`, `check` and `clippy` run by the core through pipes, their JSON messages turned
//! into diagnostics (« Problèmes », source `cargo@<dossier>`, replaced at each run) and their coloured text into the
//! project's Cargo panels; `run`, `test`, `bench` and `fmt` are typed in a terminal, like the user would.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use absinthe_core::events::{CargoRun, CoreEvent};
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_lsp::cargo::{parse_line, to_lsp, CargoMessage};
use absinthe_lsp::uri::path_to_uri;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;

use crate::state::Core;

/// Like a language server's log (« Sortie »).
const OUTPUT_CAP: usize = 256 * 1024;
/// Run by the core (pipes, diagnostics); the others go to a terminal.
const PIPED: [&str; 3] = ["build", "check", "clippy"];
const IN_TERMINAL: [&str; 4] = ["run", "test", "bench", "fmt"];

struct Job {
    run: CargoRun,
    output: String,
    /// Set while it runs: « Arrêter ».
    stop: Option<oneshot::Sender<()>>,
}

/// Each project's latest Cargo run.
#[derive(Default)]
pub struct CargoJobs(Mutex<HashMap<WorkspaceId, Job>>);

fn push_capped(log: &mut String, text: &str) {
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
fn locate(dir: &Path, file: &str) -> Option<PathBuf> {
    dir.ancestors().map(|a| a.join(file)).find(|p| p.is_file())
}

/// `arg` as the terminal's shell reads it: plain when it is only safe characters, else single-quoted.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "_-:./=+".contains(c)) {
        return arg.to_string();
    }
    // PowerShell doubles a quote inside quotes; POSIX shells close, escape and reopen.
    if cfg!(windows) { format!("'{}'", arg.replace('\'', "''")) } else { format!("'{}'", arg.replace('\'', r"'\''")) }
}

fn emit_output(core: &Core, ws: WorkspaceId, text: &str) {
    if let Some(job) = core.cargo.0.lock().unwrap().get_mut(&ws) {
        push_capped(&mut job.output, text);
    }
    core.sink.to_all(CoreEvent::CargoOutput { workspace: ws, text: text.to_string() });
}

fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or("fenêtre sans projet")?;
    Ok((ws, a.workspace(ws).map(|w| w.root.clone()).ok_or("projet fermé")?))
}

/// `cargo <command>` for `window`'s project (« Build » `Ctrl+F9`, « Clippy »): one run at a time per project.
#[tauri::command]
pub async fn cargo_run(app: AppHandle, core: State<'_, Core>, window: WindowId, command: String) -> Result<(), String> {
    if !PIPED.contains(&command.as_str()) {
        return Err(format!("commande Cargo inconnue : {command}"));
    }
    let (ws, root) = project(&core, &window)?;
    let (stop_tx, stop_rx) = oneshot::channel();
    let id = {
        let mut jobs = core.cargo.0.lock().unwrap();
        if jobs.get(&ws).is_some_and(|j| j.stop.is_some()) {
            return Err("Une commande Cargo est déjà en cours dans ce projet.".into());
        }
        let id = jobs.get(&ws).map_or(1, |j| j.run.id + 1);
        let run = CargoRun { id, command: format!("cargo {command}"), success: None, errors: 0, warnings: 0 };
        jobs.insert(ws, Job { run: run.clone(), output: String::new(), stop: Some(stop_tx) });
        core.sink.to_all(CoreEvent::CargoRun { workspace: ws, run });
        id
    };
    // From here on, a failure is the run's: shown in the Cargo panels.
    let fail = |why: String| {
        emit_output(&core, ws, &format!("{why}\n"));
        finish(&core, ws, id, false);
        Ok(())
    };
    let Some(dir) = cargo_dir(&root) else { return fail("Aucun Cargo.toml dans le projet.".into()) };
    let source = format!("cargo@{}", dir.display());
    core.lsp.clear_diagnostics(&source);
    emit_output(&core, ws, &format!("\x1b[1m> cargo {command}\x1b[0m  \x1b[2m{}\x1b[0m\n", dir.display()));
    let mut cargo = tokio::process::Command::new("cargo");
    cargo
        .args([command.as_str(), "--message-format=json-diagnostic-rendered-ansi"])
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
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return fail("cargo est introuvable : la chaîne Rust n'est pas installée.".into()),
        Err(e) => return fail(format!("cargo n'a pas pu démarrer : {e}")),
    };
    tauri::async_runtime::spawn(watch(app, ws, id, dir, source, child, stop_rx));
    Ok(())
}

/// Reads the run's output until cargo exits (or « Arrêter »), then reports how it ended.
async fn watch(app: AppHandle, ws: WorkspaceId, id: u64, dir: PathBuf, source: String, mut child: tokio::process::Child, mut stop: oneshot::Receiver<()>) {
    let core = app.state::<Core>();
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { return };
    let (mut out, mut err) = (BufReader::new(out).lines(), BufReader::new(err).lines());
    let (mut out_open, mut err_open) = (true, true);
    // This run's diagnostics by file (published whole at each new one), and the files' text (columns → UTF-16).
    let mut found: HashMap<String, Vec<Value>> = HashMap::new();
    let mut texts: HashMap<PathBuf, String> = HashMap::new();
    let mut finished = None;
    let mut stopped = false;
    while out_open || err_open {
        tokio::select! {
            line = out.next_line(), if out_open => match line {
                Ok(Some(line)) => match parse_line(&line) {
                    Some(CargoMessage::Compiler { rendered, located }) => {
                        if let Some(r) = rendered {
                            emit_output(&core, ws, &r);
                        }
                        let Some((span, d)) = located else { continue };
                        let Some(path) = locate(&dir, &span.file) else { continue };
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
                    None => {}
                },
                _ => out_open = false,
            },
            line = err.next_line(), if err_open => match line {
                Ok(Some(line)) => emit_output(&core, ws, &format!("{line}\n")),
                _ => err_open = false,
            },
            _ = &mut stop, if !stopped => {
                stopped = true;
                kill_tree(&mut child).await;
            }
        }
    }
    let status = child.wait().await;
    if stopped {
        emit_output(&core, ws, "\x1b[2mArrêté.\x1b[0m\n");
    }
    let success = !stopped && finished.unwrap_or_else(|| status.is_ok_and(|s| s.success()));
    finish(&core, ws, id, success);
}

/// Cargo's compilers are its children: on Windows they would outlive it, the whole tree is ended.
async fn kill_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let mut kill = tokio::process::Command::new("taskkill");
        kill.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000);
        let _ = kill.status().await;
    }
    let _ = child.kill().await;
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

fn finish(core: &Core, ws: WorkspaceId, id: u64, success: bool) {
    let mut jobs = core.cargo.0.lock().unwrap();
    let Some(job) = jobs.get_mut(&ws).filter(|j| j.run.id == id) else { return };
    job.stop = None;
    job.run.success = Some(success);
    core.sink.to_all(CoreEvent::CargoRun { workspace: ws, run: job.run.clone() });
}

/// « Arrêter »: ends the project's running Cargo command (and the compilers it started).
#[tauri::command]
pub async fn cargo_stop(core: State<'_, Core>, window: WindowId) -> Result<(), String> {
    let (ws, _) = project(&core, &window)?;
    if let Some(stop) = core.cargo.0.lock().unwrap().get_mut(&ws).and_then(|j| j.stop.take()) {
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
/// where Cargo runs). `args` come from the toolbar or rust-analyzer's runnables: quoted, never read by the shell.
#[tauri::command]
pub async fn cargo_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, args: Vec<String>, cwd: Option<String>) -> Result<PanelInfo, String> {
    if !args.first().is_some_and(|a| IN_TERMINAL.contains(&a.as_str())) {
        return Err(format!("commande Cargo refusée : {}", args.join(" ")));
    }
    let cwd = match cwd {
        Some(c) => c,
        None => cargo_dir(&project(&core, &window)?.1).ok_or("Aucun Cargo.toml dans le projet.")?.display().to_string(),
    };
    let line = std::iter::once("cargo".to_string()).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ");
    let info = crate::terminals::open_terminal(app.clone(), core, terms, window, Some(cwd)).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, line).await?;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_arguments_are_quoted() {
        assert_eq!(quote("tests::parses_line"), "tests::parses_line");
        assert_eq!(quote("--exact"), "--exact");
        assert_eq!(quote("a b; rm -rf /"), "'a b; rm -rf /'");
        let quoted = quote("l'été");
        assert!(quoted == "'l''été'" || quoted == r"'l'\''été'", "{quoted}");
        assert_eq!(quote(""), "''");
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
        assert_eq!(locate(&dir.path().join("src-tauri"), "src/main.rs"), Some(dir.path().join("src-tauri").join("src/main.rs")));
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(cargo_dir(dir.path()), Some(dir.path().to_path_buf()));
    }
}
