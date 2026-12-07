//! Moving to the identifier `com.seoloon.absinthe` (conception phase 6 §2): the data of the previous identifier is
//! **copied**, once, into the new folder. The old folder is never modified, moved or deleted here.

use absinthe_i18n::tr;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The identifier of the shipped app. A verification instance (`<it>.verify`) has other folders and is never migrated: it
/// must not see the author's data or secrets.
pub const IDENTIFIER: &str = "com.seoloon.absinthe";
/// The identifier before it; the only place it is written.
pub const OLD_IDENTIFIER: &str = "dev.coresys.absinthe";
/// Written in the new folder when the copy ran: where the data came from, and what could not be copied.
pub const MARKER: &str = "migrated-from.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub from: PathBuf,
    /// Unix seconds.
    pub at: u64,
    /// Files copied.
    pub copied: usize,
    /// What could not be copied, and why (the app starts with what was).
    pub failed: Vec<(PathBuf, String)>,
}

/// The folder of the old identifier next to `new` (`…/AppData/Roaming/<id>` → `…/Roaming/<OLD_IDENTIFIER>`).
pub fn old_dir_of(new: &Path) -> PathBuf {
    new.with_file_name(OLD_IDENTIFIER)
}

fn is_empty_dir(p: &Path) -> bool {
    std::fs::read_dir(p).map(|mut d| d.next().is_none()).unwrap_or(false)
}

/// Copies `old` into `new` when `old` exists and `new` does not exist (or is an empty folder). Anything already in `new`
/// is never overwritten: `None`. A file that cannot be copied is reported, the others are copied.
pub fn migrate_data_dir(old: &Path, new: &Path) -> io::Result<Option<MigrationReport>> {
    if !old.is_dir() || old == new || (new.exists() && !is_empty_dir(new)) {
        return Ok(None);
    }
    std::fs::create_dir_all(new)?;
    let mut report = MigrationReport {
        from: old.to_path_buf(),
        at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        ..Default::default()
    };
    copy_tree(old, new, &mut report);
    crate::persist::write_atomic_sync(&new.join(MARKER), &serde_json::to_vec_pretty(&report).map_err(io::Error::other)?)?;
    Ok(Some(report))
}

fn copy_tree(from: &Path, to: &Path, report: &mut MigrationReport) {
    let entries = match std::fs::read_dir(from) {
        Ok(e) => e,
        Err(e) => return report.failed.push((from.to_path_buf(), e.to_string())),
    };
    for entry in entries.flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            match std::fs::create_dir_all(&dst) {
                Ok(()) => copy_tree(&src, &dst, report),
                Err(e) => report.failed.push((src, e.to_string())),
            }
        } else {
            match std::fs::copy(&src, &dst) {
                Ok(_) => report.copied += 1,
                Err(e) => report.failed.push((src, e.to_string())),
            }
        }
    }
}

/// What « Réglages › Mises à jour » shows about the old folder: its size and how the copy went.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Legacy {
    pub path: PathBuf,
    pub bytes: u64,
    pub failed: Vec<(PathBuf, String)>,
}

fn size_of(p: &Path) -> u64 {
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| match e.file_type() {
        Ok(t) if t.is_dir() => size_of(&e.path()),
        Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
        _ => 0,
    }).sum()
}

/// The old folder next to `new`, when the copy ran (marker present) and it is still there.
pub fn legacy(new: &Path) -> Option<Legacy> {
    let old = old_dir_of(new);
    let report: MigrationReport = serde_json::from_slice(&std::fs::read(new.join(MARKER)).ok()?).ok()?;
    old.is_dir().then(|| Legacy { bytes: size_of(&old), path: old, failed: report.failed })
}

/// « Supprimer l'ancien dossier de données »: only the folder `legacy` names, and only once the copy ran.
pub fn delete_legacy(new: &Path) -> io::Result<()> {
    let old = legacy(new).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr!("rs.core.migrate.no_old_data_folder_to")))?.path;
    std::fs::remove_dir_all(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
        fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), base, out);
                } else {
                    out.push((e.path().strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(e.path()).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    fn old_data(root: &Path) -> PathBuf {
        let old = root.join(OLD_IDENTIFIER);
        for (f, c) in [("settings.json", "{}"), ("projects/a.json", "a"), ("servers/taplo/taplo.exe", "bin"), ("agents/sessions.json", "[]")] {
            let p = old.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        }
        old
    }

    #[test]
    fn copies_old_data_dir_once() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (old_data(t.path()), t.path().join("com.seoloon.absinthe"));
        let r = migrate_data_dir(&old, &new).unwrap().unwrap();
        assert_eq!((r.copied, r.failed.len()), (4, 0));
        assert_eq!(std::fs::read_to_string(new.join("servers/taplo/taplo.exe")).unwrap(), "bin");
        assert!(new.join(MARKER).exists());
        std::fs::write(new.join("settings.json"), "{\"theme\":\"light\"}").unwrap();
        assert!(migrate_data_dir(&old, &new).unwrap().is_none(), "second call: nothing");
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), "{\"theme\":\"light\"}");
    }

    #[test]
    fn existing_new_dir_is_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (old_data(t.path()), t.path().join("new"));
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("settings.json"), "mine").unwrap();
        assert!(migrate_data_dir(&old, &new).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), "mine");
        // An empty folder (created by something else) does not count as data.
        let empty = t.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(migrate_data_dir(&old, &empty).unwrap().is_some());
        // Nothing to copy: nothing happens.
        assert!(migrate_data_dir(&t.path().join("absent"), &t.path().join("x")).unwrap().is_none());
    }

    #[test]
    fn old_dir_is_left_untouched() {
        let t = tempfile::tempdir().unwrap();
        let old = old_data(t.path());
        let before = tree(&old);
        migrate_data_dir(&old, &t.path().join("new")).unwrap();
        assert_eq!(tree(&old), before);
    }

    #[cfg(windows)]
    #[test]
    fn partial_failure_is_reported_and_startup_continues() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (old_data(t.path()), t.path().join("new"));
        // Held open with no sharing: cannot be read.
        let _lock = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(old.join("settings.json")).unwrap();
        let r = migrate_data_dir(&old, &new).unwrap().unwrap();
        assert_eq!(r.failed.len(), 1);
        assert!(r.failed[0].0.ends_with("settings.json"));
        assert_eq!(r.copied, 3, "the other files are copied");
        assert!(new.join(MARKER).exists());
    }

    #[test]
    fn legacy_is_listed_then_deleted_only_after_the_copy() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (old_data(t.path()), t.path().join("com.seoloon.absinthe"));
        assert!(legacy(&new).is_none(), "no copy yet: nothing to offer");
        assert!(delete_legacy(&new).is_err());
        assert!(old.exists());
        migrate_data_dir(&old, &new).unwrap();
        let l = legacy(&new).unwrap();
        assert_eq!((l.path.clone(), l.bytes), (old.clone(), 2 + 1 + 3 + 2));
        delete_legacy(&new).unwrap();
        assert!(!old.exists() && new.join("settings.json").exists());
        assert!(legacy(&new).is_none());
    }
}
