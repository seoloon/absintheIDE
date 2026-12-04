//! The repository holding a project (conception §2.2), worktrees included: `.git` may be a file pointing elsewhere.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::errors::GitError;
use crate::runner::{GitOutput, GitRunner};

#[derive(Clone)]
pub struct Repo {
    /// The work tree.
    pub root: PathBuf,
    /// This work tree's git dir (`.git/worktrees/<name>` for a linked worktree): HEAD, index, operation in progress.
    pub git_dir: PathBuf,
    /// Shared by all worktrees: refs, objects, config.
    pub common_dir: PathBuf,
    runner: Arc<dyn GitRunner>,
}

impl Repo {
    /// The repository `path` is in; `None` outside of one.
    pub async fn discover(runner: Arc<dyn GitRunner>, path: &Path) -> Result<Option<Repo>, GitError> {
        let args = ["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir", "--absolute-git-dir"];
        let out = output(&*runner, path, &args, true).await?;
        // shortcut: 128 is any fatal error (also « dubious ownership »), shown as « not a repository »; its message is
        // in the user's language. Tell them apart if users get confused.
        if out.status == 128 {
            return Ok(None);
        }
        let failed = || failed(&args, &out);
        if out.status != 0 {
            return Err(failed());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().collect();
        let [root, _, common_dir, git_dir] = lines[..] else { return Err(failed()) };
        Ok(Some(Repo { root: root.into(), git_dir: git_dir.into(), common_dir: common_dir.into(), runner }))
    }

    /// `git <args>` at the root.
    pub(crate) async fn output(&self, args: &[&str], read_only: bool) -> Result<GitOutput, GitError> {
        output(&*self.runner, &self.root, args, read_only).await
    }

    /// The output of a read that must succeed.
    pub(crate) async fn read(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let out = self.output(args, true).await?;
        if out.status != 0 {
            return Err(failed(args, &out));
        }
        Ok(out.stdout)
    }
}

async fn output(runner: &dyn GitRunner, cwd: &Path, args: &[&str], read_only: bool) -> Result<GitOutput, GitError> {
    let os: Vec<OsString> = args.iter().map(OsString::from).collect();
    // Never cancelled here: dropping the future kills git.
    runner.run(cwd, &os, None, read_only, CancellationToken::new()).await.map_err(|e| GitError::io(command_line(args), e))
}

fn failed(args: &[&str], out: &GitOutput) -> GitError {
    GitError::Failed { command: command_line(args), stderr: out.stderr.clone(), code: out.status }
}

fn command_line(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}
