//! What the user sees, copied into a session copy (conception §4.2, preflight F5).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use absinthe_git::Repo;

use super::{CopyError, copy, read, rel};

/// The user's files that differ from HEAD (`None`: deleted), `/`-separated from the root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub files: Vec<(String, Option<Vec<u8>>)>,
}

impl Snapshot {
    /// In a repository, the files `git status` lists as changed or untracked (not ignored) with their bytes on disk;
    /// then `unsaved`, the unsaved documents' text, over them. What the copy must never hold is left out (`excluded`).
    /// Outside Git, the unsaved documents only (the folder copy reads the disk).
    /// shortcut: past the Git crate's `MAX_ENTRIES` changed files the rest is not copied; raise it if a session needs it.
    pub async fn take(project: &Path, repo: Option<&Repo>, unsaved: Vec<(String, Vec<u8>)>) -> Result<Snapshot, CopyError> {
        let mut files: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        if let Some(repo) = repo {
            let status = repo.status().await?;
            // A renamed file's old path is deleted. An untracked nested repository is one entry, `sub/`: not a file.
            for e in status.entries.into_iter().filter(|e| !e.submodule) {
                files.extend(std::iter::once(e.path).chain(e.orig_path).filter(|p| !p.ends_with('/')).map(|p| (p, None)));
            }
            // A link is never read through (its target may be a key outside the project): the copy keeps what Git
            // checked out there.
            files.retain(|p, _| !rel(p).is_ok_and(|r| std::fs::symlink_metadata(project.join(r)).is_ok_and(|m| m.file_type().is_symlink())));
            for (path, content) in files.iter_mut() {
                *content = read(&project.join(rel(path)?))?;
            }
        }
        files.extend(unsaved.into_iter().map(|(p, text)| (p, Some(text))));
        let written: Vec<String> = files.iter().filter(|(_, c)| c.is_some()).map(|(p, _)| p.clone()).collect();
        let excluded = excluded(project, repo, written).await?;
        files.retain(|path, _| !excluded.contains(path));
        Ok(Snapshot { files: files.into_iter().collect() })
    }
}

/// Which of `paths`, files of `project` the user wrote, must never be written into a copy: `.env*` names, and what
/// git ignores (`check-ignore`, no cap, on disk or not) or, outside Git, what the folder copy does not take (hidden,
/// `target`, `node_modules`, `.gitignore`, or absent from the disk). A deletion leaks nothing and is never asked.
pub(super) async fn excluded(project: &Path, repo: Option<&Repo>, paths: Vec<String>) -> Result<BTreeSet<String>, CopyError> {
    let mut out: BTreeSet<String> = paths.iter().filter(|p| is_env(p)).cloned().collect();
    match repo {
        Some(repo) => {
            // `check-ignore` dies on a path past a folder link or inside a submodule: such a path is left out unasked.
            let (beyond, asked): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| beyond_the_project(project, p));
            out.extend(beyond);
            match repo.ignored_among(&asked).await {
                Ok(ignored) => out.extend(ignored),
                // Another path git refuses: each one alone, a refused one left out, so it never fails the others.
                Err(_) => {
                    for path in asked {
                        if repo.ignored_among(std::slice::from_ref(&path)).await.map_or(true, |i| !i.is_empty()) {
                            out.insert(path);
                        }
                    }
                }
            }
        }
        None => {
            let project = project.to_path_buf();
            let left_out = tokio::task::spawn_blocking(move || paths.into_iter().filter(|p| !copy::takes(&project, p)).collect::<Vec<_>>());
            out.extend(left_out.await.map_err(|e| CopyError::Io(std::io::Error::other(e)))?);
        }
    }
    Ok(out)
}

/// Whether one of `path`'s folders is a link or another repository (a submodule, a nested clone): its files are not
/// the project's.
fn beyond_the_project(project: &Path, path: &str) -> bool {
    let mut dir = project.to_path_buf();
    let folders: Vec<&str> = path.split('/').collect();
    folders[..folders.len() - 1].iter().any(|folder| {
        dir.push(folder);
        std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) || dir.join(".git").exists()
    })
}

/// `.env`, `.env.local`…: secrets, whatever the ignore files say.
fn is_env(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|name| name.starts_with(".env"))
}
