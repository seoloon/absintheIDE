//! Starting a server process. A trait so tests use in-memory servers and Phase 5 can start them over SSH.

use std::io;
use std::path::Path;
use std::process::Stdio;

use tokio::io::{AsyncRead, AsyncWrite};

pub struct Process {
    pub stdin: Box<dyn AsyncWrite + Send + Unpin>,
    /// The process is considered gone when this stream ends.
    pub stdout: Box<dyn AsyncRead + Send + Unpin>,
    pub stderr: Box<dyn AsyncRead + Send + Unpin>,
    /// Dropping it kills the process.
    pub guard: Box<dyn Send>,
}

pub trait Launcher: Send + Sync {
    /// Must be called within a tokio runtime.
    fn launch(&self, command: &str, args: &[String], cwd: &Path) -> io::Result<Process>;
}

/// Local processes, without a console window on Windows.
pub struct LocalLauncher;

impl Launcher for LocalLauncher {
    fn launch(&self, command: &str, args: &[String], cwd: &Path) -> io::Result<Process> {
        let mut cmd = tokio::process::Command::new(command);
        cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn()?;
        let missing = || io::Error::other("tube absent");
        Ok(Process {
            stdin: Box::new(child.stdin.take().ok_or_else(missing)?),
            stdout: Box::new(child.stdout.take().ok_or_else(missing)?),
            stderr: Box::new(child.stderr.take().ok_or_else(missing)?),
            guard: Box::new(child),
        })
    }
}
