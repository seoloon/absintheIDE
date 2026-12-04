//! Writes (conception §2.5): one `git` command per operation (two for a block staged by content), one at a time per
//! repository (`queue`). The user's hooks, signing and credential manager apply: no `--no-verify`, no
//! `--no-gpg-sign`, never a bare `--force`, no time limit (a hook or pinentry may wait for the user).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::errors::{GitError, classify};
use crate::queue::RepoQueue;
use crate::repo::Repo;
use crate::runner::GitOutput;
use crate::status::{Change, Entry, RepoState, repo_state};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitOp {
    Stage { paths: Vec<String> },
    Unstage { paths: Vec<String> },
    StageAll,
    UnstageAll,
    /// The new index content of `path` (a block staged): written like `git add` would (clean filters, line
    /// endings), the index entry's mode kept.
    StageContent { path: String, content: Vec<u8> },
    /// Tracked files only (untracked ones go to the system trash, from the app).
    Discard { paths: Vec<String> },
    Commit { message: String, amend: bool, sign_off: bool },
    /// `create`: a new branch at `target`.
    Checkout { target: String, create: Option<String> },
    CreateBranch { name: String, from: Option<String> },
    RenameBranch { from: String, to: String },
    DeleteBranch { name: String, force: bool },
    DeleteRemoteBranch { remote: String, name: String },
    Merge { from: String },
    Rebase { onto: String },
    CherryPick { oid: String },
    Revert { oid: String },
    Reset { to: String, mode: ResetMode },
    /// Of the operation in progress (merge, rebase, cherry-pick, revert).
    Continue,
    Abort,
    Skip,
    Fetch { remote: Option<String>, prune: bool },
    /// `strategy: None`: the user's `pull.rebase` / `pull.ff`.
    Pull { remote: Option<String>, strategy: Option<PullStrategy> },
    Push { remote: Option<String>, set_upstream: bool, force_with_lease: bool },
    AddRemote { name: String, url: String },
    RemoveRemote { name: String },
    RenameRemote { from: String, to: String },
    SetRemoteUrl { name: String, url: String },
    StashPush { message: Option<String>, include_untracked: bool, paths: Vec<String> },
    StashApply { index: usize, pop: bool },
    StashDrop { index: usize },
    /// `create`: a new branch `branch` at HEAD.
    WorktreeAdd { path: PathBuf, branch: String, create: bool },
    WorktreeRemove { path: PathBuf, force: bool },
    /// The whole file, from one side of a conflict.
    TakeSide { paths: Vec<String>, side: Side },
    MarkResolved { paths: Vec<String> },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PullStrategy {
    Merge,
    Rebase,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Ours,
    Theirs,
}

/// What a destructive operation would lose, named by the UI's confirmation.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Loss {
    /// Files whose changes are lost.
    pub files: Vec<String>,
    /// Commits no branch keeps (`DeleteBranch`) or remote commits replaced (`Push` with lease).
    pub commits: usize,
    pub description: String,
}

impl Repo {
    /// Runs `op` when the repository's previous write is done. Its whole output (hooks included), for « Sortie › Git ».
    pub async fn apply(&self, op: GitOp, cancel: CancellationToken) -> Result<String, GitError> {
        let _turn = RepoQueue::global().write(self, &cancel).await?;
        let command = self.command_line(&op);
        if let GitOp::StageContent { path, content } = &op {
            let index = String::from_utf8_lossy(&self.read(&["ls-files", "-s", "--", path]).await?).into_owned();
            let mode = index.split(' ').next().filter(|m| !m.is_empty()).unwrap_or("100644");
            let hashed = self.write(&self.args(&op), Some(content.clone()), command, &cancel).await?;
            let oid = String::from_utf8_lossy(&hashed.stdout).trim().to_string();
            let args = ["update-index", "--add", "--cacheinfo", &format!("{mode},{oid},{path}")].map(String::from);
            let staged = self.write(&args, None, display(&args), &cancel).await?;
            return Ok(text(&hashed) + &text(&staged));
        }
        let stdin = if let GitOp::Commit { message, .. } = &op { Some(message.clone().into_bytes()) } else { None };
        match self.write(&self.args(&op), stdin, command, &cancel).await {
            Ok(out) => Ok(text(&out)),
            // git words these in the user's language: recognized from the repository instead.
            Err(e @ GitError::Failed { .. }) => Err(match op {
                GitOp::Pull { strategy: None, .. } if self.diverged_without_strategy().await => GitError::Diverged,
                GitOp::Push { set_upstream: false, .. } if self.resolves("@{u}").await == Ok(false) => GitError::NoUpstream,
                _ => e,
            }),
            Err(e) => Err(e),
        }
    }

    /// What `op` would lose; `None` when nothing.
    pub async fn loss(&self, op: &GitOp) -> Result<Option<Loss>, GitError> {
        let (files, commits) = match op {
            // Untracked files stay.
            GitOp::Reset { mode: ResetMode::Hard, .. } => (self.changed(&self.root, |e| e.worktree != Change::Untracked).await?, 0),
            // Staged changes stay.
            GitOp::Discard { paths } => {
                let lost = |e: &Entry| !matches!(e.worktree, Change::None | Change::Untracked) && paths.iter().any(|p| e.path == *p || e.path.starts_with(&format!("{p}/")));
                (self.changed(&self.root, lost).await?, 0)
            }
            GitOp::WorktreeRemove { path, force: true } => (self.changed(path, |_| true).await?, 0),
            // Commits no other branch, remote branch or tag holds.
            GitOp::DeleteBranch { name, force: true } => {
                let args = ["rev-list", "--count", &format!("refs/heads/{name}"), "--not", &format!("--exclude={name}"), "--branches", "--remotes", "--tags"];
                (Vec::new(), self.count(&args).await?)
            }
            // No upstream: nothing known to replace (the lease refuses what it does not know).
            GitOp::Push { force_with_lease: true, .. } => (Vec::new(), self.count(&["rev-list", "--count", "HEAD..@{push}"]).await.unwrap_or(0)),
            GitOp::StashDrop { index } => {
                let message = self.stashes().await?.into_iter().find(|s| s.index == *index).map(|s| s.message).unwrap_or_default();
                return Ok(Some(Loss { files: Vec::new(), commits: 0, description: format!("La remise « {message} » sera supprimée.") }));
            }
            _ => return Ok(None),
        };
        let description = match op {
            _ if files.is_empty() && commits == 0 => return Ok(None),
            GitOp::DeleteBranch { name, .. } => format!("{commits} commit(s) de {name} ne seront sur aucune autre branche."),
            GitOp::Push { .. } => format!("{commits} commit(s) distant(s) seront remplacés."),
            _ => format!("Les modifications de {} fichier(s) seront perdues.", files.len()),
        };
        Ok(Some(Loss { files, commits, description }))
    }

    /// `git <args>` as a write; `command` names it in an error.
    async fn write(&self, args: &[String], stdin: Option<Vec<u8>>, command: String, cancel: &CancellationToken) -> Result<GitOutput, GitError> {
        let os: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = self.runner.run(&self.root, &os, stdin, false, cancel.clone()).await.map_err(|e| GitError::io(command.clone(), e))?;
        if out.status != 0 {
            return Err(classify(&text(&out), out.status, command));
        }
        Ok(out)
    }

    /// Pull's divergent branches without `pull.rebase` / `pull.ff`: git refuses to choose.
    async fn diverged_without_strategy(&self) -> bool {
        for key in ["pull.rebase", "pull.ff"] {
            // `config --get` exits 1 for a key not set.
            if !matches!(self.output(&["config", "--get", key], true).await, Ok(out) if out.status == 1) {
                return false;
            }
        }
        let Ok(counts) = self.read(&["rev-list", "--left-right", "--count", "HEAD...@{u}"]).await else { return false };
        let counts = String::from_utf8_lossy(&counts);
        let mut counts = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
        counts.next() > Some(0) && counts.next() > Some(0)
    }

    /// The changed files of the work tree at `root` (this one, or another worktree) that `keep` keeps.
    async fn changed(&self, root: &Path, keep: impl Fn(&Entry) -> bool) -> Result<Vec<String>, GitError> {
        let worktree = Repo { root: root.to_path_buf(), ..self.clone() };
        Ok(worktree.status().await?.entries.into_iter().filter(|e| keep(e)).map(|e| e.path).collect())
    }

    async fn count(&self, args: &[&str]) -> Result<usize, GitError> {
        Ok(String::from_utf8_lossy(&self.read(args).await?).trim().parse().unwrap_or(0))
    }

    /// The command `op` runs, as typed in a terminal (« Réessayer dans un terminal ») and shown.
    pub fn command_line(&self, op: &GitOp) -> String {
        let args = match op {
            // In a terminal the message is an argument: `-F -` would wait for it.
            GitOp::Commit { message, .. } => [&["commit".to_string(), "-m".into(), message.clone()][..], &self.args(op)[3..]].concat(),
            _ => self.args(op),
        };
        display(&args)
    }

    fn args(&self, op: &GitOp) -> Vec<String> {
        let v = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let with_paths = |parts: &[&str], paths: &[String]| [v(parts), v(&["--"]), paths.to_vec()].concat();
        let opt = |o: &Option<String>| o.iter().cloned().collect::<Vec<_>>();
        let flag = |on: bool, f: &str| if on { v(&[f]) } else { Vec::new() };
        match op {
            GitOp::Stage { paths } => with_paths(&["add", "-A"], paths),
            // `reset`, unlike `restore --staged`, works before the first commit.
            GitOp::Unstage { paths } => with_paths(&["reset", "-q"], paths),
            GitOp::StageAll => v(&["add", "-A"]),
            GitOp::UnstageAll => v(&["reset", "-q"]),
            GitOp::StageContent { path, .. } => v(&["hash-object", "-w", "--stdin", "--path", path]),
            GitOp::Discard { paths } => with_paths(&["restore", "--worktree"], paths),
            GitOp::Commit { amend, sign_off, .. } => [v(&["commit", "-F", "-"]), flag(*amend, "--amend"), flag(*sign_off, "--signoff")].concat(),
            GitOp::Checkout { target, create: None } => v(&["checkout", target, "--"]),
            GitOp::Checkout { target, create: Some(name) } => v(&["checkout", "-b", name, target, "--"]),
            GitOp::CreateBranch { name, from } => [v(&["branch", name]), opt(from)].concat(),
            GitOp::RenameBranch { from, to } => v(&["branch", "-m", from, to]),
            GitOp::DeleteBranch { name, force } => v(&["branch", if *force { "-D" } else { "-d" }, name]),
            GitOp::DeleteRemoteBranch { remote, name } => v(&["push", remote, "--delete", name]),
            GitOp::Merge { from } => v(&["merge", "--no-edit", from]),
            GitOp::Rebase { onto } => v(&["rebase", onto]),
            GitOp::CherryPick { oid } => v(&["cherry-pick", oid]),
            GitOp::Revert { oid } => v(&["revert", "--no-edit", oid]),
            GitOp::Reset { to, mode } => {
                let mode = match mode {
                    ResetMode::Soft => "--soft",
                    ResetMode::Mixed => "--mixed",
                    ResetMode::Hard => "--hard",
                };
                v(&["reset", mode, to])
            }
            // The prepared message is kept: no editor.
            GitOp::Continue => v(&["-c", "core.editor=true", self.sequencer(), "--continue"]),
            GitOp::Abort => v(&[self.sequencer(), "--abort"]),
            GitOp::Skip => v(&[self.sequencer(), "--skip"]),
            GitOp::Fetch { remote, prune } => [v(&["fetch"]), flag(*prune, "--prune"), opt(remote)].concat(),
            GitOp::Pull { remote, strategy } => {
                let strategy = match strategy {
                    Some(PullStrategy::Merge) => v(&["--no-rebase"]),
                    Some(PullStrategy::Rebase) => v(&["--rebase"]),
                    None => Vec::new(),
                };
                [v(&["pull"]), strategy, opt(remote)].concat()
            }
            GitOp::Push { remote, set_upstream, force_with_lease } => {
                let target = if *set_upstream { v(&["-u", remote.as_deref().unwrap_or("origin"), "HEAD"]) } else { opt(remote) };
                [v(&["push"]), flag(*force_with_lease, "--force-with-lease"), target].concat()
            }
            GitOp::AddRemote { name, url } => v(&["remote", "add", name, url]),
            GitOp::RemoveRemote { name } => v(&["remote", "remove", name]),
            GitOp::RenameRemote { from, to } => v(&["remote", "rename", from, to]),
            GitOp::SetRemoteUrl { name, url } => v(&["remote", "set-url", name, url]),
            GitOp::StashPush { message, include_untracked, paths } => {
                let message = message.as_ref().map(|m| v(&["-m", m])).unwrap_or_default();
                let paths = if paths.is_empty() { Vec::new() } else { with_paths(&[], paths) };
                [v(&["stash", "push"]), flag(*include_untracked, "-u"), message, paths].concat()
            }
            GitOp::StashApply { index, pop } => v(&["stash", if *pop { "pop" } else { "apply" }, &format!("stash@{{{index}}}")]),
            GitOp::StashDrop { index } => v(&["stash", "drop", &format!("stash@{{{index}}}")]),
            GitOp::WorktreeAdd { path, branch, create: true } => v(&["worktree", "add", "-b", branch, &path.to_string_lossy()]),
            GitOp::WorktreeAdd { path, branch, create: false } => v(&["worktree", "add", &path.to_string_lossy(), branch]),
            GitOp::WorktreeRemove { path, force } => [v(&["worktree", "remove"]), flag(*force, "--force"), v(&[&path.to_string_lossy()])].concat(),
            GitOp::TakeSide { paths, side } => with_paths(&["checkout", if *side == Side::Ours { "--ours" } else { "--theirs" }], paths),
            GitOp::MarkResolved { paths } => with_paths(&["add"], paths),
        }
    }

    /// The command of the operation in progress; none: `merge`, whose own message then says so.
    fn sequencer(&self) -> &'static str {
        match repo_state(&self.git_dir) {
            RepoState::Rebasing { .. } => "rebase",
            RepoState::CherryPicking => "cherry-pick",
            RepoState::Reverting => "revert",
            _ => "merge",
        }
    }
}

/// `git <args>`, quoted where a shell would split or interpret.
/// shortcut: PowerShell quoting (`'` doubled), the default Windows terminal; a POSIX shell reads `'it''s'` as `its`.
fn display(args: &[String]) -> String {
    let quote = |a: &String| {
        if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=,+".contains(c)) {
            a.clone()
        } else {
            format!("'{}'", a.replace('\'', "''"))
        }
    };
    std::iter::once("git".to_string()).chain(args.iter().map(quote)).collect::<Vec<_>>().join(" ")
}

/// stdout then stderr, as « Sortie › Git » shows them.
fn text(out: &GitOutput) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), out.stderr)
}
