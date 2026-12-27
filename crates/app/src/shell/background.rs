//! The language servers of the projects left in the background: stopped after « Arrêter les serveurs en
//! arrière-plan », started again when their window comes back to the front. The project used last is never stopped,
//! also while another program is in front.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use absinthe_lsp::supervisor::ServerKey;

use super::Shell;

#[derive(Default)]
pub(super) struct Background {
    /// The project in front, or the last one that was.
    last: Option<PathBuf>,
    /// When each other project was last in front (or first seen).
    left: HashMap<PathBuf, Instant>,
    stopped: HashSet<ServerKey>,
}

impl Background {
    /// Whether a server rooted at `root` has been away too long: every open project holding it has.
    fn away(&mut self, root: &Path, open: &[PathBuf], now: Instant, limit: Duration) -> bool {
        let mut held = false;
        for project in open.iter().filter(|p| root.starts_with(p)) {
            held = true;
            if self.last.as_ref() == Some(project) || now.duration_since(*self.left.entry(project.clone()).or_insert(now)) < limit {
                return false;
            }
        }
        held
    }

    /// `root`'s window came to the front: the project left starts its wait.
    fn front(&mut self, root: &Path, now: Instant) {
        if let Some(left) = self.last.replace(root.to_path_buf()) {
            self.left.insert(left, now);
        }
    }
}

impl Shell {
    /// A project window came to the front: its stopped servers start again.
    pub(crate) fn project_in_front(&self, root: &Path) {
        let mut background = self.background.lock().unwrap();
        background.front(root, Instant::now());
        background.stopped.retain(|key| {
            let back = key.root.starts_with(root);
            if back {
                self.lsp.restart(key);
            }
            !back
        });
    }

    /// Stops the running servers of the projects away for `minutes` (0: never). Polled with the memory budget.
    pub(super) async fn stop_background_servers(&self, minutes: u32) {
        if minutes == 0 {
            return;
        }
        let open: Vec<PathBuf> = self.app.lock().unwrap().workspaces().map(|w| w.root.clone()).collect();
        let away: Vec<ServerKey> = {
            let mut background = self.background.lock().unwrap();
            let now = Instant::now();
            let away: Vec<ServerKey> = self.lsp.processes().into_iter().map(|s| s.0).filter(|k| background.away(&k.root, &open, now, Duration::from_secs(u64::from(minutes) * 60))).collect();
            background.stopped.extend(away.iter().cloned());
            away
        };
        for key in away {
            self.lsp.stop(&key).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_project_left_long_enough_loses_its_servers() {
        let (a, b) = (PathBuf::from("/a"), PathBuf::from("/b"));
        let open = [a.clone(), b.clone()];
        let mut bg = Background::default();
        let (start, limit) = (Instant::now(), Duration::from_secs(600));
        bg.front(&a, start);
        bg.front(&b, start);
        assert!(!bg.away(&a.join("crate"), &open, start + limit / 2, limit));
        assert!(bg.away(&a.join("crate"), &open, start + limit, limit));
        // The one used last stays, however long another program has been in front.
        assert!(!bg.away(&b, &open, start + limit * 10, limit));
        assert!(!bg.away(Path::new("/elsewhere"), &open, start + limit, limit));
    }
}
