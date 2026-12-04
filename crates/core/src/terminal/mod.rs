//! Integrated terminals: PTY processes owned by the core, displayed by whichever window shows their panel.
//! The PTY never blocks on the UI: with no view attached its output only fills the history; with a view
//! attached, the reader pauses while too much output is unacknowledged (flow control, ADR 0005).
pub mod flow;
pub mod scrollback;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::ids::TermId;
use flow::Flow;
use scrollback::Scrollback;

pub const SCROLLBACK_BYTES: usize = 1 << 20;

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

struct Term {
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

#[derive(Default)]
pub struct Terminals {
    next: AtomicU32,
    map: Mutex<HashMap<TermId, Arc<Term>>>,
}

/// PowerShell on Windows, `$SHELL` (else zsh) elsewhere.
pub fn default_shell() -> CommandBuilder {
    if cfg!(windows) {
        CommandBuilder::new("powershell.exe")
    } else {
        CommandBuilder::new(std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into()))
    }
}

/// Name shown on terminal tabs: the shell's program name ("powershell", "zsh").
pub fn default_shell_name() -> String {
    let prog = default_shell().get_argv().first().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
    std::path::Path::new(&prog).file_stem().map_or(prog.clone(), |s| s.to_string_lossy().into_owned())
}

fn reader_loop(mut reader: Box<dyn Read + Send>, shared: Arc<(Mutex<Shared>, Condvar)>, mut observer: Option<Observer>) {
    let (lock, cvar) = &*shared;
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if let Some(see) = observer.as_mut() {
            see(&buf[..n]);
        }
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
    let mut s = lock.lock().unwrap();
    let msg = "\r\n[processus terminé]\r\n".as_bytes();
    s.history.push(msg);
    if let Some(o) = &s.out {
        o.send(msg.to_vec());
    }
}

impl Terminals {
    fn get(&self, id: TermId) -> Result<Arc<Term>, String> {
        self.map.lock().unwrap().get(&id).cloned().ok_or_else(|| format!("terminal {id} inconnu"))
    }

    pub fn spawn(&self, cwd: &Path, cols: u16, rows: u16) -> Result<TermId, String> {
        self.spawn_cmd(default_shell(), cwd, cols, rows, None)
    }

    /// `cmd` in a new PTY (its environment: `CommandBuilder::env`); `observer` sees its output first.
    pub fn spawn_cmd(&self, mut cmd: CommandBuilder, cwd: &Path, cols: u16, rows: u16, observer: Option<Observer>) -> Result<TermId, String> {
        cmd.cwd(cwd);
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
        let id = TermId(self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let term = Term { writer: Mutex::new(writer), master: Mutex::new(pair.master), child: Mutex::new(child), shared };
        self.map.lock().unwrap().insert(id, Arc::new(term));
        Ok(id)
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

    pub fn write(&self, id: TermId, data: &[u8]) -> Result<(), String> {
        let term = self.get(id)?;
        let mut w = term.writer.lock().unwrap();
        w.write_all(data).and_then(|_| w.flush()).map_err(|e| e.to_string())
    }

    pub fn resize(&self, id: TermId, cols: u16, rows: u16) -> Result<(), String> {
        let term = self.get(id)?;
        let m = term.master.lock().unwrap();
        m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| e.to_string())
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
        let status = term.child.lock().unwrap().try_wait().map_err(|e| e.to_string())?;
        Ok(status.map(|s| s.success()))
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

    /// Those of `ids` whose shell is running a command (has a child process): closing would stop it.
    /// One process-table refresh for all of them. Blocking (tens of ms): call from a blocking task.
    pub fn running_children(&self, ids: &[TermId]) -> Vec<TermId> {
        let shells: Vec<(TermId, sysinfo::Pid)> = ids
            .iter()
            .filter_map(|id| Some((*id, sysinfo::Pid::from_u32(self.get(*id).ok()?.child.lock().unwrap().process_id()?))))
            .collect();
        if shells.is_empty() {
            return Vec::new();
        }
        let Ok(mut sys) = sysinfo::System::new() else { return Vec::new() };
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        shells.into_iter().filter(|(_, shell)| sys.processes().values().any(|p| p.parent() == Some(*shell))).map(|(id, _)| id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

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

    #[test]
    fn terminal_output_reaches_attached_view_and_history() {
        let terms = Terminals::default();
        let (tx, rx) = mpsc::channel();
        let (seen_tx, seen_rx) = mpsc::channel();
        let observer: Observer = Box::new(move |b: &[u8]| { let _ = seen_tx.send(b.len()); });
        let id = terms.spawn_cmd(echo_cmd(), &std::env::temp_dir(), 80, 24, Some(observer)).unwrap();
        terms.attach(id, Box::new(Collector(tx))).unwrap();
        let mut got = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline && !String::from_utf8_lossy(&got).contains("absinthe-ok") {
            if let Ok(b) = rx.recv_timeout(Duration::from_millis(200)) {
                // ConPTY asks for the cursor position (DSR) and waits for the answer, as xterm.js gives it.
                if b.windows(4).any(|w| w == b"\x1b[6n") {
                    terms.write(id, b"\x1b[1;1R").unwrap();
                }
                got.extend(b);
            }
        }
        assert!(String::from_utf8_lossy(&got).contains("absinthe-ok"), "got: {:?}", String::from_utf8_lossy(&got));
        assert!(terms.bytes(id).unwrap() > 0);
        assert!(seen_rx.try_iter().sum::<usize>() > 0, "the observer saw the output");
        terms.kill(id);
        assert!(terms.bytes(id).is_err(), "killed terminal is forgotten");
    }
}
