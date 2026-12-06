//! The palette's file list (conception phase 3 §5): every file of the project, walked with the search's rules
//! (`walk_builder`: the palette and « Rechercher » agree on which files exist), kept up to date from the watcher's
//! changes, matched by `nucleo-matcher` in the core (100 000 paths do not cross the IPC at each keystroke).
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ignore::WalkState;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::Serialize;

use crate::walk_builder;

/// A file found for a query: `path` from the project root (`/`-separated), `positions` the matched letters (UTF-16).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: String,
    pub score: u32,
    pub positions: Vec<u32>,
}

pub struct FilesIndex {
    root: PathBuf,
    /// Files, from the root, `/`-separated.
    files: BTreeSet<String>,
    /// Folders walked (not ignored); `""` is the root.
    dirs: HashSet<String>,
}

/// `p` from `root`, `/`-separated (`None` outside it).
fn relative(root: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    Some(rel)
}

fn parent_of(rel: &str) -> &str {
    rel.rfind('/').map_or("", |i| &rel[..i])
}

impl FilesIndex {
    /// An index of files listed elsewhere (a remote host): `files` from the root, `/`-separated.
    pub fn from_list(root: &Path, files: Vec<String>) -> Self {
        let dirs = files.iter().flat_map(|f| f.match_indices('/').map(|(i, _)| f[..i].to_string()).collect::<Vec<_>>()).chain(std::iter::once(String::new())).collect();
        Self { root: root.to_path_buf(), files: files.into_iter().collect(), dirs }
    }

    pub fn build(root: &Path) -> Self {
        let mut index = Self { root: root.to_path_buf(), files: BTreeSet::new(), dirs: HashSet::new() };
        index.walk("", None);
        index
    }

    /// Adds what `walk_builder` finds under folder `rel` (`depth`: how deep; `None` = all of it).
    fn walk(&mut self, rel: &str, depth: Option<usize>) -> Vec<(String, bool)> {
        let found = Mutex::new(Vec::new());
        let mut b = walk_builder(&self.root.join(rel), false);
        b.max_depth(depth);
        b.build_parallel().run(|| {
            let found = &found;
            let root = &self.root;
            Box::new(move |entry| {
                let Ok(entry) = entry else { return WalkState::Continue };
                let Some(kind) = entry.file_type() else { return WalkState::Continue };
                // Symbolic links are not followed (as in the search).
                if (kind.is_file() || kind.is_dir()) && entry.depth() > 0
                    && let Some(rel) = relative(root, entry.path())
                {
                    found.lock().unwrap().push((rel, kind.is_dir()));
                }
                WalkState::Continue
            })
        });
        let found = found.into_inner().unwrap();
        if depth.is_none() {
            self.dirs.insert(rel.to_string());
            for (p, dir) in &found {
                if *dir {
                    self.dirs.insert(p.clone());
                } else {
                    self.files.insert(p.clone());
                }
            }
        }
        found
    }

    /// Forgets `rel` and, if it was a folder, everything under it.
    fn remove(&mut self, rel: &str) {
        self.files.remove(rel);
        self.dirs.remove(rel);
        let prefix = format!("{rel}/");
        let under: Vec<String> = self.files.range(prefix.clone()..).take_while(|p| p.starts_with(&prefix)).cloned().collect();
        for p in under {
            self.files.remove(&p);
        }
        self.dirs.retain(|d| !d.starts_with(&prefix));
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The watcher saw `changed` (files or folders, created, modified or removed). Only folders already walked are
    /// listed again (one listing per folder): changes inside an ignored folder (`target/`, a build's output) cost
    /// nothing. A changed `.gitignore` or `.ignore` walks the project again.
    pub fn apply_changes(&mut self, changed: &[PathBuf]) {
        if changed.iter().any(|p| matches!(p.file_name().and_then(|n| n.to_str()), Some(".gitignore" | ".ignore"))) {
            *self = Self::build(&self.root);
            return;
        }
        // Ordered by path: a folder comes before what is under it (walked first, then known).
        let mut by_parent: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for rel in changed.iter().filter_map(|p| relative(&self.root, p)).filter(|r| !r.is_empty()) {
            by_parent.entry(parent_of(&rel).to_string()).or_default().push(rel);
        }
        for (parent, children) in by_parent {
            if !self.dirs.contains(&parent) {
                continue;
            }
            let listed: std::collections::HashMap<String, bool> = self.walk(&parent, Some(1)).into_iter().collect();
            for child in children {
                match listed.get(&child) {
                    Some(false) => {
                        self.remove(&child);
                        self.files.insert(child);
                    }
                    Some(true) if !self.dirs.contains(&child) => {
                        self.files.remove(&child);
                        self.walk(&child, None);
                    }
                    Some(true) => {}
                    None => self.remove(&child),
                }
            }
        }
    }

    /// The `limit` best files for `q` (words matched separately, smart case, accents ignored). A match in the file's
    /// name counts twice: `layout` finds `src/layout.rs` before `docs/layout-notes/readme.md`. Ties: shorter path first.
    pub fn query(&self, q: &str, limit: usize) -> Vec<Hit> {
        let pattern = Pattern::new(q, CaseMatching::Smart, Normalization::Smart, AtomKind::Fuzzy);
        if pattern.atoms.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
        let mut buf = Vec::new();
        let mut scored: Vec<(u32, &String)> = self
            .files
            .iter()
            .filter_map(|p| {
                let whole = pattern.score(Utf32Str::new(p, &mut buf), &mut matcher)?;
                let name = &p[p.rfind('/').map_or(0, |i| i + 1)..];
                let in_name = pattern.score(Utf32Str::new(name, &mut buf), &mut matcher).unwrap_or(0);
                Some((whole + in_name, p))
            })
            .collect();
        let order = |(a, p): &(u32, &String), (b, q): &(u32, &String)| b.cmp(a).then(p.len().cmp(&q.len())).then(p.cmp(q));
        // A one-letter query matches nearly every file: only the best `limit` are sorted.
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit, order);
            scored.truncate(limit);
        }
        scored.sort_by(order);
        scored
            .into_iter()
            .map(|(score, p)| {
                let mut chars = Vec::new();
                pattern.indices(Utf32Str::new(p, &mut buf), &mut matcher, &mut chars);
                chars.sort_unstable();
                chars.dedup();
                Hit { path: p.clone(), score, positions: utf16_positions(p, &chars) }
            })
            .collect()
    }
}

/// Char indices → UTF-16 offsets (what the interface highlights).
/// shortcut: nucleo counts graphemes; a name with combining marks (NFD) highlights a little off, upgrade if one shows.
fn utf16_positions(text: &str, chars: &[u32]) -> Vec<u32> {
    if text.is_ascii() {
        return chars.to_vec();
    }
    let mut offsets = Vec::with_capacity(text.len());
    let mut at = 0u32;
    for c in text.chars() {
        offsets.push(at);
        at += c.len_utf16() as u32;
    }
    chars.iter().filter_map(|&i| offsets.get(i as usize).copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for f in files {
            let p = dir.path().join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        dir
    }

    fn paths(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.path.as_str()).collect()
    }

    #[test]
    fn ranks_basename_prefix_first() {
        let dir = project(&["docs/layout-notes/readme.md", "crates/core/src/layout.rs", "ui/src/play_out.ts", "target/layout.rs"]);
        fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
        let index = FilesIndex::build(dir.path());
        assert_eq!(index.len(), 3, "hidden files (.gitignore) and ignored ones (target/) are left out");
        let hits = index.query("layout", 10);
        assert_eq!(paths(&hits)[0], "crates/core/src/layout.rs");
        assert!(!paths(&hits).contains(&"target/layout.rs"), "ignored like the search ignores it");
        assert_eq!(hits[0].positions, (16..22).collect::<Vec<u32>>(), "the basename's letters are highlighted");
        assert!(index.query("", 10).is_empty());
        assert_eq!(index.query("layout", 1).len(), 1, "at most `limit` hits");
    }

    #[test]
    fn positions_are_utf16_offsets() {
        // An astral character (two UTF-16 units) before the match shifts the highlight by two, not one.
        assert_eq!(utf16_positions("😀ab", &[1, 2]), [2, 3]);
        assert_eq!(utf16_positions("éab", &[1, 2]), [1, 2]);
        let dir = project(&["docs/😀notes.md"]);
        let hits = FilesIndex::build(dir.path()).query("notes", 10);
        assert_eq!(hits[0].positions, (7..12).collect::<Vec<u32>>(), "« notes » after « docs/😀 » (7 UTF-16 units)");
    }

    #[test]
    fn updates_on_fs_changes() {
        let dir = project(&["src/old.rs", "src/keep.rs"]);
        fs::write(dir.path().join(".gitignore"), "build/\n").unwrap();
        let mut index = FilesIndex::build(dir.path());
        let root = dir.path();
        fs::remove_file(root.join("src/old.rs")).unwrap();
        fs::write(root.join("src/new_file.rs"), "x").unwrap();
        fs::create_dir_all(root.join("pkg/sub")).unwrap();
        fs::write(root.join("pkg/sub/inner.rs"), "x").unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(root.join("build/out.rs"), "x").unwrap();
        // The watcher reports what changed, a folder with its files or alone.
        index.apply_changes(&[root.join("src/old.rs"), root.join("src/new_file.rs"), root.join("pkg"), root.join("build/out.rs"), root.join("build")]);
        assert_eq!(paths(&index.query("new_file", 10)), ["src/new_file.rs"]);
        assert!(index.query("old", 10).is_empty());
        assert_eq!(paths(&index.query("inner", 10)), ["pkg/sub/inner.rs"], "a new folder is walked");
        assert!(index.query("out", 10).is_empty(), "an ignored folder stays out");

        // A removed folder takes its files with it; a changed .gitignore is read again.
        fs::remove_dir_all(root.join("pkg")).unwrap();
        index.apply_changes(&[root.join("pkg")]);
        assert!(index.query("inner", 10).is_empty());
        fs::write(root.join(".gitignore"), "").unwrap();
        index.apply_changes(&[root.join(".gitignore")]);
        assert_eq!(paths(&index.query("out", 10)), ["build/out.rs"]);
    }
}
