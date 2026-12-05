//! Trust per project (conception phase 3 §12): a project the user did not trust opens in restricted mode, where the
//! IDE runs none of its code (language servers that load it, build scripts, tasks, debugging, Git hooks). The list
//! lives in `<données>/trusted-projects.json`, never in a repository; an entry covers the folders under it.
//! Phases 4 and 5 ask `Trust::is_trusted` too.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::persist::{set_aside, write_atomic_sync, Store};

/// Why a run control is disabled, and what a refused run answers.
pub const RESTRICTED: &str = "Faire confiance au projet pour exécuter";

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Trust {
    /// Canonical folders (links and junctions resolved), as shown to the user.
    pub trusted: Vec<PathBuf>,
}

/// `p` canonical when it exists (links and junctions resolved), without Windows' `\\?\` prefix.
fn canonical(p: &Path) -> PathBuf {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = c.to_string_lossy();
    match (s.strip_prefix(r"\\?\UNC\"), s.strip_prefix(r"\\?\")) {
        (Some(unc), _) => PathBuf::from(format!(r"\\{unc}")),
        (None, Some(local)) => PathBuf::from(local),
        _ => c,
    }
}

/// The folder as compared: canonical, `/` separators, no trailing `/`, case-folded on Windows.
fn key(p: &Path) -> String {
    let mut s = canonical(p).to_string_lossy().replace('\\', "/");
    while s.len() > 1 && s.ends_with('/') {
        s.pop();
    }
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// `entry` is `root` or one of its parents (`D:/dev` covers `d:/dev/a`, not `d:/dev-x`).
fn covers(entry: &str, root: &str) -> bool {
    root.strip_prefix(entry).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || entry.ends_with('/'))
}

impl Trust {
    /// Whether `root` is one of the trusted folders or lies under one. Reads the disk (resolves links).
    pub fn is_trusted(&self, root: &Path) -> bool {
        let root = key(root);
        self.trusted.iter().any(|t| covers(&key(t), &root))
    }

    /// Trusts `path` (and what lies under it); `false` when it already was.
    pub fn grant(&mut self, path: &Path) -> bool {
        if self.is_trusted(path) {
            return false;
        }
        self.trusted.push(canonical(path));
        true
    }

    /// `path` is no longer trusted: the entries that cover it go (the folder itself, a parent). `false`: it was not.
    pub fn revoke(&mut self, path: &Path) -> bool {
        let path = key(path);
        let before = self.trusted.len();
        self.trusted.retain(|t| !covers(&key(t), &path));
        self.trusted.len() != before
    }

    /// The saved list. The first time (no file yet), the recent projects are trusted: the user opened them before
    /// restricted mode existed. An unreadable file is set aside and the list starts empty (nothing migrated again).
    pub fn load(store: &Store) -> Trust {
        let file = store.trust_file();
        let fresh = |t: Trust| {
            let _ = t.save(store);
            t
        };
        match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                set_aside(&file);
                fresh(Trust::default())
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut t = Trust::default();
                for r in store.load_recent() {
                    t.grant(Path::new(&r.path));
                }
                fresh(t)
            }
            // Unreadable for now (locked, no permission): nothing trusted this time, and nothing written.
            Err(_) => Trust::default(),
        }
    }

    pub fn save(&self, store: &Store) -> io::Result<()> {
        write_atomic_sync(&store.trust_file(), &serde_json::to_vec_pretty(self).map_err(io::Error::other)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::RecentProject;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("data"));
        (dir, store)
    }

    #[test]
    fn unknown_project_is_restricted() {
        let (dir, store) = store();
        let project = dir.path().join("clone");
        std::fs::create_dir_all(&project).unwrap();
        let trust = Trust::load(&store);
        assert!(!trust.is_trusted(&project));
        assert!(store.trust_file().is_file(), "written at once: the next launch migrates nothing");
        let mut trust = trust;
        assert!(trust.grant(&project));
        assert!(!trust.grant(&project), "already trusted");
        assert!(trust.is_trusted(&project));
        assert!(!trust.is_trusted(&dir.path().join("other")));
        trust.save(&store).unwrap();
        assert!(Trust::load(&store).is_trusted(&project), "kept");
        assert!(trust.revoke(&project) && !trust.is_trusted(&project));
    }

    #[test]
    fn parent_folder_covers_children() {
        let (dir, _) = store();
        let dev = dir.path().join("DEV");
        for d in ["DEV/a/b", "DEV-x", "elsewhere"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        let mut trust = Trust::default();
        trust.grant(&dev);
        assert!(trust.is_trusted(&dev.join("a")) && trust.is_trusted(&dev.join("a").join("b")));
        assert!(!trust.is_trusted(&dir.path().join("DEV-x")), "same prefix, not under it");
        assert!(!trust.grant(&dev.join("a")), "covered by its parent");
        assert_eq!(trust.trusted.len(), 1);
        if cfg!(windows) {
            let upper = PathBuf::from(dev.join("a").to_string_lossy().to_uppercase());
            assert!(trust.is_trusted(&upper), "case does not matter on Windows");
            let verbatim = PathBuf::from(format!(r"\\?\{}", dev.join("a").display()));
            assert!(trust.is_trusted(&verbatim), "nor the \\\\?\\ prefix");
        }
        // A link (a junction on Windows) into a trusted folder is trusted; one out of it is not.
        let (inside, outside) = (dir.path().join("elsewhere").join("in"), dev.join("out"));
        if link(&dev.join("a"), &inside) && link(&dir.path().join("DEV-x"), &outside) {
            assert!(trust.is_trusted(&inside), "resolved to DEV/a");
            assert!(!trust.is_trusted(&outside), "resolved to DEV-x");
        }
        // No longer trusting a child removes the parent that covered it.
        assert!(trust.revoke(&dev.join("a")));
        assert!(!trust.is_trusted(&dev) && trust.trusted.is_empty());
    }

    /// `link` → `target`: a junction on Windows (no privilege needed), a symbolic link elsewhere.
    fn link(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        return std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(link).arg(target).output().is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        return std::os::unix::fs::symlink(target, link).is_ok();
    }

    #[test]
    fn recent_projects_migrate_as_trusted() {
        let (dir, store) = store();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        for (p, t) in [(&a, 1), (&b, 2)] {
            store.push_recent(RecentProject { path: p.display().to_string(), name: "p".into(), opened_at: t }).unwrap();
        }
        let mut trust = Trust::load(&store);
        assert!(trust.is_trusted(&a) && trust.is_trusted(&b), "{trust:?}");
        // Once: a project the user stops trusting is not trusted again by the next launch.
        trust.revoke(&a);
        trust.save(&store).unwrap();
        let again = Trust::load(&store);
        assert!(!again.is_trusted(&a) && again.is_trusted(&b));
        // An unreadable file: set aside, nothing trusted, and still no migration afterwards.
        std::fs::write(store.trust_file(), "{oops").unwrap();
        assert!(!Trust::load(&store).is_trusted(&b));
        assert!(!Trust::load(&store).is_trusted(&b), "the recent projects are not trusted again");
    }
}
