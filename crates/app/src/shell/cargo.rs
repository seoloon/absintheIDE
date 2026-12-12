//! « Cargo » (`src-tauri/src/cargo.rs`): `build`, `check` and `clippy` run through pipes, their JSON messages turned
//! into diagnostics (« Problèmes », source `cargo@<dossier>`, replaced at each run) and their coloured text into the
//! project's Cargo panels; `test` and `fmt` are typed in a terminal by the window. One run at a time per project.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use absinthe_core::events::CargoRun;
use absinthe_core::ids::WorkspaceId;
use absinthe_i18n::tr;
use absinthe_lsp::cargo::{parse_line, to_lsp, CargoMessage, CARGO};
use absinthe_lsp::uri::path_to_uri;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;

use super::{Project, Shell};

/// Like a language server's log (« Sortie »).
const OUTPUT_CAP: usize = 256 * 1024;
/// Run by the core (pipes, diagnostics); `test` and `fmt` go to a terminal.
const PIPED: [&str; 3] = ["build", "check", "clippy"];

struct Job {
    run: CargoRun,
    output: String,
    /// From the start of the run to its end, also while « Arrêter » ends it: one run at a time.
    running: bool,
    stop: Option<oneshot::Sender<()>>,
}

/// What a Cargo panel follows (`cargoRun` / `cargoOutput` of the Tauri app).
#[derive(Clone)]
pub enum CargoEvent {
    Run(CargoRun),
    Output(String),
}

/// Each project's latest Cargo run, and the panels told of it.
#[derive(Default)]
pub(super) struct CargoJobs {
    jobs: Mutex<HashMap<WorkspaceId, Job>>,
    listeners: Mutex<Vec<(WorkspaceId, UnboundedSender<CargoEvent>)>>,
}

impl CargoJobs {
    fn emit(&self, ws: WorkspaceId, ev: CargoEvent) {
        self.listeners.lock().unwrap().retain(|(w, l)| *w != ws || l.unbounded_send(ev.clone()).is_ok());
    }

    /// Output of run `id` (dropped if the project has moved on to another run).
    fn output(&self, ws: WorkspaceId, id: u64, text: &str) {
        {
            let mut jobs = self.jobs.lock().unwrap();
            let Some(job) = jobs.get_mut(&ws).filter(|j| j.run.id == id) else { return };
            push_capped(&mut job.output, text);
        }
        self.emit(ws, CargoEvent::Output(text.to_string()));
    }

    fn count(&self, ws: WorkspaceId, id: u64, severity: Option<u64>) {
        if let Some(job) = self.jobs.lock().unwrap().get_mut(&ws).filter(|j| j.run.id == id) {
            match severity {
                Some(1) => job.run.errors += 1,
                Some(2) => job.run.warnings += 1,
                _ => {}
            }
        }
    }

    fn finish(&self, ws: WorkspaceId, id: u64, success: bool) {
        let run = {
            let mut jobs = self.jobs.lock().unwrap();
            let Some(job) = jobs.get_mut(&ws).filter(|j| j.run.id == id) else { return };
            job.running = false;
            job.stop = None;
            job.run.success = Some(success);
            job.run.clone()
        };
        self.emit(ws, CargoEvent::Run(run));
    }
}

pub fn push_capped(log: &mut String, text: &str) {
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
pub fn cargo_dir(root: &Path) -> Option<PathBuf> {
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

/// The line typed in a terminal (`cargo test`, `cargo fmt`): each argument quoted for its shell.
pub fn command_line(args: &[&str]) -> Result<String, String> {
    let quoted = args.iter().map(|a| absinthe_core::quote::shell_quote(a)).collect::<Result<Vec<_>, _>>()?;
    Ok(std::iter::once("cargo".to_string()).chain(quoted).collect::<Vec<_>>().join(" "))
}

impl Shell {
    /// The commands running now, in every project.
    pub(super) fn cargo_all_running(&self) -> Vec<String> {
        self.cargo.jobs.lock().unwrap().values().filter(|j| j.running).map(|j| j.run.command.clone()).collect()
    }

    /// The app quits: every run ends.
    pub(super) fn cargo_stop_all(&self) {
        for stop in self.cargo.jobs.lock().unwrap().values_mut().filter_map(|j| j.stop.take()) {
            let _ = stop.send(());
        }
    }
}

impl Project {
    /// The project's latest run and its output so far (a panel's first state), then each change on the receiver.
    pub fn cargo_follow(&self) -> (Option<(CargoRun, String)>, UnboundedReceiver<CargoEvent>) {
        let (tx, rx) = unbounded();
        let c = &self.shell.cargo;
        // Under the jobs' lock: no event falls between the state read and the listener's arrival.
        let jobs = c.jobs.lock().unwrap();
        c.listeners.lock().unwrap().push((self.workspace, tx));
        (jobs.get(&self.workspace).map(|j| (j.run.clone(), j.output.clone())), rx)
    }

    /// The command of the running Cargo run, for the close confirmation (« cargo build »).
    pub fn cargo_running(&self) -> Option<String> {
        self.shell.cargo.jobs.lock().unwrap().get(&self.workspace).filter(|j| j.running).map(|j| j.run.command.clone())
    }

    /// « Arrêter »: ends the running command and the compilers it started; the run stays « running » until its task
    /// has seen them end.
    pub fn cargo_stop(&self) {
        if let Some(stop) = self.shell.cargo.jobs.lock().unwrap().get_mut(&self.workspace).and_then(|j| j.stop.take()) {
            let _ = stop.send(());
        }
    }

    /// `cargo <command>` (`build`, `check`, `clippy`), trusted projects only. A command already running is refused
    /// with `rs.app.cargo.a_cargo_command_is_already` (the panel shows it).
    pub fn cargo_run(&self, command: &str) -> Result<(), String> {
        if !PIPED.contains(&command) {
            return Err(tr!("rs.app.cargo.unknown_cargo_command", command = command));
        }
        if !self.is_trusted() {
            return Err(absinthe_core::trust::restricted_reason().into());
        }
        let (shell, ws) = (self.shell.clone(), self.workspace);
        let (stop_tx, stop_rx) = oneshot::channel();
        let run = {
            let mut jobs = shell.cargo.jobs.lock().unwrap();
            if jobs.get(&ws).is_some_and(|j| j.running) {
                return Err(tr!("rs.app.cargo.a_cargo_command_is_already").into());
            }
            let id = jobs.get(&ws).map_or(1, |j| j.run.id + 1);
            let run = CargoRun { id, command: format!("cargo {command}"), success: None, errors: 0, warnings: 0 };
            jobs.insert(ws, Job { run: run.clone(), output: String::new(), running: true, stop: Some(stop_tx) });
            run
        };
        shell.cargo.emit(ws, CargoEvent::Run(run.clone()));
        let (root, command, id) = (self.root.clone(), command.to_string(), run.id);
        drop(self.shell.spawn(async move {
            let found = tokio::task::spawn_blocking(move || cargo_dir(&root)).await.ok().flatten();
            run_piped(shell, ws, id, found, command, stop_rx).await;
        }));
        Ok(())
    }
}

/// The run itself: its output to the panels, its diagnostics to « Problèmes », stopped by « Arrêter ».
async fn run_piped(shell: std::sync::Arc<Shell>, ws: WorkspaceId, id: u64, dir: Option<PathBuf>, command: String, mut stop: oneshot::Receiver<()>) {
    let c = &shell.cargo;
    let fail = |why: String| {
        c.output(ws, id, &format!("{why}\n"));
        c.finish(ws, id, false);
    };
    let Some(dir) = dir else { return fail(tr!("rs.app.cargo.no_cargo_toml_in_the").into()) };
    let source = format!("{CARGO}{}", dir.display());
    shell.lsp.clear_diagnostics(&source);
    c.output(ws, id, &format!("\x1b[1m> cargo {command}\x1b[0m  \x1b[2m{}\x1b[0m\n", dir.display()));
    let mut cargo = tokio::process::Command::new("cargo");
    cargo
        .arg(&command)
        .arg("--message-format=json-diagnostic-rendered-ansi")
        .current_dir(&dir)
        .env("CARGO_TERM_COLOR", "always")
        // Its progress bar rewrites a line sized for 80 columns: garbled in a narrower panel.
        .env("CARGO_TERM_PROGRESS_WHEN", "never")
        // rustup would otherwise install the toolchain of the project's rust-toolchain.toml, unasked.
        .env("RUSTUP_AUTO_INSTALL", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cargo.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = match cargo.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return fail(tr!("rs.app.cargo.cargo_was_not_found_the").into()),
        Err(e) => return fail(tr!("rs.app.cargo.cargo_could_not_start", e = e)),
    };
    // Windows: a job holding the tree, closed with the app even if it crashes (the compilers would outlive cargo).
    // shortcut: assigned just after the spawn, as in the Tauri app; a compiler started in between is still reached by
    // `taskkill /T`. Spawn suspended to close it.
    let job = absinthe_core::process::hold(&child);
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { return fail("cargo".into()) };
    let (mut out, mut err) = (BufReader::new(out).lines(), BufReader::new(err).lines());
    let (mut out_open, mut err_open, mut stopped) = (true, true, false);
    // This run's diagnostics by file (published whole at each new one), and the files' text (columns → UTF-16).
    let mut found: HashMap<String, Vec<Value>> = HashMap::new();
    let mut texts: HashMap<PathBuf, String> = HashMap::new();
    let mut finished = None;
    while out_open || err_open {
        tokio::select! {
            line = out.next_line(), if out_open => match line {
                Ok(Some(line)) => match parse_line(&line) {
                    Some(CargoMessage::Compiler { rendered, located }) => {
                        if let Some(r) = rendered {
                            c.output(ws, id, &r);
                        }
                        let Some((span, d)) = located else { continue };
                        let Some(path) = locate(&dir, &span.file).await else { continue };
                        if !texts.contains_key(&path) {
                            let text = shell.fs.read(&path).await.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                            texts.insert(path.clone(), text);
                        }
                        let lsp = to_lsp(&span, &d, &texts[&path]);
                        c.count(ws, id, lsp["severity"].as_u64());
                        let uri = path_to_uri(&path);
                        let list = found.entry(uri.clone()).or_default();
                        list.push(lsp);
                        shell.lsp.publish_diagnostics(&source, &uri, Value::Array(list.clone()));
                    }
                    Some(CargoMessage::Finished { success }) => finished = Some(success),
                    _ => {}
                },
                _ => out_open = false,
            },
            line = err.next_line(), if err_open => match line {
                Ok(Some(line)) => c.output(ws, id, &format!("{line}\n")),
                _ => err_open = false,
            },
            _ = &mut stop, if !stopped => {
                stopped = true;
                if let Some(job) = &job {
                    job.terminate();
                }
                #[cfg(windows)]
                if let Some(pid) = child.id() {
                    let mut kill = tokio::process::Command::new("taskkill");
                    kill.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000);
                    let _ = kill.status().await;
                }
                let _ = child.kill().await;
            }
        }
    }
    let status = child.wait().await;
    if stopped {
        c.output(ws, id, tr!("rs.app.cargo.stopped"));
    }
    let success = !stopped && finished.unwrap_or_else(|| status.is_ok_and(|s| s.success()));
    c.finish(ws, id, success);
}

#[cfg(test)]
mod tests {
    use super::{cargo_dir, command_line, push_capped, OUTPUT_CAP};

    #[test]
    fn cargo_runs_where_the_manifest_is_and_its_lines_are_quoted() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(cargo_dir(dir.path()), None);
        std::fs::create_dir(dir.path().join("src-tauri")).unwrap();
        std::fs::write(dir.path().join("src-tauri").join("Cargo.toml"), "").unwrap();
        assert_eq!(cargo_dir(dir.path()), Some(dir.path().join("src-tauri")));
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(cargo_dir(dir.path()).as_deref(), Some(dir.path()));
        assert_eq!(command_line(&["test"]).unwrap(), "cargo test");
        assert!(command_line(&["test", "a\nb"]).is_err());
    }

    #[test]
    fn the_output_keeps_its_end() {
        let mut log = "é".repeat(OUTPUT_CAP);
        push_capped(&mut log, "end");
        assert!(log.len() <= OUTPUT_CAP && log.ends_with("end"));
    }
}
