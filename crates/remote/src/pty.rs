//! A terminal on the remote machine: an SSH channel with a PTY running the user's login shell in the project's folder.
//! The core's terminal reads and writes with blocking calls; one task here carries bytes between them and the channel.
use std::io::{Read, Write};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};

use absinthe_core::terminal::{PtyChild, RemotePty};
use tokio::sync::mpsc;

use crate::connection::{Connection, shell_quote};

enum Control {
    Input(Vec<u8>),
    Resize(u16, u16),
    Kill,
}

struct Reader(std_mpsc::Receiver<Vec<u8>>, Vec<u8>);

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            match self.0.recv() {
                Ok(b) => self.1 = b,
                Err(_) => return Ok(0), // the channel ended
            }
        }
        let n = self.1.len().min(buf.len());
        buf[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

struct Writer(mpsc::UnboundedSender<Control>);

impl Write for Writer {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.send(Control::Input(data.to_vec())).map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Child {
    ctl: mpsc::UnboundedSender<Control>,
    status: Arc<Mutex<Option<bool>>>,
}

impl PtyChild for Child {
    fn try_wait(&mut self) -> std::io::Result<Option<bool>> {
        Ok(*self.status.lock().unwrap())
    }
    fn kill(&mut self) -> std::io::Result<()> {
        let _ = self.ctl.send(Control::Kill);
        Ok(())
    }
    fn process_id(&self) -> Option<u32> {
        None
    }
}

/// `cd <cwd> && K=V … exec "${SHELL:-/bin/sh}" -l`: the user's own shell, started where the project is.
pub fn shell_line(cwd: &str, env: &[(String, String)]) -> String {
    let vars: String = env.iter().filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(|(k, v)| format!("{k}={} ", shell_quote(v))).collect();
    format!("cd {} && exec env {vars}\"${{SHELL:-/bin/sh}}\" -l", shell_quote(cwd))
}

pub async fn open(conn: &Connection, cwd: &str, env: &[(String, String)], cols: u16, rows: u16) -> Result<RemotePty, String> {
    let mut channel = conn.open_exec_pty(&shell_line(cwd, env), cols, rows).await.map_err(|e| e.to_string())?;
    let (out_tx, out_rx) = std_mpsc::channel::<Vec<u8>>();
    let (ctl_tx, mut ctl_rx) = mpsc::unbounded_channel::<Control>();
    let status = Arc::new(Mutex::new(None));
    let done = status.clone();
    tokio::spawn(async move {
        let mut code = None;
        loop {
            tokio::select! {
                msg = channel.wait() => match msg {
                    Some(russh::ChannelMsg::Data { data } | russh::ChannelMsg::ExtendedData { data, .. }) => { if out_tx.send(data.to_vec()).is_err() { break; } }
                    Some(russh::ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
                    Some(russh::ChannelMsg::Close) | None => break,
                    _ => {}
                },
                ctl = ctl_rx.recv() => match ctl {
                    Some(Control::Input(b)) => { if channel.data(&b[..]).await.is_err() { break; } }
                    Some(Control::Resize(c, r)) => { let _ = channel.window_change(u32::from(c), u32::from(r), 0, 0).await; }
                    Some(Control::Kill) | None => { let _ = channel.close().await; break; }
                },
            }
        }
        *done.lock().unwrap() = Some(code == Some(0));
        // `out_tx` drops here: the reader returns 0 and the terminal says « processus terminé ».
    });
    let resize_tx = ctl_tx.clone();
    Ok(RemotePty {
        reader: Box::new(Reader(out_rx, Vec::new())),
        writer: Box::new(Writer(ctl_tx.clone())),
        resize: Box::new(move |c, r| resize_tx.send(Control::Resize(c, r)).map_err(|e| e.to_string())),
        child: Box::new(Child { ctl: ctl_tx, status }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_line_quotes_folder_and_variables() {
        assert_eq!(shell_line("/srv/my x", &[("A".into(), "1 2".into()), ("bad key".into(), "v".into())]), "cd '/srv/my x' && exec env A='1 2' \"${SHELL:-/bin/sh}\" -l");
    }
}
