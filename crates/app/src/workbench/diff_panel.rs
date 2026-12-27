//! « Diff » (jet-01 Git centre): two versions of a file side by side (`MergeView`) or unified, each
//! side an editor: the working copy editable and bound to the core document (the same text as the file's editor tab),
//! the others read-only; the changed lines tinted (10 %), the changed text inside them stronger; the blocks one after
//! the other (▲ ▼), staged, unstaged or rejected one at a time, the whole file from the header. An agent's proposal is
//! reviewed here too: each block accepted or rejected, the last acceptance undone.
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use absinthe_agents::proposals::{plan_take_agent, plan_undo, ApplyPlan, FileProposal, Hunk, HunkId};
use absinthe_core::document::DocId;
use absinthe_git::write::GitOp;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::base::input::{FoldRange, LineDecoration, LineDecorationProvider, RopeExt as _, Spacer, SpacerProvider, TextDecoration, TextDecorationCollection};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::input::{Editor, EditorState, GutterStyle, InputEvent, Position};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, TextDiff};

use super::Workbench;
use crate::editor::EditorPanel;
use crate::shell::{AgentsError, Project};
use crate::ui::{button, icon_button, segment, segmented, Side as TipSide, Tipped as _, Variant};

actions!(diff, [NextChange, PrevChange]);

/// F7 and Maj+F7 (`nextChange`, `prevChange`) in a diff.
pub fn bind_keys(cx: &mut App) {
    // F7 / Maj+F7 come with the shortcuts (`keymap::bind`).
    let _ = cx;
}

/// One side of a diff (the core's `DiffSide`). `Rev`: `HEAD`, `INDEX`, `:1` / `:2` / `:3` (a conflict's base, ours,
/// theirs) or a commit, `path` from the repository root (`/`); `Worktree`: the file as the editor has it; `File`: any file;
/// `Text`: given text (the clipboard); `Agent`: what session `session` proposes for `rel` (`/` from the project root),
/// the user's text with the blocks left to review applied (`path`: the file in the session's copy, shown for a whole-file
/// proposal).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DiffSide {
    Rev { rev: String, path: String },
    Worktree { path: PathBuf },
    File { path: PathBuf },
    Text { label: String, text: String },
    Agent { session: String, rel: String, path: PathBuf },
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
            Self::File { path } | Self::Agent { path, .. } => base_name(&path.to_string_lossy()),
            Self::Text { label, .. } => label.clone(),
        }
    }

    fn name(&self) -> Option<String> {
        match self {
            Self::Rev { path, .. } => Some(base_name(path)),
            Self::Worktree { path } | Self::File { path } | Self::Agent { path, .. } => Some(base_name(&path.to_string_lossy())),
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
    Accept,
    Reject,
}

/// `diffActions`: index ↔ working copy stages (the file, or a block) and discards a block; HEAD ↔ index unstages; any
/// version ↔ the working copy discards a block; the working copy ↔ an agent's proposal accepts or rejects one.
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
        None if matches!((l, r), (DiffSide::Worktree { .. }, DiffSide::Agent { .. })) => &[BlockAction::Reject, BlockAction::Accept],
        None if !matches!(l, DiffSide::Text { .. }) && matches!(r, DiffSide::Worktree { .. }) => &[BlockAction::Discard],
        None => &[],
    }
}

impl BlockAction {
    /// `conflict`: the user changed the agent's block too.
    fn label(self, conflict: bool) -> SharedString {
        match self {
            Self::Discard => tr!("diffPanel.discard_hunk"),
            Self::Stage => tr!("diffPanel.stage_hunk"),
            Self::Unstage => tr!("diffPanel.unstage_hunk"),
            Self::Accept if conflict => tr!("diffPanel.take_the_agent_s"),
            Self::Accept => tr!("diffPanel.accept_hunk"),
            Self::Reject if conflict => tr!("diffPanel.keep_mine"),
            Self::Reject => tr!("diffPanel.reject_hunk"),
        }
        .into()
    }

    /// Left of the footer, without a frame: what drops a change.
    fn quiet(self) -> bool {
        matches!(self, Self::Discard | Self::Reject)
    }
}

/// The core's block a diff block shows (`hunkAt`): the user's lines `a`, an exact match first, else the block they
/// overlap or touch (an insertion has no lines of its own).
fn hunk_at<'a>(hunks: &'a [Hunk], a: &Range<usize>) -> Option<&'a Hunk> {
    hunks.iter().find(|h| h.user_range == *a).or_else(|| hunks.iter().find(|h| h.user_range.start <= a.end && a.start <= h.user_range.end))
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
        // Two blocks that touch are one.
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
    if end < out.len()
        && let Some(last) = taken.last_mut().filter(|l| !l.ends_with('\n')) {
            last.push_str(if base.contains("\r\n") { "\r\n" } else { "\n" });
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

/// A side as read: its content and, for a working copy opened as a document, the document and whether it is modified.
type Read = Option<(Content, Option<(DocId, bool)>)>;

/// The editors of the diff: the left side, the right side, and the unified view (read-only, the right side's lines with
/// the left side's removed ones between them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    A,
    B,
    U,
}

/// What a pane shows besides its text: its changed lines, tinted
/// red (`true`) or green, the blank rows facing the lines only the other side has, and the cursor's line, painted here
/// so that a changed line keeps its tint under the cursor (the diff theme's rule wins over `.cm-activeLine`).
/// Lines kept on each side of a block when the unchanged lines between blocks are folded.
const CONTEXT: usize = 3;

/// A fold of unchanged lines (`collapseUnchanged`): on each side, the line it hangs on and the line it ends on (both
/// stay shown, the lines between are hidden).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fold {
    a: (usize, usize),
    b: (usize, usize),
}

impl Fold {
    fn hidden(&self) -> usize {
        self.a.1 - self.a.0 - 1
    }

    fn side(&self, i: usize) -> (usize, usize) {
        if i == 0 { self.a } else { self.b }
    }
}

/// The folds of a side-by-side view: each run of rows both sides share, keeping `CONTEXT` lines at each end, when it
/// hides at least 3 lines.
fn unchanged_folds(rows: &[Row]) -> Vec<Fold> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let same = |r: &Row| !r.changed && r.a.is_some() && r.b.is_some();
        if !same(&rows[i]) {
            i += 1;
            continue;
        }
        let first = i;
        while i < rows.len() && same(&rows[i]) {
            i += 1;
        }
        let (start, end) = (&rows[first], &rows[i - 1]);
        let (a0, b0, a1, b1) = (start.a.unwrap_or(0), start.b.unwrap_or(0), end.a.unwrap_or(0), end.b.unwrap_or(0));
        if a1 + 1 >= a0 + 2 * CONTEXT + 3 {
            out.push(Fold { a: (a0 + CONTEXT - 1, a1 + 1 - CONTEXT), b: (b0 + CONTEXT - 1, b1 + 1 - CONTEXT) });
        }
    }
    out
}

/// « ⋯ N lignes inchangées » after a folded line: a click opens it on both sides.
#[derive(IntoElement)]
struct FoldMark {
    hidden: usize,
    open: Rc<dyn Fn(&mut App)>,
}

impl RenderOnce for FoldMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let open = self.open;
        div()
            .ml_3()
            .px_2()
            .rounded(px(6.))
            .bg(theme.foreground.opacity(0.06))
            .hover(|s| s.bg(theme.list_hover))
            .text_size(px(11.5))
            .text_color(theme.muted_foreground)
            .child(format!("⋯ {}", absinthe_i18n::trn!("diffPanel.unchanged_lines_one", "diffPanel.unchanged_lines_other", self.hidden)))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| open(cx))
    }
}

#[derive(Default)]
struct Look {
    tints: RefCell<Vec<(usize, bool)>>,
    pads: RefCell<Vec<Spacer>>,
    active: Cell<Option<usize>>,
}

impl LineDecorationProvider for Look {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let tints = self.tints.borrow();
        let first = tints.partition_point(|(l, _)| *l < rows.start);
        let (red, green) = (cx.theme().danger.opacity(0.1), cx.theme().primary.opacity(0.1));
        let mut out: Vec<LineDecoration> = tints[first..].iter().take_while(|(l, _)| *l < rows.end).map(|&(l, r)| LineDecoration::new(l).with_background(if r { red } else { green })).collect();
        let active = self.active.get().filter(|l| rows.contains(l) && tints.binary_search_by_key(l, |(t, _)| *t).is_err());
        if let (Some(l), Some(color)) = (active, cx.theme().highlight_theme.style.editor_active_line) {
            out.push(LineDecoration::new(l).with_background(color));
        }
        out
    }
}

impl SpacerProvider for Look {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        self.pads.borrow().iter().filter(|s| lines.contains(&s.line())).cloned().collect()
    }
}

struct Panes {
    a: Entity<EditorState>,
    b: Entity<EditorState>,
    u: Entity<EditorState>,
    looks: [Rc<Look>; 3],
    /// The changed text inside the paired lines of `a` and `b`.
    marks: [TextDecorationCollection; 2],
    /// The unified view's line numbers: the right side's, none on a removed line.
    numbers: Rc<[u32]>,
    _subs: Vec<Subscription>,
}

impl Panes {
    fn get(&self, pane: Pane) -> &Entity<EditorState> {
        match pane {
            Pane::A => &self.a,
            Pane::B => &self.b,
            Pane::U => &self.u,
        }
    }
}

/// A working copy bound to its core document: typed text reaches the document, Ctrl+S
/// writes it.
struct Bound {
    doc: DocId,
    path: PathBuf,
    dirty: bool,
    /// The text reaches the document once typing pauses (as `EditorPanel` does).
    syncing: Option<Task<()>>,
    /// The pending automatic save (no editor tab open).
    autosave: Option<Task<()>>,
    /// The file's editor tab, while one is open: it holds the document's text and saves it; both show the same text.
    editor: Option<(WeakEntity<EditorPanel>, Subscription)>,
}

impl Bound {
    fn editor(&self) -> Option<Entity<EditorPanel>> {
        self.editor.as_ref().and_then(|(e, _)| e.upgrade())
    }
}

fn pane_of(side: usize) -> Pane {
    if side == 0 { Pane::A } else { Pane::B }
}

pub struct DiffPanel {
    wb: WeakEntity<Workbench>,
    window: AnyWindowHandle,
    left: DiffSide,
    right: DiffSide,
    mode: Mode,
    project: Option<Project>,
    contents: Option<(Content, Content)>,
    view: Option<Arc<Computed>>,
    error: Option<String>,
    panes: Option<Panes>,
    /// The left and right sides when they are working copies opened as documents (editable).
    bound: [Option<Bound>; 2],
    /// The pane last focused: the current block is the one under its cursor (`atCursor`).
    last: Pane,
    /// The current block as last drawn: the footer is redrawn when the cursor leaves it.
    shown: Option<usize>,
    computing: Option<Task<()>>,
    focus: FocusHandle,
    /// The panel's width at the last frame: narrow, the header folds.
    width: Rc<Cell<Pixels>>,
    /// An agent's diff: the session's proposal for the file, as last read (`None`: nothing left to review).
    // shortcut: read again when the diff loads (opened, a block accepted or rejected, the file changed on disk), not as
    // the user types here or the agent writes more; follow the document and `AgentEvent::Changes` if that confuses.
    // Acting on a stale block is safe: the core plans by id on the text now and refuses a conflict.
    review: Option<FileProposal>,
    /// The last block accepted here, while « Annuler l'acceptation » can put back what it replaced (`plan_undo`).
    accepted: Option<ApplyPlan>,
    /// The unchanged lines folded on both sides (`unchanged_folds`), and those the user opened (by the right side's line).
    folds: Rc<RefCell<Vec<Fold>>>,
    opened: HashSet<usize>,
    /// A block accepted or rejected: the block shown next, once the blocks are read again (the next one takes its place).
    then_go: Option<usize>,
}

impl EventEmitter<PanelEvent> for DiffPanel {}

/// The one change turning `old` into `new` (`narrowed`): their common start and end kept, as byte ranges of each.
fn narrowed(old: &str, new: &str) -> Option<(Range<usize>, Range<usize>)> {
    if old == new {
        return None;
    }
    let mut start = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) {
        start -= 1;
    }
    let max = old.len().min(new.len()) - start;
    let mut end = old.bytes().rev().zip(new.bytes().rev()).take(max).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - end) {
        end -= 1;
    }
    Some((start..old.len() - end, start..new.len() - end))
}

/// `text` put in the editor as the one edit `narrowed` gives (Ctrl+Z undoes it), the selection kept where it was.
pub(crate) fn put(state: &Entity<EditorState>, text: &str, window: &mut Window, cx: &mut App) {
    state.update(cx, |s, cx| {
        let old = s.value();
        let Some((r, n)) = narrowed(&old, text) else { return };
        let sel = s.selected_range();
        let moved = |o: usize| if o <= r.start { o } else if o >= r.end { o - r.end + n.end } else { n.end };
        s.set_selected_range(r.clone(), cx);
        s.replace(text[n.clone()].to_string(), window, cx);
        s.set_selected_range(moved(sel.start)..moved(sel.end), cx);
    });
}

/// The blank rows a side needs to stay level with the other one, from its line on each row of the side-by-side view:
/// for each run of rows it has no line on, `(line, rows, above)`, below its line before the run, or above its first
/// line when the run comes first.
fn pads(lines: impl Iterator<Item = Option<usize>>) -> Vec<(usize, usize, bool)> {
    let (mut out, mut last, mut run) = (Vec::new(), None, 0);
    for line in lines {
        match line {
            None => run += 1,
            Some(l) => {
                if run > 0 {
                    out.push(last.map_or((l, run, true), |p| (p, run, false)));
                    run = 0;
                }
                last = Some(l);
            }
        }
    }
    if run > 0 {
        out.push(last.map_or((0, run, true), |p| (p, run, false)));
    }
    out
}

impl DiffPanel {
    pub fn new(wb: WeakEntity<Workbench>, left: DiffSide, right: DiffSide, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The workbench may be making this panel (or restoring it): read it after.
        let me = cx.weak_entity();
        cx.defer(move |cx| drop(me.update(cx, |p, cx| p.load(cx))));
        Self {
            wb,
            window: window.window_handle(),
            left,
            right,
            mode: Mode::Split,
            project: None,
            contents: None,
            view: None,
            error: None,
            panes: None,
            bound: [None, None],
            last: Pane::B,
            shown: None,
            computing: None,
            focus: cx.focus_handle(),
            width: Rc::new(Cell::new(px(1000.))),
            review: None,
            accepted: None,
            then_go: None,
            folds: Rc::default(),
            opened: HashSet::new(),
        }
    }

    pub fn sides(&self) -> (&DiffSide, &DiffSide) {
        (&self.left, &self.right)
    }

    /// Reads the sides again (a revision that moves: HEAD, the index); a working copy, once bound, is its document's.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(wb) = self.wb.upgrade() else { return };
        let project = wb.read(cx).project.clone();
        self.project = Some(project.clone());
        let mut reads: Vec<Task<Result<Read, String>>> = Vec::new();
        for (i, side) in [self.left.clone(), self.right.clone()].into_iter().enumerate() {
            if self.bound[i].is_some() {
                reads.push(Task::ready(Ok(None)));
                continue;
            }
            reads.push(match side {
                DiffSide::Rev { rev, path } => {
                    let at = project.git_file_at(rev, path);
                    cx.background_spawn(async move { at.await.map(|b| Some((b.map_or_else(|| content(Vec::new(), false), |b| content(b, true)), None))) })
                }
                DiffSide::Worktree { path } => {
                    // What is typed in the file's editor reaches the document first: both show the same text.
                    if let Some(editor) = wb.read(cx).editor_of(&path) {
                        editor.update(cx, |e, cx| e.sync_now(cx));
                    }
                    let opening = project.open_doc(path.clone());
                    cx.background_spawn(async move {
                        Ok(Some(match opening.await {
                            Some(Ok(s)) => (content(s.text.into_bytes(), true), Some((s.id, s.dirty))),
                            // Not text, or gone from the disk: shown read-only (`diff_kind`).
                            _ => (std::fs::read(&path).map_or_else(|_| content(Vec::new(), false), |b| content(b, true)), None),
                        }))
                    })
                }
                DiffSide::File { path } | DiffSide::Agent { path, .. } => cx.background_spawn(async move { std::fs::read(&path).map(|b| Some((content(b, true), None))).map_err(|e| e.to_string()) }),
                DiffSide::Text { text, .. } => Task::ready(Ok(Some((content(text.into_bytes(), true), None)))),
            });
        }
        let r = reads.pop().expect("two sides");
        let l = reads.pop().expect("two sides");
        let review = self.session().map(|(session, rel)| project.proposal_file(session, rel));
        cx.spawn(async move |this, cx| {
            let (l, r) = (l.await, r.await);
            let review = match review {
                Some(r) => r.await.ok().flatten(),
                None => None,
            };
            let Ok(window) = this.read_with(cx, |p, _| p.window) else { return };
            cx.update_window(window, |_, window, cx| {
                drop(this.update(cx, |p, cx| {
                    p.review = review;
                    p.loaded(l, r, window, cx);
                }))
            })
            .ok();
        })
        .detach();
    }

    fn loaded(&mut self, l: Result<Read, String>, r: Result<Read, String>, window: &mut Window, cx: &mut Context<Self>) {
        let (l, r) = match (l, r) {
            (Ok(l), Ok(r)) => (l, r),
            (Err(e), _) | (_, Err(e)) => {
                self.error = Some(e);
                return cx.notify();
            }
        };
        self.error = None;
        let mut kept = self.contents.take().map(|(a, b)| [Some(a), Some(b)]).unwrap_or_default();
        let mut next = Vec::new();
        let mut fresh = [None, None];
        for (i, read) in [l, r].into_iter().enumerate() {
            match read {
                Some((c, doc)) => {
                    if let (Some((id, dirty)), DiffSide::Worktree { path }) = (doc, if i == 0 { &self.left } else { &self.right }) {
                        self.bound[i] = Some(Bound { doc: id, path: path.clone(), dirty, syncing: None, autosave: None, editor: None });
                    }
                    // A bound side is the document's text as is; the others in the editor's line breaks.
                    fresh[i] = Some(if self.bound[i].is_some() { c.raw.clone() } else { c.raw.replace("\r\n", "\n") });
                    next.push(c);
                }
                None => next.push(kept[i].take().unwrap_or_else(|| content(Vec::new(), false))),
            }
        }
        let mut right = next.pop().expect("two sides");
        let left = next.pop().expect("two sides");
        if let Some(text) = self.proposed(&left, cx) {
            fresh[1] = Some(text.clone());
            right = content(text.into_bytes(), true);
        }
        let binary = left.binary || right.binary;
        let sizes = [left.raw.len(), right.raw.len()];
        self.contents = Some((left, right));
        if binary {
            self.panes = None;
            self.view = None;
            return cx.notify();
        }
        match &self.panes {
            None => {
                let [a, b] = fresh.map(Option::unwrap_or_default);
                self.make_panes(a, b, sizes, window, cx);
            }
            Some(p) => {
                for (i, text) in fresh.into_iter().enumerate() {
                    if let Some(text) = text {
                        put(p.get(pane_of(i)), &text, window, cx);
                    }
                }
            }
        }
        self.recompute(window, cx);
    }

    fn make_panes(&mut self, a: String, b: String, sizes: [usize; 2], window: &mut Window, cx: &mut Context<Self>) {
        let lang = |side: &DiffSide, size: usize| side.name().map_or("text", |n| crate::editor::language_of(Path::new(&n), size as u64));
        let (la, lb) = (lang(&self.left, sizes[0]), lang(&self.right, sizes[1]));
        let mut editor = |lang: &'static str, text: String, cx: &mut Context<Self>| {
            let state = cx.new(|cx| crate::editor::code_state(lang, window, cx));
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            state
        };
        let (a, b, u) = (editor(la, a, cx), editor(lb, b, cx), editor(lb, String::new(), cx));
        // Each editor opens with its cursor on its first line.
        let look = || Rc::new(Look { active: Cell::new(Some(0)), ..Default::default() });
        let looks = [look(), look(), look()];
        for (state, look) in [&a, &b, &u].into_iter().zip(&looks) {
            state.update(cx, |s, cx| {
                s.create_line_decorations_collection(look.clone(), cx);
                s.set_spacer_provider(Some(look.clone()), cx);
            });
        }
        // The unchanged lines fold on both sides at once (the unified view keeps them).
        // shortcut: the unified view is not folded; fold it when its rows map back to the sides' folds.
        for (i, state) in [&a, &b].into_iter().enumerate() {
            let (folds, me) = (self.folds.clone(), cx.weak_entity());
            let mark: gpui_kit::base::input::FoldPlaceholderRenderer = Rc::new(move |line| {
                let hidden = folds.borrow().iter().find(|f| f.side(i).0 == line).map_or(0, Fold::hidden);
                let me = me.clone();
                FoldMark { hidden, open: Rc::new(move |cx| drop(me.update(cx, |p, cx| p.open_fold(i, line, cx)))) }.into_any_element()
            });
            state.update(cx, |s, cx| {
                s.set_folding(true, window, cx);
                s.set_fold_placeholder_renderer(Some(mark), cx);
            });
        }
        // Both sides scroll on the right side's bar (`MergeView` has one): the left side keeps its sideways one only.
        a.update(cx, |s, _| s.set_scrollbar_renderer(Some(Rc::new(|bar, _, _| gpui_kit::component::scroll::Scrollbar::horizontal(&bar).into_any_element()))));
        let marks = [a.update(cx, |s, cx| s.create_decorations_collection(Vec::new(), cx)), b.update(cx, |s, cx| s.create_decorations_collection(Vec::new(), cx))];
        let mut subs = Vec::new();
        for (pane, state) in [(Pane::A, &a), (Pane::B, &b), (Pane::U, &u)] {
            subs.push(cx.subscribe_in(state, window, move |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.changed(pane, window, cx),
                InputEvent::Focus => {
                    this.last = pane;
                    this.refresh_current(cx);
                }
                _ => {}
            }));
            subs.push(cx.observe(state, move |this, _, cx| this.follow(pane, cx)));
        }
        self.panes = Some(Panes { a, b, u, looks, marks, numbers: Rc::from(Vec::new()), _subs: subs });
    }

    /// The blocks again, after either side changed.
    fn recompute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.panes else { return };
        let (a, b) = (p.a.read(cx).value().to_string(), p.b.read(cx).value().to_string());
        let accepted = self.accepted.clone();
        self.computing = Some(cx.spawn_in(window, async move |this, cx| {
            let (gone, view) = cx.background_spawn(async move { (accepted.filter(|p| plan_undo(p, &a).is_none()), compute(a, b)) }).await;
            this.update_in(cx, |this, window, cx| {
                // The accepted block changed since: nothing to undo (unless another was accepted meanwhile).
                if gone.is_some() && this.accepted == gone {
                    this.accepted = None;
                }
                this.apply(Arc::new(view), window, cx)
            })
            .ok();
        }));
    }

    /// The panes drawn after `view`: tints, changed text, blank rows; the unified view's text.
    fn apply(&mut self, view: Arc<Computed>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.panes else { return };
        let theme = cx.theme();
        let (red, green, spacer) = (theme.danger, theme.primary, theme.foreground.opacity(0.03));
        let mark = |c: Hsla| HighlightStyle { background_color: Some(c), ..Default::default() };
        let (mut tints, mut marks): ([Vec<(usize, bool)>; 2], [Vec<TextDecoration>; 2]) = Default::default();
        for r in view.rows.iter().filter(|r| r.changed) {
            if let Some(x) = r.a {
                tints[0].push((x, true));
                let s = view.a.lines[x].start;
                marks[0].extend(r.marks.0.iter().map(|m| TextDecoration::new(s + m.start..s + m.end, mark(red.opacity(0.28)))));
            }
            if let Some(y) = r.b {
                tints[1].push((y, false));
                let s = view.b.lines[y].start;
                marks[1].extend(r.marks.1.iter().map(|m| TextDecoration::new(s + m.start..s + m.end, mark(green.opacity(0.26)))));
            }
        }
        let spacers = |lines: Vec<(usize, usize, bool)>| -> Vec<Spacer> { lines.into_iter().map(|(l, n, above)| if above { Spacer::above(l, n) } else { Spacer::below(l, n) }.with_background(spacer)).collect() };
        let pads = [spacers(pads(view.rows.iter().map(|r| r.a))), spacers(pads(view.rows.iter().map(|r| r.b)))];
        for (i, ((tints, marks), pads)) in tints.into_iter().zip(marks).zip(pads).enumerate() {
            *p.looks[i].tints.borrow_mut() = tints;
            *p.looks[i].pads.borrow_mut() = pads;
            p.marks[i].set(marks, cx);
            p.get(pane_of(i)).update(cx, |s, cx| s.refresh_spacers(cx));
        }
        *self.folds.borrow_mut() = unchanged_folds(&view.rows);
        self.keep_folds(cx);
        let first = self.view.is_none();
        self.view = Some(view);
        if self.mode == Mode::Unified {
            self.fill_unified(window, cx);
        }
        let blocks = self.view.as_ref().map_or(0, |v| v.blocks.len());
        if first {
            // Opens on the first block (jet-01: the block bar acts on it).
            self.reveal(0, 3, window, cx);
        } else if let Some(n) = self.then_go.take().filter(|_| blocks > 0) {
            self.go(n.min(blocks - 1), false, window, cx);
        }
        self.refresh_current(cx);
        cx.notify();
    }

    /// The unified view (`unifiedMergeView`): the right side's lines, the left side's removed ones above the lines that
    /// replace them.
    fn fill_unified(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(p)) = (self.view.clone(), self.panes.as_mut()) else { return };
        let (mut text, mut numbers, mut tints) = (String::new(), Vec::with_capacity(view.urows.len()), Vec::new());
        for (row, u) in view.urows.iter().enumerate() {
            let (side, line, number, tint) = match *u {
                URow::Same(i) => (&view.b, i, i + 1, None),
                URow::Removed(i) => (&view.a, i, 0, Some(true)),
                URow::Added(i) => (&view.b, i, i + 1, Some(false)),
            };
            if row > 0 {
                text.push('\n');
            }
            text.push_str(side.line(line));
            numbers.push(number as u32);
            tints.extend(tint.map(|t| (row, t)));
        }
        *p.looks[2].tints.borrow_mut() = tints;
        p.numbers = numbers.into();
        let u = p.u.clone();
        put(&u, &text, window, cx);
        u.update(cx, |_, cx| cx.notify());
    }

    /// A pane's text changed: the blocks again, and a working copy's text to its document (or to its editor tab).
    fn changed(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let i = match pane {
            Pane::A => 0,
            Pane::B => 1,
            Pane::U => return,
        };
        self.recompute(window, cx);
        let (Some(p), Some(bound)) = (&self.panes, self.bound[i].as_mut()) else { return };
        let text = p.get(pane).read(cx).value();
        if let Some(editor) = bound.editor() {
            let state = editor.read(cx).state().clone();
            if state.read(cx).value() != text {
                put(&state, &text, window, cx);
            }
            return;
        }
        bound.syncing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            this.update(cx, |this, cx| this.sync_now(i, cx)).ok();
        }));
        cx.notify();
    }

    /// The side's text given to its document now; whether it differs from the file.
    fn sync_now(&mut self, i: usize, cx: &mut Context<Self>) {
        let (Some(bound), Some(project), Some(p)) = (self.bound[i].as_mut(), &self.project, &self.panes) else { return };
        bound.syncing = None;
        bound.dirty = project.set_text(bound.doc, &p.get(pane_of(i)).read(cx).value());
        // With an editor tab open, the tab saves.
        bound.autosave = (bound.dirty && bound.editor().is_none()).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(crate::editor::AUTOSAVE_AFTER).await;
                this.update(cx, |this, cx| this.save(i, cx).detach()).ok();
            })
        });
        cx.notify();
    }

    /// The working copies' typed text given to their documents now (before their files are read again).
    pub(crate) fn sync_bound(&mut self, cx: &mut Context<Self>) {
        for i in 0..2 {
            if self.bound[i].as_ref().is_some_and(|b| b.syncing.is_some()) {
                self.sync_now(i, cx);
            }
        }
    }

    /// Files changed on disk, their documents told (`Project::disk_changes`): a working copy without its editor tab
    /// shows the text reloaded there (with one, it follows the tab).
    pub(crate) fn from_disk(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let (Some(p), Some(project)) = (&self.panes, &self.project) else { return };
        for (i, bound) in self.bound.iter_mut().enumerate() {
            let Some(bound) = bound.as_mut().filter(|b| b.editor().is_none() && b.syncing.is_none() && paths.contains(&b.path)) else { continue };
            let Some(snap) = project.doc_snapshot(bound.doc) else { continue };
            if !snap.dirty && !snap.conflict {
                put(p.get(pane_of(i)), &snap.text, window, cx);
            }
            bound.dirty = snap.dirty;
        }
        // An agent's proposal is compared to the user's file: read again (a block may now be a conflict), its card too.
        if let Some((session, _)) = self.session().filter(|_| self.bound[0].as_ref().is_some_and(|b| paths.contains(&b.path))) {
            self.reviewed(session, cx);
        }
        cx.notify();
    }

    /// A working copy follows the file's editor tab while one is open (opened before or after the diff); closed, the
    /// side holds the document again.
    fn link_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(wb), Some(p)) = (self.wb.upgrade(), &self.panes) else { return };
        for i in 0..2 {
            let Some(bound) = self.bound[i].as_mut() else { continue };
            if bound.editor().is_some() {
                continue;
            }
            let pane = p.get(pane_of(i)).clone();
            let Some(editor) = wb.read(cx).editor_of(&bound.path) else {
                if bound.editor.take().is_some()
                    && let Some(project) = &self.project {
                        bound.dirty = project.set_text(bound.doc, &pane.read(cx).value());
                    }
                continue;
            };
            let state = editor.read(cx).state().clone();
            let (ours, theirs) = (pane.read(cx).value(), state.read(cx).value());
            // Text typed here and not yet in the document goes to the editor; otherwise the editor's text is the latest.
            if ours != theirs {
                if bound.syncing.take().is_some() {
                    put(&state, &ours, window, cx);
                } else {
                    put(&pane, &theirs, window, cx);
                }
            }
            let sub = cx.subscribe_in(&state, window, move |this: &mut Self, state, ev: &InputEvent, window, cx| {
                if !matches!(ev, InputEvent::Change) {
                    return;
                }
                let Some(pane) = this.panes.as_ref().map(|p| p.get(pane_of(i)).clone()) else { return };
                let text = state.read(cx).value();
                if pane.read(cx).value() != text {
                    put(&pane, &text, window, cx);
                }
            });
            bound.editor = Some((editor.downgrade(), sub));
        }
    }

    /// Changes of side `i` not written to the file (its editor tab's when one is open).
    fn side_dirty(&self, i: usize, cx: &App) -> bool {
        let Some(bound) = &self.bound[i] else { return false };
        match bound.editor() {
            Some(editor) => editor.read(cx).unsaved(),
            None => bound.dirty || bound.syncing.is_some(),
        }
    }

    /// The file whose changes only this diff holds (none of its editor tabs is open): closing would lose them.
    pub fn unsaved_name(&self, cx: &App) -> Option<String> {
        (0..2).find(|&i| self.bound[i].as_ref().is_some_and(|b| b.editor().is_none()) && self.side_dirty(i, cx)).and_then(|i| self.bound[i].as_ref()).map(|b| base_name(&b.path.to_string_lossy()))
    }

    /// Writes side `i` to its file (by its editor tab when one is open): whether it went through.
    fn save(&mut self, i: usize, cx: &mut Context<Self>) -> Task<bool> {
        if let Some(editor) = self.bound[i].as_ref().and_then(Bound::editor) {
            return editor.update(cx, |e, cx| e.save_now(cx));
        }
        self.sync_now(i, cx);
        let (Some(bound), Some(project)) = (&self.bound[i], &self.project) else { return Task::ready(true) };
        let saving = project.save(bound.doc);
        cx.spawn(async move |this, cx| {
            let ok = matches!(saving.await, Some(Ok(true)));
            if ok {
                this.update(cx, |this, cx| {
                    if let Some(b) = this.bound[i].as_mut() {
                        b.dirty = false;
                    }
                    cx.notify();
                })
                .ok();
            }
            ok
        })
    }

    /// Ctrl+S: the modified working copies written.
    fn save_all(&mut self, _: &crate::editor::Save, _: &mut Window, cx: &mut Context<Self>) {
        for i in 0..2 {
            if self.side_dirty(i, cx) {
                self.save(i, cx).detach();
            }
        }
    }

    /// The pane the blocks are read from: the unified view, or the side last focused.
    fn pane(&self) -> Pane {
        match (self.mode, self.last) {
            (Mode::Unified, _) => Pane::U,
            (_, Pane::A) => Pane::A,
            _ => Pane::B,
        }
    }

    /// The block's lines in `pane`.
    fn lines_of(b: &Block, pane: Pane) -> Range<usize> {
        match pane {
            Pane::A => b.a.clone(),
            Pane::B => b.b.clone(),
            Pane::U => b.urow..b.urow + b.a.len() + b.b.len(),
        }
    }

    /// The block under the cursor (`atCursor`).
    fn current(&self, cx: &App) -> Option<usize> {
        let (view, p) = (self.view.as_ref()?, self.panes.as_ref()?);
        let pane = self.pane();
        let line = p.get(pane).read(cx).cursor_position().line as usize;
        view.blocks.iter().position(|b| {
            let r = Self::lines_of(b, pane);
            r.contains(&line) || (r.is_empty() && r.start == line)
        })
    }

    fn refresh_current(&mut self, cx: &mut Context<Self>) {
        let now = self.current(cx);
        if now != self.shown {
            self.shown = now;
            cx.notify();
        }
    }

    /// A pane moved: the current block may have changed, and the other side scrolls with it (`MergeView`).
    fn follow(&mut self, from: Pane, cx: &mut Context<Self>) {
        self.refresh_current(cx);
        let Some(p) = &self.panes else { return };
        p.looks[from as usize].active.set(Some(p.get(from).read(cx).cursor_position().line as usize));
        if self.mode != Mode::Split || from == Pane::U {
            return;
        }
        let (src, dst) = if from == Pane::A { (&p.a, &p.b) } else { (&p.b, &p.a) };
        let (y, other) = (src.read(cx).scroll_y_f64(), dst.read(cx).scroll_y_f64());
        if (y - other).abs() > 0.5 {
            dst.update(cx, |d, cx| d.scroll_by_y_f64(y - other, cx));
        }
    }

    /// Block `n` shown: the cursor on its first line, the block in the middle (`goToNextChunk`, `scrollIntoView`).
    fn go(&mut self, n: usize, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(p)) = (self.view.clone(), &self.panes) else { return };
        let Some(b) = view.blocks.get(n) else { return };
        let pane = self.pane();
        let state = p.get(pane).clone();
        // Split, the folds above the block take their hidden rows away.
        let hidden: usize = if self.mode == Mode::Split { self.folds.borrow().iter().filter(|f| f.a.1 <= b.a.start && !self.opened.contains(&f.b.0)).map(Fold::hidden).sum() } else { 0 };
        let row = if self.mode == Mode::Split { b.row - hidden } else { b.urow };
        state.update(cx, |s, cx| {
            let at = s.text().position_to_offset(&Position::new(Self::lines_of(b, pane).start as u32, 0));
            s.set_selected_range(at..at, cx);
        });
        // Rows of 21 px under the 4 px top margin; both sides have the same rows.
        let height = state.read(cx).input_bounds().size.height;
        let y = (px(4. + row as f32 * 21. + 10.5) - height / 2.).max(px(0.));
        let scrolled: &[&Entity<EditorState>] = if self.mode == Mode::Split { &[&p.a, &p.b] } else { &[&p.u] };
        for s in scrolled {
            s.update(cx, |s, cx| s.set_scroll_y_f64(-f64::from(f32::from(y)), cx));
        }
        if focus {
            window.focus(&state.read(cx).focus_handle(cx), cx);
        }
        self.refresh_current(cx);
    }

    /// `go` once the pane is laid out (its height places the block in the middle), within a few frames.
    fn reveal(&mut self, n: usize, tries: u8, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, move |this, window, cx| {
            let laid = this.panes.as_ref().is_some_and(|p| p.get(this.pane()).read(cx).input_bounds().size.height > px(0.));
            if laid || tries == 0 {
                this.go(n, false, window, cx);
            } else {
                this.reveal(n, tries - 1, window, cx);
            }
        });
    }

    /// The folds put back on both sides when the editors' own (their syntax's, read after each change) replaced them; the
    /// ones the user opened stay open.
    fn keep_folds(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.panes else { return };
        let folds = self.folds.borrow();
        for (i, pane) in [Pane::A, Pane::B].into_iter().enumerate() {
            let ranges: Vec<FoldRange> = folds.iter().map(|f| FoldRange::new(f.side(i).0, f.side(i).1)).collect();
            if p.get(pane).read(cx).fold_candidates() == ranges.as_slice() {
                continue;
            }
            let closed: Vec<usize> = folds.iter().filter(|f| !self.opened.contains(&f.b.0)).map(|f| f.side(i).0).collect();
            p.get(pane).update(cx, |s, cx| {
                s.apply_highlighter_fold_candidates(ranges, cx);
                for line in closed {
                    s.set_folded(line, true, cx);
                }
            });
        }
    }

    /// « ⋯ N lignes inchangées » clicked on side `i`: that fold opens on both sides (and stays open as the blocks are read
    /// again).
    fn open_fold(&mut self, i: usize, line: usize, cx: &mut Context<Self>) {
        let Some(fold) = self.folds.borrow().iter().find(|f| f.side(i).0 == line).copied() else { return };
        self.opened.insert(fold.b.0);
        if let Some(p) = &self.panes {
            for (j, pane) in [Pane::A, Pane::B].into_iter().enumerate() {
                p.get(pane).update(cx, |s, cx| _ = s.set_folded(fold.side(j).0, false, cx));
            }
        }
        cx.notify();
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.view.clone() else { return };
        let n = view.blocks.len();
        if n == 0 {
            return;
        }
        let next = match self.current(cx) {
            Some(c) => (c as isize + by).rem_euclid(n as isize) as usize,
            // From the cursor: the next block after it, or the one before it, around the ends.
            None => {
                let pane = self.pane();
                let line = self.panes.as_ref().map_or(0, |p| p.get(pane).read(cx).cursor_position().line as usize);
                let starts = view.blocks.iter().map(|b| Self::lines_of(b, pane).start);
                if by > 0 { starts.clone().position(|s| s > line).unwrap_or(0) } else { starts.clone().rposition(|s| s < line).unwrap_or(n - 1) }
            }
        };
        self.go(next, true, window, cx);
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
        // The file as git reads it from the disk: what is typed here first (not staged if that fails).
        if action != FileAction::Stage || !self.side_dirty(1, cx) {
            return self.run(op, window, cx);
        }
        let saved = self.save(1, cx);
        cx.spawn_in(window, async move |this, cx| {
            if saved.await {
                this.update_in(cx, |this, window, cx| this.run(op, window, cx)).ok();
            }
        })
        .detach();
    }

    /// « Rejeter le bloc » (`discardHunk`): the working copy's block replaced by the other side's, an edit of the
    /// document (Ctrl+Z undoes it, Ctrl+S writes it).
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(cur), Some(p)) = (self.view.clone(), self.current(cx), &self.panes) else { return };
        let (Some(block), Some(_)) = (view.blocks.get(cur), &self.bound[1]) else { return };
        let b = p.b.clone();
        // The blocks are being read again after an edit: they would put back a stale text.
        if b.read(cx).value() != view.b.text.as_str() {
            return;
        }
        put(&b, &splice(&view.b.text, block.b.clone(), &view.a.text, block.a.clone()), window, cx);
        let shown = p.get(self.pane()).read(cx).focus_handle(cx);
        window.focus(&shown, cx);
    }

    fn block(&mut self, action: BlockAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            BlockAction::Discard => self.discard(window, cx),
            BlockAction::Stage | BlockAction::Unstage => self.block_act(window, cx),
            BlockAction::Accept => self.accept(window, cx),
            BlockAction::Reject => self.reject(window, cx),
        }
    }

    /// An agent's diff: its session and the file's path from the project root.
    fn session(&self) -> Option<(String, String)> {
        match &self.right {
            DiffSide::Agent { session, rel, .. } => Some((session.clone(), rel.clone())),
            _ => None,
        }
    }

    /// An agent's right side: the user's text with every block left to review applied, or the left side's text when
    /// none is left. `None`: not an agent's diff, or a whole file (the copy's file is shown).
    fn proposed(&self, left: &Content, cx: &App) -> Option<String> {
        self.session()?;
        match &self.review {
            None => Some(self.panes.as_ref().map_or_else(|| left.raw.clone(), |p| p.a.read(cx).value().to_string())),
            Some(p @ FileProposal::Text { hunks, user, .. }) => {
                let ids: Vec<HunkId> = hunks.iter().map(|h| h.id.clone()).collect();
                plan_take_agent(p, &ids).ok().map(|plan| plan.apply(user))
            }
            Some(_) => None,
        }
    }

    /// The core's block under the cursor, in an agent's diff.
    fn hunk(&self, cx: &App) -> Option<&Hunk> {
        let Some(FileProposal::Text { hunks, .. }) = &self.review else { return None };
        hunk_at(hunks, &self.view.as_ref()?.blocks.get(self.current(cx)?)?.a)
    }

    /// « Accepter le bloc », or for a conflict « Prendre celle de l'agent » once the user saw what it replaces.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((session, rel)), Some(h)) = (self.session(), self.hunk(cx).cloned()) else { return };
        if !h.conflict {
            return self.accept_hunk(session, rel, Some(h.id), false, window, cx);
        }
        use crate::ui::dialog::{self, Answer, Confirm};
        let mine: String = h.user_text.chars().take(400).collect();
        let c = Confirm {
            title: tr!("reviewActions.take_the_agent_s_version").into(),
            body: Some(tr!("reviewActions.you_changed_this_region_since").into()),
            code: Some(if mine.is_empty() { tr!("reviewActions.nothing").into() } else { mine }),
            confirm_label: tr!("diffPanel.take_the_agent_s").into(),
            ..Default::default()
        };
        let asked = dialog::confirm(c, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if asked.await == Ok(Answer::Yes) {
                this.update_in(cx, |this, window, cx| this.accept_hunk(session, rel, Some(h.id), true, window, cx)).ok();
            }
        })
        .detach();
    }

    /// The core's plan for block `id` (`None`: every block but the conflicts, « Tout accepter ») applied to the left side:
    /// an edit of the document (Ctrl+Z undoes it, so does « Annuler l'acceptation » while the text reads the same).
    /// Nothing is changed if the text moved since.
    fn accept_hunk(&mut self, session: String, rel: String, id: Option<HunkId>, take: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else { return };
        // The core plans on the document's text: what was typed reaches it first.
        self.sync_left(cx);
        let accepting = project.proposal_accept(session.clone(), rel.clone(), id.map(|id| vec![id]), take);
        let at = self.current(cx);
        cx.spawn_in(window, async move |this, cx| {
            let plan = match accepting.await {
                Ok(Some(plan)) => plan,
                Ok(None) | Err(AgentsError::AgentConfig(_)) => return,
                // Refused (the user changed the block since: a conflict now): said, and the proposal read again.
                Err(AgentsError::Message(e)) => {
                    return drop(this.update_in(cx, |this, window, cx| {
                        this.load(cx);
                        crate::ui::dialog::fail(e, window, cx)
                    }));
                }
            };
            this.update_in(cx, |this, window, cx| {
                if !this.put_left(&plan.expect, &plan.apply(&plan.expect), window, cx) {
                    return crate::ui::dialog::fail(tr!("actions.changed_meanwhile_not_modified", u = rel.as_str()), window, cx);
                }
                this.accepted = Some(plan);
                this.then_go = at;
                this.reviewed(session, cx);
            })
            .ok();
        })
        .detach();
    }

    /// « Rejeter le bloc » (« Garder la mienne » for a conflict): nothing changes for the user; the block comes back only
    /// if the agent changes it again.
    fn reject(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.hunk(cx).map(|h| h.id.clone()) else { return };
        self.reject_ids(Some(vec![h]), window, cx);
    }

    /// « Tout accepter »: every block of the file but the conflicts (each one is reviewed alone).
    fn accept_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((session, rel)) = self.session() {
            self.accept_hunk(session, rel, None, false, window, cx);
        }
    }

    /// « Tout rejeter »: every block of the file, conflicts included; the user's file does not change.
    fn reject_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reject_ids(None, window, cx);
    }

    /// These blocks of the file (`None`: all) rejected, then the proposal read again.
    fn reject_ids(&mut self, ids: Option<Vec<HunkId>>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((session, rel)), Some(project)) = (self.session(), &self.project) else { return };
        let rejecting = project.proposals_reject(session, vec![rel], ids);
        self.then_go = self.current(cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = rejecting.await;
            this.update_in(cx, |this, window, cx| match done {
                Err(AgentsError::Message(e)) => crate::ui::dialog::fail(e, window, cx),
                _ => this.load(cx),
            })
            .ok();
        })
        .detach();
    }

    /// « Annuler l'acceptation »: the text the last acceptance replaced put back, while that block reads the same.
    // shortcut: only the last acceptance is kept, and moving it (lines typed above) ends it; keep a list that follows
    // the edits (the old interface's margin marks) if undoing older ones is asked for.
    fn undo_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(plan), Some(p), Some((session, _))) = (self.accepted.take(), &self.panes, self.session()) else { return };
        let now = p.a.read(cx).value().to_string();
        if let Some(undo) = plan_undo(&plan, &now)
            && self.put_left(&now, &undo.apply(&now), window, cx)
        {
            self.reviewed(session, cx);
        }
        cx.notify();
    }

    /// What is typed on the left side given to its document (and the file's editor tab) now.
    fn sync_left(&mut self, cx: &mut Context<Self>) {
        match self.bound[0].as_ref().and_then(Bound::editor) {
            Some(editor) => editor.update(cx, |e, cx| e.sync_now(cx)),
            None => self.sync_bound(cx),
        }
    }

    /// The left side's text `expect` replaced by `text`, one edit, and given to its document now (the proposals are read
    /// on it). `false`: the left side no longer reads `expect`.
    fn put_left(&mut self, expect: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(p), Some(bound), Some(project)) = (&self.panes, &self.bound[0], &self.project) else { return false };
        if p.a.read(cx).value() != expect {
            return false;
        }
        put(&p.a, text, window, cx);
        project.set_text(bound.doc, text);
        true
    }

    /// A block accepted or put back: the session's changes said again (its card), then the sides read again.
    fn reviewed(&mut self, session: String, cx: &mut Context<Self>) {
        let Some(project) = &self.project else { return };
        let listing = project.proposals_list(session);
        cx.spawn(async move |this, cx| {
            drop(listing.await);
            this.update(cx, |this, cx| this.load(cx)).ok();
        })
        .detach();
    }

    /// « Indexer le bloc » / « Désindexer le bloc »: the index's new content, written only if the index is still what
    /// the diff shows.
    fn block_act(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(action), Some(path), Some(view), Some((l, r)), Some(cur)) = (file_action(&self.left, &self.right), self.repo_path(), self.view.clone(), self.contents.as_ref(), self.current(cx)) else { return };
        let Some(block) = view.blocks.get(cur).cloned() else { return };
        let (index, content) = match action {
            FileAction::Stage => (l.raw.clone(), splice(&l.raw, block.a.clone(), &view.b.text, block.b.clone())),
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
            DiffSide::Worktree { path } | DiffSide::File { path } | DiffSide::Agent { path, .. } => Some(path.clone()),
            _ => None,
        });
        let Some(wb) = self.wb.upgrade() else { return };
        let path = path.or_else(|| Some(wb.read(cx).git_root.clone()?.join(self.repo_path()?)));
        if let Some(path) = path {
            wb.update(cx, |w, cx| w.open_path(path, window, cx));
        }
    }

    /// Right click in a pane (`onContextMenu`): editing, blocks, the file, the display.
    fn menu(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        use crate::keymap;
        use crate::ui::menu::{self, Entry};
        use gpui_kit::component::input as gi;
        let Some(p) = &self.panes else { return };
        if pane != Pane::U {
            self.last = pane;
        }
        let state = p.get(pane).clone();
        let focus = state.read(cx).focus_handle(cx);
        let selected = !state.read(cx).selected_value().is_empty();
        let editable = match pane {
            Pane::A => self.bound[0].is_some(),
            Pane::B => self.bound[1].is_some(),
            Pane::U => false,
        };
        let act = |a: Box<dyn Action>| {
            let f = focus.clone();
            move |window: &mut Window, cx: &mut App| {
                window.focus(&f, cx);
                f.dispatch_action(a.boxed_clone().as_ref(), window, cx);
            }
        };
        let me = cx.weak_entity();
        let call = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let me = me.clone();
            move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| f(p, window, cx)))
        };
        let none = self.view.as_ref().is_none_or(|v| v.blocks.is_empty());
        // In an agent's diff, a block that is not the agent's (the user's own change) has no action.
        let current = self.current(cx).filter(|_| self.session().is_none() || self.hunk(cx).is_some());
        let conflict = self.hunk(cx).is_some_and(|h| h.conflict);
        let mut items = vec![
            Entry::item(tr!("diffPanel.cut"), act(Box::new(gi::Cut))).icon(IconName::Scissors).shortcut(keymap::label("cut")).disabled(!editable || !selected),
            Entry::item(tr!("diffPanel.copy"), act(Box::new(gi::Copy))).icon(IconName::Copy).shortcut(keymap::label("copy")).disabled(!selected),
            Entry::item(tr!("diffPanel.paste"), act(Box::new(gi::Paste))).icon(IconName::ClipboardPaste).shortcut(keymap::label("paste")).disabled(!editable),
            Entry::item(tr!("diffPanel.select_all"), act(Box::new(gi::SelectAll))).svg("brand/text-select.svg").shortcut(keymap::label("selectAll")),
            Entry::item(tr!("diffPanel.find"), act(Box::new(gi::Search))).icon(IconName::Search).shortcut(keymap::label("find")),
            Entry::Separator,
            Entry::item(tr!("diffPanel.previous_hunk"), call(|p, window, cx| p.step(-1, window, cx))).icon(IconName::ChevronUp).shortcut(keymap::label("prevChange")).disabled(none),
            Entry::item(tr!("diffPanel.next_hunk"), call(|p, window, cx| p.step(1, window, cx))).icon(IconName::ChevronDown).shortcut(keymap::label("nextChange")).disabled(none),
        ];
        for &a in block_actions(&self.left, &self.right) {
            let me = me.clone();
            let entry = Entry::item(a.label(conflict), move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.block(a, window, cx)))).disabled(current.is_none());
            items.push(match a {
                BlockAction::Discard | BlockAction::Reject => entry.icon(IconName::Undo2).danger(),
                BlockAction::Stage | BlockAction::Accept => entry.icon(IconName::Plus),
                BlockAction::Unstage => entry.icon(IconName::Minus),
            });
        }
        if self.session().is_some() {
            items.push(Entry::item(tr!("diffPanel.undo_accept"), call(Self::undo_accept)).icon(IconName::Undo2).disabled(self.accepted.is_none()));
            items.push(Entry::item(tr!("diffPanel.accept_all"), call(Self::accept_all)).icon(IconName::CheckCheck).disabled(none));
            items.push(Entry::item(tr!("diffPanel.reject_all"), call(Self::reject_all)).svg("brand/trash-2.svg").danger().disabled(none));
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
            move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.set_mode(m, window, cx)))
        };
        items.push(Entry::check(tr!("diffPanel.side_by_side"), self.mode == Mode::Split, mode(Mode::Split)));
        items.push(Entry::check(tr!("diffPanel.unified"), self.mode == Mode::Unified, mode(Mode::Unified)));
        menu::show(items, window.mouse_position(), false, window, cx);
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == self.mode {
            return;
        }
        let current = self.current(cx);
        self.mode = mode;
        if mode == Mode::Unified {
            self.fill_unified(window, cx);
        }
        // The new view opens on the block the cursor was in.
        self.reveal(current.unwrap_or(0), 3, window, cx);
        cx.notify();
    }

    /// The panes: 12 px mono on 21 px rows, the line numbers
    /// (12 px before them, 16 after, 44 px at least, the text 6 px further).
    fn editors(&self, p: &Panes, cx: &mut Context<Self>) -> AnyElement {
        let gutter = GutterStyle::default().with_gap(px(22.)).with_line_number_leading(px(12.), px(28.));
        // The sides fold (their fold column takes 18 px): the gap after the numbers gives them back.
        let folding = GutterStyle::default().with_gap(px(4.)).with_line_number_leading(px(12.), px(28.));
        let me = cx.weak_entity();
        let editor = |pane: Pane, readonly: bool, gutter: GutterStyle| {
            let me = me.clone();
            Editor::new(p.get(pane))
                .context_menu(move |empty, window, cx| {
                    if let Some(p) = me.upgrade() {
                        p.update(cx, |p, cx| p.menu(pane, window, cx));
                    }
                    empty
                })
                .appearance(false)
                .no_active_line(true)
                .no_fold_icons(true)
                .readonly(readonly)
                .size_full()
                .text_size(px(12.))
                .line_height(px(21.))
                .gutter_style(gutter)
        };
        // `.cm-content`'s 6 px top margin: the editor has 4.
        let body = div().flex_1().min_h_0().pt(px(2.));
        match self.mode {
            Mode::Split => body
                .flex()
                .child(div().flex_1().min_w_0().h_full().border_r_1().border_color(cx.theme().border).child(editor(Pane::A, self.bound[0].is_none(), folding.clone())))
                .child(div().flex_1().min_w_0().h_full().child(editor(Pane::B, self.bound[1].is_none(), folding)))
                .into_any_element(),
            // shortcut: the unified view is read-only (`unifiedMergeView` edits its new side), editing it would map its rows
            // back onto the working copy; do it when someone asks to edit there.
            Mode::Unified => body.child(editor(Pane::U, true, gutter.with_line_numbers(p.numbers.clone()))).into_any_element(),
        }
    }
}

/// A side's bytes: text (lossy), or binary when a NUL comes early (git's own test).
fn content(bytes: Vec<u8>, exists: bool) -> Content {
    let binary = bytes.iter().take(8000).any(|&b| b == 0);
    let size = bytes.len();
    let raw = if binary { String::new() } else { String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()) };
    Content { raw, binary, size, exists }
}

impl Focusable for DiffPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.panes {
            Some(p) => p.get(self.pane()).read(cx).focus_handle(cx),
            None => self.focus.clone(),
        }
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

    /// The working copy's unsaved dot (the document the tab edits).
    fn dirty(&self, cx: &App) -> bool {
        (0..2).any(|i| self.side_dirty(i, cx))
    }
}

/// `diffTitle`: « index ↔ copie de travail »; the arrow from a symbol font (JetBrains Mono has none).
fn diff_title(l: &DiffSide, r: &DiffSide) -> Div {
    h_flex().gap(px(4.)).child(l.label()).child(div().font_family("Segoe UI Symbol").child("↔")).child(r.label())
}

impl Render for DiffPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.link_editors(window, cx);
        self.keep_folds(cx);
        let theme = cx.theme().clone();
        let t = crate::style::tokens(cx);
        let muted = theme.muted_foreground;
        let name = self.right.name().or_else(|| self.left.name()).unwrap_or_default();
        let kind = crate::style::file_type(&name, &t, muted, theme.primary);
        let binary = self.contents.as_ref().is_some_and(|(l, r)| l.binary || r.binary);
        let blocks = self.view.as_ref().map_or(0, |v| v.blocks.len());
        let current = self.current(cx);
        let action = file_action(&self.left, &self.right);
        let width = self.width.get();
        let arrow = |id: &'static str, name: IconName, label: &'static str, key: &'static str, by: isize, cx: &mut Context<Self>| {
            icon_button(id, name, 28., 16., cx)
                .tip(TipSide::Bottom, label, Some(crate::keymap::label(key)))
                .when(blocks == 0, |b| b.opacity(0.4))
                .when(blocks > 0, |b| b.on_click(cx.listener(move |this, _, window, cx| this.step(by, window, cx))))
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
            .children(kind.map(|(l, c)| crate::style::badge(l, c, 14.)))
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
                    .child(segment("diff-split", tr!("diffPanel.side_by_side"), self.mode == Mode::Split, cx).on_click(cx.listener(|this, _, window, cx| this.set_mode(Mode::Split, window, cx))))
                    .child(segment("diff-unified", tr!("diffPanel.unified"), self.mode == Mode::Unified, cx).on_click(cx.listener(|this, _, window, cx| this.set_mode(Mode::Unified, window, cx)))),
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
            }))
            // An agent's diff: the whole file at once (narrower, from the right-click menu).
            .when(self.session().is_some() && blocks > 0 && width >= px(640.), |s| {
                s.child(button("diff-reject-all", tr!("diffPanel.reject_all"), Variant::Ghost, true, cx).h_7().px(px(10.)).on_click(cx.listener(|this, _, window, cx| this.reject_all(window, cx))))
                    .child(button("diff-accept-all", tr!("diffPanel.accept_all"), Variant::Secondary, true, cx).h_7().px(px(10.)).on_click(cx.listener(|this, _, window, cx| this.accept_all(window, cx))))
            });

        let body: AnyElement = if let Some(e) = &self.error {
            div().px_4().py_2().text_size(px(12.)).text_color(theme.danger).child(e.clone()).into_any_element()
        } else if let (true, Some((l, r))) = (binary, &self.contents) {
            let kio = |c: &Content| if c.exists { tr!("diffPanel.kib", value = (c.size / 1024).max(1)).to_string() } else { "absent".into() };
            div().flex().flex_1().items_center().justify_center().text_size(px(12.5)).text_color(muted).child(format!("{} {} → {}", tr!("diffPanel.binary_file"), kio(l), kio(r))).into_any_element()
        } else if let Some(p) = &self.panes {
            self.editors(p, cx)
        } else {
            div().flex_1().into_any_element()
        };

        let blocks_acts = block_actions(&self.left, &self.right);
        let agent = self.session().is_some();
        let conflict = self.hunk(cx).is_some_and(|h| h.conflict);
        let footer = (!blocks_acts.is_empty() && !binary).then(|| {
            let label = match current {
                _ if blocks == 0 && agent => tr!("diffPanel.nothing_left_to_review").to_string(),
                _ if blocks == 0 => tr!("diffPanel.no_difference").to_string(),
                Some(c) if agent => tr!("diffPanel.hunk_of", value = c + 1, length = blocks, value2 = if conflict { tr!("diffPanel.conflict_mark") } else { "" }).to_string(),
                Some(c) => tr!("diffPanel.hunk_of_2", value = c + 1, length = blocks).to_string(),
                None => absinthe_i18n::trn!("diffPanel.blocks_pick_one", "diffPanel.blocks_pick_other", blocks).to_string(),
            };
            // In an agent's diff, a block that is not the agent's (the user's own change) has no action.
            let (hover, enabled) = (theme.list_hover, current.is_some() && blocks > 0 && (!agent || self.hunk(cx).is_some()));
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
                // Narrow, the label gives way to the buttons.
                .child(div().flex_1().min_w_0().truncate().child(label))
                .when(agent && self.accepted.is_some(), |s| s.child(button("diff-undo-accept", tr!("diffPanel.undo_accept"), Variant::Ghost, true, cx).h_7().px(px(10.)).on_click(cx.listener(|this, _, window, cx| this.undo_accept(window, cx)))))
                // Nothing left to review: no block buttons.
                .children(blocks_acts.iter().copied().find(|a| a.quiet() && (blocks > 0 || !agent)).map(|quiet| {
                    div()
                        .id("diff-discard")
                        .flex()
                        .flex_shrink_0()
                        .h_7()
                        .items_center()
                        .rounded(px(8.))
                        .px(px(10.))
                        .font_weight(FontWeight::MEDIUM)
                        .when(!enabled, |s| s.opacity(0.5))
                        .when(enabled, |s| s.hover(move |s| s.bg(hover).text_color(fg)).on_click(cx.listener(move |this, _, window, cx| this.block(quiet, window, cx))))
                        .child(quiet.label(conflict))
                }))
                .children(blocks_acts.iter().copied().find(|a| !a.quiet() && (blocks > 0 || !agent)).map(|primary| {
                    div()
                        .id("diff-block")
                        .flex()
                        .flex_shrink_0()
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
                        .when(enabled, |s| s.hover(move |s| s.bg(hover)).on_click(cx.listener(move |this, _, window, cx| this.block(primary, window, cx))))
                        .child(primary.label(conflict))
                }))
        });

        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .key_context("DiffPanel")
            .on_action(cx.listener(|this, _: &NextChange, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &PrevChange, window, cx| this.step(-1, window, cx)))
            .on_action(cx.listener(Self::save_all))
            .relative()
            .child({
                // Folds the header when the width crosses one of its steps.
                let (cell, view) = (self.width.clone(), cx.entity().downgrade());
                let step = |w: Pixels| [420., 500., 560., 640.].iter().filter(|&&s| w >= px(s)).count();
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
            .child(header)
            .when(self.view.as_ref().is_some_and(|v| v.a.lines.len().max(v.b.lines.len()) > 50_000), |s| s.child(div().m_2().child(crate::ui::banner(tr!("diffPanel.large_file_over_5_mib"), cx))))
            .child(body)
            .children(footer)
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{compute, hunk_at, narrowed, pads, splice, unchanged_folds, URow};
    use absinthe_agents::proposals::{Hunk, HunkId};

    #[test]
    fn long_unchanged_runs_fold_with_their_context() {
        let a: String = (0..30).map(|i| format!("l{i}\n")).collect();
        // Line 20 changed, one line added after line 2.
        let b = a.replace("l20\n", "L20\n").replace("l2\n", "l2\nnew\n");
        let v = compute(a, b);
        let folds = unchanged_folds(&v.rows);
        // Before the first block (0..=2): too short. Between the blocks (3..=19, 4..=20 on the right): 3..=5 and 17..=19
        // stay. After the last (21..=30, the empty line after the last break included): 21..=23 and 28..=30 stay.
        assert_eq!(folds.iter().map(|f| (f.a, f.b, f.hidden())).collect::<Vec<_>>(), [((5, 17), (6, 18), 11), ((23, 28), (24, 29), 4)]);
    }

    #[test]
    fn a_diff_block_finds_the_core_block_it_shows() {
        let hunk = |id: &str, lines: std::ops::Range<usize>| Hunk { id: HunkId(id.into()), base_range: lines.clone(), user_range: lines, user_text: String::new(), agent_text: String::new(), conflict: false };
        let hunks = [hunk("a", 2..4), hunk("b", 6..6), hunk("c", 6..8)];
        let at = |a: std::ops::Range<usize>| hunk_at(&hunks, &a).map(|h| h.id.0.as_str());
        assert_eq!(at(2..4), Some("a"));
        // The diff split the block: each part is still it.
        assert_eq!(at(3..4), Some("a"));
        // An exact match wins over a block it touches.
        assert_eq!(at(6..8), Some("c"));
        // An insertion is the block it touches.
        assert_eq!(at(4..4), Some("a"));
        // The user's own change, away from the agent's blocks.
        assert_eq!(at(10..11), None);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn blocks_pair_lines_and_stage_one_block() {
        let index = "a\nb\nc\nd\ne\n";
        let work = "a\nB\nc\nd\ne\nf\n";
        let v = compute(index.into(), work.into());
        assert_eq!((v.added, v.removed, v.blocks.len()), (2, 1, 2));
        let first = &v.rows[v.blocks[0].row];
        assert_eq!((first.a, first.b, first.changed), (Some(1), Some(1), true));
        assert_eq!(first.marks, ([0..1].to_vec(), [0..1].to_vec()));
        assert_eq!(v.urows[1..3], [URow::Removed(1), URow::Added(1)]);
        // Staging the first block only: the index gets « B », not « f ».
        assert_eq!(splice(index, v.blocks[0].a.clone(), work, v.blocks[0].b.clone()), "a\nB\nc\nd\ne\n");
        // Unstaging it back from that index.
        assert_eq!(splice("a\nB\nc\nd\ne\n", 1..2, index, 1..2), index);
        // A last line without a break, staged in front of kept lines, gets one.
        assert_eq!(splice("x\ny\n", 0..0, "z", 0..1), "z\nx\ny\n");
    }

    #[test]
    fn sides_are_padded_level_and_edits_narrowed() {
        // Two lines only the right side has, after the left's line 0; one only the left has, before anything else.
        assert_eq!(pads([Some(0), None, None, Some(1)].into_iter()), vec![(0, 2, false)]);
        assert_eq!(pads([None, Some(0), Some(1), None].into_iter()), vec![(0, 1, true), (1, 1, false)]);
        let v = compute("a\nb\n".into(), "a\nx\ny\nb\n".into());
        assert_eq!(pads(v.rows.iter().map(|r| r.a)), vec![(0, 2, false)]);
        assert!(pads(v.rows.iter().map(|r| r.b)).is_empty());
        assert_eq!(narrowed("abc", "abXc"), Some((2..2, 2..3)));
        // Never inside a character: « é » and « è » share their first byte.
        assert_eq!(narrowed("é", "è"), Some((0..2, 0..2)));
        assert_eq!(narrowed("same", "same"), None);
    }
}
