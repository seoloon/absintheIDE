//! Starting a server process. A trait so tests use in-memory servers and Phase 5 can start them over SSH.

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::process::Stdio;

use crate::config::ServerConfig;
use crate::resolve::{self, Dirs};
use crate::supervisor::BoxFuture;

pub use absinthe_core::host::Process;

/// Why a server cannot run on this machine: (message, command that installs what is missing).
pub type Missing = (String, Option<String>);

pub trait Launcher: Send + Sync {
    /// What runs `cfg` at `cwd` (program, arguments), checked before each launch. Default: `cfg` as written.
    fn prepare<'a>(&'a self, cfg: &'a ServerConfig, _cwd: &'a Path) -> BoxFuture<'a, Result<(String, Vec<String>), Missing>> {
        Box::pin(async move { Ok((cfg.command.clone(), cfg.args.clone())) })
    }

    /// Must be called within a tokio runtime.
    fn launch(&self, command: &str, args: &[String], cwd: &Path) -> io::Result<Process>;

    /// `launch` with environment variables over the IDE's (`ServerConfig::env`). Default: a launcher that has none.
    fn launch_with_env(&self, command: &str, args: &[String], cwd: &Path, _env: &BTreeMap<String, String>) -> io::Result<Process> {
        self.launch(command, args, cwd)
    }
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
        self.launch_with_env(command, args, cwd, &BTreeMap::new())
    }

    fn launch_with_env(&self, command: &str, args: &[String], cwd: &Path, env: &BTreeMap<String, String>) -> io::Result<Process> {
        let mut cmd = absinthe_core::process::command(Path::new(command));
        cmd.args(args).envs(env).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        // Windows: the server (and what it starts: slint-lsp's preview, Node's children) also ends if the IDE crashes
        // or is killed; `kill_on_drop` only covers a normal exit.
        let job = absinthe_core::process::hold(&child);
        let missing = || io::Error::other(tr!("rs.pipe_missing"));
        Ok(Process {
            stdin: Box::new(child.stdin.take().ok_or_else(missing)?),
            stdout: Box::new(child.stdout.take().ok_or_else(missing)?),
            stderr: Box::new(child.stderr.take().ok_or_else(missing)?),
            guard: Box::new((child, job)),
        })
    }
}
