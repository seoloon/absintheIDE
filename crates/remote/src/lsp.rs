//! Language servers on the remote machine. The server speaks `file:///srv/x/a.rs`, the core knows that file as
//! `file:///@ssh/<host>/srv/x/a.rs`: each message is translated at the pipe (`Content-Length` framing redone).
use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

use absinthe_core::host::{Process, split_virtual};
use absinthe_lsp::config::ServerConfig;
use absinthe_lsp::process::{Launcher, Missing};
use absinthe_lsp::supervisor::BoxFuture;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::connection::{Connection, shell_quote};
use crate::exec::command_line;

/// The server's message, written the core's way (`to_core`) or the server's (`!to_core`).
pub fn translate(body: &str, host: &str, to_core: bool) -> String {
    let marked = format!("file:///@ssh/{host}/");
    if to_core { body.replace("file:///", &marked) } else { body.replace(&marked, "file:///") }
}

/// Reads one `Content-Length` frame; `None` at the end of the stream.
async fn read_frame(r: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<String>> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if r.read(&mut byte).await? == 0 {
            return Ok(None);
        }
        head.push(byte[0]);
        if head.len() > 4096 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, tr!("rs.remote.lsp.lsp_header_too_long")));
        }
    }
    let head = String::from_utf8_lossy(&head).to_lowercase();
    let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Content-Length absent"))?;
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

async fn write_frame(w: &mut (impl AsyncWrite + Unpin), body: &str) -> io::Result<()> {
    w.write_all(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes()).await?;
    w.write_all(body.as_bytes()).await?;
    w.flush().await
}

/// Frames from `from` to `to`, translated, until either ends.
async fn pump(mut from: impl AsyncRead + Unpin, mut to: impl AsyncWrite + Unpin, host: String, to_core: bool) {
    while let Ok(Some(body)) = read_frame(&mut from).await {
        if write_frame(&mut to, &translate(&body, &host, to_core)).await.is_err() {
            break;
        }
    }
}

pub struct RemoteLauncher {
    pub conn: Arc<Connection>,
}

impl Launcher for RemoteLauncher {
    fn prepare<'a>(&'a self, cfg: &'a ServerConfig, _cwd: &'a Path) -> BoxFuture<'a, Result<(String, Vec<String>), Missing>> {
        Box::pin(async move {
            // The server must be on the host's PATH: nothing is installed over SSH behind the user's back.
            let found = self.conn.exec(&format!("command -v {}", shell_quote(&cfg.command))).await.is_ok_and(|o| o.code == Some(0));
            if found { Ok((cfg.command.clone(), cfg.args.clone())) } else { Err((tr!("rs.remote.lsp.is_not_installed_on_the", a0 = cfg.command, a1 = self.conn.config.alias), None)) }
        })
    }

    fn launch(&self, command: &str, args: &[String], cwd: &Path, env: &BTreeMap<String, String>) -> io::Result<Process> {
        let (host, posix) = split_virtual(cwd).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.lsp.the_folder_is_not_on")))?;
        let env: Vec<(String, String)> = env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let line = command_line(command, args, &posix, &env)?;
        let conn = self.conn.clone();
        let channel = tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(conn.open_exec(&line))).map_err(|e| io::Error::other(e.to_string()))?;
        let stdin = channel.make_writer();
        let mut channel = channel;
        let ((core_in, server_in), (server_out_w, core_out), (err_w, err_r)) = (tokio::io::duplex(1 << 16), tokio::io::duplex(1 << 16), tokio::io::duplex(1 << 16));
        // The core writes `core_in`; its frames go, translated, to the server.
        let to_server = tokio::spawn(pump(server_in, stdin, host.clone(), false));
        // The server's output (channel data) is rebuilt into frames for the core.
        let (mut out_w, mut err_w) = (server_out_w, err_w);
        let (from_server_r, from_server_w) = tokio::io::duplex(1 << 16);
        let mut from_server_w = from_server_w;
        let pipe = tokio::spawn(async move {
            while let Some(msg) = channel.wait().await {
                match msg {
                    russh::ChannelMsg::Data { data } => { if from_server_w.write_all(&data).await.is_err() { break; } }
                    russh::ChannelMsg::ExtendedData { data, .. } => { let _ = err_w.write_all(&data).await; }
                    _ => {}
                }
            }
        });
        let to_core = tokio::spawn(async move { pump(from_server_r, &mut out_w, host, true).await });
        let guard = Guards(vec![to_server, pipe, to_core]);
        Ok(Process { stdin: Box::new(core_in), stdout: Box::new(core_out), stderr: Box::new(err_r), guard: Box::new(guard), pid: None })
    }
}

struct Guards(Vec<tokio::task::JoinHandle<()>>);

impl Drop for Guards {
    fn drop(&mut self) {
        for t in &self.0 {
            t.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_are_translated_both_ways() {
        let from_server = r#"{"uri":"file:///srv/x/a.rs","x":"file:///srv/y"}"#;
        let core = translate(from_server, "vps", true);
        assert_eq!(core, r#"{"uri":"file:///@ssh/vps/srv/x/a.rs","x":"file:///@ssh/vps/srv/y"}"#);
        assert_eq!(translate(&core, "vps", false), from_server);
    }

    #[tokio::test]
    async fn frames_are_reframed_with_the_new_length() {
        let (mut a, b) = tokio::io::duplex(1024);
        let (c, mut d) = tokio::io::duplex(1024);
        let body = r#"{"uri":"file:///@ssh/vps/p"}"#;
        write_frame(&mut a, body).await.unwrap();
        drop(a);
        pump(b, c, "vps".into(), false).await;
        let got = read_frame(&mut d).await.unwrap().unwrap();
        assert_eq!(got, r#"{"uri":"file:///p"}"#);
    }
}
