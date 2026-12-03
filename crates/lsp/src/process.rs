//! Starting a server process. A trait so tests use in-memory servers and Phase 5 can start them over SSH.

use std::io;
use std::path::Path;
use std::process::Stdio;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::ServerConfig;
use crate::resolve::{self, Dirs};
use crate::supervisor::BoxFuture;

pub struct Process {
    pub stdin: Box<dyn AsyncWrite + Send + Unpin>,
    /// The process is considered gone when this stream ends.
    pub stdout: Box<dyn AsyncRead + Send + Unpin>,
    pub stderr: Box<dyn AsyncRead + Send + Unpin>,
    /// Dropping it kills the process.
    pub guard: Box<dyn Send>,
}

/// Why a server cannot run on this machine: (message, command that installs what is missing).
pub type Missing = (String, Option<String>);

pub trait Launcher: Send + Sync {
    /// What runs `cfg` at `cwd` (program, arguments), checked before each launch. Default: `cfg` as written.
    fn prepare<'a>(&'a self, cfg: &'a ServerConfig, _cwd: &'a Path) -> BoxFuture<'a, Result<(String, Vec<String>), Missing>> {
        Box::pin(async move { Ok((cfg.command.clone(), cfg.args.clone())) })
    }

    /// Must be called within a tokio runtime.
    fn launch(&self, command: &str, args: &[String], cwd: &Path) -> io::Result<Process>;
}

/// Local processes, without a console window on Windows; servers shipped with the IDE are found in `dirs`.
#[derive(Default)]
pub struct LocalLauncher {
    pub dirs: Dirs,
}

impl Launcher for LocalLauncher {
    fn prepare<'a>(&'a self, cfg: &'a ServerConfig, cwd: &'a Path) -> BoxFuture<'a, Result<(String, Vec<String>), Missing>> {
        Box::pin(async move {
            if cfg.id == "rust-analyzer"
                && let Some((message, install)) = resolve::rust_toolchain(cwd).await
            {
                return Err((message, Some(install)));
            }
            let r = resolve::command(cfg, &self.dirs);
            Ok((r.program.display().to_string(), r.args))
        })
    }

    fn launch(&self, command: &str, args: &[String], cwd: &Path) -> io::Result<Process> {
        let mut cmd = tokio::process::Command::new(command);
        cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn()?;
        // Windows: the server (and what it starts: slint-lsp's preview, Node's children) also ends if the IDE crashes
        // or is killed; `kill_on_drop` only covers a normal exit.
        #[cfg(windows)]
        let job = child.raw_handle().and_then(crate::job::KillOnClose::holding);
        #[cfg(not(windows))]
        let job: Option<()> = None;
        let missing = || io::Error::other("tube absent");
        Ok(Process {
            stdin: Box::new(child.stdin.take().ok_or_else(missing)?),
            stdout: Box::new(child.stdout.take().ok_or_else(missing)?),
            stderr: Box::new(child.stderr.take().ok_or_else(missing)?),
            guard: Box::new((child, job)),
        })
    }
}
