//! Processes on the remote machine as the core's `Exec`: a command line built with POSIX quoting (the program, every
//! argument, the folder), its streams carried by one SSH channel, ended when the `Process` is dropped.
use absinthe_i18n::tr;
use std::io;
use std::path::Path;
use std::sync::Arc;

use absinthe_core::host::{Exec, Process};
use async_trait::async_trait;
use tokio::io::AsyncWriteExt;

use crate::connection::{Connection, shell_quote};

pub struct SshExec {
    conn: Arc<Connection>,
}

impl SshExec {
    pub fn new(conn: Arc<Connection>) -> Self {
        Self { conn }
    }
}

/// `cd <cwd> && env K=V exec <program> <args>`: nothing is interpreted by the remote shell but the structure.
pub fn command_line(program: &str, args: &[String], cwd: &str, env: &[(String, String)]) -> io::Result<String> {
    if cwd.contains('\\') || program.contains('\\') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.exec.a_backslash_never_goes_to")));
    }
    if let Some((k, _)) = env.iter().find(|(k, _)| k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.exec.variable_name_refused", k = format!("{:?}", k))));
    }
    let vars: String = env.iter().map(|(k, v)| format!("{k}={} ", shell_quote(v))).collect();
    let words: Vec<String> = std::iter::once(program).chain(args.iter().map(String::as_str)).map(shell_quote).collect();
    Ok(format!("cd {} && exec env {vars}{}", shell_quote(cwd), words.join(" ")))
}

/// Dropping it ends the pump task, which drops the channel and so closes it: the remote process ends.
struct Guard(tokio::task::JoinHandle<()>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[async_trait]
impl Exec for SshExec {
    async fn spawn(&self, program: &str, args: &[String], cwd: &Path, env: &[(String, String)]) -> io::Result<Process> {
        let cwd = cwd.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.exec.unreadable_folder")))?;
        let line = command_line(program, args, cwd, env)?;
        let mut channel = self.conn.open_exec(&line).await.map_err(|e| io::Error::other(e.to_string()))?;
        let stdin = channel.make_writer();
        let ((mut out_w, out_r), (mut err_w, err_r)) = (tokio::io::duplex(1 << 16), tokio::io::duplex(1 << 16));
        let pump = tokio::spawn(async move {
            while let Some(msg) = channel.wait().await {
                let sent = match msg {
                    russh::ChannelMsg::Data { data } => out_w.write_all(&data).await,
                    russh::ChannelMsg::ExtendedData { data, .. } => err_w.write_all(&data).await,
                    _ => Ok(()),
                };
                if sent.is_err() {
                    break;
                }
            }
            // Dropping both writers ends the streams: « the process is gone ».
        });
        Ok(Process { stdin: Box::new(stdin), stdout: Box::new(out_r), stderr: Box::new(err_r), guard: Box::new(Guard(pump)), pid: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backslash_never_reaches_remote() {
        assert!(command_line("ls", &[], "C:\\x", &[]).is_err());
        assert!(command_line("a\\b", &[], "/x", &[]).is_err());
        assert!(command_line("ls", &[], "/x", &[("BAD KEY".into(), "v".into())]).is_err());
    }

    #[test]
    fn command_line_quotes_every_word() {
        let l = command_line("rg", &["--json".into(), "a b".into(), "it's".into()], "/srv/my x", &[("A".into(), "1 2".into())]).unwrap();
        assert_eq!(l, "cd '/srv/my x' && exec env A='1 2' rg --json 'a b' 'it'\\''s'");
    }
}
