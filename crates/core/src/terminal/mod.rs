//! Integrated terminals: PTY processes owned by the core, displayed by whichever window shows their panel.
//! The PTY never blocks on the UI: with no view attached its output only fills the history; with a view
//! attached, the reader pauses while too much output is unacknowledged (flow control, ADR 0005).
//! The reader also follows where the shell is (`shell::ShellTracker`, conception phase 3 §7): its state, its folder,
//! and the project's command history live here, in the core, whichever window shows the terminal.
use absinthe_i18n::tr;
pub mod flow;
pub mod launch;
pub mod scrollback;
pub mod shell;

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use portable_pty::{native_pty_system, Child, CommandBuilder, PtySize};

use crate::events::{CoreEvent, EventSink};
use crate::ids::{TermId, WorkspaceId};
use flow::Flow;
use scrollback::Scrollback;
use shell::{Change, ShellState, ShellTracker};

pub const SCROLLBACK_BYTES: usize = 1 << 20;
/// Commands kept per project, in memory only: a command line may hold a secret, it is never written.
pub const HISTORY_LINES: usize = 500;

/// Sees every chunk of a terminal's output as it is read, before any view (a task's address finder): called on the
/// PTY reader's thread, with no lock held. Keep it quick, it delays the output.
pub type Observer = Box<dyn FnMut(&[u8]) + Send>;

/// Where a terminal's output goes (a window's channel). `false` = the view is gone.
pub trait TermOutput: Send {
    fn send(&self, bytes: Vec<u8>) -> bool;
}

struct Shared {
    history: Scrollback,
    out: Option<Box<dyn TermOutput>>,
    flow: Flow,
    total: u64,
}

/// What the shell's marks said last.
#[derive(Default)]
struct ShellInfo {
    state: ShellState,
    cwd: Option<PathBuf>,
}

/// The process behind a terminal: a local PTY child or a remote shell.
pub trait PtyChild: Send {
    /// `None` while it runs; then whether it succeeded.
    fn try_wait(&mut self) -> std::io::Result<Option<bool>>;
    fn kill(&mut self) -> std::io::Result<()>;
    /// The local process id (`None` for a remote shell: there is no process table to read).
    fn process_id(&self) -> Option<u32>;
}

struct LocalChild(Box<dyn Child + Send + Sync>);

impl PtyChild for LocalChild {
    fn try_wait(&mut self) -> std::io::Result<Option<bool>> {
        Ok(self.0.try_wait()?.map(|s| s.success()))
    }
    fn kill(&mut self) -> std::io::Result<()> {
        self.0.kill()
    }
    fn process_id(&self) -> Option<u32> {
        self.0.process_id()
    }
}

/// A shell running elsewhere (an SSH channel with a PTY), with the pieces a `Terminal` needs.
pub struct RemotePty {
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub resize: Box<dyn Fn(u16, u16) -> Result<(), String> + Send + Sync>,
    pub child: Box<dyn PtyChild>,
}

struct Term {
    ws: WorkspaceId,
    writer: Mutex<Box<dyn Write + Send>>,
    resize: Box<dyn Fn(u16, u16) -> Result<(), String> + Send + Sync>,
    child: Mutex<Box<dyn PtyChild>>,
    shared: Arc<(Mutex<Shared>, Condvar)>,
    shell: Arc<Mutex<ShellInfo>>,
    kind: launch::ShellKind,
    /// Where the shell started.
    dir: PathBuf,
}

type History = Arc<Mutex<HashMap<WorkspaceId, VecDeque<String>>>>;

pub struct Terminals {
    next: AtomicU32,
    map: Mutex<HashMap<TermId, Arc<Term>>>,
    sink: Arc<dyn EventSink>,
    /// `<données>/shell/`; `None` when its scripts could not be written: shells then start as in Phase 1.
    scripts: Option<PathBuf>,
    history: History,
    /// The variables of each project's active environment: given to the terminals and tasks started from now on, never
    /// to those already running.
    env: Mutex<HashMap<WorkspaceId, Vec<(String, String)>>>,
}

/// PowerShell on Windows, `$SHELL` (else zsh) elsewhere.
pub fn default_shell_path() -> PathBuf {
    if cfg!(windows) {
        "powershell.exe".into()
    } else {
        std::env::var_os("SHELL").map_or_else(|| "/bin/zsh".into(), PathBuf::from)
    }
}

/// Name shown on a terminal's tab: its shell's program name ("powershell", "bash", "zsh").
pub fn shell_name(shell: &Path) -> String {
    shell.file_stem().map_or_else(|| shell.to_string_lossy().into_owned(), |s| s.to_string_lossy().into_owned())
}

pub fn default_shell_name() -> String {
    shell_name(&default_shell_path())
}

/// A secret per terminal, given to its integration script only: the marks that carry it are the shell's.
fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Random keys per process, a new state (other keys) per call.
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    format!("{:016x}", h.finish())
}

fn reader_loop(mut reader: Box<dyn Read + Send>, shared: Arc<(Mutex<Shared>, Condvar)>, mut observer: Observer) {
    let (lock, cvar) = &*shared;
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        {
            let mut s = lock.lock().unwrap();
            s.history.push(&buf[..n]);
            s.total += n as u64;
            let sent = s.out.as_ref().map(|o| o.send(buf[..n].to_vec()));
            match sent {
                Some(false) => s.out = None,
                // Wait for the view to catch up; a detach or a re-attach ends the wait too.
                Some(true) if s.flow.on_sent(n as u64) => {
                    while s.flow.paused() && s.out.is_some() {
                        s = cvar.wait_timeout(s, Duration::from_millis(500)).unwrap().0;
                    }
                }
                _ => {}
            }
        }
        // After the view got these bytes: a state it hears of matches what it shows.
        observer(&buf[..n]);
    }
    let mut s = lock.lock().unwrap();
    let msg = tr!("rs.core.terminal.process_finished").as_bytes();
    s.history.push(msg);
    if let Some(o) = &s.out {
        o.send(msg.to_vec());
    }
}

/// A command line run in project `ws`: last in its history, once.
fn remember(history: &History, ws: WorkspaceId, line: &str) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    let mut all = history.lock().unwrap();
    let lines = all.entry(ws).or_default();
    lines.retain(|l| l != line);
    lines.push_back(line.to_string());
    if lines.len() > HISTORY_LINES {
        lines.pop_front();
    }
}

impl Terminals {
    /// `scripts`: `<données>/shell/`, where the shells' integration scripts are written (those that changed);
    /// `sink` receives each terminal's `CoreEvent::TerminalShell`.
    pub fn new(sink: Arc<dyn EventSink>, scripts: PathBuf) -> Self {
        let scripts = match launch::install(&scripts) {
            Ok(()) => Some(scripts),
            Err(e) => {
                eprintln!("intégration du shell : scripts non écrits dans {} : {e}", scripts.display());
                None
            }
        };
        Self { next: AtomicU32::new(0), map: Mutex::default(), sink, scripts, history: History::default(), env: Mutex::default() }
    }

    fn get(&self, id: TermId) -> Result<Arc<Term>, String> {
        self.map.lock().unwrap().get(&id).cloned().ok_or_else(|| tr!("rs.core.terminal.unknown_terminal", id = id))
    }

    /// A shell for project `ws`: `shell` (« Réglages › Terminal »; `None`: `default_shell`), with its integration
    /// script when `integration`, else started as in Phase 1.
    pub fn spawn(&self, ws: WorkspaceId, shell: Option<&Path>, integration: bool, cwd: &Path, cols: u16, rows: u16) -> Result<TermId, String> {
        let shell = shell.map_or_else(default_shell_path, Path::to_path_buf);
        let kind = launch::ShellKind::of(&shell);
        let nonce = nonce();
        let cmd = match &self.scripts {
            Some(dir) if integration && kind != launch::ShellKind::Other => {
                let mut cmd = launch::shell_command(&shell, kind, true, dir);
                cmd.env("ABSINTHE_NONCE", &nonce);
                cmd
            }
            _ => CommandBuilder::new(&shell),
        };
        self.spawn_with(ws, cmd, kind, cwd, cols, rows, None, nonce)
    }

    /// Project `ws`'s environment from now on (`vars` empty: none). Running terminals keep theirs.
    pub fn set_env(&self, ws: WorkspaceId, vars: Vec<(String, String)>) {
        self.env.lock().unwrap().insert(ws, vars);
    }

    pub fn env_of(&self, ws: WorkspaceId) -> Vec<(String, String)> {
        self.env.lock().unwrap().get(&ws).cloned().unwrap_or_default()
    }

    /// `cmd` in a new PTY for project `ws` (its environment: `CommandBuilder::env`); `observer` sees its output
    /// after the view, once the shell's marks are read. No integration: it never reaches `Input`.
    pub fn spawn_cmd(&self, ws: WorkspaceId, cmd: CommandBuilder, cwd: &Path, cols: u16, rows: u16, observer: Option<Observer>) -> Result<TermId, String> {
        self.spawn_with(ws, cmd, launch::ShellKind::Other, cwd, cols, rows, observer, nonce())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_with(&self, ws: WorkspaceId, mut cmd: CommandBuilder, kind: launch::ShellKind, cwd: &Path, cols: u16, rows: u16, observer: Option<Observer>, nonce: String) -> Result<TermId, String> {
        cmd.cwd(cwd);
        launch::allow_local_scripts(&mut cmd);
        launch::identify_terminal(&mut cmd);
        for (k, v) in self.env_of(ws) {
            cmd.env(k, v);
        }
        let id = TermId(self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let shell = Arc::new(Mutex::new(ShellInfo::default()));
        let observer = self.shell_observer(id, ws, shell.clone(), observer, nonce);
        let pair = native_pty_system().openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| e.to_string())?;
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let shared = Arc::new((
            Mutex::new(Shared { history: Scrollback::new(SCROLLBACK_BYTES), out: None, flow: Flow::default(), total: 0 }),
            Condvar::new(),
        ));
        let for_reader = shared.clone();
        std::thread::Builder::new().name("pty-reader".into()).spawn(move || reader_loop(reader, for_reader, observer)).map_err(|e| e.to_string())?;
        let master = Mutex::new(pair.master);
        let resize = Box::new(move |cols, rows| master.lock().unwrap().resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| e.to_string()));
        let term = Term { ws, writer: Mutex::new(writer), resize, child: Mutex::new(Box::new(LocalChild(child))), shared, shell, kind, dir: cwd.to_path_buf() };
        self.map.lock().unwrap().insert(id, Arc::new(term));
        Ok(id)
    }

    /// A terminal showing a shell that runs on another machine; `dir` is where it started (a virtual path). No shell
    /// integration: its state stays unknown, as for a shell without it.
    pub fn spawn_remote(&self, ws: WorkspaceId, pty: RemotePty, dir: &Path) -> Result<TermId, String> {
        let id = TermId(self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let shell = Arc::new(Mutex::new(ShellInfo::default()));
        let observer = self.shell_observer(id, ws, shell.clone(), None, nonce());
        let shared = Arc::new((Mutex::new(Shared { history: Scrollback::new(SCROLLBACK_BYTES), out: None, flow: Flow::default(), total: 0 }), Condvar::new()));
        let for_reader = shared.clone();
        let reader = pty.reader;
        std::thread::Builder::new().name("pty-reader".into()).spawn(move || reader_loop(reader, for_reader, observer)).map_err(|e| e.to_string())?;
        let term = Term { ws, writer: Mutex::new(pty.writer), resize: pty.resize, child: Mutex::new(pty.child), shared, shell, kind: launch::ShellKind::Other, dir: dir.to_path_buf() };
        self.map.lock().unwrap().insert(id, Arc::new(term));
        Ok(id)
    }

    /// Reads the shell's marks in each chunk, then hands it to `then`: one call per read, nothing copied.
    fn shell_observer(&self, id: TermId, ws: WorkspaceId, info: Arc<Mutex<ShellInfo>>, mut then: Option<Observer>, nonce: String) -> Observer {
        let (sink, history) = (self.sink.clone(), self.history.clone());
        let mut tracker = ShellTracker::new(Some(nonce));
        Box::new(move |bytes: &[u8]| {
            tracker.feed(bytes);
            for change in tracker.changes() {
                match change {
                    Change::State(state) => {
                        info.lock().unwrap().state = *state;
                        sink.to_all(CoreEvent::TerminalShell { term: id, state: *state });
                    }
                    Change::Cwd(dir) => info.lock().unwrap().cwd = Some(PathBuf::from(dir)),
                    Change::Command(line) => remember(&history, ws, line),
                }
            }
            if let Some(see) = then.as_mut() {
                see(bytes);
            }
        })
    }

    /// Where the terminal's shell is (`Unknown` without integration).
    pub fn shell_state(&self, id: TermId) -> Result<ShellState, String> {
        Ok(self.get(id)?.shell.lock().unwrap().state)
    }

    /// The shell's folder, as its integration last said.
    pub fn cwd(&self, id: TermId) -> Result<Option<PathBuf>, String> {
        Ok(self.get(id)?.shell.lock().unwrap().cwd.clone())
    }

    /// The shell's kind and folder (as its integration last said, else where it started): what its suggestions need.
    pub fn shell_place(&self, id: TermId) -> Result<(launch::ShellKind, PathBuf), String> {
        let term = self.get(id)?;
        let cwd = term.shell.lock().unwrap().cwd.clone();
        Ok((term.kind, cwd.unwrap_or_else(|| term.dir.clone())))
    }

    /// The project closed: its history goes.
    pub fn forget_history(&self, ws: WorkspaceId) {
        self.history.lock().unwrap().remove(&ws);
    }

    /// The commands run in the project's terminals, oldest first (`HISTORY_LINES` at most, memory only).
    pub fn history(&self, ws: WorkspaceId) -> Vec<String> {
        self.history.lock().unwrap().get(&ws).map(|h| h.iter().cloned().collect()).unwrap_or_default()
    }

    /// Replays the history to `out`, then streams live output to it (replacing any previous view).
    pub fn attach(&self, id: TermId, out: Box<dyn TermOutput>) -> Result<(), String> {
        let term = self.get(id)?;
        let (lock, cvar) = &*term.shared;
        let mut s = lock.lock().unwrap();
        out.send(s.history.snapshot());
        s.out = Some(out);
        s.flow.reset();
        cvar.notify_all();
        Ok(())
    }

    /// The view rendered `n` bytes.
    pub fn ack(&self, id: TermId, n: u64) -> Result<(), String> {
        let term = self.get(id)?;
        let (lock, cvar) = &*term.shared;
        if lock.lock().unwrap().flow.on_ack(n) {
            cvar.notify_all();
        }
        Ok(())
    }

    /// `write`, only if the shell waits for input when the bytes go (an accepted suggestion: never into a command
    /// started meanwhile).
    pub fn write_if_input(&self, id: TermId, data: &[u8]) -> Result<(), String> {
        if self.shell_state(id)? != ShellState::Input {
            return Err(tr!("rs.core.terminal.the_shell_is_no_longer").into());
        }
        self.write(id, data)
    }

    pub fn write(&self, id: TermId, data: &[u8]) -> Result<(), String> {
        let term = self.get(id)?;
        let mut w = term.writer.lock().unwrap();
        w.write_all(data).and_then(|_| w.flush()).map_err(|e| e.to_string())
    }

    pub fn resize(&self, id: TermId, cols: u16, rows: u16) -> Result<(), String> {
        let term = self.get(id)?;
        (term.resize)(cols, rows)
    }

    /// Ends the shell (its panel was closed). Never called when a panel only moves.
    pub fn kill(&self, id: TermId) {
        let term = self.map.lock().unwrap().remove(&id);
        if let Some(t) = term {
            let _ = t.child.lock().unwrap().kill();
            let (lock, cvar) = &*t.shared;
            lock.lock().unwrap().out = None;
            cvar.notify_all();
        }
    }

    /// `None` while the terminal's process runs; then whether it succeeded. Unknown terminal (closed): an error.
    pub fn exit_status(&self, id: TermId) -> Result<Option<bool>, String> {
        let term = self.get(id)?;
        term.child.lock().unwrap().try_wait().map_err(|e| e.to_string())
    }

    /// Ends the terminal's process and every process it started (a dev server under `pnpm` under the shell), keeping
    /// the terminal and its output. Blocking (reads the process table): call from a blocking task.
    pub fn stop(&self, id: TermId) -> Result<(), String> {
        let term = self.get(id)?;
        let mut child = term.child.lock().unwrap();
        if let Some(pid) = child.process_id()
            && let Ok(mut sys) = sysinfo::System::new()
        {
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            // Children first, found from the shell down, before the shell itself is gone.
            let mut tree = vec![sysinfo::Pid::from_u32(pid)];
            let mut i = 0;
            while i < tree.len() {
                let parent = tree[i];
                tree.extend(sys.processes().iter().filter(|(_, p)| p.parent() == Some(parent)).map(|(pid, _)| *pid));
                i += 1;
            }
            for pid in tree.iter().skip(1).rev() {
                if let Some(p) = sys.process(*pid) {
                    p.kill();
                }
            }
        }
        child.kill().or_else(|e| if child.try_wait().ok().flatten().is_some() { Ok(()) } else { Err(e) }).map_err(|e| e.to_string())
    }

    /// Bytes received from the PTY since spawn.
    pub fn bytes(&self, id: TermId) -> Result<u64, String> {
        Ok(self.get(id)?.shared.0.lock().unwrap().total)
    }

    /// The terminals of project `ws`, its tasks' among them.
    pub fn of(&self, ws: WorkspaceId) -> Vec<TermId> {
        self.map.lock().unwrap().iter().filter(|(_, t)| t.ws == ws).map(|(id, _)| *id).collect()
    }

    /// Each terminal's project and shell process (memory by project).
    pub fn processes(&self) -> Vec<(WorkspaceId, u32)> {
        self.map.lock().unwrap().values().filter_map(|t| Some((t.ws, t.child.lock().unwrap().process_id()?))).collect()
    }

    /// Those of `ids` whose shell is running a command: closing would stop it (`runs_command`). One process-table
    /// refresh for all of them. Blocking (tens of ms): call from a blocking task.
    pub fn running_children(&self, ids: &[TermId]) -> Vec<TermId> {
        let shells: Vec<(TermId, ShellState, sysinfo::Pid)> = ids
            .iter()
            .filter_map(|id| {
                let t = self.get(*id).ok()?;
                let state = t.shell.lock().unwrap().state;
                Some((*id, state, sysinfo::Pid::from_u32(t.child.lock().unwrap().process_id()?)))
            })
            .collect();
        if shells.is_empty() {
            return Vec::new();
        }
        let Ok(mut sys) = sysinfo::System::new() else { return Vec::new() };
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let children = |parent: sysinfo::Pid| sys.processes().iter().filter(|(_, p)| p.parent() == Some(parent)).map(|(pid, p)| (*pid, p.exe().map(Path::to_path_buf))).collect::<Vec<_>>();
        shells
            .into_iter()
            .filter(|(_, state, shell)| runs_command(*state, *shell, sys.process(*shell).and_then(|p| p.exe()), &children))
            .map(|(id, _, _)| id)
            .collect()
    }
}

/// Whether a shell runs a command (closing it would stop that command). Its integration only adds a warning
/// (`Running`), never removes one: at `Prompt` or `Input` a command can still run (PowerShell without PSReadLine never
/// leaves `Prompt`; a bash subshell `( make )`, a job `&` or a nested shell leave it at `Input`). Otherwise any child
/// process is a command, except a lone child that is another copy of the shell's program (same file name, another
/// executable: Git Bash's `bin/bash.exe` only launches `usr/bin/bash.exe`), whose own children count instead. A
/// subshell runs the shell's own executable: it is a command.
fn runs_command<P: Copy>(state: ShellState, shell: P, exe: Option<&Path>, children: &dyn Fn(P) -> Vec<(P, Option<PathBuf>)>) -> bool {
    if matches!(state, ShellState::Running) {
        return true;
    }
    let kids = children(shell);
    let same_name = |a: &Path, b: &Path| a.file_name().zip(b.file_name()).is_some_and(|(x, y)| x.eq_ignore_ascii_case(y));
    match (kids.as_slice(), exe) {
        ([(inner, Some(k))], Some(e)) if k != e && same_name(k, e) => !children(*inner).is_empty(),
        _ => !kids.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::RecordingSink;
    use std::sync::mpsc;

    /// Closing a terminal asks « Une commande est en cours » when one runs, whatever its integration says, and not for
    /// an idle Git Bash (its launcher always has a child).
    #[test]
    fn running_command_is_found_by_the_process_tree() {
        use std::path::PathBuf;
        let (launcher, bash) = (PathBuf::from("C:/Git/bin/bash.exe"), PathBuf::from("C:/Git/usr/bin/BASH.EXE"));
        let (pwsh, cargo, make) = (PathBuf::from("C:/Windows/powershell.exe"), PathBuf::from("C:/cargo.exe"), PathBuf::from("C:/Git/usr/bin/make.exe"));
        // 1: idle Git Bash (launcher → bash); 20: Git Bash running cargo; 30: Git Bash in a subshell `( make )`;
        // 40: a bash subshell with only builtins running; 10: PowerShell running cargo; 50: idle PowerShell.
        let tree = |pid: u32| -> Vec<(u32, Option<PathBuf>)> {
            match pid {
                1 => vec![(2, Some(bash.clone()))],
                20 => vec![(21, Some(bash.clone()))],
                21 => vec![(22, Some(cargo.clone()))],
                30 => vec![(31, Some(bash.clone()))],
                31 => vec![(32, Some(bash.clone()))],
                32 => vec![(33, Some(make.clone()))],
                40 => vec![(41, Some(bash.clone()))],
                10 => vec![(11, Some(cargo.clone()))],
                _ => vec![],
            }
        };
        let all = [ShellState::Unknown, ShellState::Prompt, ShellState::Input];
        for state in all {
            assert!(!runs_command(state, 1, Some(&launcher), &tree), "idle Git Bash: {state:?}");
            assert!(runs_command(state, 20, Some(&launcher), &tree), "Git Bash running cargo: {state:?}");
            assert!(runs_command(state, 30, Some(&launcher), &tree), "bash subshell `( make )` (state stays Input): {state:?}");
            // PowerShell without PSReadLine stays at Prompt the whole session.
            assert!(runs_command(state, 10, Some(&pwsh), &tree), "PowerShell running cargo: {state:?}");
            assert!(!runs_command(state, 50, Some(&pwsh), &tree), "idle PowerShell: {state:?}");
        }
        assert!(runs_command(ShellState::Input, 40, Some(&bash), &tree), "a subshell is the shell's own executable: a command");
        assert!(runs_command(ShellState::Running, 50, Some(&pwsh), &tree), "the integration adds the warning");
        assert!(runs_command(ShellState::Prompt, 40, None, &tree), "executable unknown: any child is a command");
    }

    struct Collector(mpsc::Sender<Vec<u8>>);
    impl TermOutput for Collector {
        fn send(&self, bytes: Vec<u8>) -> bool {
            self.0.send(bytes).is_ok()
        }
    }

    fn echo_cmd() -> CommandBuilder {
        let mut c = if cfg!(windows) { CommandBuilder::new("cmd.exe") } else { CommandBuilder::new("sh") };
        c.args(if cfg!(windows) { ["/c", "echo absinthe-ok"] } else { ["-c", "echo absinthe-ok"] });
        c
    }

    fn terminals() -> (Terminals, Arc<RecordingSink>, tempfile::TempDir) {
        let sink = Arc::new(RecordingSink::default());
        // A space and accents in every path: the scripts' folder, the shell's folder.
        let dir = tempfile::Builder::new().prefix("absinthe été ").tempdir().unwrap();
        (Terminals::new(sink.clone(), dir.path().join("shell")), sink, dir)
    }

    /// Output until `done` says so, at most `secs`.
    fn read_until(terms: &Terminals, id: TermId, rx: &mpsc::Receiver<Vec<u8>>, got: &mut Vec<u8>, secs: u64, mut done: impl FnMut(&[u8]) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(secs);
        while std::time::Instant::now() < deadline && !done(got) {
            if let Ok(b) = rx.recv_timeout(Duration::from_millis(200)) {
                // ConPTY asks for the cursor position (DSR) and waits for the answer.
                if b.windows(4).any(|w| w == b"\x1b[6n") {
                    terms.write(id, b"\x1b[1;1R").unwrap();
                }
                got.extend(b);
            }
        }
    }

    #[test]
    fn terminal_output_reaches_attached_view_and_history() {
        let (terms, _, _dir) = terminals();
        let (tx, rx) = mpsc::channel();
        let (seen_tx, seen_rx) = mpsc::channel();
        let observer: Observer = Box::new(move |b: &[u8]| { let _ = seen_tx.send(b.len()); });
        let id = terms.spawn_cmd(WorkspaceId(1), echo_cmd(), &std::env::temp_dir(), 80, 24, Some(observer)).unwrap();
        terms.attach(id, Box::new(Collector(tx))).unwrap();
        let mut got = Vec::new();
        read_until(&terms, id, &rx, &mut got, 10, |g| String::from_utf8_lossy(g).contains("absinthe-ok"));
        assert!(String::from_utf8_lossy(&got).contains("absinthe-ok"), "got: {:?}", String::from_utf8_lossy(&got));
        assert!(terms.bytes(id).unwrap() > 0);
        assert!(seen_rx.try_iter().sum::<usize>() > 0, "the observer saw the output");
        assert_eq!((terms.of(WorkspaceId(1)), terms.of(WorkspaceId(2))), (vec![id], vec![]), "each project its terminals");
        terms.kill(id);
        assert!(terms.bytes(id).is_err(), "killed terminal is forgotten");
    }

    /// Windows PowerShell 5.1 under the `Restricted` policy: the integration still runs (`-EncodedCommand`), and the
    /// states, the folder and the history follow a command.
    #[cfg(windows)]
    #[test]
    fn powershell_integration_under_restricted_policy() {
        let (terms, sink, dir) = terminals();
        let mut cmd = launch::shell_command(Path::new("powershell.exe"), launch::ShellKind::PowerShell, true, &dir.path().join("shell"));
        cmd.env("PSExecutionPolicyPreference", "Restricted");
        cmd.env("ABSINTHE_NONCE", "5eed");
        let ws = WorkspaceId(7);
        let id = terms.spawn_with(ws, cmd, launch::ShellKind::PowerShell, dir.path(), 120, 30, None, "5eed".into()).unwrap();
        let (tx, rx) = mpsc::channel();
        terms.attach(id, Box::new(Collector(tx))).unwrap();
        let states = || -> Vec<ShellState> {
            sink.0.lock().unwrap().iter().filter_map(|(_, e)| match e { CoreEvent::TerminalShell { term, state } if *term == id => Some(*state), _ => None }).collect()
        };
        let mut got = Vec::new();
        read_until(&terms, id, &rx, &mut got, 30, |_| terms.shell_state(id) == Ok(ShellState::Input));
        assert_eq!(terms.shell_state(id), Ok(ShellState::Input), "prompt shown; output: {:?}", String::from_utf8_lossy(&got));
        // The prompt's text lies between its marks, in the order of the output.
        let text = String::from_utf8_lossy(&got).into_owned();
        let (a, b) = (text.find("\x1b]633;A\x07").unwrap(), text.find("\x1b]633;B;5eed\x07").unwrap());
        assert!(text[a..b].contains("PS ") && text[a..b].contains('>'), "prompt between A and B: {:?}", &text[a..b]);
        assert_eq!(terms.cwd(id).unwrap().map(|p| p.canonicalize().unwrap_or_else(|e| panic!("{p:?}: {e}"))), Some(dir.path().canonicalize().unwrap()));

        let before = got.len();
        // An accepted suggestion is typed only while the shell waits for input.
        terms.write_if_input(id, b"Get-ExecutionPolicy").unwrap();
        terms.write(id, b"\r").unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |g| String::from_utf8_lossy(&g[before..]).contains("Restricted") && states().ends_with(&[ShellState::Input]) && states().contains(&ShellState::Running));
        assert!(String::from_utf8_lossy(&got[before..]).contains("Restricted"), "output: {:?}", String::from_utf8_lossy(&got[before..]));
        let seen = states();
        assert_eq!(seen[seen.len() - 3..], [ShellState::Running, ShellState::Prompt, ShellState::Input], "all: {seen:?}");
        assert_eq!(terms.history(ws), ["Get-ExecutionPolicy"]);
        assert!(terms.history(WorkspaceId(8)).is_empty(), "per project");

        // Non-ASCII command line (PowerShell 5.1 writes the console in its OEM code page): sent as UTF-8 \xHH.
        let before = got.len();
        terms.write(id, "echo 'été €'\r".as_bytes()).unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |g| String::from_utf8_lossy(&g[before..]).contains("\x1b]633;D") && terms.shell_state(id) == Ok(ShellState::Input));
        assert_eq!(terms.history(ws), ["Get-ExecutionPolicy", "echo 'été €'"]);

        // A running command printing the shell's marks without the terminal's nonce: still running.
        let before = got.len();
        terms.write(id, b"[Console]::Write(\"$([char]27)]633;B$([char]7)$([char]27)]633;B;bad$([char]7)\"); Start-Sleep 2\r").unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |g| String::from_utf8_lossy(&g[before..]).contains("\x1b]633;B;bad"));
        assert_eq!(terms.shell_state(id), Ok(ShellState::Running), "output: {:?}", String::from_utf8_lossy(&got[before..]));
        assert!(terms.write_if_input(id, b"calc").is_err(), "never into a running command");
        terms.forget_history(ws);
        assert!(terms.history(ws).is_empty(), "the project closed");
        terms.kill(id);
    }

    /// Git Bash (when installed): `--init-file`, the states around a command, then `vim` on the alternate screen.
    #[cfg(windows)]
    #[test]
    fn git_bash_integration_and_vim() {
        let bash = Path::new(r"C:\Program Files\Git\bin\bash.exe");
        if !bash.is_file() {
            eprintln!("Git Bash absent: test skipped");
            return;
        }
        let (terms, _, dir) = terminals();
        let ws = WorkspaceId(3);
        let id = terms.spawn(ws, Some(bash), true, dir.path(), 120, 30).unwrap();
        let (tx, rx) = mpsc::channel();
        terms.attach(id, Box::new(Collector(tx))).unwrap();
        let mut got = Vec::new();
        read_until(&terms, id, &rx, &mut got, 30, |_| terms.shell_state(id) == Ok(ShellState::Input));
        assert_eq!(terms.shell_state(id), Ok(ShellState::Input), "output: {:?}", String::from_utf8_lossy(&got));
        assert_eq!(terms.cwd(id).unwrap().map(|p| p.canonicalize().unwrap_or_else(|e| panic!("{p:?}: {e}"))), Some(dir.path().canonicalize().unwrap()), "Git Bash's /c/… folder as C:/…");

        let before = got.len();
        terms.write(id, b"echo 'a;b' | cat\r").unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |g| String::from_utf8_lossy(&g[before..]).contains("\x1b]633;D;0") && terms.shell_state(id) == Ok(ShellState::Input));
        assert_eq!(terms.history(ws), ["echo 'a;b' | cat"], "output: {:?}", String::from_utf8_lossy(&got[before..]));

        let before = got.len();
        terms.write(id, b"vim\r").unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |_| terms.shell_state(id) == Ok(ShellState::Running));
        assert_eq!(terms.shell_state(id), Ok(ShellState::Running), "output: {:?}", String::from_utf8_lossy(&got[before..]));
        let before = got.len();
        terms.write(id, b"\x1b:q!\r").unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |_| terms.shell_state(id) == Ok(ShellState::Input));
        assert_eq!(terms.shell_state(id), Ok(ShellState::Input), "output: {:?}", String::from_utf8_lossy(&got[before..]));
        assert_eq!(terms.history(ws), ["echo 'a;b' | cat", "vim"]);
        terms.kill(id);
    }

    /// Without PSReadLine (a screen reader, `Remove-Module PSReadLine` in a profile), no `C` can follow the prompt:
    /// the shell never says `Input`, so nothing is offered or intercepted while a command runs.
    #[cfg(windows)]
    #[test]
    fn powershell_without_enter_hook_never_reports_input() {
        let (terms, sink, dir) = terminals();
        let mut cmd = CommandBuilder::new("powershell.exe");
        let script = format!("Remove-Module PSReadLine\n{}", launch::POWERSHELL);
        cmd.args(["-NoProfile", "-NoLogo", "-NoExit", "-EncodedCommand", &launch::encoded(&script)]);
        cmd.env("ABSINTHE_NONCE", "1234abcd");
        let ws = WorkspaceId(9);
        let id = terms.spawn_with(ws, cmd, launch::ShellKind::PowerShell, dir.path(), 120, 30, None, "1234abcd".into()).unwrap();
        let (tx, rx) = mpsc::channel();
        terms.attach(id, Box::new(Collector(tx))).unwrap();
        let states = || -> Vec<ShellState> {
            sink.0.lock().unwrap().iter().filter_map(|(_, e)| match e { CoreEvent::TerminalShell { term, state } if *term == id => Some(*state), _ => None }).collect()
        };
        let mut got = Vec::new();
        read_until(&terms, id, &rx, &mut got, 30, |g| String::from_utf8_lossy(g).contains("PS "));
        read_until(&terms, id, &rx, &mut got, 2, |_| false);
        let before = got.len();
        terms.write(id, b"echo ('do'+'ne')\r").unwrap();
        read_until(&terms, id, &rx, &mut got, 30, |g| String::from_utf8_lossy(&g[before..]).matches("PS ").count() >= 1 && String::from_utf8_lossy(&g[before..]).contains("done"));
        read_until(&terms, id, &rx, &mut got, 2, |_| false);
        assert!(String::from_utf8_lossy(&got[before..]).contains("done"), "output: {:?}", String::from_utf8_lossy(&got));
        let seen = states();
        assert!(seen.contains(&ShellState::Prompt), "the prompt is marked: {seen:?}");
        assert!(!seen.contains(&ShellState::Input), "no Enter hook, no input state: {seen:?}");
        assert!(terms.history(ws).is_empty());
        terms.kill(id);
    }
}
