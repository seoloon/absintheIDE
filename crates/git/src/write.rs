//! Writes (conception §2.5): one `git` command per operation (two for a block staged by content), one at a time per
//! repository (`queue`). The user's hooks, signing and credential manager apply: no `--no-verify`, no
//! `--no-gpg-sign`, never a bare `--force`, no time limit (a hook or pinentry may wait for the user).

use absinthe_i18n::tr;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use absinthe_core::process::shell_quote;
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
    /// `create`: a new branch `branch` at `start` (HEAD when `None`). `detach`: no branch, HEAD detached at `start`.
    WorktreeAdd {
        path: PathBuf,
        branch: String,
        create: bool,
        #[serde(default)]
        start: Option<String>,
        #[serde(default)]
        detach: bool,
    },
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
        let args = self.args(&op, self.sequencer(&op).await);
        // Named in an error even when it cannot be typed in a terminal (a control character).
        let command = typed(&op, &args).unwrap_or_else(|_| format!("git {}", args.join(" ")));
        if let GitOp::StageContent { path, content } = &op {
            let index = String::from_utf8_lossy(&self.read(&["--literal-pathspecs", "ls-files", "-s", "--", path]).await?).into_owned();
            let mut fields = index.split(' ');
            let mode = fields.next().filter(|m| !m.is_empty()).unwrap_or("100644");
            // `git add` keeps CRLF already in the index blob (« safer autocrlf »); `hash-object` does not look at the
            // index: autocrlf off for it then, the other filters (attributes, LFS) still applied.
            let mut args = args;
            if let Some(oid) = fields.next().filter(|o| !o.is_empty())
                && self.read(&["cat-file", "blob", oid]).await?.contains(&b'\r')
            {
                args.splice(0..0, ["-c".to_string(), "core.autocrlf=false".to_string()]);
            }
            let hashed = self.checked(&op, &args, Some(content.clone()), &command, &cancel).await?;
            let oid = String::from_utf8_lossy(&hashed.stdout).trim().to_string();
            let update = ["update-index", "--add", "--cacheinfo", &format!("{mode},{oid},{path}")].map(String::from);
            let staged = self.checked(&op, &update, None, &command, &cancel).await?;
            return Ok(text(&hashed) + &text(&staged));
        }
        let stdin = if let GitOp::Commit { message, .. } = &op { Some(message.clone().into_bytes()) } else { None };
        Ok(text(&self.checked(&op, &args, stdin, &command, &cancel).await?))
    }

    /// The command `op` runs, as typed in a terminal (« Réessayer dans un terminal ») and shown. Refused when an
    /// argument holds a control character (typed as keystrokes, it would edit the prompt).
    pub async fn command_line(&self, op: &GitOp) -> Result<String, String> {
        typed(op, &self.args(op, self.sequencer(op).await))
    }

    /// What `op` would lose; `None` when nothing.
    pub async fn loss(&self, op: &GitOp) -> Result<Option<Loss>, GitError> {
        let only = |description: String| Ok(Some(Loss { files: Vec::new(), commits: 0, description }));
        let (files, commits) = match op {
            // Untracked files stay (`--hard`); the commits left behind that no other branch, remote branch or tag holds.
            GitOp::Reset { to, mode } => {
                let files = if *mode == ResetMode::Hard { self.changed(&self.root, |e| e.worktree != Change::Untracked).await? } else { Vec::new() };
                let branch = self.current_branch().await.unwrap_or_default();
                let exclude = format!("--exclude={branch}");
                if to.starts_with('-') {
                    return Err(GitError::Failed { command: format!("git reset {to}"), stderr: tr!("rs.git.write.invalid_revision", to = to), code: -1 });
                }
                let mut args = vec!["rev-list", "--count", "HEAD", "--not", to.as_str()];
                args.extend((!branch.is_empty()).then_some(exclude.as_str()));
                args.extend(["--branches", "--remotes", "--tags"]);
                (files, self.count(&args).await?)
            }
            GitOp::RemoveRemote { name } => {
                let url = self.remotes().await?.into_iter().find(|r| &r.name == name).map(|r| r.fetch_url).unwrap_or_default();
                let refs = self.read(&["for-each-ref", "--format=%(refname)", &format!("refs/remotes/{name}/")]).await?;
                let n = String::from_utf8_lossy(&refs).lines().filter(|l| !l.ends_with("/HEAD")).count();
                return only(tr!("rs.git.write.the_remote_and_its_local", name = name, url = url, n = n));
            }
            // Staged changes stay.
            GitOp::Discard { paths } => {
                let lost = |e: &Entry| !matches!(e.worktree, Change::None | Change::Untracked) && paths.iter().any(|p| covers(p, &e.path));
                (self.changed(&self.root, lost).await?, 0)
            }
            GitOp::WorktreeRemove { path, force: true } => (self.changed(path, |_| true).await?, 0),
            // The working copy (a resolution already saved, the markers) is replaced by that side's version.
            GitOp::TakeSide { paths, side } => {
                let stage = if *side == Side::Ours { 2 } else { 3 };
                let mut lost = Vec::new();
                for path in paths {
                    let Some(chosen) = self.file_at(crate::refs::Rev::Stage(stage), path).await? else { continue };
                    if tokio::fs::read(self.root.join(path)).await.is_ok_and(|current| current != chosen) {
                        lost.push(path.clone());
                    }
                }
                (lost, 0)
            }
            // Commits no other branch, remote branch or tag holds.
            GitOp::DeleteBranch { name, force: true } => {
                let args = ["rev-list", "--count", &format!("refs/heads/{name}"), "--not", &format!("--exclude={name}"), "--branches", "--remotes", "--tags"];
                (Vec::new(), self.count(&args).await?)
            }
            // The remote branch as last fetched (what the lease expects); none known: nothing to replace.
            GitOp::Push { remote, force_with_lease: true, .. } => {
                let target = match remote {
                    Some(remote) => format!("refs/remotes/{remote}/{}", self.current_branch().await?),
                    None => "@{push}".to_string(),
                };
                let commits = if self.resolves(&target).await? { self.count(&["rev-list", "--count", &format!("HEAD..{target}")]).await? } else { 0 };
                (Vec::new(), commits)
            }
            GitOp::StashDrop { index } => {
                let Some(stash) = self.stashes().await?.into_iter().find(|s| s.index == *index) else {
                    let stderr = tr!("rs.git.write.the_stash_stash_no_longer", index = index);
                    return Err(GitError::Failed { command: format!("git stash drop stash@{{{index}}}"), stderr, code: -1 });
                };
                return only(tr!("rs.git.write.the_stash_will_be_dropped", a0 = stash.message));
            }
            GitOp::Checkout { target, create: None } if self.detaches(target).await? => {
                return only(tr!("rs.git.write.is_not_a_branch_head", target = target));
            }
            _ => return Ok(None),
        };
        let description = match op {
            _ if files.is_empty() && commits == 0 => return Ok(None),
            GitOp::DeleteBranch { name, .. } => tr!("rs.git.write.commit_s_of_will_be", commits = commits, name = name),
            GitOp::Push { .. } => tr!("rs.git.write.remote_commit_s_will_be", commits = commits),
            GitOp::Reset { .. } => {
                let files = (!files.is_empty()).then(|| tr!("rs.git.write.the_changes_of_file_s", a0 = files.len()));
                let commits = (commits > 0).then(|| tr!("rs.git.write.commit_s_will_no_longer", commits = commits));
                [files, commits].into_iter().flatten().collect::<Vec<_>>().join(" ")
            }
            GitOp::TakeSide { side, .. } => {
                if *side == Side::Ours { tr!("rs.git.write.replaced_ours", files = files.len()) } else { tr!("rs.git.write.replaced_theirs", files = files.len()) }
            }
            _ => tr!("rs.git.write.the_changes_of_file_s", a0 = files.len()),
        };
        Ok(Some(Loss { files, commits, description }))
    }

    fn args(&self, op: &GitOp, sequencer: &str) -> Vec<String> {
        let v = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        // The UI's paths are file names, not patterns (`a[1].txt`).
        let with_paths = |parts: &[&str], paths: &[String]| [v(&["--literal-pathspecs"]), v(parts), v(&["--"]), paths.to_vec()].concat();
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
            // The prepared message is kept: no editor (the runner's GIT_EDITOR too).
            GitOp::Continue => v(&["-c", "core.editor=true", sequencer, "--continue"]),
            GitOp::Abort => v(&[sequencer, "--abort"]),
            GitOp::Skip => v(&[sequencer, "--skip"]),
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
                // No paths: no literal pathspecs either (`stash -u` then uses a `:/` pattern of its own).
                let (literal, paths) = if paths.is_empty() { (Vec::new(), Vec::new()) } else { (v(&["--literal-pathspecs"]), [v(&["--"]), paths.clone()].concat()) };
                [literal, v(&["stash", "push"]), flag(*include_untracked, "-u"), message, paths].concat()
            }
            GitOp::StashApply { index, pop } => v(&["stash", if *pop { "pop" } else { "apply" }, &format!("stash@{{{index}}}")]),
            GitOp::StashDrop { index } => v(&["stash", "drop", &format!("stash@{{{index}}}")]),
            GitOp::WorktreeAdd { path, start, detach: true, .. } => [v(&["worktree", "add", "--detach", &path.to_string_lossy()]), opt(start)].concat(),
            GitOp::WorktreeAdd { path, branch, create: true, start, .. } => [v(&["worktree", "add", "-b", branch, &path.to_string_lossy()]), opt(start)].concat(),
            GitOp::WorktreeAdd { path, branch, create: false, .. } => v(&["worktree", "add", &path.to_string_lossy(), branch]),
            GitOp::WorktreeRemove { path, force } => [v(&["worktree", "remove"]), flag(*force, "--force"), v(&[&path.to_string_lossy()])].concat(),
            GitOp::TakeSide { paths, side } => with_paths(&["checkout", if *side == Side::Ours { "--ours" } else { "--theirs" }], paths),
            GitOp::MarkResolved { paths } => with_paths(&["add"], paths),
        }
    }

    /// For Continue / Abort / Skip, the command of the operation in progress; none: `merge`, whose own message
    /// then says so. Read off the async threads.
    async fn sequencer(&self, op: &GitOp) -> &'static str {
        if !matches!(op, GitOp::Continue | GitOp::Abort | GitOp::Skip) {
            return "";
        }
        let git_dir = self.git_dir.clone();
        tokio::task::spawn_blocking(move || match repo_state(&git_dir) {
            // `rebase-apply` is also `git am`'s.
            RepoState::Rebasing { .. } if git_dir.join("rebase-apply/applying").exists() => "am",
            RepoState::Rebasing { .. } => "rebase",
            RepoState::CherryPicking => "cherry-pick",
            RepoState::Reverting => "revert",
            _ => "merge",
        })
        .await
        .unwrap_or("merge")
    }

    /// `git <args>` as a write; `command` names it in an error.
    async fn checked(&self, op: &GitOp, args: &[String], stdin: Option<Vec<u8>>, command: &str, cancel: &CancellationToken) -> Result<GitOutput, GitError> {
        let fetch_head = modified(&self.git_dir.join("FETCH_HEAD")).await;
        let os: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = self.runner.run(&self.root, &os, stdin, false, cancel.clone()).await.map_err(|e| GitError::io(command.to_string(), e))?;
        if out.status == 0 {
            return Ok(out);
        }
        Err(self.failure(op, &out, command.to_string(), fetch_head).await)
    }

    /// Why `op` failed. git's words count only where `op` can produce them (a hook prints anything); the messages
    /// git translates (conflicts, divergent branches, no upstream) are read from the repository instead.
    /// `fetch_head`: when FETCH_HEAD was last written before `op`.
    async fn failure(&self, op: &GitOp, out: &GitOutput, command: String, fetch_head: Option<SystemTime>) -> GitError {
        let output = text(out);
        let remote = matches!(op, GitOp::Fetch { .. } | GitOp::Pull { .. } | GitOp::Push { .. } | GitOp::DeleteRemoteBranch { .. });
        let merging = matches!(
            op,
            GitOp::Merge { .. } | GitOp::Rebase { .. } | GitOp::CherryPick { .. } | GitOp::Revert { .. } | GitOp::Pull { .. } | GitOp::StashApply { .. } | GitOp::Continue | GitOp::Skip
        );
        match classify(&output, out.status, command.clone()) {
            e @ GitError::Locked { .. } => return e,
            e @ (GitError::AuthRequired { .. } | GitError::Rejected { .. }) if remote => return e,
            e @ GitError::Conflict { .. } if merging => return e,
            _ => {}
        }
        if merging && self.read(&["ls-files", "-u", "-z"]).await.is_ok_and(|unmerged| !unmerged.is_empty()) {
            return GitError::Conflict { output };
        }
        match op {
            // git refuses after fetching: FETCH_HEAD rewritten with what was fetched (a fetch that failed leaves it
            // as it was, or empty).
            GitOp::Pull { strategy: None, .. } if self.fetched_since(fetch_head).await && self.diverged_without_strategy().await => GitError::Diverged,
            GitOp::Push { set_upstream: false, .. } if self.on_branch_without_upstream().await => GitError::NoUpstream,
            _ => GitError::Failed { command, stderr: output, code: out.status },
        }
    }

    async fn fetched_since(&self, before: Option<SystemTime>) -> bool {
        let Ok(meta) = tokio::fs::metadata(self.git_dir.join("FETCH_HEAD")).await else { return false };
        meta.len() > 0 && meta.modified().ok() > before
    }

    /// Divergent branches without `pull.rebase` / `pull.ff`: git refuses to choose.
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

    /// On a branch (not a detached HEAD) that has no upstream.
    async fn on_branch_without_upstream(&self) -> bool {
        self.current_branch().await.is_ok() && self.resolves("@{u}").await == Ok(false)
    }

    async fn current_branch(&self) -> Result<String, GitError> {
        Ok(String::from_utf8_lossy(&self.read(&["symbolic-ref", "--short", "-q", "HEAD"]).await?).trim().to_string())
    }

    /// Whether checking out `target` detaches HEAD: neither a local branch nor a remote one git turns into a branch.
    async fn detaches(&self, target: &str) -> Result<bool, GitError> {
        if self.output(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{target}")], true).await?.status == 0 {
            return Ok(false);
        }
        Ok(self.read(&["for-each-ref", "--format=%(refname)", &format!("refs/remotes/*/{target}")]).await?.is_empty())
    }

    /// The changed files of the work tree at `root` (this one, or another worktree) that `keep` keeps.
    async fn changed(&self, root: &Path, keep: impl Fn(&Entry) -> bool) -> Result<Vec<String>, GitError> {
        let worktree = Repo { root: root.to_path_buf(), ..self.clone() };
        Ok(worktree.status().await?.entries.into_iter().filter(|e| keep(e)).map(|e| e.path).collect())
    }

    /// How many commits `branch` has that `base` has not (`rev-list --count base..branch`).
    pub async fn commits_between(&self, base: &str, branch: &str) -> Result<usize, GitError> {
        self.count(&["rev-list", "--count", "--end-of-options", &format!("{base}..{branch}")]).await
    }

    /// An unreadable count is an error, never 0: a 0 would skip the confirmation before losing commits.
    async fn count(&self, args: &[&str]) -> Result<usize, GitError> {
        let out = self.read(args).await?;
        let text = String::from_utf8_lossy(&out);
        text.trim().parse().map_err(|_| GitError::Failed { command: format!("git {}", args.join(" ")), stderr: text.into_owned(), code: 0 })
    }
}

/// `git <args>` as typed in the terminal's shell (`shell_quote`: PowerShell on Windows, POSIX elsewhere).
fn typed(op: &GitOp, args: &[String]) -> Result<String, String> {
    // The message is written in the user's editor: on a command line its line breaks would be keystrokes.
    let args = if let GitOp::Commit { .. } = op { [&args[..1], &args[3..]].concat() } else { args.to_vec() };
    let words = args.iter().map(|a| shell_quote(a)).collect::<Result<Vec<_>, _>>()?;
    Ok(format!("git {}", words.join(" ")))
}

/// Whether `p`, a path given to git (a file, a folder, `.` for all), covers `path`.
fn covers(p: &str, path: &str) -> bool {
    let p = p.trim_end_matches('/');
    p.is_empty() || p == "." || path == p || path.strip_prefix(p).is_some_and(|rest| rest.starts_with('/'))
}

async fn modified(path: &Path) -> Option<SystemTime> {
    tokio::fs::metadata(path).await.and_then(|m| m.modified()).ok()
}

/// stdout then stderr, as « Sortie › Git » shows them.
fn text(out: &GitOutput) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), out.stderr)
}
