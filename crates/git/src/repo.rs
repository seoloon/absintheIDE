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
    pub(crate) runner: Arc<dyn GitRunner>,
}

impl Repo {
    /// The repository `path` is in; `None` outside of one.
    pub async fn discover(runner: Arc<dyn GitRunner>, path: &Path) -> Result<Option<Repo>, GitError> {
        let args = ["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir", "--absolute-git-dir"];
        let out = output(&*runner, path, &args, true).await?;
        let failed = || failed(&args, &out);
        if out.status != 0 {
            // git's message is in the user's language: no `.git` above `path` tells « not a repository » from one git
            // refuses (« dubious ownership », a damaged `.git`), whose message the UI shows.
            if out.status == 128 && !under_git(path).await {
                return Ok(None);
            }
            return Err(failed());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().collect();
        let [root, _, common_dir, git_dir] = lines[..] else { return Err(failed()) };
        Ok(Some(Repo { root: root.into(), git_dir: git_dir.into(), common_dir: common_dir.into(), runner }))
    }

    /// How this repository runs git (to open another of its worktrees with `discover`).
    pub fn runner(&self) -> Arc<dyn GitRunner> {
        self.runner.clone()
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

    /// Whether `rev` names an object (`rev-parse --verify --quiet` exits 1 when it does not).
    pub(crate) async fn resolves(&self, rev: &str) -> Result<bool, GitError> {
        let args = ["rev-parse", "--verify", "--quiet", "--end-of-options", rev];
        let out = self.output(&args, true).await?;
        match out.status {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(failed(&args, &out)),
        }
    }
}

async fn output(runner: &dyn GitRunner, cwd: &Path, args: &[&str], read_only: bool) -> Result<GitOutput, GitError> {
    let os: Vec<OsString> = args.iter().map(OsString::from).collect();
    // Never cancelled here: dropping the future kills git.
    runner.run(cwd, &os, None, read_only, CancellationToken::new()).await.map_err(|e| GitError::io(command_line(args), e))
}

/// A `.git` (folder, or file of a linked worktree) in `path` or one of its parents.
async fn under_git(path: &Path) -> bool {
    for dir in path.ancestors() {
        if tokio::fs::try_exists(dir.join(".git")).await.unwrap_or(false) {
            return true;
        }
    }
    false
}

pub(crate) fn failed(args: &[&str], out: &GitOutput) -> GitError {
    GitError::Failed { command: command_line(args), stderr: out.stderr.clone(), code: out.status }
}

fn command_line(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}
