//! The worktree of a session copy, through the Git crate's write queue (the user's hooks and config apply; no commit).

use std::path::{Path, PathBuf};

use absinthe_git::status::RepoState;
use absinthe_git::{GitError, GitOp, Repo};
use tokio_util::sync::CancellationToken;

use super::{CopyError, CopyKind, pick};

/// `git worktree add -b agent/<name> <parent>/<name> <HEAD>` (`--detach` while merging or rebasing). `None` before the
/// first commit: there is no HEAD to start from.
pub(super) async fn add(repo: &Repo, parent: &Path, slug: &str) -> Result<Option<(PathBuf, CopyKind, Repo)>, CopyError> {
    let status = repo.status().await?;
    let Some(head_oid) = status.oid else { return Ok(None) };
    let detach = matches!(status.state, RepoState::Merging | RepoState::Rebasing { .. });
    let branches: Vec<String> = repo.branches().await?.into_iter().filter(|b| b.remote.is_none()).map(|b| b.name).collect();
    let name = pick(parent, slug, |n| branches.iter().any(|b| *b == format!("agent/{n}")));
    let root = parent.join(&name);
    std::fs::create_dir_all(parent)?;
    let branch = format!("agent/{name}");
    let op = GitOp::WorktreeAdd { path: root.clone(), branch: branch.clone(), create: !detach, start: Some(head_oid.clone()), detach };
    repo.apply(op, CancellationToken::new()).await?;
    let notarepo = || CopyError::Git(GitError::NotARepo);
    let git = Repo::discover(repo.runner(), &root).await?.ok_or_else(notarepo)?;
    Ok(Some((root, CopyKind::Worktree { branch: (!detach).then_some(branch), head_oid }, git)))
}

/// Removes the worktree, then its branch unless the agent committed in it or `keep`. Whether the branch stays.
pub(super) async fn remove(repo: &Repo, root: &Path, branch: Option<&str>, head_oid: &str, keep: bool) -> Result<bool, CopyError> {
    repo.apply(GitOp::WorktreeRemove { path: root.to_path_buf(), force: true }, CancellationToken::new()).await?;
    let Some(branch) = branch else { return Ok(false) };
    if keep || repo.commits_between(head_oid, branch).await? > 0 {
        return Ok(true);
    }
    repo.apply(GitOp::DeleteBranch { name: branch.to_string(), force: true }, CancellationToken::new()).await?;
    Ok(false)
}
