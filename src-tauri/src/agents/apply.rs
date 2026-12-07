//! Accepting an agent's proposals (conception §4.4): a text block becomes a `WorkspaceEdit` of whole lines pinned to
//! the document's version (preflight F12), applied by `documents::apply_workspace_edit` like a rename, so a keystroke
//! between the plan and the edit makes it stale; a whole file is written or trashed through `Fs`. The accepted regions
//! are kept per document and follow later edits (the editor's margin, the Git legend).

use absinthe_i18n::tr;
use std::ops::Range;
use std::path::{Path, PathBuf};

use absinthe_agents::proposals::{ApplyPlan, FileProposal, HunkId, file_proposal, plan_accept, plan_take_agent};
use absinthe_core::changeset::{Rope, apply_with};
use absinthe_core::document::Document;
use absinthe_core::fs::Fs;
use serde::Serialize;
use serde_json::{Value, json};

/// The texts a file's proposal is computed on: its base and the agent's copy (`None`: absent there).
pub type Sides = (Option<Vec<u8>>, Option<Vec<u8>>);

/// An LSP position at the start of `line`, or the end of the text past its last line.
fn line_start(rope: &Rope, line: usize) -> Value {
    if line < rope.len_lines() {
        return json!({ "line": line, "character": 0 });
    }
    let last = rope.len_lines().saturating_sub(1);
    json!({ "line": last, "character": rope.line(last).len_utf16_cu() })
}

/// The plan as a `WorkspaceEdit` of document `d`, pinned to its version.
pub fn workspace_edit(d: &Document, plan: &ApplyPlan) -> Value {
    let rope = d.rope();
    let edits: Vec<Value> = plan.edits.iter().map(|e| json!({ "range": { "start": line_start(rope, e.lines.start), "end": line_start(rope, e.lines.end) }, "newText": e.text })).collect();
    json!({ "documentChanges": [{ "textDocument": { "uri": absinthe_lsp::uri::path_to_uri(&d.path), "version": d.version() }, "edits": edits }] })
}

/// Under the `app` lock: the plan that accepts `hunks` of `path` (`take`: conflicts included, « Prendre celle de
/// l'agent ») computed on document `d`'s text as it is now, and its edit. The text the plan expects is the text it is
/// applied to (carry-over of Task 3): the edit is pinned to this version.
pub fn accept_edit(d: &Document, path: &str, sides: &Sides, rejected: &std::collections::HashSet<HunkId>, hunks: &[HunkId], take: bool) -> Result<(ApplyPlan, Value), String> {
    let user = d.rope().to_string();
    let proposal = file_proposal(path, sides.0.as_deref(), sides.1.as_deref(), Some(user.as_bytes()), rejected).ok_or_else(|| tr!("rs.app.apply.nothing_left_to_accept_read", path = path))?;
    let plan = if take { plan_take_agent(&proposal, hunks) } else { plan_accept(&proposal, hunks) }.map_err(|e| format!("{path} : {e}"))?;
    let edit = workspace_edit(d, &plan);
    Ok((plan, edit))
}

/// A whole file accepted: written with the agent's bytes, or sent to the system's trash.
#[derive(Debug, PartialEq)]
pub enum FileOp {
    Write { path: PathBuf, bytes: Vec<u8> },
    Trash(PathBuf),
}

/// The operations that accept the whole-file proposal `p` (`take`: also when the user changed the file too).
/// `agent(path)`: the agent's bytes of that file.
pub fn file_ops(root: &Path, p: &FileProposal, agent: impl Fn(&str) -> Option<Vec<u8>>, take: bool) -> Result<Vec<FileOp>, String> {
    let write = |path: &str| agent(path).map(|bytes| FileOp::Write { path: root.join(path), bytes }).ok_or_else(|| tr!("rs.app.apply.absent_from_the_session_copy", path = path));
    Ok(match p {
        FileProposal::Text { .. } => return Err(tr!("rs.app.apply.this_file_is_accepted_by").into()),
        FileProposal::Created { path, .. } => vec![write(path)?],
        FileProposal::Deleted { path, .. } => vec![FileOp::Trash(root.join(path))],
        FileProposal::Renamed { from, to, .. } => vec![write(to)?, FileOp::Trash(root.join(from))],
        FileProposal::Binary { path, conflict: true, .. } if !take => return Err(tr!("rs.app.apply.was_also_changed_by_you", path = path)),
        FileProposal::Binary { path, after: None, .. } => vec![FileOp::Trash(root.join(path))],
        FileProposal::Binary { path, .. } => vec![write(path)?],
    })
}

/// Writes (creating the missing folders under `root`) and trashes, in order; stops at the first failure.
pub async fn apply_files(fs: &dyn Fs, root: &Path, ops: &[FileOp]) -> Result<(), String> {
    for op in ops {
        match op {
            FileOp::Write { path, bytes } => {
                let mut dirs: Vec<&Path> = path.ancestors().skip(1).take_while(|d| d.starts_with(root) && *d != root).collect();
                dirs.reverse();
                for d in dirs {
                    if let Err(e) = fs.create_dir(d).await
                        && e.kind() != std::io::ErrorKind::AlreadyExists
                    {
                        return Err(format!("{} : {e}", d.display()));
                    }
                }
                fs.write_atomic(path, bytes).await.map_err(|e| format!("{} : {e}", path.display()))?;
            }
            FileOp::Trash(path) => fs.remove_to_trash(path).await.map_err(|e| format!("{} : {e}", path.display()))?,
        }
    }
    Ok(())
}

/// An accepted region, as the margin and the Git legend show it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    /// The acceptance (`proposals_undo`).
    pub id: u64,
    pub session: String,
    /// `0`-based, end excluded.
    pub lines: Range<usize>,
}

/// One acceptance: its regions in UTF-16 units of `rope`, the text at `version` of document `doc`.
struct Acceptance {
    id: u64,
    session: String,
    path: PathBuf,
    doc: absinthe_core::ids::DocId,
    rope: Rope,
    version: u64,
    regions: Vec<Range<usize>>,
    /// What was applied: `proposals::plan_undo` puts it back.
    plan: ApplyPlan,
}

/// The accepted regions of the core's documents (conception §4.4), in memory.
#[derive(Default)]
pub struct Accepted {
    next: u64,
    list: Vec<Acceptance>,
}

impl Accepted {
    /// `plan` accepted in document `d` as it is before the change (the change is pushed next, by the core or by the
    /// window that applies it locally): the regions follow it once it lands.
    pub fn add(&mut self, session: &str, d: &Document, plan: &ApplyPlan) -> u64 {
        let rope = d.rope().clone();
        let offset = |line: usize| if line < rope.len_lines() { rope.char_to_utf16_cu(rope.line_to_char(line)) } else { rope.len_utf16_cu() };
        let regions = plan.edits.iter().map(|e| offset(e.lines.start)..offset(e.lines.end)).collect();
        self.next += 1;
        self.list.push(Acceptance { id: self.next, session: session.into(), path: d.path.clone(), doc: d.id, rope, version: d.version(), regions, plan: plan.clone() });
        self.next
    }

    /// The regions of `d` now: each acceptance follows the changes made since (dropped when the document no longer
    /// keeps them).
    pub fn regions(&mut self, d: &Document) -> Vec<Region> {
        let mut out = Vec::new();
        self.list.retain_mut(|a| {
            if a.path != d.path {
                return true;
            }
            // Reopened: its versions restart, so only the same text is known to hold the regions.
            if a.doc != d.id {
                if a.rope != *d.rope() {
                    return false;
                }
                (a.doc, a.version) = (d.id, d.version());
            }
            let Some(updates) = d.pull(a.version) else { return false };
            for u in updates {
                if apply_with(&mut a.rope, &u.changes, |_, from, to, text| follow(&mut a.regions, from, to, text.encode_utf16().count())).is_err() {
                    return false;
                }
            }
            a.version = d.version();
            for r in &a.regions {
                let line = |at: usize| a.rope.char_to_line(a.rope.utf16_cu_to_char(at.min(a.rope.len_utf16_cu())));
                // A region ending at the start of a line does not cover that line.
                let end = if r.end > r.start { line(r.end - 1) + 1 } else { line(r.end) };
                out.push(Region { id: a.id, session: a.session.clone(), lines: line(r.start)..end.max(line(r.start)) });
            }
            true
        });
        out
    }

    /// The acceptance `id` of `session`: its document and what it applied.
    pub fn get(&self, session: &str, id: u64) -> Option<(PathBuf, ApplyPlan)> {
        self.list.iter().find(|a| a.id == id && a.session == session).map(|a| (a.path.clone(), a.plan.clone()))
    }

    /// Takes the acceptance `id` of `session` out: its document and what it applied.
    pub fn take(&mut self, session: &str, id: u64) -> Option<(PathBuf, ApplyPlan)> {
        let i = self.list.iter().position(|a| a.id == id && a.session == session)?;
        let a = self.list.remove(i);
        Some((a.path, a.plan))
    }

    /// The acceptances of a closed session go (its legend would name a session that no longer exists).
    pub fn forget_session(&mut self, session: &str) {
        self.list.retain(|a| a.session != session);
    }
}

/// `from..to` replaced by `inserted` units: the regions follow. A region's start stays before text inserted right at
/// it (the accepted change itself inserts there), its end follows text replaced up to it.
fn follow(regions: &mut [Range<usize>], from: usize, to: usize, inserted: usize) {
    let moved = |at: usize| at - (to - from) + inserted;
    for r in regions {
        r.start = if r.start > to || (r.start == to && to > from) { moved(r.start) } else if r.start > from { from } else { r.start };
        r.end = if r.end >= to { moved(r.end) } else if r.end > from { from + inserted } else { r.end };
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use absinthe_core::app::App;
    use absinthe_core::changeset::diff;
    use absinthe_core::document::Update;
    use absinthe_core::fs::DirEntry;
    use absinthe_core::ids::WorkspaceId;

    use super::*;
    use crate::documents::apply_edit_in;

    fn root() -> PathBuf {
        std::env::temp_dir().join("absinthe-agents-apply-test")
    }

    /// A project with `src/a.rs` open, its text `text`.
    fn project(text: &str) -> (App, WorkspaceId, absinthe_core::ids::DocId) {
        let mut app = App::new();
        let ws = app.open_workspace(root());
        let doc = app.workspace_mut(ws).unwrap().docs.open(root().join("src/a.rs"), text.as_bytes()).unwrap();
        (app, ws, doc)
    }

    /// The user types: `text` becomes the document's text.
    fn type_in(app: &mut App, ws: WorkspaceId, doc: absinthe_core::ids::DocId, text: &str) {
        let d = app.workspace_mut(ws).unwrap().docs.get_mut(doc).unwrap();
        let changes = diff(&d.rope().to_string(), text);
        d.push(d.version(), vec![Update { client_id: "fenêtre".into(), changes }]).unwrap();
    }

    fn sides(base: &str, agent: &str) -> Sides {
        (Some(base.as_bytes().to_vec()), Some(agent.as_bytes().to_vec()))
    }

    fn ids(path: &str, sides: &Sides, user: &str) -> Vec<HunkId> {
        match file_proposal(path, sides.0.as_deref(), sides.1.as_deref(), Some(user.as_bytes()), &HashSet::new()) {
            Some(FileProposal::Text { hunks, .. }) => hunks.into_iter().map(|h| h.id).collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn region_changed_since_review_is_not_overwritten() {
        let base = "fn a() {}\nfn b() {}\nfn c() {}\n";
        let s = sides(base, "fn a() {}\nfn b() { agent() }\nfn c() {}\n");
        let (mut app, ws, doc) = project(base);
        // Reviewed, accepted: the edit is planned on the text the user sees.
        let reviewed = ids("src/a.rs", &s, base);
        let (_, edit) = accept_edit(app.workspace(ws).unwrap().docs.get(doc).unwrap(), "src/a.rs", &s, &HashSet::new(), &reviewed, false).unwrap();
        // A keystroke in that block lands before the edit does.
        let typed = "fn a() {}\nfn b() { mine() }\nfn c() {}\n";
        type_in(&mut app, ws, doc, typed);
        assert!(apply_edit_in(app.workspace_mut(ws).unwrap(), &edit, &[]).is_err(), "pinned to the reviewed version");
        let w = app.workspace(ws).unwrap();
        assert_eq!(w.docs.get(doc).unwrap().rope().to_string(), typed, "nothing overwritten");
        // Planned again on the new text: a conflict, never applied as is.
        let again = accept_edit(w.docs.get(doc).unwrap(), "src/a.rs", &s, &HashSet::new(), &reviewed, false);
        assert!(again.is_err_and(|e| e.contains("modifié de votre côté")));

        // Unchanged since the review: applied.
        let (mut app, ws, doc) = project(base);
        let (_, edit) = accept_edit(app.workspace(ws).unwrap().docs.get(doc).unwrap(), "src/a.rs", &s, &HashSet::new(), &reviewed, false).unwrap();
        apply_edit_in(app.workspace_mut(ws).unwrap(), &edit, &[]).unwrap();
        assert_eq!(app.workspace(ws).unwrap().docs.get(doc).unwrap().rope().to_string(), "fn a() {}\nfn b() { agent() }\nfn c() {}\n");
    }

    #[test]
    fn last_line_without_newline_is_replaced_whole() {
        let base = "a\nb";
        let s = sides(base, "a\nB");
        let (mut app, ws, doc) = project(base);
        let (_, edit) = accept_edit(app.workspace(ws).unwrap().docs.get(doc).unwrap(), "src/a.rs", &s, &HashSet::new(), &ids("src/a.rs", &s, base), false).unwrap();
        apply_edit_in(app.workspace_mut(ws).unwrap(), &edit, &[]).unwrap();
        assert_eq!(app.workspace(ws).unwrap().docs.get(doc).unwrap().rope().to_string(), "a\nB");
    }

    #[test]
    fn accepted_regions_follow_edits() {
        let base = "a\nb\nc\n";
        let s = sides(base, "a\nB1\nB2\nc\n");
        let (mut app, ws, doc) = project(base);
        let mut accepted = Accepted::default();
        let d = app.workspace(ws).unwrap().docs.get(doc).unwrap();
        let (plan, edit) = accept_edit(d, "src/a.rs", &s, &HashSet::new(), &ids("src/a.rs", &s, base), false).unwrap();
        let id = accepted.add("s1", d, &plan);
        // Before the change lands (a window applies it locally, then pushes it): the user's line.
        assert_eq!(accepted.regions(app.workspace(ws).unwrap().docs.get(doc).unwrap())[0].lines, 1..2);
        apply_edit_in(app.workspace_mut(ws).unwrap(), &edit, &[]).unwrap();
        assert_eq!(accepted.regions(app.workspace(ws).unwrap().docs.get(doc).unwrap()), [Region { id, session: "s1".into(), lines: 1..3 }]);
        // Two lines typed above: the region moves down with its text.
        type_in(&mut app, ws, doc, "x\ny\na\nB1\nB2\nc\n");
        assert_eq!(accepted.regions(app.workspace(ws).unwrap().docs.get(doc).unwrap())[0].lines, 3..5);
        // Typing below changes nothing; inside, it stays the region.
        type_in(&mut app, ws, doc, "x\ny\na\nB1\nB2\nc\nz\n");
        type_in(&mut app, ws, doc, "x\ny\na\nB1 !\nB2\nc\nz\n");
        assert_eq!(accepted.regions(app.workspace(ws).unwrap().docs.get(doc).unwrap())[0].lines, 3..5);
        // An insertion accepted between two lines (no user line replaced) covers the inserted lines.
        let base = "a\nc\n";
        let s = sides(base, "a\nb\nc\n");
        let (mut app, ws, doc) = project(base);
        let d = app.workspace(ws).unwrap().docs.get(doc).unwrap();
        let (plan, edit) = accept_edit(d, "src/a.rs", &s, &HashSet::new(), &ids("src/a.rs", &s, base), false).unwrap();
        accepted.add("s1", d, &plan);
        apply_edit_in(app.workspace_mut(ws).unwrap(), &edit, &[]).unwrap();
        assert_eq!(accepted.regions(app.workspace(ws).unwrap().docs.get(doc).unwrap()).last().unwrap().lines, 1..2);
        assert!(accepted.take("s1", id).is_some());
        assert!(accepted.take("s1", id).is_none());
    }

    /// A closed file is opened, changed, saved and released (conception §4.4): reopened with the same text, its region
    /// is still there; changed while closed (its version count restarts), it is dropped rather than misplaced.
    #[test]
    fn accepted_region_survives_reopen_only_unchanged() {
        let base = "a\nc\n";
        let s = sides(base, "a\nb\nc\n");
        let (mut app, ws, doc) = project(base);
        let mut accepted = Accepted::default();
        let d = app.workspace(ws).unwrap().docs.get(doc).unwrap();
        let (plan, edit) = accept_edit(d, "src/a.rs", &s, &HashSet::new(), &ids("src/a.rs", &s, base), false).unwrap();
        let id = accepted.add("s1", d, &plan);
        apply_edit_in(app.workspace_mut(ws).unwrap(), &edit, &[]).unwrap();
        // What `accept_text` does before releasing a document it opened.
        accepted.regions(app.workspace(ws).unwrap().docs.get(doc).unwrap());
        let docs = &mut app.workspace_mut(ws).unwrap().docs;
        docs.close(doc);
        let again = docs.open(root().join("src/a.rs"), b"a\nb\nc\n").unwrap();
        assert_eq!(accepted.regions(docs.get(again).unwrap()), [Region { id, session: "s1".into(), lines: 1..2 }]);
        docs.close(again);
        let changed = docs.open(root().join("src/a.rs"), b"a\nb\nX\nc\n").unwrap();
        assert_eq!(accepted.regions(docs.get(changed).unwrap()), []);
    }

    /// Records what reaches the disk: no test writes a real file or fills the Recycle Bin (preflight F12).
    #[derive(Default)]
    struct RecordingFs(Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl Fs for RecordingFs {
        async fn read(&self, _: &Path) -> std::io::Result<Vec<u8>> {
            Err(std::io::ErrorKind::NotFound.into())
        }
        async fn write_atomic(&self, p: &Path, data: &[u8]) -> std::io::Result<()> {
            self.0.lock().unwrap().push(format!("write {} {}", p.display(), String::from_utf8_lossy(data)));
            Ok(())
        }
        async fn read_dir(&self, _: &Path) -> std::io::Result<Vec<DirEntry>> {
            Ok(Vec::new())
        }
        async fn rename(&self, _: &Path, _: &Path) -> std::io::Result<()> {
            unreachable!()
        }
        async fn remove_to_trash(&self, p: &Path) -> std::io::Result<()> {
            self.0.lock().unwrap().push(format!("trash {}", p.display()));
            Ok(())
        }
        async fn create_dir(&self, p: &Path) -> std::io::Result<()> {
            self.0.lock().unwrap().push(format!("mkdir {}", p.display()));
            Ok(())
        }
        async fn create_file(&self, _: &Path) -> std::io::Result<()> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn deleted_file_goes_to_trash() {
        let root = root();
        let none = HashSet::new();
        let fs = RecordingFs::default();
        let deleted = file_proposal("src/old.rs", Some(b"old\n"), None, Some(b"old\n"), &none).unwrap();
        apply_files(&fs, &root, &file_ops(&root, &deleted, |_| None, false).unwrap()).await.unwrap();
        assert_eq!(*fs.0.lock().unwrap(), [format!("trash {}", root.join("src/old.rs").display())]);

        // A created file is written, its missing folders first.
        let fs = RecordingFs::default();
        let created = file_proposal("src/new/b.rs", None, Some(b"new\n"), None, &none).unwrap();
        apply_files(&fs, &root, &file_ops(&root, &created, |_| Some(b"new\n".to_vec()), false).unwrap()).await.unwrap();
        let p = |rel: &str| root.join(rel).display().to_string();
        assert_eq!(*fs.0.lock().unwrap(), [format!("mkdir {}", p("src")), format!("mkdir {}", p("src/new")), format!("write {} new\n", p("src/new/b.rs"))]);

        // A binary file the user changed too is never replaced without « Prendre celle de l'agent ».
        let binary = file_proposal("img.png", Some(b"\0a"), Some(b"\0b"), Some(b"\0c"), &none).unwrap();
        assert!(file_ops(&root, &binary, |_| Some(b"\0b".to_vec()), false).is_err());
        assert_eq!(file_ops(&root, &binary, |_| Some(b"\0b".to_vec()), true).unwrap(), [FileOp::Write { path: root.join("img.png"), bytes: b"\0b".to_vec() }]);
    }
}
