//! One write at a time per repository (conception §2.2); reads never wait. A repository's worktrees share its refs:
//! the line is keyed by `common_dir`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use tokio::sync::OwnedMutexGuard;
use tokio_util::sync::CancellationToken;

use crate::errors::GitError;
use crate::repo::Repo;

#[derive(Default)]
pub struct RepoQueue {
    repos: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl RepoQueue {
    /// The process's queue: every `Repo` value of a repository (each window's) waits in the same line.
    pub fn global() -> &'static RepoQueue {
        static QUEUE: LazyLock<RepoQueue> = LazyLock::new(RepoQueue::default);
        &QUEUE
    }

    /// Waits for `repo`'s turn; the write runs while the guard lives. Refused when another process holds
    /// `index.lock`, which the IDE never removes.
    pub async fn write(&self, repo: &Repo, cancel: &CancellationToken) -> Result<OwnedMutexGuard<()>, GitError> {
        let line = self.repos.lock().unwrap().entry(repo.common_dir.clone()).or_default().clone();
        let turn = tokio::select! {
            turn = line.lock_owned() => turn,
            () = cancel.cancelled() => return Err(GitError::Cancelled),
        };
        if tokio::fs::try_exists(repo.git_dir.join("index.lock")).await.unwrap_or(false) {
            return Err(GitError::Locked { output: String::new() });
        }
        Ok(turn)
    }
}
