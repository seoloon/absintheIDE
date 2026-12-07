//! `git` on the remote machine, for the project's repository: the same commands as the local runner, run over SSH in
//! the project's folder. The paths git prints (`rev-parse`) come back as the core's virtual paths.
use absinthe_i18n::tr;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::Arc;

use absinthe_core::host::{split_virtual, virtual_path};
use absinthe_git::runner::{BoxFuture, GitOutput, GitRunner};
use tokio_util::sync::CancellationToken;

use crate::connection::{Connection, shell_quote};

pub struct RemoteGit {
    pub host: String,
    pub conn: Arc<Connection>,
}

/// The remote command line for `git args` in `cwd` (POSIX), with the same environment the local runner sets.
pub fn command_line(cwd: &str, args: &[String], read_only: bool) -> String {
    let fixed: &[&str] = if read_only { &["-c", "core.quotepath=false", "-c", "color.ui=false", "-c", "core.fsmonitor=false"] } else { &["-c", "core.quotepath=false", "-c", "color.ui=false"] };
    let env = if read_only { "GIT_OPTIONAL_LOCKS=0" } else { "GIT_EDITOR=true GIT_SEQUENCE_EDITOR=true" };
    let words: Vec<String> = fixed.iter().map(|s| s.to_string()).chain(args.iter().cloned()).map(|a| shell_quote(&a)).collect();
    format!("cd {} && GIT_TERMINAL_PROMPT=0 GIT_PAGER=cat {env} exec git {}", shell_quote(cwd), words.join(" "))
}

impl GitRunner for RemoteGit {
    fn run(&self, cwd: &Path, args: &[OsString], stdin: Option<Vec<u8>>, read_only: bool, cancel: CancellationToken) -> BoxFuture<'static, io::Result<GitOutput>> {
        let (host, conn) = (self.host.clone(), self.conn.clone());
        let cwd = split_virtual(cwd).map(|(_, p)| p);
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        Box::pin(async move {
            let cwd = cwd.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.git.the_folder_is_not_on")))?;
            let line = command_line(&cwd, &args, read_only);
            let out = tokio::select! {
                r = conn.exec_with_stdin(&line, stdin) => r.map_err(|e| io::Error::other(e.to_string()))?,
                () = cancel.cancelled() => return Err(io::Error::from(io::ErrorKind::Interrupted)),
            };
            let mut stdout = out.stdout;
            // `rev-parse --path-format=absolute` prints host paths: the core knows them as virtual paths.
            if args.iter().any(|a| a == "--show-toplevel") {
                let text = String::from_utf8_lossy(&stdout).into_owned();
                stdout = text.lines().map(|l| if l.starts_with('/') { virtual_path(&host, l).map_or_else(|_| l.to_string(), |p| p.to_string_lossy().into_owned()) } else { l.to_string() }).collect::<Vec<_>>().join("\n").into_bytes();
                stdout.push(b'\n');
            }
            Ok(GitOutput { status: out.code.unwrap_or(-1), stdout, stderr: String::from_utf8_lossy(&out.stderr).into_owned() })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_is_quoted_and_read_only_is_safe() {
        let l = command_line("/srv/my x", &["status".into(), "a b".into()], true);
        assert_eq!(l, "cd '/srv/my x' && GIT_TERMINAL_PROMPT=0 GIT_PAGER=cat GIT_OPTIONAL_LOCKS=0 exec git -c core.quotepath=false -c color.ui=false -c core.fsmonitor=false status 'a b'");
        assert!(command_line("/x", &[], false).contains("GIT_EDITOR=true") && !command_line("/x", &[], false).contains("fsmonitor"));
    }
}
