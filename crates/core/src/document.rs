//! Authoritative text documents, synchronized with every editor view through the
//! `@codemirror/collab` protocol: views push updates on a version, the core accepts them only on
//! the current version, views pull what they missed and rebase locally.

use std::collections::HashMap;
use std::path::PathBuf;

use ropey::Rope;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::changeset::{apply, diff};
pub use crate::ids::DocId;

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Updates kept for views that are behind; an older view reopens the snapshot (`pull` → `None`).
/// Views pull as soon as they are told of a change, so only a stalled view falls this far behind.
pub const MAX_LOG: usize = 1000;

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

/// What a save writes, and the text it makes clean once written.
pub struct SaveSnapshot {
    pub bytes: Vec<u8>,
    text: Rope,
}

pub struct Document {
    pub id: DocId,
    pub path: PathBuf,
    rope: Rope,
    /// The last updates; `updates[0]` was made on version `base`.
    updates: Vec<Update>,
    base: u64,
    /// Text known to be on disk (last load or save). Cheap to keep: ropes share their chunks.
    /// `None`: the disk holds something that is not text, so the document is always dirty.
    saved: Option<Rope>,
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
pub fn decode(bytes: &[u8]) -> Result<(String, LineEnding, bool), DocError> {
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
            saved: Some(rope.clone()),
            rope,
            updates: Vec::new(),
            base: 0,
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
        self.base + self.updates.len() as u64
    }

    /// The current text (cheap to clone: ropes share their chunks).
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    fn log(&mut self, updates: impl IntoIterator<Item = Update>) {
        self.updates.extend(updates);
        if let Some(excess) = self.updates.len().checked_sub(MAX_LOG).filter(|n| *n > 0) {
            self.updates.drain(..excess);
            self.base += excess as u64;
        }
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
        self.log(updates);
        Ok(self.version())
    }

    /// Updates made since version `since`; `None` when they are no longer kept (reopen the snapshot).
    pub fn pull(&self, since: u64) -> Option<Vec<Update>> {
        let from = usize::try_from(since.checked_sub(self.base)?).ok()?;
        Some(self.updates.get(from..).map(<[Update]>::to_vec).unwrap_or_default())
    }

    /// Differs from the saved text (typing then undoing back to it is clean, as in JetBrains IDEs).
    /// Rope equality checks the length first, so most keystrokes cost nothing more.
    pub fn is_dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.rope)
    }

    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    /// Checks the file's current content (`None`: it no longer exists) just before writing it: a save
    /// never overwrites an external change, even one the watcher has not reported yet.
    /// shortcut: the file could still change between this read and the write (a few ms).
    pub fn prepare_save(&mut self, disk: Option<&[u8]>) -> Result<SaveSnapshot, DiskChange> {
        if self.conflict {
            return Err(DiskChange::Conflict);
        }
        match disk.map(|d| self.on_disk(d)) {
            None | Some(DiskChange::Unchanged) => Ok(self.bytes_for_save()),
            Some(change) => Err(change),
        }
    }

    pub fn bytes_for_save(&self) -> SaveSnapshot {
        SaveSnapshot { bytes: self.encode(), text: self.rope.clone() }
    }

    fn encode(&self) -> Vec<u8> {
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

    /// `saved` reached the disk: its text is clean (not edits accepted during the write), and our own
    /// write is not an external change.
    pub fn mark_saved(&mut self, saved: &SaveSnapshot) {
        self.saved = Some(saved.text.clone());
        self.disk_hash = hash(&saved.bytes);
        self.conflict = false;
    }

    /// Takes the disk content, sent to views as one minimal update from the "disk" client.
    /// Not text: nothing changes and the error is returned.
    fn take_disk(&mut self, bytes: &[u8]) -> Result<(), DocError> {
        let (text, line_ending, bom) = decode(bytes)?;
        let changes = diff(&self.rope.to_string(), &text);
        self.rope = Rope::from_str(&text);
        self.log([Update { client_id: "disk".into(), changes }]);
        self.line_ending = line_ending;
        self.bom = bom;
        self.saved = Some(self.rope.clone());
        self.disk_hash = hash(bytes);
        self.conflict = false;
        Ok(())
    }

    /// The file changed on disk (watcher). Content that is no longer text is never taken silently.
    pub fn on_disk(&mut self, bytes: &[u8]) -> DiskChange {
        if hash(bytes) == self.disk_hash {
            return DiskChange::Unchanged;
        }
        if self.is_dirty() || self.take_disk(bytes).is_err() {
            self.conflict = true;
            return DiskChange::Conflict;
        }
        DiskChange::Reloaded
    }

    /// `keep_mine`: keep the edits (the next save overwrites the disk); otherwise take the disk version,
    /// which fails if it is not text (the conflict stays).
    pub fn resolve_conflict(&mut self, keep_mine: bool, disk: &[u8]) -> Result<(), DocError> {
        if !keep_mine {
            return self.take_disk(disk);
        }
        // Dirty from now on unless the edits equal what the disk holds.
        self.saved = decode(disk).ok().map(|(text, ..)| Rope::from_str(&text));
        self.disk_hash = hash(disk);
        self.conflict = false;
        Ok(())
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
        let missed = d.pull(0).unwrap();
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].client_id, "A");
        assert_eq!(d.push(1, vec![up("B", json!([4, [0, "Y"]]))]), Ok(2));
        assert_eq!(d.snapshot().text, "XabcY");
        assert_eq!(d.pull(1).unwrap().len(), 1);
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
        assert_eq!(d.bytes_for_save().bytes, b"\xEF\xBB\xBFa\r\nb\r\nc");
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
        for u in d.pull(0).unwrap() {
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
        d.resolve_conflict(false, b"disk").unwrap();
        assert_eq!(d.snapshot().text, "disk");
        assert!(!d.has_conflict() && !d.is_dirty());
    }

    #[test]
    fn resolving_conflict_by_keeping_mine_keeps_text_and_stays_dirty() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        d.on_disk(b"disk");
        d.resolve_conflict(true, b"disk").unwrap();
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
        assert_eq!(d.on_disk(&bytes.bytes), DiskChange::Unchanged);
    }

    #[test]
    fn save_marks_only_the_saved_text_clean() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        let snap = d.bytes_for_save();
        // A keystroke accepted while the file is being written.
        d.push(1, vec![up("A", json!([4, [0, "Y"]]))]).unwrap();
        d.mark_saved(&snap);
        assert!(d.is_dirty(), "the keystroke typed during the write is not saved");
        assert_eq!(d.on_disk(&snap.bytes), DiskChange::Unchanged);
    }

    #[test]
    fn save_is_refused_while_in_conflict() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        d.on_disk(b"disk");
        assert_eq!(d.prepare_save(Some(b"disk")).err(), Some(DiskChange::Conflict));
    }

    #[test]
    fn save_sees_an_external_change_the_watcher_missed() {
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        assert_eq!(d.prepare_save(Some(b"other")).err(), Some(DiskChange::Conflict));
        assert!(d.has_conflict());
        assert_eq!(d.snapshot().text, "Xabc", "nothing written, nothing lost");

        let mut clean = doc(b"abc");
        assert_eq!(clean.prepare_save(Some(b"other")).err(), Some(DiskChange::Reloaded));
        assert_eq!(clean.snapshot().text, "other");

        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        assert_eq!(d.prepare_save(Some(b"abc")).unwrap().bytes, b"Xabc");
        assert_eq!(d.prepare_save(None).unwrap().bytes, b"Xabc", "deleted file: saving re-creates it");
    }

    #[test]
    fn reload_sends_only_what_changed() {
        let mut d = doc(b"a\nb");
        assert_eq!(d.on_disk(b"a\nb\nc"), DiskChange::Reloaded);
        let ups = d.pull(0).unwrap();
        assert_eq!(ups[0].changes, json!([3, [0, "", "c"]]), "an append keeps the rest of the text (cursor, scroll)");
        let mut view = Rope::from_str("a\nb");
        crate::changeset::apply(&mut view, &ups[0].changes).unwrap();
        assert_eq!(view.to_string(), "a\nb\nc");
    }

    #[test]
    fn update_log_is_bounded_and_too_old_views_are_told() {
        let mut d = doc(b"");
        let n = MAX_LOG as u64 + 10;
        for v in 0..n {
            d.push(v, vec![up("A", json!([[0, "x"], v]))]).unwrap();
        }
        assert_eq!(d.version(), n);
        assert_eq!(d.pull(n - 1).unwrap().len(), 1);
        assert_eq!(d.pull(0), None, "too old: the view must reopen the snapshot");
        assert!(d.push(0, vec![up("B", json!([[0, "y"], n]))]).is_err());
    }

    #[test]
    fn undecodable_disk_never_marks_edits_clean() {
        let binary = b"PNG\0\0data";
        let mut d = doc(b"abc");
        d.push(0, vec![up("A", json!([[0, "X"], 3]))]).unwrap();
        assert_eq!(d.on_disk(binary), DiskChange::Conflict);
        assert!(d.resolve_conflict(false, binary).is_err(), "cannot reload a binary file");
        assert!(d.is_dirty() && d.has_conflict());
        d.resolve_conflict(true, binary).unwrap();
        assert!(d.is_dirty() && !d.has_conflict(), "the disk does not hold this text");

        let mut clean = doc(b"abc");
        assert_eq!(clean.on_disk(binary), DiskChange::Conflict, "the user chooses; the text is not silently kept as clean");
        clean.resolve_conflict(true, binary).unwrap();
        assert!(clean.is_dirty());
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
