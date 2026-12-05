//! What the user sees, copied into a session copy (conception §4.2, preflight F5).

use std::collections::BTreeMap;
use std::path::Path;

use absinthe_git::Repo;

use super::{CopyError, read, rel};

/// The user's files that differ from HEAD (`None`: deleted), `/`-separated from the root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub files: Vec<(String, Option<Vec<u8>>)>,
}

impl Snapshot {
    /// In a repository, the files `git status` lists as changed or untracked (not ignored) with their bytes on disk;
    /// then `unsaved`, the unsaved documents' text, over them. Ignored files and `.env*` never enter it. Outside Git,
    /// the unsaved documents only (the folder copy reads the disk).
    /// shortcut: past the Git crate's `MAX_ENTRIES` changed files the rest is not copied; raise it if a session needs it.
    pub async fn take(project: &Path, repo: Option<&Repo>, unsaved: Vec<(String, Vec<u8>)>) -> Result<Snapshot, CopyError> {
        let mut files: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let mut ignored = Vec::new();
        if let Some(repo) = repo {
            let status = repo.status().await?;
            // A renamed file's old path is deleted.
            for e in status.entries.into_iter().filter(|e| !e.submodule) {
                files.extend(std::iter::once(e.path).chain(e.orig_path).map(|p| (p, None)));
            }
            for (path, content) in files.iter_mut() {
                *content = read(&project.join(rel(path)?))?;
            }
            ignored = status.ignored;
        }
        files.extend(unsaved.into_iter().map(|(p, text)| (p, Some(text))));
        files.retain(|path, _| !is_env(path) && !ignored.iter().any(|i| i == path || (i.ends_with('/') && path.starts_with(i.as_str()))));
        Ok(Snapshot { files: files.into_iter().collect() })
    }
}

/// `.env`, `.env.local`…: secrets, whatever the ignore files say.
fn is_env(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|name| name.starts_with(".env"))
}
