//! A project's breakpoints, kept by the core (persisted with the project's state, `Store::save_project` under
//! `breakpoints`) and sent to every session of the project. A breakpoint follows its line when the document changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use absinthe_core::changeset::{apply_with, ChangeError, Rope};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Folder of the project state (`absinthe_core::persist::Store::load_project`).
pub const STATE: &str = "breakpoints";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Breakpoint {
    /// 1-based, like DAP (`linesStartAt1`) and CodeMirror.
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Breakpoints {
    /// By absolute path (the layout is kept per project root too); a file without any has no entry.
    files: BTreeMap<PathBuf, Vec<Breakpoint>>,
}

impl Breakpoints {
    pub fn of(&self, path: &Path) -> &[Breakpoint] {
        self.files.get(path).map_or(&[], Vec::as_slice)
    }

    pub fn files(&self) -> impl Iterator<Item = (&Path, &[Breakpoint])> {
        self.files.iter().map(|(p, b)| (p.as_path(), b.as_slice()))
    }

    /// Replaces the file's breakpoints (sorted by line, one per line).
    pub fn set(&mut self, path: &Path, mut list: Vec<Breakpoint>) {
        list.sort_by_key(|b| b.line);
        list.dedup_by_key(|b| b.line);
        if list.is_empty() {
            self.files.remove(path);
        } else {
            self.files.insert(path.to_path_buf(), list);
        }
    }

    /// Adds a breakpoint at `line`, or removes the one there (`F9`, click in the gutter): whether there is one now.
    pub fn toggle(&mut self, path: &Path, line: u32) -> bool {
        let mut list = self.of(path).to_vec();
        let had = list.iter().any(|b| b.line == line);
        if had {
            list.retain(|b| b.line != line);
        } else {
            list.push(Breakpoint { line, condition: None });
        }
        self.set(path, list);
        !had
    }

    /// The document `path`, whose text was `before`, accepted `changes` (a collab change set; it needs the text: its
    /// positions are offsets, not lines). Each breakpoint follows the first non-blank character of its line, so Enter
    /// above it (even after the indentation) moves it down, and a line joined to the previous one takes it along; two
    /// on one line become one. Whether any line changed (the sessions and the persisted state then need the new lines).
    pub fn shift(&mut self, path: &Path, before: &Rope, changes: &Value) -> Result<bool, ChangeError> {
        let Some(list) = self.files.get(path) else { return Ok(false) };
        let mut rope = before.clone();
        let last = rope.len_lines().saturating_sub(1);
        let anchor = |line: u32| {
            let line = (line as usize).saturating_sub(1).min(last);
            let blank = rope.line(line).chars().take_while(|c| *c == ' ' || *c == '\t').count();
            rope.char_to_utf16_cu(rope.line_to_char(line) + blank)
        };
        // In UTF-16 units of the text as modified so far.
        let mut anchors: Vec<usize> = list.iter().map(|b| anchor(b.line)).collect();
        apply_with(&mut rope, changes, |_, from, to, text| {
            let inserted = text.encode_utf16().count();
            for a in &mut anchors {
                if *a >= to {
                    // After the change (or text inserted right at the line's start): moves with the text.
                    *a = *a - (to - from) + inserted;
                } else if *a > from {
                    // Inside a deletion: where the deletion was.
                    *a = from;
                }
            }
        })?;
        let moved: Vec<Breakpoint> = list.iter().zip(anchors).map(|(b, a)| Breakpoint { line: rope.char_to_line(rope.utf16_cu_to_char(a)) as u32 + 1, ..b.clone() }).collect();
        let changed = moved != *list;
        self.set(path, moved);
        Ok(changed)
    }

    /// `from` (a file or a folder) was renamed `to`: its breakpoints follow. Each file whose list changed, with its
    /// list now (empty: none left there).
    pub fn rename(&mut self, from: &Path, to: &Path) -> Vec<(PathBuf, Vec<Breakpoint>)> {
        let moving: Vec<PathBuf> = self.files.keys().filter(|p| p.starts_with(from)).cloned().collect();
        let mut out = Vec::new();
        for old in moving {
            let list = self.files.remove(&old).unwrap_or_default();
            // `to.join("")` would end with a separator: the renamed file itself is `to`.
            let rest = old.strip_prefix(from).unwrap_or(&old);
            let new = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
            self.set(&new, list);
            out.push((old, Vec::new()));
            out.push((new.clone(), self.of(&new).to_vec()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::changeset::diff;
    use absinthe_core::persist::Store;
    use serde_json::json;

    fn lines(b: &Breakpoints, path: &Path) -> Vec<u32> {
        b.of(path).iter().map(|b| b.line).collect()
    }

    #[test]
    fn breakpoints_survive_document_edit_shift() {
        let path = PathBuf::from("C:/p/src/main.rs");
        let text = "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"{a}{b}\");\n}\n";
        let mut b = Breakpoints::default();
        assert!(b.toggle(&path, 2));
        assert!(b.toggle(&path, 4));
        // A line inserted above (Enter at the end of line 1): both move down.
        let edited = text.replacen("{\n", "{\n    // é😀\n", 1);
        assert!(b.shift(&path, &Rope::from_str(text), &diff(text, &edited)).unwrap());
        assert_eq!(lines(&b, &path), [3, 5]);
        // Typing inside a line: nothing moves.
        let typed = edited.replacen("let b = 2;", "let b = 22;", 1);
        assert!(!b.shift(&path, &Rope::from_str(&edited), &diff(&edited, &typed)).unwrap());
        assert_eq!(lines(&b, &path), [3, 5]);
        // A newline typed at the very start of line 3: its text moves down, its breakpoint with it.
        // (UTF-16 units: « é😀 » above counts 3.)
        let start = typed[..typed.find("    let a").unwrap()].encode_utf16().count();
        let at_start = json!([start, [0, "", ""], typed.encode_utf16().count() - start]);
        let before = Rope::from_str(&typed);
        let mut after = before.clone();
        absinthe_core::changeset::apply(&mut after, &at_start).unwrap();
        assert_eq!(after.line(3).to_string(), "    let a = 1;\n");
        b.shift(&path, &before, &at_start).unwrap();
        assert_eq!(lines(&b, &path), [4, 6]);
        // Line 4 joined to line 3 (its line break deleted): the breakpoint goes up with its text.
        let t = after.to_string();
        let joined = t.replacen("\n\n    let a", "\n    let a", 1);
        b.shift(&path, &after, &diff(&t, &joined)).unwrap();
        assert_eq!(lines(&b, &path), [3, 5]);
        // Everything above deleted: the breakpoint of a deleted line lands where the deletion was.
        let gone = joined[joined.find("    let b").unwrap()..].to_string();
        b.shift(&path, &Rope::from_str(&joined), &diff(&joined, &gone)).unwrap();
        assert_eq!(lines(&b, &path), [1, 2]);
        // Another file is untouched, and a stale change set is refused.
        let other = PathBuf::from("C:/p/src/lib.rs");
        assert!(!b.shift(&other, &Rope::from_str("x"), &json!([1, [0, "\n"]])).unwrap());
        assert!(b.shift(&path, &Rope::from_str("abc"), &json!([5])).is_err());

        // Persisted with the project's state, and read back.
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        store.save_project(Path::new("C:/p"), STATE, &b).unwrap();
        assert_eq!(store.load_project::<Breakpoints>(Path::new("C:/p"), STATE), Some(b.clone()));
        assert!(!b.toggle(&path, 1));
        assert!(!b.toggle(&path, 2));
        assert_eq!(b, Breakpoints::default(), "a file without breakpoints is forgotten");
    }

    #[test]
    fn breakpoints_follow_a_renamed_file_or_folder() {
        let (main, lib, other) = (PathBuf::from("C:/p/src/main.rs"), PathBuf::from("C:/p/src/util/lib.rs"), PathBuf::from("C:/p/srcx/a.rs"));
        let mut b = Breakpoints::default();
        for p in [&main, &lib, &other] {
            b.toggle(p, 3);
        }
        let changed = b.rename(&main, Path::new("C:/p/src/app.rs"));
        assert_eq!(changed, [(main.clone(), vec![]), (PathBuf::from("C:/p/src/app.rs"), vec![Breakpoint { line: 3, condition: None }])]);
        assert!(b.of(&main).is_empty());
        // A folder: every file under it, not `srcx` beside it.
        assert_eq!(b.rename(Path::new("C:/p/src"), Path::new("C:/p/code")).len(), 4);
        assert_eq!(lines(&b, Path::new("C:/p/code/app.rs")), [3]);
        assert_eq!(lines(&b, Path::new("C:/p/code/util/lib.rs")), [3]);
        assert_eq!(lines(&b, &other), [3]);
        assert!(b.rename(Path::new("C:/p/none"), Path::new("C:/p/x")).is_empty());
    }
}
