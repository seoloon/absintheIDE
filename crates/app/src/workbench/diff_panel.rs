//! « Diff » (`DiffPanel.tsx`, jet-01 Git centre): two versions of a file side by side or unified, the changed lines
//! tinted (10 %), the changed text inside them stronger; the blocks one after the other (▲ ▼), staged or unstaged one at
//! a time, the whole file from the header.
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use absinthe_git::write::GitOp;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, TextDiff};

use super::Workbench;

actions!(diff, [NextChange, PrevChange]);

/// F7 and Maj+F7 (`nextChange`, `prevChange`) in a diff.
pub fn bind_keys(cx: &mut App) {
    // F7 / Maj+F7 come with the shortcuts (`keymap::bind`).
    let _ = cx;
}
use crate::ui::{icon_button, segment, segmented, Side as TipSide, Tipped as _};

/// One side of a diff (the core's `DiffSide`). `Rev`: `HEAD`, `INDEX`, `:1` / `:2` / `:3` (a conflict's base, ours,
/// theirs) or a commit, `path` from the repository root (`/`); `Worktree`: the file as the editor has it; `File`: any file;
/// `Text`: given text (the clipboard).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DiffSide {
    Rev { rev: String, path: String },
    Worktree { path: PathBuf },
    File { path: PathBuf },
    Text { label: String, text: String },
}

impl DiffSide {
    pub fn rev(rev: &str, path: &str) -> Self {
        Self::Rev { rev: rev.into(), path: path.into() }
    }

    /// `sideLabel`: `HEAD`, `index`, `nôtre`, a short hash, a file name.
    fn label(&self) -> String {
        match self {
            Self::Rev { rev, .. } => match rev.as_str() {
                "HEAD" => "HEAD".into(),
                "INDEX" => "index".into(),
                ":1" => "base".into(),
                ":2" => tr!("diffSides.ours").into(),
                ":3" => tr!("diffSides.theirs").into(),
                r if r.len() == 40 && r.chars().all(|c| c.is_ascii_hexdigit()) => r[..7].into(),
                r => r.into(),
            },
            Self::Worktree { .. } => tr!("diffSides.working_tree").into(),
            Self::File { path } => base_name(&path.to_string_lossy()),
            Self::Text { label, .. } => label.clone(),
        }
    }

    fn name(&self) -> Option<String> {
        match self {
            Self::Rev { path, .. } => Some(base_name(path)),
            Self::Worktree { path } | Self::File { path } => Some(base_name(&path.to_string_lossy())),
            Self::Text { .. } => None,
        }
    }

    fn is_rev(&self, which: &str) -> bool {
        matches!(self, Self::Rev { rev, .. } if rev == which)
    }
}

fn base_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileAction {
    Stage,
    Unstage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockAction {
    Discard,
    Stage,
    Unstage,
}

/// `diffActions`: index ↔ working copy stages (the file, or a block) and discards a block; HEAD ↔ index unstages; any
/// version ↔ the working copy discards a block.
fn file_action(l: &DiffSide, r: &DiffSide) -> Option<FileAction> {
    if l.is_rev("INDEX") && matches!(r, DiffSide::Worktree { .. }) {
        Some(FileAction::Stage)
    } else if l.is_rev("HEAD") && r.is_rev("INDEX") {
        Some(FileAction::Unstage)
    } else {
        None
    }
}

fn block_actions(l: &DiffSide, r: &DiffSide) -> &'static [BlockAction] {
    match file_action(l, r) {
        Some(FileAction::Stage) => &[BlockAction::Discard, BlockAction::Stage],
        Some(FileAction::Unstage) => &[BlockAction::Unstage],
        None if !matches!(l, DiffSide::Text { .. }) && matches!(r, DiffSide::Worktree { .. }) => &[BlockAction::Discard],
        None => &[],
    }
}

impl BlockAction {
    fn label(self) -> SharedString {
        match self {
            Self::Discard => tr!("diffPanel.discard_hunk"),
            Self::Stage => tr!("diffPanel.stage_hunk"),
            Self::Unstage => tr!("diffPanel.unstage_hunk"),
        }
        .into()
    }
}

/// What a row of the side-by-side view shows: a line of each side (0-based), or one of them and a spacer.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    a: Option<usize>,
    b: Option<usize>,
    /// Part of a block (a change).
    changed: bool,
    /// The changed text inside the lines (byte ranges of each line), for a paired change.
    marks: (Vec<Range<usize>>, Vec<Range<usize>>),
}

/// A row of the unified view: the right side's line, or a removed line of the left.
#[derive(Clone, Copy, Debug, PartialEq)]
enum URow {
    Same(usize),
    Removed(usize),
    Added(usize),
}

/// A block: its lines on each side, and its first row in each view.
#[derive(Clone, Debug, PartialEq)]
struct Block {
    a: Range<usize>,
    b: Range<usize>,
    row: usize,
    urow: usize,
}

struct Text {
    text: String,
    /// Each line's byte range, without its end of line.
    lines: Vec<Range<usize>>,
}

impl Text {
    fn new(text: String) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for piece in text.split_inclusive('\n') {
            let body = piece.trim_end_matches('\n').trim_end_matches('\r');
            lines.push(start..start + body.len());
            start += piece.len();
        }
        if text.is_empty() || text.ends_with('\n') {
            lines.push(text.len()..text.len());
        }
        Self { text, lines }
    }

    fn line(&self, i: usize) -> &str {
        &self.text[self.lines[i].clone()]
    }
}

/// The diff of two texts, line by line (patience, as `lineDiff` keeps the lines both sides have), then by character
/// inside the paired lines of a block.
struct Computed {
    a: Text,
    b: Text,
    rows: Vec<Row>,
    urows: Vec<URow>,
    blocks: Vec<Block>,
    added: usize,
    removed: usize,
}

/// The changed text of a paired line (char diff), skipped for long lines (`REFINE_BLOCK`).
fn inline_marks(a: &str, b: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if a.len() + b.len() > 2000 {
        return (Vec::new(), Vec::new());
    }
    let diff = TextDiff::configure().algorithm(Algorithm::Myers).diff_chars(a, b);
    let (mut ma, mut mb) = (Vec::new(), Vec::new());
    let (ca, cb): (Vec<usize>, Vec<usize>) = (a.char_indices().map(|(i, _)| i).chain([a.len()]).collect(), b.char_indices().map(|(i, _)| i).chain([b.len()]).collect());
    for op in diff.ops() {
        match *op {
            DiffOp::Delete { old_index, old_len, .. } => ma.push(ca[old_index]..ca[old_index + old_len]),
            DiffOp::Insert { new_index, new_len, .. } => mb.push(cb[new_index]..cb[new_index + new_len]),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                ma.push(ca[old_index]..ca[old_index + old_len]);
                mb.push(cb[new_index]..cb[new_index + new_len]);
            }
            DiffOp::Equal { .. } => {}
        }
    }
    (ma, mb)
}

fn compute(left: String, right: String) -> Computed {
    let (a, b) = (Text::new(left), Text::new(right));
    let la: Vec<&str> = (0..a.lines.len()).map(|i| a.line(i)).collect();
    let lb: Vec<&str> = (0..b.lines.len()).map(|i| b.line(i)).collect();
    let ops = similar::capture_diff_slices_deadline(Algorithm::Patience, &la, &lb, Some(std::time::Instant::now() + std::time::Duration::from_secs(1)));
    let (mut rows, mut urows, mut blocks) = (Vec::new(), Vec::new(), Vec::new());
    let (mut added, mut removed) = (0, 0);
    for op in ops {
        let (oi, ol, ni, nl) = match op {
            DiffOp::Equal { old_index, new_index, len } => {
                for k in 0..len {
                    rows.push(Row { a: Some(old_index + k), b: Some(new_index + k), changed: false, marks: Default::default() });
                    urows.push(URow::Same(new_index + k));
                }
                continue;
            }
            DiffOp::Delete { old_index, old_len, new_index } => (old_index, old_len, new_index, 0),
            DiffOp::Insert { old_index, new_index, new_len } => (old_index, 0, new_index, new_len),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => (old_index, old_len, new_index, new_len),
        };
        // Two blocks that touch are one (CodeMirror's chunks).
        let joined = blocks.last().is_some_and(|k: &Block| k.a.end == oi && k.b.end == ni && rows.len() > k.row && rows.last().is_some_and(|r: &Row| r.changed));
        if !joined {
            blocks.push(Block { a: oi..oi, b: ni..ni, row: rows.len(), urow: urows.len() });
        }
        let block = blocks.last_mut().unwrap();
        block.a.end = oi + ol;
        block.b.end = ni + nl;
        removed += ol;
        added += nl;
        for k in 0..ol.max(nl) {
            let (x, y) = ((k < ol).then_some(oi + k), (k < nl).then_some(ni + k));
            let marks = match (x, y) {
                (Some(x), Some(y)) => inline_marks(la[x], lb[y]),
                _ => Default::default(),
            };
            rows.push(Row { a: x, b: y, changed: true, marks });
        }
        urows.extend((oi..oi + ol).map(URow::Removed));
        urows.extend((ni..ni + nl).map(URow::Added));
    }
    Computed { a, b, rows, urows, blocks, added, removed }
}

/// `stageHunk` / `unstageHunk`: `base` with the lines `replace` of it given `with` (lines `from` of `other`), line ends
/// kept as each side has them.
fn splice(base: &str, replace: Range<usize>, other: &str, from: Range<usize>) -> String {
    let lines = |t: &str| -> Vec<String> { t.split_inclusive('\n').map(str::to_string).collect() };
    let (mut out, theirs) = (lines(base), lines(other));
    let end = replace.end.min(out.len());
    let start = replace.start.min(end);
    let mut taken: Vec<String> = theirs.get(from.start.min(theirs.len())..from.end.min(theirs.len())).unwrap_or_default().to_vec();
    // A block ending the file without a final line break, put before kept lines: give it the base's line break.
    if end < out.len() {
        if let Some(last) = taken.last_mut().filter(|l| !l.ends_with('\n')) {
            last.push_str(if base.contains("\r\n") { "\r\n" } else { "\n" });
        }
    }
    out.splice(start..end, taken);
    out.concat()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Split,
    Unified,
}

/// What was read of a side: its text, or that it is binary (its size).
struct Content {
    raw: String,
    binary: bool,
    size: usize,
    exists: bool,
}

pub struct DiffPanel {
    wb: WeakEntity<Workbench>,
    left: DiffSide,
    right: DiffSide,
    mode: Mode,
    contents: Option<(Content, Content)>,
    view: Option<Arc<Computed>>,
    /// Each side's highlighting (byte range, style) over its whole text.
    styles: Arc<(Vec<(Range<usize>, HighlightStyle)>, Vec<(Range<usize>, HighlightStyle)>)>,
    error: Option<String>,
    current: Option<usize>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// The panel's width at the last frame: narrow, the header folds (`@container` of the Tauri app).
    width: Rc<Cell<Pixels>>,
    /// How far the lines are scrolled sideways (CodeMirror's horizontal scroll), both sides together.
    hscroll: Pixels,
}

impl EventEmitter<PanelEvent> for DiffPanel {}

/// The highlighter's language for a file name (the editor's, by extension).
fn language(name: &str) -> &'static str {
    crate::editor::language_of(Path::new(name), 0)
}

impl DiffPanel {
    pub fn new(wb: WeakEntity<Workbench>, left: DiffSide, right: DiffSide, cx: &mut Context<Self>) -> Self {
        // The workbench may be making this panel (or restoring it): read it after.
        let me = cx.weak_entity();
        cx.defer(move |cx| drop(me.update(cx, |p, cx| p.load(cx))));
        Self { wb, left, right, mode: Mode::Split, contents: None, view: None, styles: Default::default(), error: None, current: None, scroll: UniformListScrollHandle::new(), focus: cx.focus_handle(), width: Rc::new(Cell::new(px(1000.))), hscroll: px(0.) }
    }

    pub fn sides(&self) -> (&DiffSide, &DiffSide) {
        (&self.left, &self.right)
    }

    /// Reads both sides again (a revision that moves: HEAD, the index).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(wb) = self.wb.upgrade() else { return };
        let read = |side: &DiffSide, cx: &mut Context<Self>| -> Task<Result<Content, String>> {
            let w = wb.read(cx);
            match side.clone() {
                DiffSide::Rev { rev, path } => {
                    let at = w.project.git_file_at(rev, path);
                    cx.background_spawn(async move { at.await.map(|b| b.map_or_else(|| content(Vec::new(), false), |b| content(b, true))) })
                }
                DiffSide::Worktree { path } => {
                    // The editor's text when the file is open in one (unsaved changes included), else the disk's.
                    match w.editor_text(&path, cx) {
                        Some(text) => Task::ready(Ok(content(text.into_bytes(), true))),
                        None => cx.background_spawn(async move { Ok(std::fs::read(&path).map_or_else(|_| content(Vec::new(), false), |b| content(b, true))) }),
                    }
                }
                DiffSide::File { path } => cx.background_spawn(async move { std::fs::read(&path).map(|b| content(b, true)).map_err(|e| e.to_string()) }),
                DiffSide::Text { text, .. } => Task::ready(Ok(content(text.into_bytes(), true))),
            }
        };
        let (l, r) = (read(&self.left.clone(), cx), read(&self.right.clone(), cx));
        let (ll, rl) = (self.left.name().map(|n| language(&n)).unwrap_or("text"), self.right.name().map(|n| language(&n)).unwrap_or("text"));
        cx.spawn(async move |this, cx| {
            let (l, r) = (l.await, r.await);
            let (l, r) = match (l, r) {
                (Ok(l), Ok(r)) => (l, r),
                (Err(e), _) | (_, Err(e)) => {
                    this.update(cx, |this, cx| {
                        this.error = Some(e);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let binary = l.binary || r.binary;
            let (lt, rt) = (l.raw.clone(), r.raw.clone());
            let built = cx.background_spawn(async move { (!binary).then(|| compute(lt, rt)) }).await;
            this.update(cx, |this, cx| {
                let theme = cx.theme().highlight_theme.clone();
                let styles = built.as_ref().map(|v| (highlight(&v.a.text, ll, &theme), highlight(&v.b.text, rl, &theme))).unwrap_or_default();
                let first = this.view.is_none();
                this.styles = Arc::new(styles);
                this.view = built.map(Arc::new);
                this.contents = Some((l, r));
                this.error = None;
                let blocks = this.view.as_ref().map_or(0, |v| v.blocks.len());
                this.current = if blocks == 0 { None } else { this.current.map(|c| c.min(blocks - 1)).or(Some(0)) };
                if first {
                    this.reveal();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn row_of(&self, block: usize) -> Option<usize> {
        let b = self.view.as_ref()?.blocks.get(block)?;
        Some(if self.mode == Mode::Split { b.row } else { b.urow })
    }

    fn reveal(&self) {
        if let Some(row) = self.current.and_then(|c| self.row_of(c)) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.view.as_ref().map_or(0, |v| v.blocks.len()) as isize;
        if n == 0 {
            return;
        }
        self.current = Some(self.current.map_or(0, |c| (c as isize + by).rem_euclid(n) as usize));
        self.reveal();
        cx.notify();
    }

    /// The repository path the file actions name.
    fn repo_path(&self) -> Option<String> {
        [&self.right, &self.left].into_iter().find_map(|s| match s {
            DiffSide::Rev { path, .. } => Some(path.clone()),
            _ => None,
        })
    }

    fn file_act(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(action), Some(path)) = (file_action(&self.left, &self.right), self.repo_path()) else { return };
        let op = match action {
            FileAction::Stage => GitOp::Stage { paths: vec![path] },
            FileAction::Unstage => GitOp::Unstage { paths: vec![path] },
        };
        // The file as git reads it from the disk: what is typed in its editor first (not staged if that fails).
        let editor = match (&self.right, &self.wb.upgrade()) {
            (DiffSide::Worktree { path }, Some(wb)) if action == FileAction::Stage => wb.read(cx).editor_of(path).filter(|e| e.read(cx).unsaved()),
            _ => None,
        };
        let Some(editor) = editor else { return self.run(op, window, cx) };
        let saved = editor.update(cx, |e, cx| e.save_now(cx));
        cx.spawn_in(window, async move |this, cx| {
            if saved.await {
                this.update_in(cx, |this, window, cx| this.run(op, window, cx)).ok();
            }
        })
        .detach();
    }

    /// « Rejeter le bloc »: the working copy's block replaced by the other side's, in its editor when one is open (an
    /// edit it can undo), else on the disk.
    // shortcut: without an open editor the file is written at once, where the Tauri app's diff keeps the edit (and its
    // undo) until Ctrl+S; give the diff an editable side when that undo is missed.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (DiffSide::Worktree { path }, Some(view), Some((l, r)), Some(cur)) = (self.right.clone(), self.view.clone(), self.contents.as_ref(), self.current) else { return };
        let Some(block) = view.blocks.get(cur) else { return };
        let text = splice(&r.raw, block.b.clone(), &l.raw, block.a.clone());
        let Some(wb) = self.wb.upgrade() else { return };
        if let Some(editor) = wb.read(cx).editor_of(&path) {
            editor.update(cx, |e, cx| e.set_text(text, window, cx));
            return self.load(cx);
        }
        let written = cx.background_spawn(async move { std::fs::write(&path, text) });
        cx.spawn_in(window, async move |this, cx| {
            let result = written.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => this.load(cx),
                Err(e) => crate::ui::dialog::fail(e.to_string(), window, cx),
            })
            .ok();
        })
        .detach();
    }

    fn block(&mut self, action: BlockAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            BlockAction::Discard => self.discard(window, cx),
            BlockAction::Stage | BlockAction::Unstage => self.block_act(window, cx),
        }
    }

    /// « Indexer le bloc » / « Désindexer le bloc »: the index's new content, written only if the index is still what
    /// the diff shows.
    fn block_act(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(action), Some(path), Some(view), Some((l, r)), Some(cur)) = (file_action(&self.left, &self.right), self.repo_path(), self.view.clone(), self.contents.as_ref(), self.current) else { return };
        let Some(block) = view.blocks.get(cur).cloned() else { return };
        let (index, content) = match action {
            FileAction::Stage => (l.raw.clone(), splice(&l.raw, block.a.clone(), &r.raw, block.b.clone())),
            FileAction::Unstage => (r.raw.clone(), splice(&r.raw, block.b.clone(), &l.raw, block.a.clone())),
        };
        let Some(wb) = self.wb.upgrade() else { return };
        let now = wb.read(cx).project.git_file_at("INDEX".into(), path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let same = now.await.ok().flatten().is_some_and(|b| String::from_utf8_lossy(&b) == index);
            this.update_in(cx, |this, window, cx| {
                if !same {
                    this.load(cx);
                    return crate::ui::dialog::fail(tr!("diffPanel.this_file_s_index_changed"), window, cx);
                }
                this.run(GitOp::StageContent { path, content: content.into_bytes() }, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// A Git write through the workbench (its failures shown there), then the sides read again.
    fn run(&mut self, op: GitOp, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        self.wb
            .update(cx, |w, cx| {
                // Called inside the workbench's update: the panel reads the workbench, so after it.
                w.run_op_then(op, window, cx, move |_, _, _, cx| cx.defer(move |cx| drop(me.update(cx, |p, cx| p.load(cx)))))
            })
            .ok();
    }

    fn open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = [&self.right, &self.left].into_iter().find_map(|s| match s {
            DiffSide::Worktree { path } | DiffSide::File { path } => Some(path.clone()),
            _ => None,
        });
        let Some(wb) = self.wb.upgrade() else { return };
        let path = path.or_else(|| Some(wb.read(cx).git_root.clone()?.join(self.repo_path()?)));
        if let Some(path) = path {
            wb.update(cx, |w, cx| w.open_path(path, window, cx));
        }
    }

    fn menu(&self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::menu::{self, Entry};
        let me = cx.weak_entity();
        let call = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let me = me.clone();
            move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| f(p, window, cx)))
        };
        let none = self.view.as_ref().is_none_or(|v| v.blocks.is_empty());
        // shortcut: the sides are drawn, not editors: no selection, so cut, copy, paste, select all and find stay
        // disabled; lift when the sides become editors.
        let keyed = |label: SharedString, icon: IconName, key: &str| Entry::item(label, |_, _| {}).icon(icon).shortcut(crate::keymap::label(key)).disabled(true);
        let mut items = vec![
            keyed(tr!("diffPanel.cut").into(), IconName::Scissors, "cut"),
            keyed(tr!("diffPanel.copy").into(), IconName::Copy, "copy"),
            keyed(tr!("diffPanel.paste").into(), IconName::ClipboardPaste, "paste"),
            Entry::item(tr!("diffPanel.select_all"), |_, _| {}).svg("brand/text-select.svg").shortcut(crate::keymap::label("selectAll")).disabled(true),
            keyed(tr!("diffPanel.find").into(), IconName::Search, "find"),
            Entry::Separator,
            Entry::item(tr!("diffPanel.previous_hunk"), call(|p, _, cx| p.step(-1, cx))).icon(IconName::ChevronUp).shortcut(crate::keymap::label("prevChange")).disabled(none),
            Entry::item(tr!("diffPanel.next_hunk"), call(|p, _, cx| p.step(1, cx))).icon(IconName::ChevronDown).shortcut(crate::keymap::label("nextChange")).disabled(none),
        ];
        for &a in block_actions(&self.left, &self.right) {
            let me = me.clone();
            let entry = Entry::item(a.label(), move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.block(a, window, cx)))).disabled(self.current.is_none());
            items.push(match a {
                BlockAction::Discard => entry.icon(IconName::Undo2).danger(),
                BlockAction::Stage => entry.icon(IconName::Plus),
                BlockAction::Unstage => entry.icon(IconName::Minus),
            });
        }
        if let Some(action) = file_action(&self.left, &self.right) {
            let (file, icon) = match action {
                FileAction::Stage => (tr!("diffPanel.stage_file"), IconName::Plus),
                FileAction::Unstage => (tr!("diffPanel.unstage"), IconName::Minus),
            };
            items.push(Entry::item(file, call(Self::file_act)).icon(icon));
        }
        items.push(Entry::Separator);
        items.push(Entry::item(tr!("diffPanel.open_file"), call(Self::open_file)).icon(IconName::FileText));
        items.push(Entry::Separator);
        let mode = |m: Mode| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.set_mode(m, cx)))
        };
        items.push(Entry::check(tr!("diffPanel.side_by_side"), self.mode == Mode::Split, mode(Mode::Split)));
        items.push(Entry::check(tr!("diffPanel.unified"), self.mode == Mode::Unified, mode(Mode::Unified)));
        menu::show(items, at, false, window, cx);
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.reveal();
        cx.notify();
    }
}

/// A side's bytes: text (lossy), or binary when a NUL comes early (git's own test).
fn content(bytes: Vec<u8>, exists: bool) -> Content {
    let binary = bytes.iter().take(8000).any(|&b| b == 0);
    let size = bytes.len();
    let raw = if binary { String::new() } else { String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()) };
    Content { raw, binary, size, exists }
}

/// The text's syntax highlighting, as the editor colours it.
fn highlight(text: &str, lang: &str, theme: &gpui_kit::component::highlighter::HighlightTheme) -> Vec<(Range<usize>, HighlightStyle)> {
    if lang == "text" || text.len() > 2 * 1024 * 1024 {
        return Vec::new();
    }
    let mut h = SyntaxHighlighter::new(lang);
    let rope = gpui_kit::component::input::Rope::from(text);
    h.update(None, &rope, None);
    h.styles(&(0..text.len()), theme).into_iter().filter(|(_, s)| *s != HighlightStyle::default()).collect()
}

/// The highlights of `line` (a byte range of the side's text), shifted to the line's start, with the changed text marked.
fn line_runs(styles: &[(Range<usize>, HighlightStyle)], line: Range<usize>, marks: &[Range<usize>], mark: Hsla) -> Vec<(Range<usize>, HighlightStyle)> {
    let first = styles.partition_point(|(r, _)| r.end <= line.start);
    let mut out: Vec<(Range<usize>, HighlightStyle)> = styles[first..].iter().take_while(|(r, _)| r.start < line.end).map(|(r, s)| (r.start.max(line.start) - line.start..r.end.min(line.end) - line.start, *s)).filter(|(r, _)| !r.is_empty()).collect();
    if marks.is_empty() {
        return out;
    }
    // Split at the marks' edges, then give the marked pieces their background.
    let mut cuts: Vec<usize> = marks.iter().flat_map(|m| [m.start, m.end]).collect();
    cuts.extend(out.iter().flat_map(|(r, _)| [r.start, r.end]));
    cuts.push(0);
    cuts.push(line.end - line.start);
    cuts.sort_unstable();
    cuts.dedup();
    out = cuts
        .windows(2)
        .map(|w| w[0]..w[1])
        .filter(|r| !r.is_empty())
        .map(|r| {
            let mut s = out.iter().find(|(o, _)| o.start <= r.start && r.end <= o.end).map(|(_, s)| *s).unwrap_or_default();
            if marks.iter().any(|m| m.start <= r.start && r.end <= m.end) {
                s.background_color = Some(mark);
            }
            (r, s)
        })
        .collect();
    out
}

impl Focusable for DiffPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DiffPanel {
    fn panel_name(&self) -> &'static str {
        "diff"
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "diff".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "left": self.left, "right": self.right })) }
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        // HEAD and the index move: read again when the tab comes back.
        if active && self.view.is_some() {
            self.load(cx);
        }
    }
}

impl Panel for DiffPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // « Diff · name », the right side's (`panel_title`).
        let name = match &self.right {
            DiffSide::Text { label, .. } => label.clone(),
            side => side.name().unwrap_or_default(),
        };
        h_flex().gap_2().min_w_0().child(crate::ui::icon(IconName::GitCompareArrows, 14.).flex_shrink_0()).child(div().truncate().child(format!("Diff · {name}")))
    }
}

/// `diffTitle`: « index ↔ copie de travail »; the arrow from a symbol font (JetBrains Mono has none).
fn diff_title(l: &DiffSide, r: &DiffSide) -> Div {
    h_flex().gap(px(4.)).child(l.label()).child(div().font_family("Segoe UI Symbol").child("↔")).child(r.label())
}

impl Render for DiffPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = crate::style::tokens(cx);
        let muted = theme.muted_foreground;
        let name = self.right.name().or_else(|| self.left.name()).unwrap_or_default();
        let kind = crate::style::file_type(&name, &t, muted, theme.primary);
        let binary = self.contents.as_ref().is_some_and(|(l, r)| l.binary || r.binary);
        let blocks = self.view.as_ref().map_or(0, |v| v.blocks.len());
        let action = file_action(&self.left, &self.right);
        let width = self.width.get();
        let arrow = |id: &'static str, name: IconName, label: &'static str, key: &'static str, by: isize, cx: &mut Context<Self>| {
            icon_button(id, name, 28., 16., cx)
                .tip(TipSide::Bottom, label, Some(crate::keymap::label(key)))
                .when(blocks == 0, |b| b.opacity(0.4))
                .when(blocks > 0, |b| b.on_click(cx.listener(move |this, _, _, cx| this.step(by, cx))))
        };
        let header = h_flex()
            .h_11()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(theme.border)
            .pl_4()
            .pr_2()
            .text_size(px(13.))
            .children(kind.map(|(l, c)| div().font_family("JetBrains Mono").text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c).child(l)))
            .child(div().flex_shrink_0().max_w(px(260.)).truncate().font_weight(FontWeight::MEDIUM).child(name))
            .when(width >= px(560.), |s| s.child(diff_title(&self.left, &self.right).min_w_0().flex_shrink(1.).overflow_hidden().whitespace_nowrap().font_family("JetBrains Mono").text_size(px(11.5)).text_color(muted)))
            .when(!binary && width >= px(420.), |s| {
                let (added, removed) = self.view.as_ref().map_or((0, 0), |v| (v.added, v.removed));
                s.child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(12.)).text_color(theme.primary).child(format!("+{added}")))
                    .child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(12.)).text_color(theme.danger).child(format!("−{removed}")))
            })
            .child(div().flex_1())
            .when(width >= px(500.), |s| s.child(
                segmented(cx)
                    .flex_shrink_0()
                    .child(segment("diff-split", tr!("diffPanel.side_by_side"), self.mode == Mode::Split, cx).on_click(cx.listener(|this, _, _, cx| this.set_mode(Mode::Split, cx))))
                    .child(segment("diff-unified", tr!("diffPanel.unified"), self.mode == Mode::Unified, cx).on_click(cx.listener(|this, _, _, cx| this.set_mode(Mode::Unified, cx)))),
            ))
            .child(arrow("diff-prev", IconName::ChevronUp, tr!("diffPanel.previous_hunk"), "prevChange", -1, cx))
            .child(arrow("diff-next", IconName::ChevronDown, tr!("diffPanel.next_hunk"), "nextChange", 1, cx))
            .children(action.map(|a| {
                let label = if a == FileAction::Stage { tr!("diffPanel.stage_file") } else { tr!("diffPanel.unstage") };
                let hover = theme.list_hover;
                div()
                    .id("diff-file")
                    .flex()
                    .h_7()
                    .flex_shrink_0()
                    .items_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(t.surface_raised)
                    .px(px(10.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .hover(move |s| s.bg(hover))
                    .child(label)
                    .on_click(cx.listener(|this, _, window, cx| this.file_act(window, cx)))
            }));

        let body: AnyElement = if let Some(e) = &self.error {
            div().px_4().py_2().text_size(px(12.)).text_color(theme.danger).child(e.clone()).into_any_element()
        } else if let (true, Some((l, r))) = (binary, &self.contents) {
            let kio = |c: &Content| if c.exists { tr!("diffPanel.kib", value = (c.size / 1024).max(1)).to_string() } else { "absent".into() };
            div().flex().flex_1().items_center().justify_center().text_size(px(12.5)).text_color(muted).child(format!("{} {} → {}", tr!("diffPanel.binary_file"), kio(l), kio(r))).into_any_element()
        } else if let Some(view) = self.view.clone() {
            self.lines(view, cx)
        } else {
            div().flex_1().into_any_element()
        };

        let blocks_acts = block_actions(&self.left, &self.right);
        let footer = (!blocks_acts.is_empty() && !binary).then(|| {
            let label = match self.current {
                _ if blocks == 0 => tr!("diffPanel.no_difference").to_string(),
                Some(c) => tr!("diffPanel.hunk_of_2", value = c + 1, length = blocks).to_string(),
                None => absinthe_i18n::trn!("diffPanel.blocks_pick_one", "diffPanel.blocks_pick_other", blocks).to_string(),
            };
            let (hover, enabled) = (theme.list_hover, self.current.is_some() && blocks > 0);
            let fg = theme.foreground;
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(theme.border)
                .px_3()
                .py_2()
                .text_size(px(12.))
                .text_color(muted)
                .child(label)
                .child(div().flex_1())
                .when(blocks_acts.contains(&BlockAction::Discard), |s| {
                    s.child(
                        div()
                            .id("diff-discard")
                            .flex()
                            .h_7()
                            .items_center()
                            .rounded(px(8.))
                            .px(px(10.))
                            .font_weight(FontWeight::MEDIUM)
                            .when(!enabled, |s| s.opacity(0.5))
                            .when(enabled, |s| s.hover(move |s| s.bg(hover).text_color(fg)).on_click(cx.listener(|this, _, window, cx| this.discard(window, cx))))
                            .child(BlockAction::Discard.label()),
                    )
                })
                .children(blocks_acts.iter().copied().find(|a| *a != BlockAction::Discard).map(|primary| {
                    div()
                        .id("diff-block")
                        .flex()
                        .h_7()
                        .items_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(t.surface_raised)
                        .px(px(10.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.foreground)
                        .when(!enabled, |s| s.opacity(0.5))
                        .when(enabled, |s| s.hover(move |s| s.bg(hover)).on_click(cx.listener(|this, _, window, cx| this.block_act(window, cx))))
                        .child(primary.label())
                }))
        });

        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .key_context("DiffPanel")
            .on_action(cx.listener(|this, _: &NextChange, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PrevChange, _, cx| this.step(-1, cx)))
            .relative()
            .child({
                // Folds the header when the width crosses one of its steps.
                let (cell, view) = (self.width.clone(), cx.entity().downgrade());
                let step = |w: Pixels| [420., 500., 560.].iter().filter(|&&s| w >= px(s)).count();
                canvas(
                    move |b, _, cx| {
                        let before = cell.replace(b.size.width);
                        if step(before) != step(b.size.width) {
                            view.update(cx, |_, cx| cx.notify()).ok();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            })
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.menu(e.position, window, cx)))
            .child(header)
            .when(self.view.as_ref().is_some_and(|v| v.a.lines.len().max(v.b.lines.len()) > 50_000), |s| s.child(div().m_2().child(crate::ui::banner(tr!("diffPanel.large_file_over_5_mib"), cx))))
            .child(body)
            .children(footer)
    }
}

impl DiffPanel {
    /// The lines (`MergeView` / `unifiedMergeView`): 12 px mono on 21 px rows, numbers as the editor's gutter.
    fn lines(&self, view: Arc<Computed>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let style = theme.highlight_theme.style.clone();
        let (num, num_on) = (style.editor_line_number.unwrap_or(theme.muted_foreground), style.editor_active_line_number.unwrap_or(theme.foreground));
        let active = style.editor_active_line.unwrap_or(theme.list_hover);
        let (red, green) = (theme.danger, theme.primary);
        let spacer = theme.foreground.opacity(0.03);
        let styles = self.styles.clone();
        let current = self.current.and_then(|c| view.blocks.get(c).cloned());
        let digits = view.a.lines.len().max(view.b.lines.len()).to_string().len().max(2);
        let gutter = px((digits as f32 * 7.2 + 28.).max(44.));
        let mode = self.mode;
        let count = if mode == Mode::Split { view.rows.len() } else { view.urows.len() };
        let (fg, border) = (theme.foreground, theme.border);
        // The wheel's sideways motion, or Shift with the wheel, scrolls the lines sideways, up to the longest one's end
        // (12 px mono: 7.2 px a character).
        let longest = view.a.lines.iter().chain(&view.b.lines).map(|r| r.len()).max().unwrap_or(0) as f32;
        let side = if mode == Mode::Split { self.width.get() / 2. } else { self.width.get() } - gutter;
        let max = (px(longest * 7.2 + 24.) - side).max(px(0.));
        // A shorter text, or a wider panel, than when it was scrolled.
        let hs = self.hscroll.min(max);
        // One side's cell: number and text, tinted when changed, a spacer when the line is the other side's only.
        let cell = move |text: &Text, styles: &[(Range<usize>, HighlightStyle)], line: Option<usize>, tint: Option<Hsla>, marks: &[Range<usize>], mark: Hsla, on: bool, numbered: bool| {
            let row = h_flex().h(px(21.)).flex_1().min_w_0().overflow_hidden();
            let Some(i) = line else { return row.bg(spacer) };
            let range = text.lines[i].clone();
            let runs = line_runs(styles, range.clone(), marks, mark);
            row.when_some(tint, |s, t| s.bg(t))
                .when(on && tint.is_none(), |s| s.bg(active))
                .child(div().w(gutter).flex_shrink_0().pl(px(12.)).pr(px(16.)).text_right().text_color(if on { num_on } else { num }).when(numbered, |s| s.child((i + 1).to_string())))
                .child(div().flex_1().min_w_0().h_full().overflow_hidden().child(div().ml(-hs).whitespace_nowrap().text_color(fg).child(StyledText::new(text.text[range].to_string()).with_highlights(runs))))
        };
        let list = uniform_list("diff-rows", count, move |range: Range<usize>, _, _| {
            range
                .map(|ix| {
                    let in_current = current.as_ref().is_some_and(|b| if mode == Mode::Split { (b.row..b.row + (b.a.len().max(b.b.len())).max(1)).contains(&ix) } else { (b.urow..b.urow + b.a.len() + b.b.len()).contains(&ix) });
                    match mode {
                        Mode::Split => {
                            let r = &view.rows[ix];
                            let (ta, tb) = (r.changed.then_some(red.opacity(0.1)), r.changed.then_some(green.opacity(0.1)));
                            h_flex()
                                .w_full()
                                .child(cell(&view.a, &styles.0, r.a, ta, &r.marks.0, red.opacity(0.28), in_current, true).border_r_1().border_color(border))
                                .child(cell(&view.b, &styles.1, r.b, tb, &r.marks.1, green.opacity(0.26), in_current, true))
                                .into_any_element()
                        }
                        Mode::Unified => {
                            let (text, st, line, tint) = match view.urows[ix] {
                                URow::Same(i) => (&view.b, &styles.1, i, None),
                                URow::Removed(i) => (&view.a, &styles.0, i, Some(red.opacity(0.1))),
                                URow::Added(i) => (&view.b, &styles.1, i, Some(green.opacity(0.1))),
                            };
                            // A removed line has no number (CodeMirror's deleted chunk, the right side's gutter).
                            let numbered = !matches!(view.urows[ix], URow::Removed(_));
                            cell(text, st, Some(line), tint, &[], red, in_current, numbered).w_full().into_any_element()
                        }
                    }
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .font_family("JetBrains Mono")
        .text_size(px(12.))
        .pt(px(6.));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .on_scroll(cx.listener(move |p, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(21.));
                let dx = if e.modifiers.shift && d.x.is_zero() { d.y } else { d.x };
                if dx.is_zero() {
                    return;
                }
                let next = (p.hscroll - dx).clamp(px(0.), max);
                if next != p.hscroll {
                    p.hscroll = next;
                    cx.notify();
                }
            }))
            .child(list.size_full())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{compute, splice, URow};

    #[test]
    fn blocks_pair_lines_and_stage_one_block() {
        let index = "a\nb\nc\nd\ne\n";
        let work = "a\nB\nc\nd\ne\nf\n";
        let v = compute(index.into(), work.into());
        assert_eq!((v.added, v.removed, v.blocks.len()), (2, 1, 2));
        let first = &v.rows[v.blocks[0].row];
        assert_eq!((first.a, first.b, first.changed), (Some(1), Some(1), true));
        assert_eq!(first.marks, (vec![0..1], vec![0..1]));
        assert_eq!(v.urows[1..3], [URow::Removed(1), URow::Added(1)]);
        // Staging the first block only: the index gets « B », not « f ».
        assert_eq!(splice(index, v.blocks[0].a.clone(), work, v.blocks[0].b.clone()), "a\nB\nc\nd\ne\n");
        // Unstaging it back from that index.
        assert_eq!(splice("a\nB\nc\nd\ne\n", 1..2, index, 1..2), index);
        // A last line without a break, staged in front of kept lines, gets one.
        assert_eq!(splice("x\ny\n", 0..0, "z", 0..1), "z\nx\ny\n");
    }
}
