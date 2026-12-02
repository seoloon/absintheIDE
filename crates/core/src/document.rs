//! Authoritative text documents, synchronized with every editor view through the
//! `@codemirror/collab` protocol: views push updates on a version, the core accepts them only on
//! the current version, views pull what they missed and rebase locally.

use std::collections::HashMap;
use std::path::PathBuf;

use ropey::Rope;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::changeset::{apply, replace_all};
pub use crate::ids::DocId;

const BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

/// One `@codemirror/collab` update, as the views send and receive it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Update {
    #[serde(rename = "clientID")]
    pub client_id: String,
    pub changes: serde_json::Value,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocSnapshot {
    pub id: DocId,
    pub text: String,
    pub version: u64,
    pub dirty: bool,
    pub conflict: bool,
    /// "LF" or "CRLF": how the file is written back.
    pub line_ending: &'static str,
}

#[derive(Debug, PartialEq)]
pub struct Stale;

#[derive(Debug)]
pub enum DocError {
    /// Not UTF-8, or contains NUL bytes (binary).
    NotText,
}

#[derive(Debug, PartialEq)]
pub enum DiskChange {
    Unchanged,
    /// The document was clean: it now holds the disk content (sent to views as an update).
    Reloaded,
    /// The document has unsaved edits: the user must choose.
    Conflict,
}

pub struct Document {
    pub id: DocId,
    pub path: PathBuf,
    rope: Rope,
    updates: Vec<Update>,
    /// Text as last loaded or saved. Cheap to keep: ropes share their chunks.
    saved: Rope,
    line_ending: LineEnding,
    bom: bool,
    /// Hash of what is known to be on disk (last load or save).
    disk_hash: [u8; 32],
    conflict: bool,
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Text normalized to `\n`, with the original line ending and BOM.
fn decode(bytes: &[u8]) -> Result<(String, LineEnding, bool), DocError> {
    let bom = bytes.starts_with(BOM);
    let body = if bom { &bytes[BOM.len()..] } else { bytes };
    if body.contains(&0) {
        return Err(DocError::NotText);
    }
    let text = std::str::from_utf8(body).map_err(|_| DocError::NotText)?;
    let line_ending = if text.contains("\r\n") { LineEnding::CrLf } else { LineEnding::Lf };
    Ok((text.replace("\r\n", "\n"), line_ending, bom))
}

impl Document {
    pub fn from_bytes(id: DocId, path: PathBuf, bytes: &[u8]) -> Result<Self, DocError> {
        let (text, line_ending, bom) = decode(bytes)?;
        let rope = Rope::from_str(&text);
        Ok(Self {
            id,
            path,
            saved: rope.clone(),
            rope,
            updates: Vec::new(),
            line_ending,
            bom,
            disk_hash: hash(bytes),
            conflict: false,
        })
    }

    pub fn snapshot(&self) -> DocSnapshot {
        DocSnapshot { id: self.id, text: self.rope.to_string(), version: self.version(), dirty: self.is_dirty(), conflict: self.conflict, line_ending: match self.line_ending {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        } }
    }

    pub fn version(&self) -> u64 {
        self.updates.len() as u64
    }

    /// Accepts the updates only if they were made on the current version; all or nothing.
    pub fn push(&mut self, base: u64, updates: Vec<Update>) -> Result<u64, Stale> {
        if base != self.version() {
            return Err(Stale);
        }
        let mut rope = self.rope.clone();
        for u in &updates {
            apply(&mut rope, &u.changes).map_err(|_| Stale)?;
        }
        self.rope = rope;
        self.updates.extend(updates);
        Ok(self.version())
    }

    pub fn pull(&self, since: u64) -> Vec<Update> {
        self.updates.get(since as usize..).map(<[Update]>::to_vec).unwrap_or_default()
    }

    /// Differs from the saved text (typing then undoing back to it is clean, as in JetBrains IDEs).
    /// Rope equality checks the length first, so most keystrokes cost nothing more.
    pub fn is_dirty(&self) -> bool {
        self.rope != self.saved
    }

    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    pub fn bytes_for_save(&self) -> Vec<u8> {
        let text = self.rope.to_string();
        let text = match self.line_ending {
            LineEnding::Lf => text,
            LineEnding::CrLf => text.replace('\n', "\r\n"),
        };
        let mut out = Vec::with_capacity(text.len() + 3);
        if self.bom {
            out.extend_from_slice(BOM);
        }
        out.extend_from_slice(text.as_bytes());
        out
    }

    /// `written` reached the disk: the document is clean and our own write is not an external change.
    pub fn mark_saved(&mut self, written: &[u8]) {
        self.saved = self.rope.clone();
        self.disk_hash = hash(written);
        self.conflict = false;
    }

    /// Replaces the whole text by `text` as an update from the "disk" client.
    fn take_disk(&mut self, bytes: &[u8]) {
        if let Ok((text, line_ending, bom)) = decode(bytes) {
            let changes = replace_all(&self.rope, &text);
            self.rope = Rope::from_str(&text);
            self.updates.push(Update { client_id: "disk".into(), changes });
            self.line_ending = line_ending;
            self.bom = bom;
        }
        self.saved = self.rope.clone();
        self.disk_hash = hash(bytes);
        self.conflict = false;
    }

    /// The file changed on disk (watcher).
    pub fn on_disk(&mut self, bytes: &[u8]) -> DiskChange {
        if hash(bytes) == self.disk_hash {
            return DiskChange::Unchanged;
        }
        if self.is_dirty() {
            self.conflict = true;
            return DiskChange::Conflict;
        }
        self.take_disk(bytes);
        DiskChange::Reloaded
    }

    /// `keep_mine`: keep the edits (the next save overwrites the disk); otherwise take the disk version.
    pub fn resolve_conflict(&mut self, keep_mine: bool, disk: &[u8]) {
        if keep_mine {
            self.disk_hash = hash(disk);
            self.conflict = false;
        } else {
            self.take_disk(disk);
        }
    }
}

/// Open documents: one per file, shared by every editor showing it.
#[derive(Default)]
pub struct Documents {
    by_path: HashMap<PathBuf, DocId>,
    docs: HashMap<DocId, Document>,
    next: u64,
}

impl Documents {
    /// Returns the already-open document for `path`, or creates it from `bytes`.
    pub fn open(&mut self, path: PathBuf, bytes: &[u8]) -> Result<DocId, DocError> {
        if let Some(id) = self.by_path.get(&path) {
            return Ok(*id);
        }
        self.next += 1;
        let id = DocId(self.next);
        let doc = Document::from_bytes(id, path.clone(), bytes)?;
        self.by_path.insert(path, id);
        self.docs.insert(id, doc);
        Ok(id)
    }

    pub fn id_for(&self, path: &std::path::Path) -> Option<DocId> {
        self.by_path.get(path).copied()
    }

    pub fn get(&self, id: DocId) -> Option<&Document> {
        self.docs.get(&id)
    }

    pub fn get_mut(&mut self, id: DocId) -> Option<&mut Document> {
        self.docs.get_mut(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Document> {
        self.docs.values()
    }

    pub fn close(&mut self, id: DocId) {
        if let Some(d) = self.docs.remove(&id) {
            self.by_path.remove(&d.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(bytes: &[u8]) -> Document {
        Document::from_bytes(DocId(1), PathBuf::from("/p/a.txt"), bytes).unwrap()
    }

    fn up(client: &str, changes: serde_json::Value) -> Update {
        Update { client_id: client.into(), changes }
    }

    #[test]
    fn stale_push_is_rejected() {
        let mut d = doc(b"abc");
        assert_eq!(d.push(0, vec![up("A", json!([[0, "X"], 3]))]), Ok(1));
        assert_eq!(d.push(0, vec![up("B", json!([3, [0, "Y"]]))]), Err(Stale));
        assert_eq!(d.snapshot().text, "Xabc");
    }

    #[test]
    fn concurrent_pushes_converge() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        // B typed "Y" at the end on version 0: refused, pulls A's update, rebases (end is now 4).
        assert!(d.push(0, vec![up("B", json!([3, [0, "Y"]]))]).is_err());
        let missed = d.pull(0);
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].client_id, "A");
        assert_eq!(d.push(1, vec![up("B", json!([4, [0, "Y"]]))]), Ok(2));
        assert_eq!(d.snapshot().text, "XabcY");
        assert_eq!(d.pull(1).len(), 1);
    }

    #[test]
    fn invalid_update_is_rejected_without_partial_apply() {
        let mut d = doc(b"abc");
        assert!(d.push(0, vec![up("A", json!([[0, "X"], 3])), up("A", json!([99]))]).is_err());
        assert_eq!(d.snapshot().text, "abc");
        assert_eq!(d.version(), 0);
    }

    #[test]
    fn preserves_crlf_and_bom_on_save() {
        let mut d = doc(b"\xEF\xBB\xBFa\r\nb\r\n");
        assert_eq!(d.snapshot().text, "a\nb\n");
        d.push(0, vec![up("A", json!([4, [0, "c"]]))]).unwrap();
        assert_eq!(d.bytes_for_save(), b"\xEF\xBB\xBFa\r\nb\r\nc");
    }

    #[test]
    fn dirty_until_saved() {
        let mut d = doc(b"abc");
        assert!(!d.is_dirty());
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        assert!(d.is_dirty());
        let bytes = d.bytes_for_save();
        d.mark_saved(&bytes);
        assert!(!d.is_dirty());
    }

    #[test]
    fn typing_then_undoing_is_clean() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([3, [0, "f"]]))]).unwrap();
        assert!(d.is_dirty());
        d.push(1, vec![up("A", json!([3, [1, ""]]))]).unwrap();
        assert!(!d.is_dirty(), "back to the saved text: nothing to save");
    }

    #[test]
    fn back_to_text_saved_later_is_clean() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([3, [0, "X"]]))]).unwrap();
        let bytes = d.bytes_for_save();
        d.mark_saved(&bytes);
        d.push(1, vec![up("A", json!([4, [0, "Y"]]))]).unwrap();
        d.push(2, vec![up("A", json!([4, [1, ""]]))]).unwrap();
        assert!(!d.is_dirty());
    }

    #[test]
    fn external_change_on_clean_doc_reloads() {
        let mut d = doc(b"abc");
        assert_eq!(d.on_disk(b"xyz"), DiskChange::Reloaded);
        assert_eq!(d.snapshot().text, "xyz");
        assert!(!d.is_dirty());
        // Views get the reload as an ordinary update.
        let mut view = Rope::from_str("abc");
        for u in d.pull(0) {
            crate::changeset::apply(&mut view, &u.changes).unwrap();
        }
        assert_eq!(view.to_string(), "xyz");
    }

    #[test]
    fn external_change_on_dirty_doc_is_conflict() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        assert_eq!(d.on_disk(b"disk"), DiskChange::Conflict);
        assert_eq!(d.snapshot().text, "Xabc");
        assert!(d.has_conflict());
    }

    #[test]
    fn resolving_conflict_by_reloading_takes_the_disk_version() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        d.on_disk(b"disk");
        d.resolve_conflict(false, b"disk");
        assert_eq!(d.snapshot().text, "disk");
        assert!(!d.has_conflict() && !d.is_dirty());
    }

    #[test]
    fn resolving_conflict_by_keeping_mine_keeps_text_and_stays_dirty() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        d.on_disk(b"disk");
        d.resolve_conflict(true, b"disk");
        assert_eq!(d.snapshot().text, "Xabc");
        assert!(!d.has_conflict() && d.is_dirty());
        assert_eq!(d.on_disk(b"disk"), DiskChange::Unchanged, "the disk version is now known");
    }

    #[test]
    fn own_save_is_not_an_external_change() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        let bytes = d.bytes_for_save();
        d.mark_saved(&bytes);
        assert_eq!(d.on_disk(&bytes), DiskChange::Unchanged);
    }

    #[test]
    fn non_utf8_is_refused() {
        assert!(matches!(Document::from_bytes(DocId(1), PathBuf::from("/x"), &[0xff, 0xfe, 0x41]), Err(DocError::NotText)));
    }

    #[test]
    fn binary_is_refused() {
        assert!(matches!(Document::from_bytes(DocId(1), PathBuf::from("/x"), b"PNG\0\0data"), Err(DocError::NotText)));
    }

    #[test]
    fn same_path_returns_same_doc() {
        let mut docs = Documents::default();
        let a = docs.open(PathBuf::from("/p/a.txt"), b"abc").unwrap();
        assert_eq!(docs.open(PathBuf::from("/p/a.txt"), b"ignored").unwrap(), a);
        assert_eq!(docs.get(a).unwrap().snapshot().text, "abc");
        assert_ne!(docs.open(PathBuf::from("/p/b.txt"), b"b").unwrap(), a);
        docs.close(a);
        assert!(docs.get(a).is_none());
    }
}
