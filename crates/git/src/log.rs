//! History (conception §2.7): `git log -z` with NUL-separated fields, and a commit's files (`git show --numstat -z`).

use serde::{Deserialize, Serialize};

use crate::errors::GitError;
use crate::graph::{Edge, EdgeKind, GraphRow, LayoutState, layout_continue};
use crate::repo::Repo;

#[derive(Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct LogQuery {
    /// Every branch, remote branch and tag (and HEAD), not only HEAD.
    pub all: bool,
    /// One file's history (`--follow`). Its `parents` are the real ones, outside the list: no graph for it.
    pub path: Option<String>,
    pub skip: usize,
    pub limit: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub oid: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// Author time, Unix seconds.
    pub time: i64,
    pub refs: Vec<RefLabel>,
    pub subject: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RefLabel {
    /// Short name: `main`, `origin/main`, `v1.0`; `HEAD` for a detached HEAD.
    pub name: String,
    pub kind: RefKind,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    /// What is checked out: the current branch, or `HEAD` itself when detached.
    Head,
    Branch,
    Remote,
    Tag,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    /// The message after the subject.
    pub body: String,
    pub files: Vec<FileStat>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    pub path: String,
    pub orig_path: Option<String>,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

/// A page of history and its graph rows (`git_log`).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    pub commits: Vec<Commit>,
    pub graph: Vec<GraphRow>,
    /// The history moved since the previous page (a commit, a fetch, a checkout): nothing given, read it again from
    /// its first commit.
    pub stale: bool,
}

/// A history read page by page: the core keeps where the graph stands, so each page's graph continues the last one's.
#[derive(Default)]
pub struct LogPages {
    /// The history being read (`skip` and `limit` cleared).
    query: Option<LogQuery>,
    /// The `skip` of the page that continues it.
    next: usize,
    state: LayoutState,
    /// The last commit given: the next page must start right after it.
    last: Option<String>,
}

impl LogPages {
    pub async fn page(&mut self, repo: &Repo, query: LogQuery) -> Result<LogPage, GitError> {
        let key = LogQuery { skip: 0, limit: 0, ..query.clone() };
        let commits = if query.skip > 0 && self.query.as_ref() == Some(&key) && self.next == query.skip {
            // The page after the last one, read with the commit before it: still the last one given, or the history
            // moved (its pages would overlap or skip commits, its graph would not join).
            let mut commits = repo.log(LogQuery { skip: query.skip - 1, limit: query.limit + 1, ..query.clone() }).await?;
            if commits.first().map(|c| &c.oid) != self.last.as_ref() {
                *self = LogPages::default();
                return Ok(LogPage { commits: Vec::new(), graph: Vec::new(), stale: true });
            }
            commits.remove(0);
            commits
        } else {
            // Another history, or not the page after the last one: laid out again from its first commit. Kept only
            // once read: a failed read leaves the previous state, never a half-primed one.
            let mut state = LayoutState::default();
            let mut last = None;
            if query.skip > 0 {
                let before = repo.log(LogQuery { skip: 0, limit: query.skip, ..query.clone() }).await?;
                layout_continue(&mut state, &before);
                last = before.last().map(|c| c.oid.clone());
            }
            let commits = repo.log(query.clone()).await?;
            *self = LogPages { query: Some(key), next: query.skip, state, last };
            commits
        };
        let graph = if query.path.is_some() {
            // `--follow`: the parents are outside the list; one straight lane.
            let straight = Edge { from_lane: 0, to_lane: 0, kind: EdgeKind::Straight, color: 0 };
            (0..commits.len()).map(|i| GraphRow { lane: 0, color: 0, edges: if self.next + i > 0 { vec![straight] } else { Vec::new() } }).collect()
        } else {
            layout_continue(&mut self.state, &commits)
        };
        self.next += commits.len();
        if let Some(c) = commits.last() {
            self.last = Some(c.oid.clone());
        }
        Ok(LogPage { commits, graph, stale: false })
    }
}

const FORMAT: &str = "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s";

impl Repo {
    pub async fn log(&self, query: LogQuery) -> Result<Vec<Commit>, GitError> {
        let (skip, limit) = (format!("--skip={}", query.skip), format!("--max-count={}", query.limit));
        // Full ref names tell a local `feature/x` from a remote `origin/x`; a user's `log.showSignature` would
        // insert gpg's lines.
        let args = |head: bool| {
            let mut args = vec!["log", "-z", "--topo-order", "--decorate=full", "--no-show-signature", FORMAT, &skip, &limit];
            if query.all {
                args.extend(["--branches", "--remotes", "--tags"]);
                args.extend(head.then_some("HEAD"));
            }
            if let Some(path) = &query.path {
                args.extend(["--follow", "--", path]);
            }
            args
        };
        let out = self.output(&args(true), true).await?;
        if out.status == 0 {
            return Ok(parse_log(&out.stdout));
        }
        // No commit yet on the current branch: nothing on it, the other refs without HEAD.
        if !self.resolves("HEAD").await? {
            return if query.all { Ok(parse_log(&self.read(&args(false)).await?)) } else { Ok(vec![]) };
        }
        Err(crate::repo::failed(&args(true), &out))
    }

    /// The Unix times of HEAD's commits of the last `days` days.
    pub async fn commit_times(&self, days: u32) -> Result<Vec<i64>, GitError> {
        let since = format!("--since={days}.days.ago");
        let out = self.read(&["log", "--no-show-signature", "--format=%at", &since]).await?;
        Ok(String::from_utf8_lossy(&out).lines().filter_map(|l| l.trim().parse().ok()).collect())
    }

    /// The message body and changed files of `oid` (a merge: against its first parent).
    pub async fn show(&self, oid: &str) -> Result<CommitDetail, GitError> {
        let args = ["show", "-z", "--numstat", "--no-show-signature", "--diff-merges=first-parent", "--format=%b%x00", "--end-of-options", oid];
        Ok(parse_show(&self.read(&args).await?))
    }
}

/// Seven NUL-terminated fields per commit (`FORMAT`).
pub fn parse_log(bytes: &[u8]) -> Vec<Commit> {
    let fields: Vec<String> = bytes.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned()).collect();
    let (commits, _) = fields.as_chunks::<7>();
    commits
        .iter()
        .map(|[oid, parents, author, email, time, refs, subject]| Commit {
            oid: oid.clone(),
            parents: parents.split_whitespace().map(Into::into).collect(),
            author: author.clone(),
            email: email.clone(),
            time: time.parse().unwrap_or(0),
            refs: refs.split(", ").filter_map(ref_label).collect(),
            subject: subject.clone(),
        })
        .collect()
}

/// One `%D` item with `--decorate=full`; `None` for refs outside branches and tags (`refs/stash`).
fn ref_label(item: &str) -> Option<RefLabel> {
    let (name, kind) = if item == "HEAD" {
        (item, RefKind::Head)
    } else if let Some(branch) = item.strip_prefix("HEAD -> refs/heads/") {
        (branch, RefKind::Head)
    } else if let Some(tag) = item.strip_prefix("tag: refs/tags/") {
        (tag, RefKind::Tag)
    } else if let Some(branch) = item.strip_prefix("refs/heads/") {
        (branch, RefKind::Branch)
    } else {
        (item.strip_prefix("refs/remotes/")?, RefKind::Remote)
    };
    Some(RefLabel { name: name.into(), kind })
}

/// `%b` and a NUL, then `added<TAB>removed<TAB>path` records (for a rename: an empty path, then the original path and
/// the new one as records of their own).
pub fn parse_show(bytes: &[u8]) -> CommitDetail {
    let (body, stats) = bytes.split_at(bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len()));
    let start = stats.iter().position(|b| !matches!(b, 0 | b'\n')).unwrap_or(stats.len());
    let mut records = stats[start..].split(|b| *b == 0).map(|r| String::from_utf8_lossy(r).into_owned());
    let mut files = Vec::new();
    while let Some(record) = records.next() {
        let mut parts = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let (path, orig_path) = match path {
            "" => {
                let orig = records.next();
                (records.next().unwrap_or_default(), orig)
            }
            path => (path.to_string(), None),
        };
        // Binary: `-` for both counts.
        let binary = added == "-";
        files.push(FileStat { path, orig_path, added: added.parse().unwrap_or(0), removed: removed.parse().unwrap_or(0), binary });
    }
    CommitDetail { body: String::from_utf8_lossy(body).trim_end().into(), files }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(name: &str, kind: RefKind) -> RefLabel {
        RefLabel { name: name.into(), kind }
    }

    #[test]
    fn nul_separated_log_with_decorations() {
        let out = "c3\0c2 b1\0Zoé\0z@x\x001796348847\0HEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1.0\0Merge branch 'x'\0\
                   c2\0c1\0Al\0a@x\x001796348800\0\0deux\0\
                   b1\0c1\0Al\0a@x\x001796348700\0HEAD, refs/heads/feature/x\0with \u{1}odd\0\
                   c1\0\0Al\0a@x\x001796348600\0\0un\0";
        let log = parse_log(out.as_bytes());
        assert_eq!(log.len(), 4);
        assert_eq!(log[0].parents, ["c2", "b1"]);
        assert_eq!((log[0].author.as_str(), log[0].email.as_str(), log[0].time, log[0].subject.as_str()), ("Zoé", "z@x", 1796348847, "Merge branch 'x'"));
        assert_eq!(
            log[0].refs,
            [label("main", RefKind::Head), label("origin/main", RefKind::Remote), label("origin/HEAD", RefKind::Remote), label("v1.0", RefKind::Tag)]
        );
        assert_eq!((log[1].refs.len(), log[1].subject.as_str()), (0, "deux"));
        assert_eq!(log[2].refs, [label("HEAD", RefKind::Head), label("feature/x", RefKind::Branch)]);
        assert!(log[3].parents.is_empty());
    }

    #[test]
    fn show_numstat_with_rename_and_binary() {
        let out = b"body line\n\n\0\0\n-\t-\tbin.dat\x000\t0\t\0b c.txt\0d \xc3\xa9.txt\x002\t1\ta.txt\0";
        let d = parse_show(out);
        assert_eq!(d.body, "body line");
        let stat = |path: &str, orig: Option<&str>, added, removed, binary| FileStat { path: path.into(), orig_path: orig.map(Into::into), added, removed, binary };
        assert_eq!(d.files, [stat("bin.dat", None, 0, 0, true), stat("d é.txt", Some("b c.txt"), 0, 0, false), stat("a.txt", None, 2, 1, false)]);
    }
}
