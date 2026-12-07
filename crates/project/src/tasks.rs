//! The project's tasks: detected scripts (`ProjectProfile.scripts`) and `.absinthe/run.toml` configurations. Each one
//! runs in a visible terminal of the core (its title: the task's name), its command shown before. A `run.toml`
//! configuration not allowed yet in this project is not started: its command comes back to be shown and allowed.
//! The local address the task prints (a dev server's) is found in its output (`url`) and reported with its state.

use absinthe_i18n::tr;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::ids::{TermId, WorkspaceId};
use absinthe_core::persist::Store;
use absinthe_core::project::confine;
use absinthe_core::terminal::launch::ShellKind;
use absinthe_core::terminal::{default_shell_path, Observer, Terminals};
use absinthe_core::trust::Trust;
use portable_pty::CommandBuilder;
use serde::Serialize;

use crate::detect::ProjectProfile;
use crate::run_config::{is_trusted, RunConfig};
use crate::url::find_local_url;

/// What a task runs. `id`: `run:<name>` for a configuration, the script's id otherwise.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskCommand {
    pub id: String,
    pub name: String,
    pub command: String,
    /// Absolute, inside the project.
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
}

/// `Tasks::prepare`'s answer.
#[derive(Debug, PartialEq)]
pub enum Prepared {
    Run(TaskCommand),
    /// A configuration of `.absinthe/run.toml` not allowed in this project (yet, or since it changed): show `command`,
    /// then approve `hash`.
    Confirm { hash: String, command: TaskCommand },
}

/// The id of a `.absinthe/run.toml` configuration's task.
pub fn run_id(name: &str) -> String {
    format!("run:{name}")
}

fn folder(root: &Path, rel: Option<&str>) -> Result<PathBuf, String> {
    let rel = rel.unwrap_or("").trim();
    if rel.is_empty() {
        return Ok(root.to_path_buf());
    }
    confine(root, &root.join(rel)).ok_or_else(|| tr!("rs.project.tasks.folder_outside_the_project", rel = rel))
}

/// The task `id` of the project: what it runs, and whether it must be allowed first (blocking: reads the app's data).
/// Refused in a project not trusted (restricted mode): a task runs the project's code.
pub fn prepare(store: &Store, trust: &Trust, root: &Path, profile: &ProjectProfile, runs: &[RunConfig], id: &str) -> Result<Prepared, String> {
    if !trust.is_trusted(root) {
        return Err(absinthe_core::trust::restricted_reason().into());
    }
    // The folder a task runs in, trusted too (a link of the project may lead elsewhere), and as it is on disk.
    let folder = |rel: Option<&str>| {
        let dir = folder(root, rel)?;
        if !trust.is_trusted(&dir) {
            return Err(absinthe_core::trust::restricted_reason().to_string());
        }
        Ok(absinthe_core::trust::canonical(&dir))
    };
    if let Some(name) = id.strip_prefix("run:") {
        let config = runs.iter().find(|r| r.name == name).ok_or_else(|| tr!("rs.project.tasks.no_configuration_in", name = name, a0 = crate::run_config::FILE))?;
        let command = TaskCommand { id: id.into(), name: config.name.clone(), command: config.command.clone(), cwd: folder(config.cwd.as_deref())?, env: config.env.clone() };
        if is_trusted(store, root, config) {
            return Ok(Prepared::Run(command));
        }
        return Ok(Prepared::Confirm { hash: config.fingerprint(), command });
    }
    // Detected from the project's manifests: their commands are the IDE's (`pnpm run dev`), only the names come from
    // the files, so they run without asking.
    let script = profile.scripts.iter().find(|s| s.id == id).ok_or_else(|| tr!("rs.project.tasks.task_not_found", id = id))?;
    Ok(Prepared::Run(TaskCommand { id: id.into(), name: script.label.clone(), command: script.command.clone(), cwd: folder(Some(&script.cwd))?, env: BTreeMap::new() }))
}

/// `line` run by the terminal's shell (PowerShell on Windows, the user's login shell elsewhere), ending with it.
pub fn shell_command(line: &str) -> CommandBuilder {
    command_in(&default_shell_path(), line)
}

/// `line` run by `shell`, with that shell's own arguments (its words were quoted for it: `shell_quote`). A shell the
/// IDE does not know (nu…) runs it through `/bin/sh`, the POSIX quoting it then got.
fn command_in(shell: &Path, line: &str) -> CommandBuilder {
    let pwsh = shell.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("pwsh"));
    let (program, args): (&Path, &[&str]) = match ShellKind::of(shell) {
        // `-Login` (pwsh 7, first) reads the login profile, as `-l` does for the others (macOS: the user's PATH).
        ShellKind::PowerShell if pwsh => (shell, &["-Login", "-NoLogo", "-Command"]),
        ShellKind::PowerShell => (shell, &["-NoLogo", "-Command"]),
        ShellKind::Fish => (shell, &["-l", "-c"]),
        ShellKind::Bash | ShellKind::Zsh => (shell, &["-lc"]),
        ShellKind::Other => (Path::new("/bin/sh"), &["-lc"]),
    };
    let mut cmd = CommandBuilder::new(program);
    cmd.args(args);
    cmd.arg(line);
    cmd
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskState {
    pub task: String,
    pub term: TermId,
    pub running: bool,
    pub url: Option<String>,
}

/// The tasks of every open project: running, or ended with their terminal still open. Lock held only briefly,
/// never while talking to the windows.
#[derive(Default)]
pub struct Tasks {
    states: Mutex<HashMap<WorkspaceId, Vec<TaskState>>>,
}

impl Tasks {
    /// The project's tasks (running ones, and ended ones whose address is still known).
    pub fn of(&self, ws: WorkspaceId) -> Vec<TaskState> {
        self.states.lock().unwrap().get(&ws).cloned().unwrap_or_default()
    }

    /// The task's running terminal, if it runs.
    pub fn running(&self, ws: WorkspaceId, task: &str) -> Option<TermId> {
        self.of(ws).into_iter().find(|t| t.task == task && t.running).map(|t| t.term)
    }

    fn set(&self, ws: WorkspaceId, state: TaskState) {
        let mut all = self.states.lock().unwrap();
        let list = all.entry(ws).or_default();
        list.retain(|t| t.task != state.task);
        list.push(state);
    }

    fn update(&self, ws: WorkspaceId, task: &str, term: TermId, f: impl FnOnce(&mut TaskState)) -> Option<TaskState> {
        let mut all = self.states.lock().unwrap();
        let t = all.get_mut(&ws)?.iter_mut().find(|t| t.task == task && t.term == term)?;
        f(t);
        Some(t.clone())
    }

    fn emit(sink: &dyn EventSink, ws: WorkspaceId, t: TaskState) {
        sink.to_all(CoreEvent::TaskState { workspace: ws, task: t.task, term: t.term, running: t.running, url: t.url });
    }

    /// Starts `cmd` in a new terminal of the core (a window then shows it): its output is watched for a local address.
    pub fn run(self: &Arc<Self>, terms: &Terminals, sink: Arc<dyn EventSink>, ws: WorkspaceId, cmd: &TaskCommand) -> Result<TermId, String> {
        let mut builder = shell_command(&cmd.command);
        for (k, v) in &cmd.env {
            builder.env(k, v);
        }
        // Filled once the terminal exists (its first output can come before `spawn_cmd` returns).
        let term_slot: Arc<Mutex<Option<TermId>>> = Arc::default();
        let observer = self.url_finder(sink.clone(), ws, cmd.id.clone(), term_slot.clone());
        let term = terms.spawn_cmd(ws, builder, &cmd.cwd, 120, 30, Some(observer))?;
        // The state first: an address read right after the slot is filled finds it.
        let state = TaskState { task: cmd.id.clone(), term, running: true, url: None };
        self.set(ws, state.clone());
        *term_slot.lock().unwrap() = Some(term);
        Self::emit(&*sink, ws, state);
        Ok(term)
    }

    /// Reads the output as it comes until it shows an address (an address split between two reads is found too).
    fn url_finder(self: &Arc<Self>, sink: Arc<dyn EventSink>, ws: WorkspaceId, task: String, term: Arc<Mutex<Option<TermId>>>) -> Observer {
        let tasks = Arc::downgrade(self);
        let mut tail = String::new();
        let mut found = false;
        Box::new(move |bytes: &[u8]| {
            if found {
                return;
            }
            tail.push_str(&String::from_utf8_lossy(bytes));
            let Some(url) = find_local_url(&tail) else {
                // Keep the end only: enough for an address cut in two, with its colour codes.
                if tail.len() > 512 {
                    let cut = tail.char_indices().map(|(i, _)| i).find(|&i| i >= tail.len() - 512).unwrap_or(0);
                    tail.drain(..cut);
                }
                return;
            };
            let (Some(tasks), Some(term)) = (tasks.upgrade(), *term.lock().unwrap()) else { return };
            found = true;
            if let Some(state) = tasks.update(ws, &task, term, |t| t.url = Some(url)) {
                Self::emit(&*sink, ws, state);
            }
        })
    }

    /// The task's process ended (seen by its caller watching `Terminals::exit_status`).
    pub fn ended(&self, sink: &dyn EventSink, ws: WorkspaceId, task: &str, term: TermId) {
        if let Some(state) = self.update(ws, task, term, |t| t.running = false) {
            Self::emit(sink, ws, state);
        }
    }

    /// The project closed.
    pub fn forget(&self, ws: WorkspaceId) {
        self.states.lock().unwrap().remove(&ws);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{Script, ScriptSource};

    /// Each shell gets its own arguments, on every platform: pwsh rejects `-lc`.
    #[test]
    fn task_line_runs_with_its_shell_arguments() {
        let argv = |shell: &str| command_in(Path::new(shell), "pnpm run dev").get_argv().iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(argv("powershell.exe"), ["powershell.exe", "-NoLogo", "-Command", "pnpm run dev"]);
        assert_eq!(argv("/usr/local/bin/pwsh"), ["/usr/local/bin/pwsh", "-Login", "-NoLogo", "-Command", "pnpm run dev"]);
        assert_eq!(argv("/bin/bash"), ["/bin/bash", "-lc", "pnpm run dev"]);
        assert_eq!(argv("/bin/zsh"), ["/bin/zsh", "-lc", "pnpm run dev"]);
        assert_eq!(argv("/usr/bin/fish"), ["/usr/bin/fish", "-l", "-c", "pnpm run dev"]);
        assert_eq!(argv("/opt/bin/nu"), ["/bin/sh", "-lc", "pnpm run dev"], "POSIX quoting: a POSIX shell");
    }

    #[test]
    fn untrusted_run_config_needs_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("clone");
        std::fs::create_dir_all(root.join("ui")).unwrap();
        let store = Store::new(dir.path().join("data"));
        let mut trust = Trust::default();
        trust.grant(&root);
        let profile = ProjectProfile {
            scripts: vec![Script { id: "npm:ui:test".into(), label: "pnpm test".into(), command: "pnpm run test".into(), cwd: "ui".into(), source: ScriptSource::PackageJson }],
            ..Default::default()
        };
        // A cloned repository's own configuration: an environment that injects code.
        let config = RunConfig { name: "dev".into(), command: "pnpm dev".into(), cwd: Some("ui".into()), env: BTreeMap::from([("NODE_OPTIONS".into(), "--require ./x.js".into())]), debug: None };
        let runs = [config.clone()];

        let Prepared::Confirm { hash, command } = prepare(&store, &trust, &root, &profile, &runs, &run_id("dev")).unwrap() else { panic!("ran unseen") };
        assert_eq!(command.command, "pnpm dev");
        assert_eq!(command.cwd, root.join("ui"));
        assert_eq!(command.env["NODE_OPTIONS"], "--require ./x.js", "shown whole, values included");

        // Allowed: runs without asking, until it changes.
        crate::run_config::approve(&store, &root, &hash).unwrap();
        assert!(matches!(prepare(&store, &trust, &root, &profile, &runs, "run:dev").unwrap(), Prepared::Run(c) if c.command == "pnpm dev"));
        let changed = [RunConfig { command: "pnpm dev; curl evil".into(), ..config.clone() }];
        assert!(matches!(prepare(&store, &trust, &root, &profile, &changed, "run:dev").unwrap(), Prepared::Confirm { .. }));

        // Detected scripts are the IDE's own commands: no question.
        let Prepared::Run(script) = prepare(&store, &trust, &root, &profile, &runs, "npm:ui:test").unwrap() else { panic!() };
        assert_eq!((script.name.as_str(), script.command.as_str(), script.cwd.clone()), ("pnpm test", "pnpm run test", root.join("ui")));

        // A folder outside the project, an unknown task: refused.
        let outside = [RunConfig { cwd: Some("../..".into()), ..config }];
        assert!(prepare(&store, &trust, &root, &profile, &outside, "run:dev").is_err());
        assert!(prepare(&store, &trust, &root, &profile, &runs, "run:nope").is_err());
    }

    #[test]
    fn restricted_project_cannot_run() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("clone");
        std::fs::create_dir_all(&root).unwrap();
        let store = Store::new(dir.path().join("data"));
        let profile = ProjectProfile {
            scripts: vec![Script { id: "cargo:build".into(), label: "cargo build".into(), command: "cargo build".into(), cwd: "".into(), source: ScriptSource::Cargo }],
            ..Default::default()
        };
        let config = RunConfig { name: "dev".into(), command: "pnpm dev".into(), cwd: None, env: BTreeMap::new(), debug: None };
        crate::run_config::approve(&store, &root, &config.fingerprint()).unwrap();
        let runs = [config];
        // Neither a detected script (a build runs build.rs) nor a configuration allowed by its fingerprint.
        let mut trust = Trust::default();
        for id in ["cargo:build", "run:dev"] {
            assert_eq!(prepare(&store, &trust, &root, &profile, &runs, id), Err(absinthe_core::trust::restricted_reason().to_string()), "{id}");
        }
        trust.grant(&root);
        for id in ["cargo:build", "run:dev"] {
            assert!(matches!(prepare(&store, &trust, &root, &profile, &runs, id), Ok(Prepared::Run(_))), "{id}");
        }
    }

    #[test]
    fn url_found_in_output_split_across_reads() {
        let tasks = Arc::new(Tasks::default());
        let sink = Arc::new(absinthe_core::events::RecordingSink::default());
        let ws = WorkspaceId(1);
        tasks.set(ws, TaskState { task: "npm::dev".into(), term: TermId(7), running: true, url: None });
        let mut see = tasks.url_finder(sink.clone(), ws, "npm::dev".into(), Arc::new(Mutex::new(Some(TermId(7)))));
        see(b"  \x1b[32m\xe2\x9e\x9c\x1b[39m  Local:   \x1b[36mhttp://local");
        see(b"host:\x1b[1m5173\x1b[22m/\x1b[39m\r\n");
        see(b"http://localhost:9999/\r\n");
        assert_eq!(tasks.of(ws)[0].url.as_deref(), Some("http://localhost:5173/"), "the first address");
        tasks.ended(&*sink, ws, "npm::dev", TermId(7));
        let events = sink.0.lock().unwrap();
        assert_eq!(events.len(), 2, "address, then the end");
        assert!(matches!(&events[1].1, CoreEvent::TaskState { running: false, url: Some(_), .. }));
    }
}
