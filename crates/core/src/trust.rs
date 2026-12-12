//! Trust per project (conception phase 3 §12): a project the user did not trust opens in restricted mode, where the
//! IDE runs none of its code (language servers that load it or run Cargo, build scripts, tasks, debugging, Git,
//! package managers). The list lives in `<données>/trusted-projects.json`, never in a repository; an entry covers the
//! folders under it. Phases 4 and 5 ask `Trust::is_trusted` too.

use absinthe_i18n::tr;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::persist::{set_aside, write_atomic_sync, Store};

/// Why a run control is disabled, and what a refused run answers.
pub fn restricted_reason() -> &'static str {
    tr!("rs.core.trust.trust_the_project_to_run")
}

/// A folder as compared: its path as written (`..` resolved, no disk access), and the folder it is on disk (links
/// and junctions resolved; `None` when it cannot be resolved). `/` separators, case-folded on Windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    logical: String,
    canonical: Option<String>,
}

impl Place {
    /// Reads the disk (resolves links): call it off async threads, then ask `Trust::covers` (no disk).
    pub fn of(p: &Path) -> Place {
        let logical = text(&crate::project::normalize(p));
        // A folder on an SSH host (`/@ssh/<host>/…`) is not on this disk: its path is the place.
        // shortcut: links on the host are not resolved (one more round trip per check), resolve them over SFTP if a
        // linked folder on a host ever needs telling apart.
        if crate::host::split_virtual(&crate::project::normalize(p)).is_some() {
            return Place { canonical: Some(logical.clone()), logical };
        }
        Place { logical, canonical: std::fs::canonicalize(p).ok().map(|c| text(&c)) }
    }

    /// Its path as written only (no disk): an entry not resolved yet, which covers nothing.
    fn written(p: &Path) -> Place {
        Place { logical: text(&crate::project::normalize(p)), canonical: None }
    }
}

/// `p` without Windows' `\\?\` prefix (`\\?\UNC\` → `\\`), `/` separators, no trailing `/`, case-folded on Windows.
fn text(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut s = match (s.strip_prefix("//?/UNC/"), s.strip_prefix("//?/")) {
        (Some(unc), _) => format!("//{unc}"),
        (None, Some(local)) => local.to_string(),
        _ => s,
    };
    while s.len() > 1 && s.ends_with('/') {
        s.pop();
    }
    // A host's POSIX paths keep their case: `/srv/App` and `/srv/app` are two folders there.
    if cfg!(windows) && crate::host::split_virtual(p).is_none() { s.to_lowercase() } else { s }
}

/// `p` canonical (links resolved, no `\\?\`): what `Place::of` compares. `p` itself when it cannot be resolved.
pub fn canonical(p: &Path) -> PathBuf {
    let Ok(c) = std::fs::canonicalize(p) else { return p.to_path_buf() };
    let s = c.to_string_lossy();
    match (s.strip_prefix(r"\\?\UNC\"), s.strip_prefix(r"\\?\")) {
        (Some(unc), _) => PathBuf::from(format!(r"\\{unc}")),
        (None, Some(local)) => PathBuf::from(local),
        _ => c,
    }
}

/// `entry` is `root` or one of its parents (`d:/dev` covers `d:/dev/a`, not `d:/dev-x`).
fn under(entry: &str, root: &str) -> bool {
    root.strip_prefix(entry).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || entry.ends_with('/'))
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Trust {
    /// The trusted folders, as the user chose them (`..` resolved).
    trusted: Vec<PathBuf>,
    /// Each entry's `Place`, resolved once (load, grant): a check reads no disk for the entries.
    #[serde(skip)]
    places: Vec<Place>,
}

impl Trust {
    pub fn list(&self) -> &[PathBuf] {
        &self.trusted
    }

    /// Whether the folder is trusted: both its path as written and the folder it is on disk lie in trusted folders,
    /// so a link from an untrusted project into a trusted folder (or out of a trusted one) is not trusted. A folder
    /// that cannot be resolved is not. No disk access.
    pub fn covers(&self, p: &Place) -> bool {
        let Some(c) = &p.canonical else { return false };
        let on_disk = self.places.iter().any(|e| e.canonical.as_deref().is_some_and(|k| under(k, c)));
        let written = self.places.iter().any(|e| under(&e.logical, &p.logical) || e.canonical.as_deref().is_some_and(|k| under(k, &p.logical)));
        on_disk && written
    }

    /// `covers(Place::of(root))`: reads the disk for `root` only.
    pub fn is_trusted(&self, root: &Path) -> bool {
        self.covers(&Place::of(root))
    }

    /// The entries that make `p` trusted: those `revoke` removes (a covering parent among them).
    pub fn covering(&self, p: &Place) -> Vec<PathBuf> {
        self.trusted.iter().zip(&self.places).filter(|(_, e)| covering(e, p)).map(|(t, _)| t.clone()).collect()
    }

    /// Trusts `path` (and what lies under it); `false` when it already was.
    pub fn grant(&mut self, path: &Path) -> bool {
        let place = Place::of(path);
        if self.covers(&place) {
            return false;
        }
        self.trusted.push(crate::project::normalize(path));
        self.places.push(place);
        true
    }

    /// `path` is no longer trusted: the entries that cover it go (the folder itself, a parent). `false`: it was not.
    pub fn revoke(&mut self, path: &Path) -> bool {
        let p = Place::of(path);
        let before = self.trusted.len();
        let entries = std::mem::take(&mut self.trusted).into_iter().zip(std::mem::take(&mut self.places));
        (self.trusted, self.places) = entries.filter(|(_, e)| !covering(e, &p)).unzip();
        self.trusted.len() != before
    }

    /// The saved list, its folders not resolved (no disk access but the list's file: a trusted folder on an offline
    /// share would stall the startup): each covers nothing until `resolve_pending` resolved it. Once (a marker file
    /// written first, so a failed migration never runs again), the recent projects are trusted: the user opened them
    /// before restricted mode existed. An unreadable list is set aside.
    pub fn load(store: &Store) -> Trust {
        let file = store.trust_file();
        let saved = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice::<Trust>(&bytes).unwrap_or_else(|_| {
                set_aside(&file);
                Trust::default()
            }),
            Err(_) => Trust::default(),
        };
        let mut t = Trust { places: saved.trusted.iter().map(|p| Place::written(p)).collect(), ..saved };
        let marker = store.trust_marker();
        if !marker.exists() && write_atomic_sync(&marker, b"1\n").is_ok() {
            for r in store.load_recent() {
                let place = Place::written(Path::new(&r.path));
                if !t.places.iter().any(|e| under(&e.logical, &place.logical)) {
                    t.trusted.push(crate::project::normalize(Path::new(&r.path)));
                    t.places.push(place);
                }
            }
            let _ = t.save(store);
        }
        t
    }

    /// The entries not resolved yet (just loaded, or unreachable when last tried).
    pub fn unresolved(&self) -> Vec<PathBuf> {
        self.trusted.iter().zip(&self.places).filter(|(_, e)| e.canonical.is_none()).map(|(t, _)| t.clone()).collect()
    }

    /// Resolves the entries not resolved yet, one at a time (reads the disk: call it off the async threads), each put
    /// in `trust` as soon as it is: its lock is never held while the disk is read. Whether one now covers folders.
    pub fn resolve_pending(trust: &std::sync::Mutex<Trust>) -> bool {
        let pending = trust.lock().unwrap().unresolved();
        let mut any = false;
        for p in pending {
            let place = Place::of(&p);
            if place.canonical.is_none() {
                continue;
            }
            let mut t = trust.lock().unwrap();
            // Removed meanwhile, or resolved by another pass: nothing to do.
            if let Some(k) = t.trusted.iter().zip(&t.places).position(|(e, at)| *e == p && at.canonical.is_none()) {
                t.places[k] = place;
                any = true;
            }
        }
        any
    }

    pub fn save(&self, store: &Store) -> io::Result<()> {
        write_atomic_sync(&store.trust_file(), &serde_json::to_vec_pretty(self).map_err(io::Error::other)?)
    }
}

/// `entry` covers `p` on disk or as written.
fn covering(entry: &Place, p: &Place) -> bool {
    under(&entry.logical, &p.logical) || matches!((&entry.canonical, &p.canonical), (Some(e), Some(c)) if under(e, c))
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
        let mut trust = Trust::load(&store);
        assert!(!trust.is_trusted(&project));
        assert!(trust.grant(&project));
        assert!(!trust.grant(&project), "already trusted");
        assert!(trust.is_trusted(&project));
        assert!(!trust.is_trusted(&dir.path().join("other")));
        assert!(!trust.is_trusted(&project.join("missing")), "a folder that cannot be resolved is not trusted");
        assert!(!trust.is_trusted(&project.join("..").join("other")), "`..` resolved before comparing");
        trust.save(&store).unwrap();
        assert!(resolved(Trust::load(&store)).is_trusted(&project), "kept");
        assert!(trust.revoke(&project) && !trust.is_trusted(&project));
    }

    #[test]
    fn a_folder_on_an_ssh_host_can_be_trusted() {
        let root = crate::host::virtual_path("vps", "/srv/App").unwrap();
        let mut trust = Trust::default();
        assert!(!trust.is_trusted(&root), "restricted until trusted");
        assert!(trust.grant(&root) && trust.is_trusted(&root) && trust.is_trusted(&root.join("crates")));
        assert!(!trust.is_trusted(&crate::host::virtual_path("vps", "/srv/app").unwrap()), "the host's paths keep their case");
        assert!(!trust.is_trusted(&crate::host::virtual_path("other", "/srv/App").unwrap()), "another host");
        assert!(!trust.is_trusted(&root.join("..").join("..").join("..").join("..")), "`..` cannot leave the host");
        let loaded = std::sync::Mutex::new(Trust { places: trust.trusted.iter().map(|p| Place::written(p)).collect(), ..trust.clone() });
        assert!(Trust::resolve_pending(&loaded) && loaded.lock().unwrap().is_trusted(&root), "resolved after a restart");
        assert!(trust.revoke(&root) && !trust.is_trusted(&root));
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
        assert_eq!(trust.list().len(), 1);
        if cfg!(windows) {
            let upper = PathBuf::from(dev.join("a").to_string_lossy().to_uppercase());
            assert!(trust.is_trusted(&upper), "case does not matter on Windows");
            let verbatim = PathBuf::from(format!(r"\\?\{}", dev.join("a").display()));
            assert!(trust.is_trusted(&verbatim), "nor the \\\\?\\ prefix");
        }
        // No longer trusting a child removes the parent that covered it.
        assert_eq!(trust.covering(&Place::of(&dev.join("a"))), std::slice::from_ref(&dev));
        assert!(trust.revoke(&dev.join("a")));
        assert!(!trust.is_trusted(&dev) && trust.list().is_empty());
    }

    /// A link (a junction on Windows) is trusted only when both its path and the folder it leads to are: an untrusted
    /// project cannot borrow a trusted folder's trust through a link, nor a trusted one lend its own to a folder
    /// outside. Trusting the link itself trusts the folder both ways.
    #[test]
    fn links_need_both_paths_trusted() {
        let (dir, _) = store();
        // Its long name: a temporary folder named in 8.3 (`RUNNER~1` on CI) is written short and resolved long.
        let root = canonical(dir.path());
        let (dev, repo, other) = (root.join("dev"), root.join("repo"), root.join("other"));
        for d in [&dev, &repo, &other] {
            std::fs::create_dir_all(d.join("crate")).unwrap();
        }
        let mut trust = Trust::default();
        trust.grant(&dev);
        let (borrowed, lent, alias) = (repo.join("link"), dev.join("out"), root.join("alias"));
        let linked = link(&dev.join("crate"), &borrowed) && link(&other, &lent) && link(&dev, &alias);
        // Junctions need no privilege on Windows: the check always runs there.
        assert!(linked || !windows(), "junctions could not be made");
        if !linked {
            return; // no symbolic links here (unprivileged Unix sandbox): nothing to check
        }
        assert!(!trust.is_trusted(&borrowed), "untrusted path into a trusted folder");
        assert!(!trust.is_trusted(&lent.join("crate")), "trusted path out to an untrusted folder");
        assert!(!trust.is_trusted(&alias.join("crate")), "a trusted folder reached through an untrusted path");
        let mut through = Trust::default();
        through.grant(&alias);
        assert!(through.is_trusted(&alias.join("crate")) && through.is_trusted(&dev.join("crate")), "trusted through its link and directly");
    }

    /// Entries are resolved once: a check reads the disk for the folder asked about only.
    #[test]
    fn checks_read_no_entry_from_disk() {
        let (dir, _) = store();
        let dev = dir.path().join("dev");
        std::fs::create_dir_all(dev.join("a")).unwrap();
        let mut trust = Trust::default();
        trust.grant(&dev);
        let place = Place::of(&dev.join("a"));
        // The entry's folder gone (an unreachable drive would block): the cached key still answers, at once.
        std::fs::remove_dir_all(&dev).unwrap();
        assert!(trust.covers(&place));
        assert!(!trust.covers(&Place::default()), "an unresolved folder");
    }

    fn windows() -> bool {
        cfg!(windows)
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
        for (p, t) in [(&a, 1), (&b, 2)] {
            std::fs::create_dir_all(p).unwrap();
            store.push_recent(RecentProject { path: p.display().to_string(), name: "p".into(), opened_at: t , folder: None }).unwrap();
        }
        let mut trust = resolved(Trust::load(&store));
        assert!(trust.is_trusted(&a) && trust.is_trusted(&b), "{trust:?}");
        // Once: a project the user stops trusting is not trusted again by the next launch.
        trust.revoke(&a);
        trust.save(&store).unwrap();
        let again = resolved(Trust::load(&store));
        assert!(!again.is_trusted(&a) && again.is_trusted(&b));
        // An unreadable list, or none (deleted, or its first save failed): set aside, and the recent projects (opened
        // in restricted mode since) are not trusted again.
        std::fs::write(store.trust_file(), "{oops").unwrap();
        assert!(!resolved(Trust::load(&store)).is_trusted(&b));
        assert!(!store.trust_file().exists(), "set aside");
        assert!(!resolved(Trust::load(&store)).is_trusted(&b), "the marker, not the list, says it was done");
    }

    fn resolved(t: Trust) -> Trust {
        let t = std::sync::Mutex::new(t);
        Trust::resolve_pending(&t);
        t.into_inner().unwrap()
    }

    /// Startup reads no trusted folder (an offline share stalled it): until resolved, an entry trusts nothing; one
    /// that cannot be resolved (missing, unreachable) stays pending and is tried again, and covers once it resolves.
    #[test]
    fn load_resolves_no_folder() {
        let (dir, store) = store();
        let (here, later) = (dir.path().join("here"), dir.path().join("later"));
        std::fs::create_dir_all(&here).unwrap();
        let mut t = Trust::default();
        t.grant(&here);
        t.trusted.push(later.clone());
        t.places.push(Place::written(&later));
        t.save(&store).unwrap();
        std::fs::write(store.trust_marker(), "1\n").unwrap();

        let trust = std::sync::Mutex::new(Trust::load(&store));
        assert_eq!(trust.lock().unwrap().unresolved(), [here.clone(), later.clone()], "nothing resolved by `load`");
        assert!(!trust.lock().unwrap().is_trusted(&here), "not yet resolved: not trusted");
        assert!(Trust::resolve_pending(&trust));
        assert!(trust.lock().unwrap().is_trusted(&here));
        assert_eq!(trust.lock().unwrap().unresolved(), std::slice::from_ref(&later), "a folder that does not exist stays pending");
        assert!(!Trust::resolve_pending(&trust), "still missing: nothing new");
        std::fs::create_dir_all(&later).unwrap();
        assert!(Trust::resolve_pending(&trust) && trust.lock().unwrap().is_trusted(&later), "reachable again: covers");
        assert!(trust.lock().unwrap().unresolved().is_empty());
    }
}
