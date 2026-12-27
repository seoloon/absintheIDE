//! Discord « Rich Presence » (off by default): the project and the language of the last editor focused, never a file
//! name, over Discord's local pipe.
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::*;

use crate::shell::Shell;
use crate::workbench::Benches;

const APP_ID: &str = "1586755730625667247";

/// What is shown: the project's name, the language if a file is open.
type Shown = Option<(String, Option<String>)>;

pub fn start(shell: &Arc<Shell>, cx: &mut App) {
    let (tx, rx) = mpsc::channel::<Shown>();
    // The pipe blocks: its own thread, which ends with the app.
    std::thread::spawn(move || run(rx));
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        let mut last: Shown = None;
        loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let shown = cx.update(|cx| {
                if !crate::settings::current(&shell, cx).discord_presence {
                    return None;
                }
                // Another program in front: what was shown stays, while a project is open.
                shown(cx).or_else(|| last.clone().filter(|_| cx.try_global::<Benches>().is_some_and(|b| b.0.values().any(|w| w.upgrade().is_some()))))
            });
            last = shown.clone();
            // Sent each time: the thread ignores what did not change, and tries again while Discord is not there.
            if tx.send(shown).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn shown(cx: &mut App) -> Shown {
    let window = cx.active_window()?;
    let bench = cx.try_global::<Benches>()?.0.get(&window)?.upgrade()?;
    Some(bench.read(cx).presence(window, cx))
}

fn run(rx: mpsc::Receiver<Shown>) {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut pipe: Option<Box<dyn Pipe>> = None;
    let mut sent: Shown = None;
    let mut tried: Option<Instant> = None;
    for shown in rx {
        let Some((project, language)) = shown.clone() else {
            // Closing the pipe takes the presence down.
            (pipe, sent) = (None, None);
            continue;
        };
        if pipe.is_some() && !due(shown == sent, tried) {
            continue;
        }
        // Discord takes five updates per 20 s.
        if tried.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            continue;
        }
        tried = Some(Instant::now());
        let mut open = match pipe.take() {
            Some(p) => p,
            None => match connect() {
                Ok(p) => p,
                Err(_) => continue,
            },
        };
        let mut activity = serde_json::json!({ "details": project, "timestamps": { "start": since } });
        if let Some(language) = language {
            activity["state"] = language.into();
        }
        let command = serde_json::json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": since.to_string() });
        match exchange(&mut *open, 1, &command) {
            Ok(()) => (pipe, sent) = (Some(open), shown),
            Err(e) => tracing::debug!("présence Discord : {e}"),
        }
    }
}

/// A change is sent; the same again once a minute, which is how a Discord restarted since is noticed.
fn due(unchanged: bool, sent_at: Option<Instant>) -> bool {
    !unchanged || sent_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
}

trait Pipe: Read + Write {}
impl<T: Read + Write> Pipe for T {}

/// The first of Discord's ten pipes that answers, the handshake done.
fn connect() -> io::Result<Box<dyn Pipe>> {
    for n in 0..10 {
        #[cfg(windows)]
        let opened = {
            use std::os::windows::fs::OpenOptionsExt as _;
            // Anyone may have made a pipe of this name: its server learns who we are, and cannot act as us
            // (SECURITY_IDENTIFICATION).
            std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x0001_0000).open(format!(r"\\.\pipe\discord-ipc-{n}"))
        };
        #[cfg(unix)]
        let opened = {
            let dir = std::env::var_os("XDG_RUNTIME_DIR").or_else(|| std::env::var_os("TMPDIR")).unwrap_or_else(|| "/tmp".into());
            std::os::unix::net::UnixStream::connect(std::path::Path::new(&dir).join(format!("discord-ipc-{n}")))
        };
        let Ok(mut pipe) = opened else { continue };
        exchange(&mut pipe, 0, &serde_json::json!({ "v": 1, "client_id": APP_ID }))?;
        return Ok(Box::new(pipe));
    }
    Err(io::ErrorKind::NotFound.into())
}

/// A frame: the opcode, the length (both little-endian), then the JSON.
fn frame(op: u32, body: &serde_json::Value) -> Vec<u8> {
    let body = body.to_string();
    [&op.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body.as_bytes()].concat()
}

/// Sends a frame and reads Discord's answer to it.
fn exchange(pipe: &mut (impl Read + Write + ?Sized), op: u32, body: &serde_json::Value) -> io::Result<()> {
    pipe.write_all(&frame(op, body))?;
    let mut head = [0; 8];
    pipe.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]).min(64 * 1024);
    pipe.read_exact(&mut vec![0; len as usize])?;
    // 2: Discord closes (unknown application, bad handshake).
    if u32::from_le_bytes([head[0], head[1], head[2], head[3]]) == 2 {
        return Err(io::ErrorKind::ConnectionAborted.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_presence_is_sent_again_after_a_minute() {
        use std::time::{Duration, Instant};
        assert!(super::due(false, Some(Instant::now())));
        assert!(!super::due(true, Some(Instant::now())));
        assert!(Instant::now().checked_sub(Duration::from_secs(61)).is_none_or(|t| super::due(true, Some(t))));
    }

    #[test]
    fn a_frame_is_opcode_length_and_json() {
        let f = super::frame(1, &serde_json::json!({ "a": 1 }));
        assert_eq!(f, b"\x01\0\0\0\x07\0\0\0{\"a\":1}");
    }
}
