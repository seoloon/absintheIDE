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

/// Build output and VCS internals change constantly and are never shown: skip them.
pub fn is_noise(p: &Path) -> bool {
    p.components().any(|c| matches!(c.as_os_str().to_str(), Some("target" | ".git" | "node_modules")))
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
    fn ignores_build_and_vcs_folders() {
        assert!(is_noise(Path::new("/p/target/debug/x.o")));
        assert!(is_noise(Path::new("/p/.git/index")));
        assert!(is_noise(Path::new("/p/node_modules/a/b.js")));
        assert!(!is_noise(Path::new("/p/src/main.rs")));
    }
}
