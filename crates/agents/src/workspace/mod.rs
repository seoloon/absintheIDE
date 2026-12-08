//! The session copy (conception §4): the agent never works in the user's working copy. In a repository, a worktree
//! `agent/<name>` at HEAD with the user's state copied in; outside Git, a copy of the folder. The IDE creates no commit
//! and no signed object: the base of each file is HEAD, or its copy kept in `<data>/agents/sessions/<id>/base/` when
//! the user's state (or a sync) set it.

use absinthe_i18n::tr;
mod copy;
mod git;
mod snapshot;
mod watch;

pub use snapshot::Snapshot;
pub use watch::{CopyWatch, watch};

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};

use absinthe_core::persist::fingerprint;
use absinthe_git::refs::Rev;
use absinthe_git::{GitError, Repo};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CopyKind {
    /// `branch`: `agent/<name>`; `None` when HEAD is detached (the project was merging or rebasing). `head_oid`: the
    /// commit the copy started from.
    #[serde(rename_all = "camelCase")]
    Worktree { branch: Option<String>, head_oid: String },
    Folder,
}

#[derive(Debug)]
pub enum CopyError {
    Git(GitError),
    Io(io::Error),
    /// Outside Git, past `copy::MAX_FILES` or `copy::MAX_BYTES`: the counts when the walk stopped.
    TooLarge { files: usize, bytes: u64 },
}

impl std::fmt::Display for CopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CopyError::Git(e) => write!(f, "Git : {e:?}"),
            CopyError::Io(e) => write!(f, "{}", tr!("rs.agents.workspace.session_copy", e = e)),
            CopyError::TooLarge { files, bytes } => write!(f, "{}", tr!("rs.agents.workspace.the_project_exceeds_the_limit", files = files, a0 = bytes / (1024 * 1024))),
        }
    }
}

impl std::error::Error for CopyError {}

impl From<GitError> for CopyError {
    fn from(e: GitError) -> Self {
        CopyError::Git(e)
    }
}

impl From<io::Error> for CopyError {
    fn from(e: io::Error) -> Self {
        CopyError::Io(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseOutcome {
    /// The agent committed in `agent/<name>`: the branch stays.
    pub branch_kept: bool,
}

pub struct SessionCopy {
    /// Where the agent works: `<data>/agents/worktrees/<project hash>/<name>`, outside the project.
    pub root: PathBuf,
    pub kind: CopyKind,
    /// The bases that are not HEAD: the user's state at the start and what syncs copied since (outside Git, every file).
    base_dir: PathBuf,
    /// The worktree's own repository.
    git: Option<Repo>,
    /// The user's project and its repository: what may enter the copy is decided there, never by the agent's copy.
    project: PathBuf,
    project_git: Option<Repo>,
    /// Absent from the base (deleted by the user); also in `deleted.json` beside `base/`, for `reopen`.
    deleted: BTreeSet<String>,
}

impl SessionCopy {
    /// The copy of `project` for session `id` (letters, digits, `-`, `_`), named after `name` (a suffix `-2`, `-3`…
    /// when taken). `repo`: the project's repository; without one, or before its first commit, a folder copy.
    pub async fn create(project: &Path, repo: Option<&Repo>, id: &str, name: &str, snapshot: Snapshot, data_dir: &Path) -> Result<SessionCopy, CopyError> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.agents.workspace.invalid_session_identifier", id = id)).into());
        }
        let parent = data_dir.join("agents").join("worktrees").join(project_hash(project));
        let base_dir = data_dir.join("agents").join("sessions").join(id).join("base");
        let slug = slug(name);
        let worktree = match repo {
            Some(repo) => git::add(repo, &parent, &slug).await?,
            None => None,
        };
        let (root, kind, git, copied) = match worktree {
            Some((root, kind, git)) => (root, kind, Some(git), None),
            None => {
                let root = parent.join(pick(&parent, &slug, |_| false));
                let copied = copy::copy_project(project, &root, &base_dir).await?;
                (root, CopyKind::Folder, None, Some(copied))
            }
        };
        let (project, project_git) = (project.to_path_buf(), repo.cloned());
        let mut copy = SessionCopy { root, kind, base_dir, git, project, project_git, deleted: BTreeSet::new() };
        for (path, content) in snapshot.files {
            // Outside Git, the unsaved documents of files the copy took (not hidden, not a build output).
            if copied.as_ref().is_some_and(|c| !c.contains(&path)) {
                continue;
            }
            if let Err(e) = copy.put(&path, content.as_deref()) {
                let _ = copy.close(repo).await;
                return Err(e.into());
            }
        }
        Ok(copy)
    }

    /// The copy `create` made for session `id`, after a restart: `root` and `kind` as it reported them. `repo`: the
    /// project's repository, the one `create` was given.
    pub async fn reopen(project: &Path, repo: Option<&Repo>, id: &str, root: PathBuf, kind: CopyKind, data_dir: &Path) -> Result<SessionCopy, CopyError> {
        let base_dir = data_dir.join("agents").join("sessions").join(id).join("base");
        let git = match (&kind, repo) {
            (CopyKind::Worktree { .. }, Some(repo)) => Some(Repo::discover(repo.runner(), &root).await?.ok_or(CopyError::Git(GitError::NotARepo))?),
            (CopyKind::Worktree { .. }, None) => return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.agents.workspace.the_projects_repository_is_required")).into()),
            (CopyKind::Folder, _) => None,
        };
        if !root.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, tr!("rs.agents.workspace.missing_session_copy", a0 = root.display())).into());
        }
        let deleted = std::fs::read(deleted_file(&base_dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok(SessionCopy { root, kind, base_dir, git, project: project.to_path_buf(), project_git: repo.cloned(), deleted })
    }

    /// What the user sees of the files a sync must look at (preflight F5): those that differ from HEAD
    /// (`Snapshot::take`) and those whose base the copy keeps (one the user reverted to HEAD included); `unsaved`, the
    /// unsaved documents, over the disk. `None`: absent.
    /// shortcut: outside Git every file is kept, so every file is read on each message; follow the project watcher's
    /// changes instead if Task 11 measures it too slow.
    pub async fn user_changes(&self, unsaved: Vec<(String, Vec<u8>)>) -> Result<Vec<(String, Option<Vec<u8>>)>, CopyError> {
        let mut files: BTreeMap<String, Option<Vec<u8>>> = Snapshot::take(&self.project, self.project_git.as_ref(), unsaved.clone()).await?.files.into_iter().collect();
        for path in self.kept_paths().await? {
            let file = self.project.join(rel(&path)?);
            // A link is never read through, as in `Snapshot::take`: a key outside the project does not enter the copy.
            if files.contains_key(&path) || std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            let user = match unsaved.iter().find(|(p, _)| *p == path) {
                Some((_, text)) => Some(text.clone()),
                None => read(&file)?,
            };
            files.insert(path, user);
        }
        Ok(files.into_iter().collect())
    }

    /// The files whose base is kept beside the copy (deleted ones included).
    async fn kept_paths(&self) -> io::Result<Vec<String>> {
        let base_dir = self.base_dir.clone();
        let kept = tokio::task::spawn_blocking(move || copy::walk(&base_dir, true).map(|(p, _)| p).collect::<Vec<String>>()).await.map_err(io::Error::other)?;
        Ok(kept.into_iter().chain(self.deleted.iter().cloned()).collect::<BTreeSet<_>>().into_iter().collect())
    }

    /// The file at the start of the session (`/`-separated, from the root); `None`: it did not exist.
    pub async fn base(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        if let Some(kept) = self.kept_base(path)? {
            return Ok(kept);
        }
        match (&self.kind, &self.git) {
            (CopyKind::Worktree { head_oid, .. }, Some(git)) => git.file_at(Rev::Commit(head_oid.clone()), path).await.map_err(git_error),
            _ => Ok(None),
        }
    }

    /// `base` of many files: a missing one costs no process, the rest are read together (200 files: seconds, not a
    /// minute).
    pub async fn bases(&self, paths: &[String]) -> io::Result<Vec<Option<Vec<u8>>>> {
        let mut out: Vec<Option<Vec<u8>>> = vec![None; paths.len()];
        let mut from_git = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            match self.kept_base(path)? {
                Some(kept) => out[i] = kept,
                None => from_git.push(i),
            }
        }
        if let (CopyKind::Worktree { head_oid, .. }, Some(git), false) = (&self.kind, &self.git, from_git.is_empty()) {
            let wanted: Vec<String> = from_git.iter().map(|i| paths[*i].clone()).collect();
            for (i, text) in from_git.iter().zip(git.files_at(head_oid, &wanted).await.map_err(git_error)?) {
                out[*i] = text;
            }
        }
        Ok(out)
    }

    /// The file in the copy now.
    pub fn current(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        read(&self.root.join(rel(path)?))
    }

    /// The files whose copy differs from their base, sorted. A rename is a deleted and a created file (preflight F10).
    pub async fn changed_files(&self) -> io::Result<Vec<String>> {
        let (base_dir, root, folder) = (self.base_dir.clone(), self.root.clone(), self.kind == CopyKind::Folder);
        // shortcut: outside Git every file of the copy and of the base is listed and the kept ones read on each call;
        // follow the `watch` batches instead if Task 11 measures it too slow on a large folder.
        let (kept, walked) = tokio::task::spawn_blocking(move || {
            let kept: Vec<String> = copy::walk(&base_dir, true).map(|(p, _)| p).collect();
            let walked: Vec<String> = if folder { copy::walk(&root, false).map(|(p, _)| p).collect() } else { Vec::new() };
            (kept, walked)
        })
        .await
        .map_err(io::Error::other)?;
        let kept: BTreeSet<String> = kept.into_iter().chain(self.deleted.iter().cloned()).collect();
        // Not kept: the base is HEAD (git says whether it differs) or, outside Git, nothing (created by the agent).
        let mut others = walked;
        if let (CopyKind::Worktree { head_oid, .. }, Some(git)) = (&self.kind, &self.git) {
            others.extend(git.changed_from(head_oid).await.map_err(git_error)?);
            // A repository the agent cloned is one entry, `vendor/`: not a file.
            others.extend(git.untracked(&[]).await.map_err(git_error)?.into_iter().filter(|p| !p.ends_with('/')));
        }
        let mut changed: BTreeSet<String> = others.into_iter().filter(|p| !kept.contains(p)).collect();
        for path in kept {
            if self.kept_base(&path)?.flatten() != self.current(&path)? {
                changed.insert(path);
            }
        }
        Ok(changed.into_iter().collect())
    }

    /// Before each user message (conception §4.3): a file the user changed and the agent did not is copied in (its
    /// base moves); one changed on both sides stays as it is and is returned. `user_changed`: the user's view of the
    /// files (`None`: deleted). A file the copy must never hold (ignored, `.env*`, outside Git hidden or a build output:
    /// `snapshot::excluded`) is skipped.
    pub async fn sync_from_user(&mut self, user_changed: &[(String, Option<Vec<u8>>)]) -> io::Result<Vec<String>> {
        for (path, _) in user_changed {
            rel(path)?;
        }
        let written = user_changed.iter().filter(|(_, c)| c.is_some()).map(|(p, _)| p.clone()).collect();
        let excluded = snapshot::excluded(&self.project, self.project_git.as_ref(), written).await.map_err(|e| match e {
            CopyError::Io(e) => e,
            e => io::Error::other(e.to_string()),
        })?;
        let mut both = Vec::new();
        for (path, user) in user_changed.iter().filter(|(p, c)| c.is_none() || !excluded.contains(p)) {
            let base = self.base(path).await?;
            if *user == base {
                continue;
            }
            let current = self.current(path)?;
            if current == base {
                self.put(path, user.as_deref())?;
            } else if current != *user {
                both.push(path.clone());
            }
        }
        Ok(both)
    }

    /// Removes the copy and its base (`git worktree remove --force`); `agent/<name>` is deleted only when it has no
    /// commit past the base. `repo`: the project's repository, required for a worktree.
    pub async fn close(self, repo: Option<&Repo>) -> Result<CloseOutcome, CopyError> {
        self.close_keeping(repo, false).await
    }

    /// `close`; `keep_branch`: `agent/<name>` stays even with no commit of the agent.
    pub async fn close_keeping(self, repo: Option<&Repo>, keep_branch: bool) -> Result<CloseOutcome, CopyError> {
        let branch_kept = match (&self.kind, repo) {
            (CopyKind::Worktree { branch, head_oid }, Some(repo)) => git::remove(repo, &self.root, branch.as_deref(), head_oid, keep_branch).await?,
            (CopyKind::Worktree { .. }, None) => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.agents.workspace.the_projects_repository_is_required_2")).into());
            }
            (CopyKind::Folder, _) => {
                remove_all(&self.root)?;
                false
            }
        };
        remove_all(&self.base_dir)?;
        let _ = std::fs::remove_file(deleted_file(&self.base_dir));
        // The session's folder, if nothing else is in it.
        let _ = self.base_dir.parent().map(std::fs::remove_dir);
        Ok(CloseOutcome { branch_kept })
    }

    /// Sets `path` in the copy and as its base.
    fn put(&mut self, path: &str, content: Option<&[u8]>) -> io::Result<()> {
        write_or_remove(&self.root.join(rel(path)?), content)?;
        write_or_remove(&self.base_dir.join(rel(path)?), content)?;
        let changed = if content.is_some() { self.deleted.remove(path) } else { self.deleted.insert(path.to_string()) };
        if changed {
            absinthe_core::persist::write_atomic_sync(&deleted_file(&self.base_dir), &serde_json::to_vec(&self.deleted).map_err(io::Error::other)?)?;
        }
        Ok(())
    }

    /// The base kept for `path` (`Some(None)`: deleted); `None` when the base is HEAD or nothing.
    fn kept_base(&self, path: &str) -> io::Result<Option<Option<Vec<u8>>>> {
        let file = self.base_dir.join(rel(path)?);
        if self.deleted.contains(path) {
            return Ok(Some(None));
        }
        Ok(read(&file)?.map(Some))
    }
}

/// The user's deletions of a session, beside its `base/`.
fn deleted_file(base_dir: &Path) -> PathBuf {
    base_dir.with_file_name("deleted.json")
}

/// The project's fingerprint in the data folder's paths: 16 hex digits of the SHA-256 of its canonical path (short:
/// Windows paths stop at 260 characters, and the copy's own paths come after it).
pub fn project_hash(project: &Path) -> String {
    let canonical = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    fingerprint(canonical.to_string_lossy().replace('\\', "/").as_bytes())[..16].to_string()
}

/// The environment of a session's processes: one `CARGO_TARGET_DIR` per project, shared by its sessions and apart
/// from the user's `target/` (conception §4.2).
pub fn session_env(project_hash: &str, data_dir: &Path) -> Vec<(String, String)> {
    vec![("CARGO_TARGET_DIR".into(), data_dir.join("agents").join("target").join(project_hash).to_string_lossy().into_owned())]
}

/// `path` (`/`-separated, from the root) if it stays inside the root.
fn rel(path: &str) -> io::Result<&Path> {
    let p = Path::new(path);
    if path.is_empty() || (cfg!(windows) && path.contains('\\')) || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.agents.workspace.path_outside_the_session_copy", path = path)));
    }
    Ok(p)
}

/// The first of `slug`, `slug-2`, `slug-3`… with no folder in `parent` and not `taken`.
fn pick(parent: &Path, slug: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..).map(|n| if n == 1 { slug.to_string() } else { format!("{slug}-{n}") }).find(|n| !parent.join(n).exists() && !taken(n)).unwrap()
}

/// A folder and branch name from a session title: `Monitor fallback` → `monitor-fallback`.
fn slug(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let slug: String = words.join("-").to_ascii_lowercase().chars().take(40).collect();
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "session".into() } else { slug.into() }
}

/// `/`-separated.
fn slash(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// `None` when absent.
fn read(file: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn write_or_remove(file: &Path, content: Option<&[u8]>) -> io::Result<()> {
    match content {
        Some(bytes) => {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(file, bytes)
        }
        None => match std::fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

fn remove_all(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn git_error(e: GitError) -> io::Error {
    io::Error::other(format!("{e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths() {
        assert_eq!(slug("Monitor fallback"), "monitor-fallback");
        assert_eq!(slug("Fix: l'été !"), "fix-l-t");
        assert_eq!(slug("…"), "session");
        assert_eq!(slug(&"a".repeat(60)).len(), 40);
        for bad in ["", "../x", "/etc/passwd", "a/../../b", "./a"] {
            assert!(rel(bad).is_err(), "{bad}");
        }
        assert!(rel("src/a.rs").is_ok());
    }
}
