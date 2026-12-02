pub mod scrollback;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;

use scrollback::Scrollback;

const SCROLLBACK_BYTES: usize = 1 << 20;

struct Output {
    history: Scrollback,
    /// Bytes read from the PTY since spawn (what the shell side actually delivered).
    total: u64,
    /// Window currently displaying this terminal; `None` while no panel is attached.
    channel: Option<Channel<InvokeResponseBody>>,
}

struct Term {
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    output: Arc<Mutex<Output>>,
}

#[derive(Default)]
pub struct Terminals {
    next: AtomicU32,
    map: Mutex<HashMap<u32, Arc<Term>>>,
}

impl Terminals {
    fn get(&self, id: u32) -> Result<Arc<Term>, String> {
        self.map.lock().unwrap().get(&id).cloned().ok_or_else(|| format!("terminal {id} inconnu"))
    }

    /// Kills the shell; used when its panel is closed by the user (never when a panel moves).
    pub fn kill(&self, id: u32) {
        if let Some(t) = self.map.lock().unwrap().remove(&id) {
            let _ = t.child.lock().unwrap().kill();
        }
    }
}

fn default_shell() -> CommandBuilder {
    #[cfg(windows)]
    let cmd = CommandBuilder::new("powershell.exe");
    #[cfg(not(windows))]
    let cmd = CommandBuilder::new(std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into()));
    let mut cmd = cmd;
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        cmd.cwd(home);
    }
    cmd
}

#[tauri::command]
pub async fn spawn_terminal(state: State<'_, Terminals>, cols: u16, rows: u16) -> Result<u32, String> {
    let pair = native_pty_system()
        .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;
    let child = pair.slave.spawn_command(default_shell()).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    let output = Arc::new(Mutex::new(Output { history: Scrollback::new(SCROLLBACK_BYTES), total: 0, channel: None }));

    // The reader never blocks on the UI: with no window attached it only fills the history.
    let out = output.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut o = out.lock().unwrap();
            o.history.push(&buf[..n]);
            o.total += n as u64;
            if let Some(ch) = &o.channel {
                if ch.send(InvokeResponseBody::Raw(buf[..n].to_vec())).is_err() {
                    o.channel = None;
                }
            }
        }
        let mut o = out.lock().unwrap();
        let msg = b"\r\n[processus termin\xc3\xa9]\r\n";
        o.history.push(msg);
        if let Some(ch) = &o.channel {
            let _ = ch.send(InvokeResponseBody::Raw(msg.to_vec()));
        }
    });

    let id = state.next.fetch_add(1, Ordering::Relaxed) + 1;
    let term = Term { writer: Mutex::new(writer), master: Mutex::new(pair.master), child: Mutex::new(child), output };
    state.map.lock().unwrap().insert(id, Arc::new(term));
    Ok(id)
}

/// Replays the history then streams live output to `on_data`, replacing any previous window.
#[tauri::command]
pub async fn attach_terminal(state: State<'_, Terminals>, id: u32, on_data: Channel<InvokeResponseBody>) -> Result<(), String> {
    let term = state.get(id)?;
    let mut o = term.output.lock().unwrap();
    on_data.send(InvokeResponseBody::Raw(o.history.snapshot())).map_err(|e| e.to_string())?;
    o.channel = Some(on_data);
    Ok(())
}

#[tauri::command]
pub async fn write_terminal(state: State<'_, Terminals>, id: u32, data: String) -> Result<(), String> {
    let term = state.get(id)?;
    let mut w = term.writer.lock().unwrap();
    w.write_all(data.as_bytes()).and_then(|_| w.flush()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn resize_terminal(state: State<'_, Terminals>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let term = state.get(id)?;
    let m = term.master.lock().unwrap();
    m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| e.to_string())
}

/// Bytes received from the PTY since the terminal started (measurement aid).
#[tauri::command]
pub async fn terminal_bytes(state: State<'_, Terminals>, id: u32) -> Result<u64, String> {
    Ok(state.get(id)?.output.lock().unwrap().total)
}
