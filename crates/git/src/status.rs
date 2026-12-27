//! `git status --porcelain=v2 -z` (conception §2.3), and the operation in progress read from the git dir.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use serde::Serialize;

use crate::errors::GitError;
use crate::repo::Repo;

/// More entries are dropped (`Status::truncated`, a banner in the panel).
pub const MAX_ENTRIES: usize = 10_000;
/// Ignored paths kept for the explorer's tint; an ignored folder is one path (`target/`), not its contents.
/// shortcut: paths past this one lose their tint, raise it if a project shows untinted ignored files.
pub const MAX_IGNORED: usize = 5_000;

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// `None`: detached HEAD.
    pub branch: Option<String>,
    /// `None`: no commit yet.
    pub oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub state: RepoState,
    pub entries: Vec<Entry>,
    pub stash_count: u32,
    pub truncated: bool,
    /// Paths `.gitignore`, `.git/info/exclude` or the global excludes match (`--ignored=matching`): a folder ends
    /// with `/` and stands for everything in it.
    pub ignored: Vec<String>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RepoState {
    #[default]
    Clean,
    Merging,
    /// `step` of `total` (0 when git's files could not be read).
    Rebasing { step: u32, total: u32 },
    CherryPicking,
    Reverting,
    Bisecting,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Relative to the repository root, `/`-separated.
    pub path: String,
    /// Renamed or copied from.
    pub orig_path: Option<String>,
    pub index: Change,
    pub worktree: Change,
    pub conflict: Option<ConflictKind>,
    pub submodule: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    None,
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConflictKind {
    BothDeleted,
    AddedByUs,
    DeletedByThem,
    AddedByThem,
    DeletedByUs,
    BothAdded,
    BothModified,
}

impl Repo {
    /// The branch, ahead/behind and the changed paths, without what only the panel needs (ignored files, every
    /// untracked file): cheap enough for the home to ask of every project.
    pub async fn summary(&self) -> Result<Status, GitError> {
        let out = self.read(&["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=normal", "--ignore-submodules=dirty"]).await?;
        Ok(parse_porcelain_v2(&out, &self.git_dir))
    }

    /// Never two at once for a work tree (conception §2.3), whoever asks (the refresh, a loss to name): the second
    /// waits for the first.
    pub async fn status(&self) -> Result<Status, GitError> {
        static IN_FLIGHT: LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);
        let line = IN_FLIGHT.lock().unwrap().entry(self.root.clone()).or_default().clone();
        let _turn = line.lock().await;
        let args = ["status", "--porcelain=v2", "-z", "--branch", "--show-stash", "--untracked-files=all", "--ignore-submodules=dirty", "--ignored=matching"];
        let out = self.read(&args).await?;
        let git_dir = self.git_dir.clone();
        // Up to 10 000 entries and a few files read in the git dir: off the async threads.
        tokio::task::spawn_blocking(move || parse_porcelain_v2(&out, &git_dir))
            .await
            .map_err(|e| GitError::Failed { command: "git status".into(), stderr: e.to_string(), code: -1 })
    }
}

/// `bytes`: `git status --porcelain=v2 -z --branch --show-stash`; `git_dir`: where the operation in progress is read.
pub fn parse_porcelain_v2(bytes: &[u8], git_dir: &Path) -> Status {
    let mut status = Status { state: repo_state(git_dir), ..Status::default() };
    let mut records = bytes.split(|b| *b == 0).map(String::from_utf8_lossy);
    while let Some(record) = records.next() {
        let entry = match record.split_at_checked(2) {
            Some(("# ", header)) => {
                let (key, value) = header.split_once(' ').unwrap_or((header, ""));
                match key {
                    "branch.oid" if value != "(initial)" => status.oid = Some(value.into()),
                    "branch.head" if value != "(detached)" => status.branch = Some(value.into()),
                    "branch.upstream" => status.upstream = Some(value.into()),
                    "branch.ab" => {
                        let mut counts = value.split(' ').map(|n| n.trim_start_matches(['+', '-']).parse().unwrap_or(0));
                        (status.ahead, status.behind) = (counts.next().unwrap_or(0), counts.next().unwrap_or(0));
                    }
                    "stash" => status.stash_count = value.parse().unwrap_or(0),
                    _ => {}
                }
                continue;
            }
            // `1 XY sub mH mI mW hH hI path`
            Some(("1 ", rest)) => changed(rest, 7, None),
            // `2 XY sub mH mI mW hH hI Xscore path`, then the original path as the next record.
            Some(("2 ", rest)) => changed(rest, 8, records.next().map(|p| p.into_owned())),
            // `u XY sub m1 m2 m3 mW h1 h2 h3 path`
            Some(("u ", rest)) => changed(rest, 9, None).map(|mut e| {
                e.conflict = conflict(&rest[..2]);
                e
            }),
            Some(("! ", path)) => {
                if status.ignored.len() < MAX_IGNORED {
                    status.ignored.push(path.into());
                }
                continue;
            }
            Some(("? ", path)) => Some(Entry { path: path.into(), orig_path: None, index: Change::None, worktree: Change::Untracked, conflict: None, submodule: false }),
            _ => None,
        };
        if let Some(entry) = entry {
            // Not `break`: the ignored paths come last.
            if status.entries.len() == MAX_ENTRIES {
                status.truncated = true;
            } else {
                status.entries.push(entry);
            }
        }
    }
    status
}

/// A record after its type: `fields` space-separated fields (XY first), then the path (which may hold spaces).
fn changed(rest: &str, fields: usize, orig_path: Option<String>) -> Option<Entry> {
    let mut parts = rest.splitn(fields + 1, ' ');
    let xy = parts.next()?.as_bytes();
    let submodule = parts.next()?.starts_with('S');
    let path = parts.nth(fields - 2)?;
    Some(Entry { path: path.into(), orig_path, index: change(*xy.first()?), worktree: change(*xy.get(1)?), conflict: None, submodule })
}

fn change(code: u8) -> Change {
    match code {
        b'A' => Change::Added,
        b'M' | b'U' => Change::Modified,
        b'D' => Change::Deleted,
        b'R' => Change::Renamed,
        b'C' => Change::Copied,
        b'T' => Change::TypeChanged,
        _ => Change::None,
    }
}

fn conflict(xy: &str) -> Option<ConflictKind> {
    Some(match xy {
        "DD" => ConflictKind::BothDeleted,
        "AU" => ConflictKind::AddedByUs,
        "UD" => ConflictKind::DeletedByThem,
        "UA" => ConflictKind::AddedByThem,
        "DU" => ConflictKind::DeletedByUs,
        "AA" => ConflictKind::BothAdded,
        "UU" => ConflictKind::BothModified,
        _ => return None,
    })
}

/// The operation in progress, from the files git keeps in this work tree's git dir.
pub(crate) fn repo_state(git_dir: &Path) -> RepoState {
    let number = |dir: &str, file: &str| std::fs::read_to_string(git_dir.join(dir).join(file)).ok().and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    if git_dir.join("rebase-merge").is_dir() {
        RepoState::Rebasing { step: number("rebase-merge", "msgnum"), total: number("rebase-merge", "end") }
    } else if git_dir.join("rebase-apply").is_dir() {
        RepoState::Rebasing { step: number("rebase-apply", "next"), total: number("rebase-apply", "last") }
    } else if git_dir.join("MERGE_HEAD").is_file() {
        RepoState::Merging
    } else if git_dir.join("CHERRY_PICK_HEAD").is_file() {
        RepoState::CherryPicking
    } else if git_dir.join("REVERT_HEAD").is_file() {
        RepoState::Reverting
    } else if git_dir.join("BISECT_LOG").is_file() {
        RepoState::Bisecting
    } else {
        RepoState::Clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef01234567";

    fn parse(text: &str) -> Status {
        parse_porcelain_v2(text.as_bytes(), Path::new("/nonexistent/.git"))
    }

    fn entry(path: &str, orig_path: Option<&str>, index: Change, worktree: Change) -> Entry {
        Entry { path: path.into(), orig_path: orig_path.map(Into::into), index, worktree, conflict: None, submodule: false }
    }

    #[test]
    fn porcelain_v2_parses_unicode_and_newline_paths() {
        let text = format!(
            "# branch.oid {H}\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0# stash 3\0\
             1 .M N... 100644 100644 100644 {H} {H} with space.txt\0\
             1 A. N... 000000 100644 100644 {H} {H} d\u{e9}j\u{e0} vu.txt\0\
             2 R. N... 100644 100644 100644 {H} {H} R100 new\nline.txt\0old name.txt\0\
             1 .M SC.. 160000 160000 160000 {H} {H} vendor/lib\0\
             ? dir/un tracked\0"
        );
        let s = parse(&text);
        assert_eq!((s.branch.as_deref(), s.oid.as_deref(), s.upstream.as_deref()), (Some("main"), Some(H), Some("origin/main")));
        assert_eq!((s.ahead, s.behind, s.stash_count, s.state.clone(), s.truncated), (2, 1, 3, RepoState::Clean, false));
        let mut submodule = entry("vendor/lib", None, Change::None, Change::Modified);
        submodule.submodule = true;
        assert_eq!(
            s.entries,
            vec![
                entry("with space.txt", None, Change::None, Change::Modified),
                entry("déjà vu.txt", None, Change::Added, Change::None),
                entry("new\nline.txt", Some("old name.txt"), Change::Renamed, Change::None),
                submodule,
                entry("dir/un tracked", None, Change::None, Change::Untracked),
            ]
        );
    }

    #[test]
    fn conflict_codes_are_mapped() {
        let codes = [
            ("DD", ConflictKind::BothDeleted),
            ("AU", ConflictKind::AddedByUs),
            ("UD", ConflictKind::DeletedByThem),
            ("UA", ConflictKind::AddedByThem),
            ("DU", ConflictKind::DeletedByUs),
            ("AA", ConflictKind::BothAdded),
            ("UU", ConflictKind::BothModified),
        ];
        let text: String = codes.iter().map(|(xy, _)| format!("u {xy} N... 100644 100644 100644 100644 {H} {H} {H} c {xy}.rs\0")).collect();
        let s = parse(&format!("# branch.oid (initial)\0# branch.head (detached)\0{text}"));
        assert_eq!((s.branch, s.oid), (None, None));
        let got: Vec<_> = s.entries.iter().map(|e| (e.path.clone(), e.conflict)).collect();
        let want: Vec<_> = codes.iter().map(|(xy, k)| (format!("c {xy}.rs"), Some(*k))).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn long_status_is_truncated() {
        let text: String = (0..=MAX_ENTRIES).map(|i| format!("? f{i}\0")).collect();
        let s = parse(&text);
        assert_eq!((s.entries.len(), s.truncated), (MAX_ENTRIES, true));
    }

    #[test]
    fn ignored_paths_are_kept_apart_and_bounded() {
        // Git lists ignored paths last: a truncated list of changes still has them.
        let text: String = (0..=MAX_ENTRIES).map(|i| format!("? f{i}\0")).collect::<String>() + "! target/\0! a b.log\0";
        let s = parse(&text);
        assert_eq!((s.entries.len(), s.truncated), (MAX_ENTRIES, true));
        assert_eq!(s.ignored, ["target/", "a b.log"]);
        let many: String = (0..MAX_IGNORED + 5).map(|i| format!("! g{i}.log\0")).collect();
        assert_eq!(parse(&many).ignored.len(), MAX_IGNORED);
    }
}
