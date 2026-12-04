//! Groups bursts of file-system events (a build, a `git checkout`) into one batch.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
pub use std::time::{Duration, Instant};

pub struct Debouncer {
    window: Duration,
    pending: BTreeSet<PathBuf>,
    first: Option<Instant>,
}

impl Debouncer {
    pub fn new(window: Duration) -> Self {
        Self { window, pending: BTreeSet::new(), first: None }
    }

    pub fn push(&mut self, p: PathBuf, now: Instant) {
        self.first.get_or_insert(now);
        self.pending.insert(p);
    }

    /// Everything pending, once `window` has elapsed since the first event of the batch.
    pub fn take_ready(&mut self, now: Instant) -> Option<Vec<PathBuf>> {
        let first = self.first?;
        if now.duration_since(first) < self.window {
            return None;
        }
        self.first = None;
        Some(std::mem::take(&mut self.pending).into_iter().collect())
    }
}

/// Build output and VCS internals change constantly and are never shown: skip them. Except what changes the Git
/// status (`is_git_signal`), which the watcher sends to the project's Git refresh instead.
pub fn is_noise(p: &Path) -> bool {
    !is_git_signal(p) && p.components().any(|c| matches!(c.as_os_str().to_str(), Some("target" | ".git" | "node_modules")))
}

/// A path under a `.git` folder that changes the status: HEAD, the index, refs, an operation in progress.
pub fn is_git_signal(p: &Path) -> bool {
    let mut parts = p.components();
    parts.by_ref().any(|c| c.as_os_str() == ".git") && git_dir_signal(parts.as_path())
}

/// `rel`, a path inside a git dir (a linked worktree's, watched on its own), changes the status.
pub fn git_dir_signal(rel: &Path) -> bool {
    let parts: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    let parts = match parts.as_slice() {
        // The git dir of a linked worktree, inside the main one.
        ["worktrees", _, rest @ ..] => rest,
        all => all,
    };
    if parts.last().is_some_and(|f| f.ends_with(".lock")) {
        return false;
    }
    match parts {
        ["HEAD" | "index" | "packed-refs"] | ["refs", ..] => true,
        [file] => file.ends_with("_HEAD"),
        [dir, ..] => dir.starts_with("rebase-"),
        [] => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounces_burst_into_one_batch() {
        let t0 = Instant::now();
        let mut d = Debouncer::new(Duration::from_millis(100));
        d.push(PathBuf::from("/p/a"), t0);
        d.push(PathBuf::from("/p/b"), t0 + Duration::from_millis(30));
        d.push(PathBuf::from("/p/a"), t0 + Duration::from_millis(60));
        let batch = d.take_ready(t0 + Duration::from_millis(100)).unwrap();
        assert_eq!(batch, vec![PathBuf::from("/p/a"), PathBuf::from("/p/b")]);
        assert_eq!(d.take_ready(t0 + Duration::from_millis(500)), None, "emptied");
    }

    #[test]
    fn nothing_ready_before_window() {
        let t0 = Instant::now();
        let mut d = Debouncer::new(Duration::from_millis(100));
        assert_eq!(d.take_ready(t0), None);
        d.push(PathBuf::from("/p/a"), t0);
        assert_eq!(d.take_ready(t0 + Duration::from_millis(99)), None);
    }

    #[test]
    fn git_dir_signals_pass_the_noise_filter() {
        for p in ["/p/.git/HEAD", "/p/.git/index", "/p/.git/refs/heads/feat/x", "/p/.git/packed-refs", "/p/.git/MERGE_HEAD", "/p/.git/CHERRY_PICK_HEAD", "/p/.git/rebase-merge/done", "/p/.git/worktrees/w/HEAD"] {
            assert!(!is_noise(Path::new(p)), "{p} passes");
            assert!(is_git_signal(Path::new(p)), "{p} is a git signal");
        }
        for p in ["/p/.git/objects/ab/cdef", "/p/.git/index.lock", "/p/.git/logs/HEAD", "/p/.git/config", "/p/.git/hooks/pre-commit"] {
            assert!(is_noise(Path::new(p)), "{p} is noise");
            assert!(!is_git_signal(Path::new(p)));
        }
        // A work tree file is not a git signal; a git dir watched on its own (a linked worktree's) is read from its root.
        assert!(!is_git_signal(Path::new("/p/src/HEAD")));
        assert!(git_dir_signal(Path::new("HEAD")) && git_dir_signal(Path::new("refs/tags/v1")) && !git_dir_signal(Path::new("objects/pack/x.idx")));
    }

    #[test]
    fn ignores_build_and_vcs_folders() {
        assert!(is_noise(Path::new("/p/target/debug/x.o")));
        assert!(is_noise(Path::new("/p/.git/objects/ab/cd")));
        assert!(is_noise(Path::new("/p/node_modules/a/b.js")));
        assert!(!is_noise(Path::new("/p/src/main.rs")));
    }
}
