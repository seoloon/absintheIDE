//! Branches, remotes, stashes, worktrees, and a file's content at a revision.

use std::path::PathBuf;

use serde::Serialize;

use crate::errors::GitError;
use crate::repo::Repo;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    /// `main`, or `origin/main` for a remote branch.
    pub name: String,
    /// The remote of a remote branch.
    pub remote: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Checked out here.
    pub head: bool,
    /// Unix seconds.
    pub last_commit_time: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Stash {
    /// `stash@{index}`.
    pub index: usize,
    pub message: String,
    pub oid: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: PathBuf,
    /// `None`: detached (or bare).
    pub branch: Option<String>,
    pub head: Option<String>,
    pub locked: bool,
    pub prunable: bool,
    /// The repository's own work tree.
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rev {
    Head,
    Index,
    Commit(String),
    /// Of a conflicted file: 1 base, 2 ours, 3 theirs.
    Stage(u8),
}

impl Repo {
    /// Which of `paths` are untracked and not ignored (« Mettre à la corbeille » trashes only those).
    pub async fn untracked(&self, paths: &[String]) -> Result<Vec<String>, GitError> {
        let args: Vec<&str> = ["--literal-pathspecs", "ls-files", "-z", "--others", "--exclude-standard", "--"].into_iter().chain(paths.iter().map(String::as_str)).collect();
        let out = self.read(&args).await?;
        Ok(out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
    }

    /// Tracked files (from the root, `/`-separated) whose working copy differs from `rev` (« Comparer avec la copie de
    /// travail » of a branch).
    pub async fn changed_from(&self, rev: &str) -> Result<Vec<String>, GitError> {
        if rev.starts_with('-') {
            return Err(GitError::Failed { command: format!("git diff {rev}"), stderr: format!("Révision invalide : {rev}"), code: -1 });
        }
        let out = self.read(&["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", rev, "--"]).await?;
        Ok(out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
    }

    pub async fn branches(&self) -> Result<Vec<Branch>, GitError> {
        let format = "--format=%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)%00%(committerdate:unix)%00%(symref)";
        let out = self.read(&["for-each-ref", format, "refs/heads", "refs/remotes"]).await?;
        Ok(String::from_utf8_lossy(&out).lines().filter_map(branch).collect())
    }

    pub async fn remotes(&self) -> Result<Vec<Remote>, GitError> {
        let out = self.read(&["remote", "-v"]).await?;
        let mut remotes: Vec<Remote> = Vec::new();
        // `origin\thttps://… (fetch)`: URLs as git uses them (`insteadOf` applied).
        for line in String::from_utf8_lossy(&out).lines() {
            let Some((name, rest)) = line.split_once('\t') else { continue };
            let Some((url, kind)) = rest.rsplit_once(' ') else { continue };
            let i = match remotes.iter().position(|r| r.name == name) {
                Some(i) => i,
                None => {
                    remotes.push(Remote { name: name.into(), fetch_url: String::new(), push_url: String::new() });
                    remotes.len() - 1
                }
            };
            let slot = if kind == "(push)" { &mut remotes[i].push_url } else { &mut remotes[i].fetch_url };
            *slot = without_password(url);
        }
        Ok(remotes)
    }

    pub async fn stashes(&self) -> Result<Vec<Stash>, GitError> {
        let out = self.read(&["stash", "list", "-z", "--format=%H%x00%gs"]).await?;
        let fields: Vec<String> = out.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned()).collect();
        Ok(fields.as_chunks::<2>().0.iter().enumerate().map(|(index, [oid, message])| Stash { index, oid: oid.clone(), message: message.clone() }).collect())
    }

    pub async fn worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        let out = self.read(&["worktree", "list", "--porcelain", "-z"]).await?;
        let mut worktrees = Vec::new();
        let mut current: Option<Worktree> = None;
        // One `attribute value` per NUL, an empty field after each worktree.
        for field in out.split(|b| *b == 0).map(String::from_utf8_lossy) {
            let (key, value) = field.split_once(' ').unwrap_or((&field, ""));
            match (key, current.as_mut()) {
                ("worktree", _) => {
                    let path = PathBuf::from(value);
                    let here = path == self.root;
                    worktrees.extend(current.replace(Worktree { path, branch: None, head: None, locked: false, prunable: false, current: here }));
                }
                ("HEAD", Some(w)) => w.head = Some(value.into()),
                ("branch", Some(w)) => w.branch = Some(value.strip_prefix("refs/heads/").unwrap_or(value).into()),
                ("locked", Some(w)) => w.locked = true,
                ("prunable", Some(w)) => w.prunable = true,
                _ => {}
            }
        }
        worktrees.extend(current);
        Ok(worktrees)
    }

    /// `path` (from the root, `/`-separated) at `rev`, through the output filters (end of lines, LFS) so it compares
    /// with the working copy. `None` when it does not exist there; an error when git fails to read it (a filter that
    /// fails, a damaged object, an unknown commit).
    pub async fn file_at(&self, rev: Rev, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        let object = match &rev {
            Rev::Head => format!("HEAD:{path}"),
            Rev::Index => format!(":{path}"),
            Rev::Commit(oid) if oid.starts_with('-') => {
                return Err(GitError::Failed { command: format!("git cat-file --filters {oid}:{path}"), stderr: format!("Révision invalide : {oid}"), code: -1 });
            }
            Rev::Commit(oid) => format!("{oid}:{path}"),
            Rev::Stage(n) => format!(":{n}:{path}"),
        };
        let args = ["cat-file", "--filters", "--end-of-options", &object];
        let out = self.output(&args, true).await?;
        if out.status == 0 {
            return Ok(Some(out.stdout));
        }
        // The parent of a root commit (`<root>^`, the left side of its diff): nothing there.
        if let Rev::Commit(oid) = &rev
            && let Some(child) = oid.strip_suffix('^')
            && !self.resolves(&format!("{oid}^{{commit}}")).await?
            && self.resolves(&format!("{child}^{{commit}}")).await?
        {
            return Ok(None);
        }
        // Absent: the object does not resolve, from a commit that does (an unknown commit is an error).
        let commit_known = match &rev {
            Rev::Commit(oid) => self.resolves(&format!("{oid}^{{commit}}")).await?,
            _ => true,
        };
        if commit_known && !self.resolves(&object).await? {
            return Ok(None);
        }
        Err(crate::repo::failed(&args, &out))
    }
}

/// Every URL of `text` (a command line, git's output) without its password: what the IDE logs or shows.
pub fn redact(text: &str) -> String {
    let stop = |c: char| c.is_whitespace() || "'\"`<>()".contains(c);
    let flush = |token: &str| if token.contains("://") { without_password(token) } else { token.to_string() };
    let (mut out, mut token) = (String::with_capacity(text.len()), String::new());
    for c in text.chars() {
        if stop(c) {
            out.push_str(&flush(&token));
            token.clear();
            out.push(c);
        } else {
            token.push(c);
        }
    }
    out + &flush(&token)
}

/// `https://user:token@host/…` → `https://user@host/…`: the IDE never shows nor keeps a credential.
fn without_password(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.into() };
    let authority = &rest[..rest.find('/').unwrap_or(rest.len())];
    match authority.rsplit_once('@') {
        Some((userinfo, _)) if userinfo.contains(':') => {
            let (user, host) = (userinfo.split(':').next().unwrap_or_default(), &rest[userinfo.len() + 1..]);
            if user.is_empty() { format!("{scheme}://{host}") } else { format!("{scheme}://{user}@{host}") }
        }
        _ => url.into(),
    }
}

/// A `for-each-ref` line; `None` for `origin/HEAD` (a link to another branch).
fn branch(line: &str) -> Option<Branch> {
    let [refname, upstream, track, head, time, symref] = line.split('\0').collect::<Vec<_>>()[..] else { return None };
    if !symref.is_empty() {
        return None;
    }
    let (name, remote) = match refname.strip_prefix("refs/heads/") {
        Some(name) => (name, None),
        // shortcut: a remote whose name has a `/` is cut at the first one; read `remote.<name>.fetch` if one appears.
        None => {
            let name = refname.strip_prefix("refs/remotes/")?;
            (name, name.split('/').next())
        }
    };
    // `ahead 1, behind 2`, `gone` or empty: never translated by for-each-ref.
    let count = |word: &str| track.split(", ").find_map(|p| p.strip_prefix(word)?.trim().parse().ok()).unwrap_or(0);
    Some(Branch {
        name: name.into(),
        remote: remote.map(Into::into),
        upstream: (!upstream.is_empty()).then(|| upstream.into()),
        ahead: count("ahead "),
        behind: count("behind "),
        head: head == "*",
        last_commit_time: time.parse().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_urls_lose_their_password() {
        assert_eq!(without_password("https://user:ghp_secret@github.com/o/r.git"), "https://user@github.com/o/r.git");
        assert_eq!(without_password("https://:token@host/r"), "https://host/r");
        assert_eq!(without_password("https://user@host/a:b@c"), "https://user@host/a:b@c");
        assert_eq!(without_password("git@github.com:o/r.git"), "git@github.com:o/r.git");
        assert_eq!(without_password("ssh://git@host:22/r"), "ssh://git@host:22/r");
        // Command lines and git's output: every URL, wherever it sits.
        assert_eq!(redact("git remote add o https://u:ghp_x@h/r.git"), "git remote add o https://u@h/r.git");
        assert_eq!(redact("fatal: unable to access 'https://u:ghp_x@h/r.git/': 403\n"), "fatal: unable to access 'https://u@h/r.git/': 403\n");
        assert_eq!(redact("To https://:tok@h/r\n ! [rejected]"), "To https://h/r\n ! [rejected]");
        assert_eq!(redact("Auto-merging a:b@c.rs"), "Auto-merging a:b@c.rs", "not a URL");
    }
}
