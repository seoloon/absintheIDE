//! Branches, remotes, stashes, worktrees, and a file's content at a revision.

use absinthe_i18n::tr;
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
    /// Without credentials (`redact`).
    pub fetch_url: String,
    pub push_url: String,
    /// Its web page (« Ouvrir sur GitHub »), `None` for a local one (`forge::remote_web_url`).
    pub web: Option<String>,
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

    /// Which of `paths` git ignores (`.gitignore`, `info/exclude`, global excludes), on disk or not, with no cap (unlike
    /// the status's ignored list). A tracked file never is.
    pub async fn ignored_among(&self, paths: &[String]) -> Result<Vec<String>, GitError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let args = ["check-ignore", "-z", "--stdin"];
        let os: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        let stdin = paths.iter().flat_map(|p| p.bytes().chain([0])).collect();
        let command = format!("git {}", args.join(" "));
        let out = self.runner.run(&self.root, &os, Some(stdin), true, tokio_util::sync::CancellationToken::new()).await.map_err(|e| GitError::io(command, e))?;
        // 1: none of them is ignored.
        if out.status > 1 {
            return Err(crate::repo::failed(&args, &out));
        }
        Ok(out.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
    }

    /// Tracked files (from the root, `/`-separated) whose working copy differs from `rev` (« Comparer avec la copie de
    /// travail » of a branch).
    pub async fn changed_from(&self, rev: &str) -> Result<Vec<String>, GitError> {
        if rev.starts_with('-') {
            return Err(GitError::Failed { command: format!("git diff {rev}"), stderr: tr!("rs.git.refs.invalid_revision", rev = rev), code: -1 });
        }
        let out = self.read(&["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", rev, "--"]).await?;
        Ok(out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
    }

    pub async fn branches(&self) -> Result<Vec<Branch>, GitError> {
        let format = "--format=%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)%00%(committerdate:unix)%00%(symref)";
        let out = self.read(&["for-each-ref", format, "refs/heads", "refs/remotes"]).await?;
        Ok(String::from_utf8_lossy(&out).lines().filter_map(branch).collect())
    }

    /// Tag names, newest first.
    pub async fn tags(&self) -> Result<Vec<String>, GitError> {
        let out = self.read(&["for-each-ref", "--sort=-creatordate", "--format=%(refname:short)", "refs/tags"]).await?;
        Ok(String::from_utf8_lossy(&out).lines().map(str::to_string).collect())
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
                    remotes.push(Remote { name: name.into(), fetch_url: String::new(), push_url: String::new(), web: None });
                    remotes.len() - 1
                }
            };
            if kind == "(push)" {
                remotes[i].push_url = without_password(url);
            } else {
                remotes[i].fetch_url = without_password(url);
                remotes[i].web = crate::forge::remote_web_url(url);
            }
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

    /// What is staged, as a patch (the base of « Rédiger le message avec un agent »), cut at `max` bytes on a line.
    pub async fn staged_diff(&self, max: usize) -> Result<String, GitError> {
        let out = self.read(&["diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames"]).await?;
        let text = String::from_utf8_lossy(&out);
        if text.len() <= max {
            return Ok(text.into_owned());
        }
        let mut cut = max;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let end = text[..cut].rfind('\n').unwrap_or(cut);
        Ok(tr!("rs.git.refs.truncated_patch", a0 = &text[..end]))
    }

    /// Many files of one commit at once: one `ls-tree` says which exist (an absent one costs no process), the others are
    /// read eight at a time. Same answers as `file_at(Rev::Commit(oid), path)` for each path, in order.
    pub async fn files_at(&self, oid: &str, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, GitError> {
        if oid.starts_with('-') {
            return Err(GitError::Failed { command: format!("git ls-tree {oid}"), stderr: tr!("rs.git.refs.invalid_revision_2", oid = oid), code: -1 });
        }
        let mut present = std::collections::HashSet::new();
        for chunk in paths.chunks(100) {
            let mut args = vec!["ls-tree", "-r", "-z", "--name-only", "--end-of-options", oid, "--"];
            args.extend(chunk.iter().map(String::as_str));
            let out = self.read(&args).await?;
            present.extend(out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()));
        }
        let mut out: Vec<Option<Vec<u8>>> = vec![None; paths.len()];
        let wanted: Vec<usize> = (0..paths.len()).filter(|i| present.contains(&paths[*i])).collect();
        for batch in wanted.chunks(8) {
            let mut set = tokio::task::JoinSet::new();
            for &i in batch {
                let (repo, oid, path) = (self.clone(), oid.to_string(), paths[i].clone());
                set.spawn(async move { (i, repo.file_at(Rev::Commit(oid), &path).await) });
            }
            while let Some(done) = set.join_next().await {
                let (i, read) = done.map_err(|e| GitError::Failed { command: "git cat-file".into(), stderr: e.to_string(), code: -1 })?;
                out[i] = read?;
            }
        }
        Ok(out)
    }

    /// `path` (from the root, `/`-separated) at `rev`, through the output filters (end of lines, LFS) so it compares
    /// with the working copy. `None` when it does not exist there; an error when git fails to read it (a filter that
    /// fails, a damaged object, an unknown commit).
    pub async fn file_at(&self, rev: Rev, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        let object = match &rev {
            Rev::Head => format!("HEAD:{path}"),
            Rev::Index => format!(":{path}"),
            Rev::Commit(oid) if oid.starts_with('-') => {
                return Err(GitError::Failed { command: format!("git cat-file --filters {oid}:{path}"), stderr: tr!("rs.git.refs.invalid_revision_2", oid = oid), code: -1 });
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

/// Every URL of `text` (a command line, git's output) without its credentials: what the IDE logs or shows. The user
/// part runs to the last `@` of the line, whatever it holds (quotes, brackets, spaces, `?`, `#`, `/`, `@` or `://` in
/// an unencoded password); the host after it ends at a `/`. Text after a URL may then be masked too: a credential is
/// never shown, a message sometimes shortened.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let after = &rest[i + 3..];
        let line = after.find(['\n', '\r']).unwrap_or(after.len());
        let Some(at) = after[..line].rfind('@') else {
            out.push_str(&rest[..i + 3]);
            rest = after;
            continue;
        };
        let end = after[at..line].find('/').map_or(line, |k| at + k);
        let scheme = rest[..i].char_indices().rev().take_while(|(_, c)| c.is_ascii_alphanumeric() || "+-.".contains(*c)).last().map_or(i, |(k, _)| k);
        out.push_str(&rest[..scheme]);
        out.push_str(&masked(&rest[scheme..i], &after[..at], &after[at + 1..end]));
        rest = &after[end..];
    }
    out + rest
}

/// The IDE never shows nor keeps a credential. HTTP(S): the whole user part is masked, a token is often the user
/// (`https://ghp_…@host`, `https://user:token@host` → `https://•••@host`). Other schemes (`ssh://git@host`) keep their
/// user, never a password; scp-style `git@host:o/r` has no `://` and stays as it is.
/// The user part runs to the last `@`, as in `redact`: a password may hold an unencoded `/` (an `@` in the path then
/// masks the path's start too, never a credential shown).
fn without_password(url: &str) -> String {
    redact(url)
}

/// `scheme://userinfo@host` (`host` with whatever follows it) without the password (`without_password`).
fn masked(scheme: &str, userinfo: &str, host: &str) -> String {
    // `ends_with`: a token of `redact` may hold text before the scheme (`url=https://…`).
    let lower = scheme.to_ascii_lowercase();
    if lower.ends_with("http") || lower.ends_with("https") {
        return format!("{scheme}://•••@{host}");
    }
    match userinfo.split_once(':') {
        Some(("", _)) => format!("{scheme}://{host}"),
        Some((user, _)) => format!("{scheme}://{user}@{host}"),
        None => format!("{scheme}://{userinfo}@{host}"),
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
        // HTTP(S): the whole user part, a token being often the user.
        assert_eq!(without_password("https://user:ghp_secret@github.com/o/r.git"), "https://•••@github.com/o/r.git");
        assert_eq!(without_password("https://ghp_secret@github.com/o/r.git"), "https://•••@github.com/o/r.git", "token as the user");
        assert_eq!(without_password("https://:token@host/r"), "https://•••@host/r");
        assert_eq!(without_password("HTTP://u:p@host:8080/r"), "HTTP://•••@host:8080/r");
        assert_eq!(without_password("https://user@host/a:b@c"), "https://•••@c", "an @ in the path: masked up to it (a password may hold a `/`)");
        // A `/`, `://`, `@` or `#` in an unencoded password: never shown in « Remotes ».
        for password in ["a/b", "a://b", "p@ss", "x#y/z"] {
            for scheme in ["https", "ssh"] {
                let shown = without_password(&format!("{scheme}://ana:{password}@github.com/o/r.git"));
                assert!(!shown.contains(password), "{shown}");
                assert!(shown.ends_with("@github.com/o/r.git"), "{shown}");
            }
        }
        assert_eq!(without_password("https://github.com/o/r.git"), "https://github.com/o/r.git", "no userinfo");
        // ssh and scp-style keep their user, never a password.
        assert_eq!(without_password("git@github.com:o/r.git"), "git@github.com:o/r.git");
        assert_eq!(without_password("ssh://git@host:22/r"), "ssh://git@host:22/r");
        assert_eq!(without_password("ssh://git:secret@host/r"), "ssh://git@host/r");
        // Command lines and git's output: every URL, wherever it sits.
        assert_eq!(redact("git remote add o https://u:ghp_x@h/r.git"), "git remote add o https://•••@h/r.git");
        assert_eq!(redact("git remote add o https://ghp_x@h/r.git"), "git remote add o https://•••@h/r.git");
        assert_eq!(redact("fatal: unable to access 'https://u:ghp_x@h/r.git/': 403\n"), "fatal: unable to access 'https://•••@h/r.git/': 403\n");
        assert_eq!(redact("To https://:tok@h/r\n ! [rejected]"), "To https://•••@h/r\n ! [rejected]");
        assert_eq!(redact("url=https://ghp_x@h/r"), "url=https://•••@h/r");
        assert_eq!(redact("Auto-merging a:b@c.rs"), "Auto-merging a:b@c.rs", "not a URL");
        // Unencoded characters in the password: never split there, the whole user part masked.
        for password in ["pa(ss", "p)w", "it's", "a\"b", "pa ss", "x`<y>", "a#b", "a?b", "a://b", "p@ss", "a b#c?d@e://f"] {
            let line = format!("fatal: unable to access 'https://ana:{password}@h/r.git/': 403\n");
            assert_eq!(redact(&line), "fatal: unable to access 'https://•••@h/r.git/': 403\n", "{password}");
            assert_eq!(redact(&format!("git push https://ana:{password}@h/r")), "git push https://•••@h/r", "{password}");
            assert_eq!(redact(&format!("https://ana:{password}@h")), "https://•••@h", "{password}");
        }
        assert_eq!(redact("ssh://git:pa ss@host/r et https://h/x"), "ssh://git@host/r et https://h/x");
        assert_eq!(redact("Fetching https://h/r.git (été)\nhttps://ex@mple"), "Fetching https://h/r.git (été)\nhttps://•••@mple");
    }
}
