//! The copy of a project outside Git (conception §4.6), its base kept beside it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use absinthe_search::walk_builder;

use super::{CopyError, remove_all, slash};

pub(super) const MAX_FILES: usize = 20_000;
pub(super) const MAX_BYTES: u64 = 500 * 1024 * 1024;

/// The files under `root` with their length, `/`-separated. `all`: every one; otherwise the project's files as the
/// search sees them (`walk_builder`: hidden files out, `.env*` included, and `.gitignore`) without `target` and
/// `node_modules` (preflight F8).
/// shortcut: the copy does not take the project's `.gitignore` (hidden), so what the agent builds in an ignored folder
/// other than `target`/`node_modules` shows as created files; read the project's ignore files if that shows up.
pub(super) fn walk(root: &Path, all: bool) -> impl Iterator<Item = (String, u64)> {
    let mut b = walk_builder(root, all);
    if all {
        b.hidden(false);
    } else {
        b.filter_entry(|e| !is_build(e.file_name()));
    }
    let root = root.to_path_buf();
    b.build().filter_map(Result::ok).filter(|e| e.file_type().is_some_and(|t| t.is_file())).filter_map(move |e| {
        let len = e.metadata().ok()?.len();
        Some((slash(e.path().strip_prefix(&root).ok()?), len))
    })
}

/// Whether the folder copy takes `path`, a file of `project` (`walk`'s rule): the same walk, down `path`'s folders only.
/// A file absent from the disk is not taken.
pub(super) fn takes(project: &Path, path: &str) -> bool {
    let target = project.join(path);
    let mut b = walk_builder(project, false);
    let along = target.clone();
    b.filter_entry(move |e| along.starts_with(e.path()) && !is_build(e.file_name()));
    b.build().filter_map(Result::ok).any(|e| e.path() == target && e.file_type().is_some_and(|t| t.is_file()))
}

fn is_build(name: &std::ffi::OsStr) -> bool {
    matches!(name.to_str(), Some("target" | "node_modules"))
}

/// Copies the project's files into `root` and `base_dir`, refused past `MAX_FILES` / `MAX_BYTES` before anything is
/// written. The paths copied.
pub(super) async fn copy_project(project: &Path, root: &Path, base_dir: &Path) -> Result<BTreeSet<String>, CopyError> {
    let (project, root, base_dir) = (project.to_path_buf(), root.to_path_buf(), base_dir.to_path_buf());
    tokio::task::spawn_blocking(move || {
        let (mut files, mut bytes) = (Vec::new(), 0);
        for (path, len) in walk(&project, false) {
            bytes += len;
            files.push(path);
            if files.len() > MAX_FILES || bytes > MAX_BYTES {
                return Err(CopyError::TooLarge { files: files.len(), bytes });
            }
        }
        let copied = copy_all(&project, &files, &[&root, &base_dir]);
        if copied.is_err() {
            let _ = remove_all(&root);
            let _ = remove_all(&base_dir);
        }
        copied?;
        Ok(files.into_iter().collect())
    })
    .await
    .map_err(|e| CopyError::Io(std::io::Error::other(e)))?
}

fn copy_all(project: &Path, files: &[String], into: &[&PathBuf]) -> std::io::Result<()> {
    for file in files {
        for dir in into {
            let to = dir.join(file);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(project.join(file), to)?;
        }
    }
    Ok(())
}
