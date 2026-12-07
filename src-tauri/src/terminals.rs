//! Terminal commands: the core owns the PTYs; a window's channel receives raw output bytes.
use absinthe_i18n::tr;
use std::path::Path;

use absinthe_core::ids::{TermId, WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::launch::{shells, ShellChoice};
use absinthe_core::terminal::shell::ShellState;
use absinthe_core::terminal::{default_shell_name, shell_name, TermOutput, Terminals};
use tauri::ipc::{Channel, InvokeResponseBody};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;
use crate::windows::{add_titled_panel, schedule_save};

/// Raw bytes (an `ArrayBuffer` in JS): a `Vec<u8>` would be serialized as a JSON number array.
struct ChannelOutput(Channel<InvokeResponseBody>);

impl TermOutput for ChannelOutput {
    fn send(&self, bytes: Vec<u8>) -> bool {
        self.0.send(InvokeResponseBody::Raw(bytes)).is_ok()
    }
}

/// A new shell of project `ws` in `dir`, as « Réglages › Terminal » says (integration on or off). `chosen`: the shell
/// chosen there (when its program is still there); else the default one, for a line the IDE types (quoted for it).
/// Also the tab's title: the shell's name.
pub fn spawn_shell(core: &Core, terms: &Terminals, ws: WorkspaceId, dir: &Path, chosen: bool) -> Result<(TermId, String), String> {
    if let Some((alias, posix)) = absinthe_core::host::split_virtual(dir) {
        let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.terminals.the_host_is_not_connected", alias = alias))?;
        let env = terms.env_of(ws);
        let handle = tauri::async_runtime::handle().inner().clone();
        // Called from async commands on the multi-thread runtime: blocking here waits for the channel to open.
        let pty = tokio::task::block_in_place(|| handle.block_on(absinthe_remote::pty::open(&conn, &posix, &env, 80, 24)))?;
        return Ok((terms.spawn_remote(ws, pty, dir)?, format!("ssh {alias}")));
    }
    let settings = core.store.load_settings();
    let shell = settings.terminal_shell.as_deref().map(Path::new).filter(|p| chosen && p.is_file());
    let title = shell.map_or_else(default_shell_name, shell_name);
    Ok((terms.spawn(ws, shell, settings.shell_integration, dir, 80, 24)?, title))
}

/// New terminal in the project root, or in `cwd` (« Ouvrir un terminal ici »: a folder of the project), shown in `window`.
#[tauri::command]
pub async fn open_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, cwd: Option<String>) -> Result<PanelInfo, String> {
    open_in(app, core, terms, window, cwd, true).await
}

/// `open_terminal`, for a line the IDE then types (`type_when_ready`): `chosen` false, the default shell.
pub async fn open_in(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, cwd: Option<String>, chosen: bool) -> Result<PanelInfo, String> {
    let (ws, root) = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or(tr!("rs.app.terminals.window_without_a_project"))?;
        (ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.terminals.project_closed"))?)
    };
    let dir = match cwd {
        Some(c) => crate::projects::confined(&core, ws, &c)?,
        None => root,
    };
    let (term_id, title) = spawn_shell(&core, &terms, ws, &dir, chosen)?;
    let info = add_titled_panel(&core, ws, &window, None, PanelKind::Terminal { term_id }, None, title)?;
    schedule_save(&app, ws);
    Ok(info)
}

/// Types `line` then Enter in the terminal, visibly, once its shell is up: as soon as its integration says it waits
/// for input; without integration, after its first output, when it has been quiet for 500 ms (at most 15 s), so the
/// keys reach the prompt and not ConPTY's start-up exchange.
/// Whatever was typed meanwhile is cleared first: only `line` runs. The window focuses the terminal afterwards.
// shortcut: without integration (setting off, no PSReadLine), "quiet for 500 ms" guesses that the prompt is up; a
// shell profile that prints after a longer pause gets the line early (still shown and run).
pub async fn type_when_ready(app: AppHandle, id: TermId, line: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    let (mut seen, mut quiet_since) = (0, start);
    while start.elapsed() < Duration::from_secs(15) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let terms = app.state::<Terminals>();
        let n = terms.bytes(id).map_err(|_| tr!("rs.app.terminals.the_terminal_was_closed_before").to_string())?;
        if terms.shell_state(id) == Ok(ShellState::Input) {
            break;
        }
        if n != seen {
            (seen, quiet_since) = (n, std::time::Instant::now());
        } else if n > 0 && quiet_since.elapsed() >= Duration::from_millis(500) {
            break;
        }
    }
    // In the same write (no gap for a key to slip in): Ctrl+Home deletes the input before the cursor in PowerShell
    // and cmd (checked on PowerShell 5.1, also with keys typed while it starts), Ctrl+U in zsh and bash.
    let clear = if cfg!(windows) { "\x1b[1;5H" } else { "\x15" };
    write_terminal(app, id, format!("{clear}{line}\r")).await
}

#[tauri::command]
pub async fn attach_terminal(terms: State<'_, Terminals>, id: TermId, on_data: Channel<InvokeResponseBody>) -> Result<(), String> {
    terms.attach(id, Box::new(ChannelOutput(on_data)))
}

/// The PTY write blocks while the shell does not read (full pipe): never on an async worker.
#[tauri::command]
pub async fn write_terminal(app: AppHandle, id: TermId, data: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Terminals>().write(id, data.as_bytes())).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn resize_terminal(terms: State<'_, Terminals>, id: TermId, cols: u16, rows: u16) -> Result<(), String> {
    terms.resize(id, cols, rows)
}

/// The view rendered `bytes` more bytes (flow control).
#[tauri::command]
pub async fn ack_terminal(terms: State<'_, Terminals>, id: TermId, bytes: u64) -> Result<(), String> {
    terms.ack(id, bytes)
}

/// « Réglages › Terminal »: the shells found on this machine, the default one first.
#[tauri::command]
pub async fn terminal_shells() -> Result<Vec<ShellChoice>, String> {
    tauri::async_runtime::spawn_blocking(shells).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn terminal_bytes(terms: State<'_, Terminals>, id: TermId) -> Result<u64, String> {
    terms.bytes(id)
}
