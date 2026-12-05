//! Running `git`. A trait so Phase 5 can run it over SSH and tests can fake it.

use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;

use absinthe_core::process;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug)]
pub struct GitOutput {
    /// Exit code (-1 when ended by a signal).
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

pub trait GitRunner: Send + Sync {
    /// `git <args>` in `cwd`, fed `stdin`. `read_only`: takes no optional lock (a status while the user commits in
    /// a terminal). Cancelling kills git and yields `ErrorKind::Interrupted`.
    fn run(&self, cwd: &Path, args: &[OsString], stdin: Option<Vec<u8>>, read_only: bool, cancel: CancellationToken) -> BoxFuture<'static, io::Result<GitOutput>>;
}

/// The arguments `git` gets. A read (a status the IDE starts by itself) never runs a program the repository's config
/// names: `core.fsmonitor` can be a hook path in an untrusted clone. In restricted mode (`no_hooks`), neither does a
/// write: hooks are looked for in an empty folder.
fn command_args(args: &[OsString], read_only: bool, no_hooks: Option<&Path>) -> Vec<OsString> {
    let fixed: &[&str] = if read_only || no_hooks.is_some() { &["-c", "core.quotepath=false", "-c", "color.ui=false", "-c", "core.fsmonitor=false"] } else { &["-c", "core.quotepath=false", "-c", "color.ui=false"] };
    let mut all: Vec<OsString> = fixed.iter().map(OsString::from).collect();
    if let Some(empty) = no_hooks {
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(empty);
        all.extend([OsString::from("-c"), hooks]);
    }
    all.extend(args.iter().cloned());
    all
}

#[cfg(unix)]
unsafe extern "C" {
    fn setsid() -> i32;
}

/// The local `git` (`locate::find_git`): the user's own config, credential manager and hooks apply.
pub struct LocalGit {
    pub program: PathBuf,
    /// Restricted mode (project not trusted, conception phase 3 §12): hooks are looked for in this empty folder, so
    /// none runs; the repository's own stay untouched.
    pub no_hooks: Option<PathBuf>,
}

impl GitRunner for LocalGit {
    fn run(&self, cwd: &Path, args: &[OsString], stdin: Option<Vec<u8>>, read_only: bool, cancel: CancellationToken) -> BoxFuture<'static, io::Result<GitOutput>> {
        let mut cmd = process::command(&self.program);
        cmd.args(command_args(args, read_only, self.no_hooks.as_deref())).current_dir(cwd);
        // Never a prompt nobody sees; LC_ALL/LANG untouched: messages stay in the user's language.
        cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_PAGER", "cat");
        if read_only {
            cmd.env("GIT_OPTIONAL_LOCKS", "0");
        } else {
            // No editor nobody sees: wins over the user's GIT_EDITOR (`--continue`, a revert's message).
            cmd.env("GIT_EDITOR", "true").env("GIT_SEQUENCE_EDITOR", "true");
        }
        // No controlling terminal: ssh (host key, passphrase) fails instead of waiting on the tty the IDE was
        // started from. The user's GIT_SSH_COMMAND / core.sshCommand stay as they are.
        #[cfg(unix)]
        // SAFETY: `setsid` is async-signal-safe; it runs in the child between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                setsid();
                Ok(())
            });
        }
        cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        Box::pin(async move {
            let mut child = cmd.spawn()?;
            let _job = process::hold(&child);
            let pipe = child.stdin.take();
            let feed = async move {
                if let (Some(mut pipe), Some(input)) = (pipe, stdin) {
                    // git may exit before reading everything: its exit code tells what happened.
                    let _ = pipe.write_all(&input).await;
                }
            };
            let run = async { tokio::join!(feed, child.wait_with_output()).1 };
            tokio::select! {
                out = run => {
                    let out = out?;
                    Ok(GitOutput { status: out.status.code().unwrap_or(-1), stdout: out.stdout, stderr: String::from_utf8_lossy(&out.stderr).into_owned() })
                }
                // Dropping `run` drops the child: killed (`kill_on_drop`), with its job on Windows.
                () = cancel.cancelled() => Err(io::Error::from(io::ErrorKind::Interrupted)),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_never_run_the_repository_fsmonitor() {
        let args = [OsString::from("status")];
        let read = command_args(&args, true, None);
        assert!(read.windows(2).any(|w| w[0] == "-c" && w[1] == "core.fsmonitor=false"), "{read:?}");
        assert_eq!(read.last().unwrap(), "status", "git's own arguments after the -c options");
        // A write is the user's: their fsmonitor applies, as on the command line.
        assert!(!command_args(&args, false, None).iter().any(|a| a == "core.fsmonitor=false"));
        // Restricted mode: neither for a write.
        let write = command_args(&args, false, Some(Path::new("/data/no-hooks")));
        assert!(write.iter().any(|a| a == "core.fsmonitor=false") && write.iter().any(|a| a == "core.hooksPath=/data/no-hooks"), "{write:?}");
    }
}
