//! « Git » (jet-01 Git, left column): branch and remote, Pull · Push · Stash, the commit message, the
//! changes, stashes and worktrees. The status is the workbench's (read at the start, when the window comes back and after
//! each write); the writes go through `run_op` (confirmed when they lose something).
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use absinthe_git::refs::{Stash, Worktree};
use absinthe_git::status::{Change, Entry as GitEntry, RepoState};
use absinthe_git::write::GitOp;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::diff_panel::DiffSide;
use super::Workbench;
use crate::ui::dialog::{self, Answer, Confirm, Prompt};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, icon_button, Side, Tipped as _, Variant};
use crate::{keymap, style};

/// The subject line git tools show whole (jet-01: the first line past 72 characters is pointed out).
const SUBJECT: usize = 72;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum List {
    Conflicts,
    Staged,
    Unstaged,
    Untracked,
}

/// `groups`: conflicts, staged, unstaged and untracked entries, each sorted by path.
fn groups(entries: &[GitEntry]) -> [Vec<GitEntry>; 4] {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut g: [Vec<GitEntry>; 4] = Default::default();
    for e in sorted {
        if e.conflict.is_some() {
            g[0].push(e);
        } else if e.worktree == Change::Untracked {
            g[3].push(e);
        } else {
            if e.index != Change::None {
                g[1].push(e.clone());
            }
            if e.worktree != Change::None {
                g[2].push(e);
            }
        }
    }
    g
}

fn letter(c: Change) -> &'static str {
    match c {
        Change::None => "",
        Change::Added => "A",
        Change::Modified => "M",
        Change::Deleted => "D",
        Change::Renamed => "R",
        Change::Copied => "C",
        Change::TypeChanged => "T",
        Change::Untracked => "U",
    }
}

/// `crates/core/src/lib.rs` → (`lib.rs`, `crates/core/src`).
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').map_or((path, ""), |(dir, name)| (name, dir))
}

pub struct GitPanel {
    wb: WeakEntity<Workbench>,
    me: WeakEntity<Self>,
    message: Entity<TextareaState>,
    amend: bool,
    /// « Commiter quand même » despite the project's errors.
    forced: bool,
    selected: Option<(List, String)>,
    folded: HashSet<&'static str>,
    stashes: Vec<Stash>,
    worktrees: Vec<Worktree>,
    /// What the lists were read for (stash count, branch, writes done): read again when it changes.
    read_for: Option<(u32, Option<String>, usize)>,
    pub shown: bool,
    /// MinGit is being installed (« Installer Git pour AbsintheIDE »).
    installing: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for GitPanel {}

impl GitPanel {
    pub fn new(wb: WeakEntity<Workbench>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 3).placeholder(tr!("commitBox.message_to_commit", value = keymap::label("commit"))));
        let mut subscriptions = vec![cx.subscribe_in(&message, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { secondary: true, .. } => this.commit(false, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        if let Some(w) = wb.upgrade() {
            subscriptions.push(cx.observe(&w, |this, _, cx| {
                this.read_lists(cx);
                cx.notify();
            }));
        }
        let this = Self { wb, me: cx.weak_entity(), message, amend: false, forced: false, selected: None, folded: HashSet::new(), stashes: Vec::new(), worktrees: Vec::new(), read_for: None, shown: false, installing: false, focus: cx.focus_handle(), scroll: ScrollHandle::new(), _subscriptions: subscriptions };
        // The workbench is being updated while it makes the panel (`show_git`, a layout restored): read after.
        let me = cx.weak_entity();
        cx.defer(move |cx| drop(me.update(cx, |this, cx| this.read_lists(cx))));
        this
    }

    /// « Utiliser comme message du commit »: an agent's answer in the field (nothing is committed).
    pub fn set_message(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.message.update(cx, |m, cx| m.set_value(text, window, cx));
    }

    /// Stashes and worktrees, read again when the stash count, the branch or a write changes them.
    fn read_lists(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        let w = w.read(cx);
        let Some(status) = &w.git else { return };
        let key = (status.stash_count, status.branch.clone(), w.git_done);
        if self.read_for.as_ref() == Some(&key) {
            return;
        }
        self.read_for = Some(key);
        let reading = w.project.git_lists();
        cx.spawn(async move |this, cx| {
            let (stashes, worktrees) = reading.await;
            this.update(cx, |this, cx| {
                this.stashes = stashes;
                this.worktrees = worktrees;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn commit(&mut self, push: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        let message = self.message.read(cx).value().to_string();
        let (staged, busy, errors, lease) = {
            let w = w.read(cx);
            let staged = w.git.as_ref().map_or(0, |s| groups(&s.entries)[1].len());
            (staged, w.git_running > 0, w.counts.0, w.project.shell().store.load_settings().git_force_with_lease)
        };
        if message.trim().is_empty() || (staged == 0 && !self.amend) || busy || (errors > 0 && !self.forced) {
            return;
        }
        let amend = self.amend;
        let panel = cx.weak_entity();
        w.update(cx, |w, cx| {
            w.run_op_then(GitOp::Commit { message, amend, sign_off: false }, window, cx, move |w, ok, window, cx| {
                if !ok {
                    return;
                }
                panel
                    .update(cx, |p, cx| {
                        p.message.update(cx, |m, cx| m.set_value("", window, cx));
                        p.amend = false;
                        p.forced = false;
                    })
                    .ok();
                // An amended commit already pushed replaces the remote one: only with --force-with-lease, confirmed.
                if push {
                    w.run_op(GitOp::Push { remote: None, set_upstream: false, force_with_lease: amend || lease }, window, cx);
                }
            })
        });
    }

    fn new_branch(&self, window: &mut Window, cx: &mut App) {
        let prompt = Prompt { title: tr!("gitPanel.new_branch").into(), label: Some(tr!("gitPanel.name").into()), confirm_label: tr!("gitPanel.create_and_switch").into(), ..Default::default() };
        let answer = dialog::prompt(prompt, window, cx);
        let wb = self.wb.clone();
        window
            .spawn(cx, async move |cx| {
                if let Ok(Some(name)) = answer.await {
                    wb.update_in(cx, |w, window, cx| w.run_op(GitOp::Checkout { target: "HEAD".into(), create: Some(name) }, window, cx)).ok();
                }
            })
            .detach();
    }

    /// « Mettre à la corbeille » of untracked files (they cannot be got back from Git), confirmed.
    fn trash_untracked(&self, root: &Path, paths: Vec<String>, window: &mut Window, cx: &mut App) {
        let title = match paths.as_slice() {
            [one] => tr!("changesList.move_to_the_trash", value = one.as_str()),
            _ => tr!("changesList.move_untracked_files_to_the", length = paths.len()),
        };
        let asked = dialog::confirm(Confirm { title, body: Some(tr!("changesList.this_file_is_not_tracked").into()), confirm_label: tr!("changesList.move_to_trash").into(), ..Default::default() }, window, cx);
        let (wb, root) = (self.wb.clone(), root.to_path_buf());
        window
            .spawn(cx, async move |cx| {
                if asked.await != Ok(Answer::Yes) {
                    return;
                }
                let Ok(project) = wb.update(cx, |w, _| w.project.clone()) else { return };
                for p in paths {
                    if let Some(Err(e)) = project.trash(&root.join(&p)).await {
                        wb.update_in(cx, |_, window, cx| dialog::fail(e.to_string(), window, cx)).ok();
                        break;
                    }
                }
                wb.update(cx, |w, cx| w.read_git(cx)).ok();
            })
            .detach();
    }

    /// « Marquer comme résolu »: refused while the file still has conflict markers, unless « Marquer quand même ». A file
    /// modified in its editor is read there, and saved first (git takes it from the disk).
    fn mark_resolved(&self, root: &Path, path: String, window: &mut Window, cx: &mut App) {
        let file = root.join(&path);
        let editor = self.wb.upgrade().and_then(|w| w.read(cx).editor_of(&file)).filter(|e| e.read(cx).unsaved());
        let text = editor.as_ref().map_or_else(|| std::fs::read_to_string(&file).ok(), |e| Some(e.read(cx).text(cx)));
        let markers = text.map(|t| t.lines().filter(|l| l.starts_with("<<<<<<<")).count());
        let wb = self.wb.clone();
        let mark = async move |cx: &mut AsyncWindowContext| {
            if let Some(e) = editor {
                // Refused (the file changed on disk): the editor's banner says so.
                let saved = e.update(cx, |e, cx| e.save_now(cx));
                if !saved.await {
                    return;
                }
            }
            wb.update_in(cx, |w, window, cx| w.run_op(GitOp::MarkResolved { paths: vec![path] }, window, cx)).ok();
        };
        if markers == Some(0) {
            return window.spawn(cx, mark).detach();
        }
        let title = match markers {
            None => tr!("confirmLoss.cannot_check_the_conflict_markers").to_string(),
            Some(n) => absinthe_i18n::trn!("confirmLoss.markers_left_one", "confirmLoss.markers_left_other", n).to_string(),
        };
        let asked = dialog::confirm(Confirm { title, body: Some(tr!("confirmLoss.its_markers_would_be_saved").into()), confirm_label: tr!("confirmLoss.mark_anyway").into(), ..Default::default() }, window, cx);
        window
            .spawn(cx, async move |cx| {
                if asked.await == Ok(Answer::Yes) {
                    mark(cx).await;
                }
            })
            .detach();
    }

    /// Double-click and Entrée: the diff; a conflict opens its file, where it is resolved.
    fn activate(&self, root: &Path, entry: &GitEntry, list: List, window: &mut Window, cx: &mut App) {
        if list == List::Conflicts {
            let path = root.join(&entry.path);
            self.wb.update(cx, |w, cx| w.open_path(path, window, cx)).ok();
            return;
        }
        Self::diff(&self.wb, root, entry, list, window, cx);
    }

    /// « Indexés »: HEAD ↔ index (a staged rename: HEAD's side under its old name); a conflict: ours ↔ theirs; the
    /// others: index ↔ working copy.
    fn diff(wb: &WeakEntity<super::Workbench>, root: &Path, entry: &GitEntry, list: List, window: &mut Window, cx: &mut App) {
        use super::diff_panel::DiffSide;
        let rev = |r: &str| DiffSide::rev(r, &entry.path);
        let (l, r) = match list {
            List::Staged => (DiffSide::rev("HEAD", entry.orig_path.as_deref().unwrap_or(&entry.path)), rev("INDEX")),
            List::Conflicts => (rev(":2"), rev(":3")),
            _ if entry.worktree == Change::Deleted => (rev("INDEX"), DiffSide::Text { label: tr!("changesList.deleted").into(), text: String::new() }),
            _ => (rev("INDEX"), DiffSide::Worktree { path: root.join(&entry.path) }),
        };
        wb.update(cx, |w, cx| w.open_diff(l, r, window, cx)).ok();
    }

    fn row_menu(&self, root: &Path, entry: &GitEntry, list: List) -> Vec<Entry> {
        let this = self.wb.clone();
        let run = |op: GitOp| {
            let wb = this.clone();
            move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.run_op(op.clone(), window, cx)))
        };
        let path = entry.path.clone();
        let abs = root.join(&path);
        let gone = entry.worktree == Change::Deleted;
        let mut items = Vec::new();
        match list {
            List::Staged => items.push(Entry::item(tr!("changesList.unstage"), run(GitOp::Unstage { paths: vec![path.clone()] })).icon(IconName::Minus)),
            List::Conflicts => {
                let (me, root, path) = (self.weak(), root.to_path_buf(), path.clone());
                items.push(Entry::item(tr!("changesList.mark_as_resolved"), move |window, cx| drop(me.update(cx, |p, cx| p.mark_resolved(&root, path.clone(), window, cx)))).icon(IconName::Check));
            }
            _ => items.push(Entry::item(tr!("changesList.stage"), run(GitOp::Stage { paths: vec![path.clone()] })).icon(IconName::Plus)),
        }
        if list == List::Unstaged {
            items.push(Entry::item(tr!("changesList.discard_changes"), run(GitOp::Discard { paths: vec![path.clone()] })).icon(IconName::Undo2).danger());
        }
        if list == List::Untracked {
            let (me, root, path) = (self.weak(), root.to_path_buf(), path.clone());
            items.push(Entry::item(tr!("changesList.move_to_trash"), move |window, cx| drop(me.update(cx, |p, cx| p.trash_untracked(&root, vec![path.clone()], window, cx)))).svg("brand/trash-2.svg").danger());
        }
        items.push(Entry::Separator);
        let (diff_label, diff_icon) = if list == List::Conflicts { (tr!("changesList.compare_versions"), IconName::GitCompareArrows) } else { (tr!("changesList.open_diff"), IconName::FileDiff) };
        {
            let (wb, root, entry) = (this.clone(), root.to_path_buf(), entry.clone());
            items.push(Entry::item(diff_label, move |window, cx| Self::diff(&wb, &root, &entry, list, window, cx)).icon(diff_icon));
        }
        {
            let (wb, abs) = (this.clone(), abs.clone());
            items.push(Entry::item(tr!("changesList.open"), move |window, cx| drop(wb.update(cx, |w, cx| w.open_path(abs.clone(), window, cx)))).icon(IconName::FileText).disabled(gone));
        }
        {
            let shown = abs.to_string_lossy().into_owned();
            items.push(Entry::item(tr!("changesList.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(shown.clone()))).icon(IconName::Copy));
        }
        {
            let (wb, shown) = (this.clone(), abs.clone());
            items.push(Entry::item(tr!("changesList.reveal_in_file_manager"), move |window, cx| drop(wb.update(cx, |w, cx| w.reveal_file(shown.clone(), window, cx)))).icon(IconName::ListTree).disabled(gone));
        }
        {
            let abs = abs.clone();
            items.push(Entry::item(crate::editor::reveal_label(), move |_, cx| cx.reveal_path(&abs)).icon(IconName::FolderOpen).disabled(gone));
        }
        if list == List::Untracked {
            let (wb, root, path) = (this.clone(), root.to_path_buf(), path.clone());
            items.push(
                Entry::item(tr!("changesList.add_to_gitignore"), move |window, cx| {
                    let Ok(project) = wb.update(cx, |w, _| w.project.clone()) else { return };
                    let (wb, ignoring) = (wb.clone(), project.git_ignore(root.clone(), path.clone()));
                    window
                        .spawn(cx, async move |cx| {
                            let done = ignoring.await;
                            wb.update_in(cx, |w, window, cx| match done {
                                Ok(()) => w.read_git(cx),
                                Err(e) => dialog::fail(e, window, cx),
                            })
                            .ok();
                        })
                        .detach();
                })
                .icon(IconName::EyeOff),
            );
        }
        items
    }

    fn weak(&self) -> WeakEntity<Self> {
        self.me.clone()
    }
}

impl Focusable for GitPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for GitPanel {
    fn panel_name(&self) -> &'static str {
        "git"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for GitPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::GitBranch, 14.).flex_shrink_0()).child("Git")
    }

    /// The side column shows no tab bar: the panel draws its heading.
    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

/// The count after Pull / Push and in a section's title.
fn count(n: usize, cx: &App) -> Div {
    let theme = cx.theme();
    div().flex().h_4().items_center().rounded_full().border_1().border_color(theme.border).px(px(6.)).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(n.to_string())
}

/// A small button: 28 px, 8 px radius, bordered, raised.
fn small(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover = theme.list_hover;
    h_flex()
        .id(id)
        .h_7()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(style::tokens(cx).surface_raised)
        .px(px(10.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.foreground)
        .whitespace_nowrap()
        .map(|s| if disabled { s.opacity(0.5) } else { s.hover(move |s| s.bg(hover)) })
}

fn link(id: &'static str, label: String) -> Stateful<Div> {
    div().id(id).child(label)
}

/// Runs `op` from a menu entry or a button.
fn runner(wb: &WeakEntity<Workbench>, op: GitOp) -> impl Fn(&mut Window, &mut App) + 'static {
    let wb = wb.clone();
    move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.run_op(op.clone(), window, cx)))
}

impl GitPanel {
    /// A list's title (jet-01: chevron, name, count, an action on the right), folding it.
    #[allow(clippy::too_many_arguments)]
    fn section(&self, key: &'static str, title: String, n: usize, action: Option<Stateful<Div>>, rows: Vec<AnyElement>, first: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let open = !self.folded.contains(key);
        let fg = theme.foreground;
        v_flex()
            .when(!first, |s| s.mt(px(6.)))
            .child(
                h_flex()
                    .h(px(26.))
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(6.))
                    .pl_2()
                    .pr(px(10.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.muted_foreground)
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("git-section-{key}")))
                            .min_w_0()
                            .items_center()
                            .gap(px(6.))
                            .hover(move |s| s.text_color(fg))
                            .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0())
                            .child(title.to_uppercase())
                            .child(count(n, cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.folded.remove(key) {
                                    this.folded.insert(key);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .children(action.map(|a| a.hover(move |s| s.text_color(fg)))),
            )
            .when(open, |s| s.children(rows))
    }

    fn change_row(&self, root: &Path, entry: &GitEntry, list: List, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (name, dir) = split(&entry.path);
        let kind = style::file_type(name, &t, theme.muted_foreground, theme.primary);
        let change = match list {
            List::Conflicts => None,
            List::Staged => Some(entry.index),
            _ => Some(entry.worktree),
        };
        let color = match change {
            None | Some(Change::Deleted) => theme.danger,
            Some(Change::Added | Change::Untracked) => theme.primary,
            _ => t.accent_2,
        };
        let key = (list, entry.path.clone());
        let selected = self.selected.as_ref() == Some(&key);
        let hover = theme.list_hover;
        let gone = entry.worktree == Change::Deleted || entry.index == Change::Deleted;
        let tip = match &entry.orig_path {
            Some(o) => format!("{o} → {}", entry.path),
            None => entry.path.clone(),
        };
        let (root_c, entry_c) = (root.to_path_buf(), entry.clone());
        let (root_m, entry_m) = (root.to_path_buf(), entry.clone());
        let resolve = (list == List::Conflicts).then(|| {
            let (root, path) = (root.to_path_buf(), entry.path.clone());
            icon_button("git-resolve", IconName::Check, 20., 13., cx).tip(Side::Top, tr!("changesList.mark_as_resolved"), None::<&str>).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.mark_resolved(&root, path.clone(), window, cx);
            }))
        });
        h_flex()
            .id(SharedString::from(format!("git-{list:?}-{}", entry.path)))
            .h(px(26.))
            .items_center()
            .gap(px(6.))
            .whitespace_nowrap()
            .rounded(px(6.))
            .pl_7()
            .pr(px(10.))
            .text_size(px(12.5))
            .map(|s| if selected { s.bg(t.accent_muted) } else { s.hover(move |s| s.bg(hover)) })
            .tip(Side::Right, tip, None::<&str>)
            .child(style::badge(kind.map_or("icons/file.svg", |k| k.0), kind.map_or(theme.muted_foreground, |k| k.1), 14.))
            .child(div().flex_shrink_0().when(gone, |s| s.line_through()).child(name.to_string()))
            .child(div().min_w_0().truncate().text_size(px(11.)).text_color(theme.muted_foreground).child(dir.to_string()))
            .child(div().flex_1())
            .children(resolve)
            .child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(11.)).text_color(color).child(change.map_or("!", letter)))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.selected = Some(key.clone());
                cx.notify();
                if e.click_count() == 2 {
                    this.activate(&root_c, &entry_c, list, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.selected = Some((list, entry_m.path.clone()));
                    cx.notify();
                    menu::show(this.row_menu(&root_m, &entry_m, list), e.position, false, window, cx);
                    cx.stop_propagation();
                }),
            )
            .into_any_element()
    }

    fn more_menu(&self, cx: &App) -> Div {
        let (wb, me, amend) = (self.wb.clone(), self.me.clone(), self.amend);
        let lease = wb.upgrade().map(|w| w.read(cx).project.shell().store.load_settings().git_force_with_lease).unwrap_or_default();
        menu::dropdown(icon_button("git-more", IconName::Ellipsis, 24., 14., cx).tip(Side::Bottom, tr!("gitPanel.more_actions"), None::<&str>), true, move |_, _| {
            let (me2, me3, wb2) = (me.clone(), me.clone(), wb.clone());
            vec![
                Entry::item("Fetch", runner(&wb, GitOp::Fetch { remote: None, prune: false })).icon(IconName::Download),
                Entry::item("Pull", runner(&wb, GitOp::Pull { remote: None, strategy: None })).icon(IconName::ArrowDown),
                Entry::item("Push", runner(&wb, GitOp::Push { remote: None, set_upstream: false, force_with_lease: lease })).icon(IconName::ArrowUp),
                Entry::item("Stash", runner(&wb, GitOp::StashPush { message: None, include_untracked: false, paths: Vec::new() })).icon(IconName::Archive),
                Entry::item(tr!("gitPanel.stash_with_untracked_files"), runner(&wb, GitOp::StashPush { message: None, include_untracked: true, paths: Vec::new() })).icon(IconName::FolderArchive),
                Entry::Separator,
                Entry::check(tr!("commitBox.amend_change_the_last_commit"), amend, move |_, cx| {
                    drop(me2.update(cx, |p, cx| {
                        p.amend = !p.amend;
                        cx.notify();
                    }))
                }),
                Entry::item(tr!("gitPanel.branch"), move |window, cx| drop(me3.update(cx, |p, cx| p.new_branch(window, cx)))).icon(IconName::GitBranch),
                {
                    let wb = wb.clone();
                    Entry::item("Remotes…", move |window, cx| super::remotes::open(wb.clone(), window, cx)).icon(IconName::Cloud)
                },
                Entry::Separator,
                {
                    let wb = wb.clone();
                    Entry::item(tr!("gitPanel.history"), move |window, cx| drop(wb.update(cx, |w, cx| w.toggle_history(window, cx)))).svg("brand/history.svg").shortcut(keymap::label("gitHistory"))
                },
                Entry::item(tr!("gitPanel.open_git_output"), move |window, cx| drop(wb2.update(cx, |w, cx| w.show_output(Some("Git".into()), window, cx)))).icon(IconName::Braces),
            ]
        })
    }
}

impl Render for GitPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let Some(wb) = self.wb.upgrade() else { return div().into_any_element() };
        let (status, root, ready, restricted, busy, (errors, warnings), remote) = {
            let w = wb.read(cx);
            let remote = w.git.as_ref().and_then(|s| s.upstream.as_ref().and_then(|u| u.split('/').next().map(str::to_string))).or_else(|| w.branches.iter().find_map(|b| b.remote.clone()));
            (w.git.clone(), w.git_root.clone(), w.git_ready, w.restricted, w.git_running > 0, w.counts, remote)
        };
        let this = self.wb.clone();

        let heading = h_flex()
            .id("git-heading")
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .child(div().flex_1().truncate().child("GIT"))
            .when(busy, |s| {
                let wb = this.clone();
                let hover = cx.theme().list_hover;
                let fg = cx.theme().foreground;
                s.child(
                    h_flex()
                        .id("git-cancel")
                        .on_click(move |_, _, cx| {
                            drop(wb.update(cx, |w, _| {
                                w.git_cancel.cancel();
                                w.git_cancel = Default::default();
                            }))
                        })
                        .hover(move |s| s.bg(hover).text_color(fg))
                        .h_6()
                        .gap_1()
                        .px(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .child(icon(IconName::LoaderCircle, 14.).with_animation("git-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d)))))
                        .child(tr!("gitPanel.cancel")),
                )
            })
            .when(status.is_some(), |s| s.child(div().id("git-history").on_click({
                let wb = this.clone();
                move |_, window, cx| drop(wb.update(cx, |w, cx| w.toggle_history(window, cx)))
            }).flex().flex_shrink_0().size(px(24.)).items_center().justify_center().rounded(px(8.)).hover(|s| s.bg(cx.theme().list_hover)).child(svg().path("brand/history.svg").size(px(14.)).text_color(muted)).tip(Side::Bottom, tr!("gitPanel.history"), Some(keymap::label("gitHistory")))))
            .child({
                let wb = this.clone();
                icon_button("git-refresh", IconName::RefreshCw, 24., 14., cx).tip(Side::Bottom, tr!("gitPanel.refresh"), None::<&str>).on_click(move |_, _, cx| drop(wb.update(cx, |w, cx| w.read_git(cx))))
            })
            .when(status.is_some(), |s| s.child(self.more_menu(cx)));

        let note = |text: String| div().px(px(14.)).py_2().text_size(px(12.)).text_color(muted).child(text);
        let body: AnyElement = if !ready {
            note(tr!("gitPanel.loading").into()).into_any_element()
        } else if restricted {
            let wb = this.clone();
            v_flex()
                .items_start()
                .gap_2()
                .px(px(14.))
                .py_2()
                .text_size(px(12.))
                .text_color(muted)
                .child(tr!("gitPanel.git_is_disabled_in_restricted"))
                .child(button("git-trust", tr!("gitPanel.trust"), Variant::Primary, true, cx).on_click(move |_, _, cx| drop(wb.update(cx, |w, cx| w.grant_trust(false, cx)))))
                .into_any_element()
        } else if let (Some(status), Some(root)) = (status, root) {
            self.repo_body(status, root, remote, busy, errors, warnings, window, cx)
        } else if let Some(missing) = wb.read(cx).git_missing.clone() {
            self.missing_body(missing, cx)
        } else {
            let wb = this.clone();
            v_flex()
                .items_start()
                .gap_2()
                .px(px(14.))
                .py_2()
                .text_size(px(12.))
                .text_color(muted)
                .child(tr!("gitPanel.this_project_is_not_in"))
                .child(button("git-init", tr!("gitPanel.initialize_a_git_repository"), Variant::Primary, true, cx).on_click(move |_, window, cx| {
                    let Ok(init) = wb.update(cx, |w, _| w.project.git_init()) else { return };
                    let wb = wb.clone();
                    window
                        .spawn(cx, async move |cx| {
                            let done = init.await;
                            wb.update_in(cx, |w, window, cx| {
                                if let Err(e) = done {
                                    dialog::fail(e, window, cx);
                                }
                                w.read_git(cx);
                            })
                            .ok();
                        })
                        .detach();
                }))
                .into_any_element()
        };
        v_flex().size_full().bg(theme.background).track_focus(&self.focus).child(gpui_kit::component::dock::header_drag(heading, cx.entity_id(), cx)).child(body).into_any_element()
    }
}

impl GitPanel {
    /// `GitMissingView`: Git not installed, or too old; MinGit for the IDE (Windows) or the system's Git, each after a
    /// confirmation, the system's typed in a visible terminal.
    fn missing_body(&self, missing: absinthe_git::locate::GitMissing, cx: &mut Context<Self>) -> AnyElement {
        use absinthe_git::locate::GitMissing;
        let muted = cx.theme().muted_foreground;
        let old = match &missing {
            GitMissing::TooOld { version: (a, b, c), .. } => Some(format!("{a}.{b}.{c}")),
            GitMissing::NotFound => None,
        };
        let installing = self.installing;
        let for_ide = cx.listener(|this, _, window, cx| {
            let answer = dialog::confirm(
                Confirm {
                    title: tr!("gitPanel.install_git_for_absintheide").into(),
                    body: Some(tr!("gitPanel.mingit_a_minimal_git_for").into()),
                    confirm_label: tr!("gitPanel.download_and_install").into(),
                    primary: true,
                    ..Default::default()
                },
                window,
                cx,
            );
            let wb = this.wb.clone();
            cx.spawn_in(window, async move |this, cx| {
                if answer.await != Ok(Answer::Yes) {
                    return;
                }
                let Ok(shell) = this.update(cx, |this, cx| {
                    this.installing = true;
                    cx.notify();
                    wb.upgrade().map(|w| w.read(cx).project.shell().clone())
                }) else { return };
                let Some(shell) = shell else { return };
                let done = cx.background_executor().spawn(async move { shell.change_module("git") }).await;
                this.update_in(cx, |this, window, cx| {
                    this.installing = false;
                    if let Err(e) = done {
                        dialog::fail(e, window, cx);
                    }
                    drop(this.wb.update(cx, |w, cx| w.read_git(cx)));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        });
        let for_system = cx.listener(|this, _, window, cx| {
            let command = if cfg!(target_os = "macos") { "xcode-select --install" } else { "winget install --id Git.Git -e" };
            let answer = dialog::confirm(
                Confirm {
                    title: tr!("gitPanel.install_git_on_the_system").into(),
                    body: Some(tr!("gitPanel.this_command_is_typed_in").into()),
                    code: Some(command.into()),
                    confirm_label: tr!("gitPanel.open_terminal").into(),
                    primary: true,
                    ..Default::default()
                },
                window,
                cx,
            );
            let wb = this.wb.clone();
            cx.spawn_in(window, async move |_, cx| {
                if answer.await == Ok(Answer::Yes) {
                    wb.update_in(cx, |w, window, cx| {
                        let root = w.project.root.clone();
                        w.typed_terminal(&root, command.into(), window, cx);
                    })
                    .ok();
                }
            })
            .detach();
        });
        v_flex()
            .gap_3()
            .px(px(14.))
            .py_3()
            .text_size(px(12.5))
            .child(div().font_weight(FontWeight::MEDIUM).child(match &old {
                Some(v) => tr!("gitPanel.git_is_too_old", value = v.as_str()).to_string(),
                None => tr!("gitPanel.git_is_not_installed").to_string(),
            }))
            .child(div().text_color(muted).child(if old.is_some() { tr!("gitPanel.absintheide_needs_git_2_40") } else { tr!("gitPanel.absintheide_uses_the_git_command") }))
            .when(!cfg!(target_os = "macos"), |s| {
                s.child(
                    button("git-mingit", tr!("gitPanel.install_git_for_absintheide_2"), Variant::Primary, true, cx)
                        .when(installing, |b| b.opacity(0.5).child(icon(IconName::LoaderCircle, 14.).with_animation("mingit-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))).flex_row_reverse())
                        .when(!installing, |b| b.on_click(for_ide)),
                )
            })
            .child(button("git-system", tr!("gitPanel.install_git_on_the_system_2"), Variant::Secondary, true, cx).on_click(for_system))
            .child(div().text_size(px(11.5)).text_color(muted).child(tr!("gitPanel.another_git_settings_git_git")))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn repo_body(&mut self, status: absinthe_git::status::Status, root: PathBuf, remote: Option<String>, busy: bool, errors: usize, warnings: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let [conflicts, staged, unstaged, untracked] = groups(&status.entries);
        let branch = self.branch_button(&status, remote, cx);
        let actions = self.op_buttons(&status, busy, cx);
        let commit_box = self.commit_box(staged.len(), busy, errors, warnings, window, cx);
        let banner = self.state_banner(&status, conflicts.len(), cx);
        let failure = self.failure_banner(banner.is_some(), cx);

        let mut sections: Vec<Div> = Vec::new();
        if !conflicts.is_empty() {
            let rows = conflicts.iter().map(|e| self.change_row(&root, e, List::Conflicts, cx)).collect();
            sections.push(self.section("conflicts", tr!("changesList.conflicts").into(), conflicts.len(), None, rows, true, cx));
        }
        {
            let action = (!staged.is_empty()).then(|| {
                let run = runner(&self.wb, GitOp::UnstageAll);
                link("git-unstage-all", tr!("changesList.unstage_all").into()).on_click(move |_, window, cx| run(window, cx))
            });
            let rows = staged.iter().map(|e| self.change_row(&root, e, List::Staged, cx)).collect();
            let first = sections.is_empty();
            sections.push(self.section("staged", tr!("changesList.staged").into(), staged.len(), action, rows, first, cx));
        }
        {
            let action = (!unstaged.is_empty()).then(|| {
                let run = runner(&self.wb, GitOp::Stage { paths: unstaged.iter().map(|e| e.path.clone()).collect() });
                link("git-stage-all", tr!("changesList.stage_all").into()).on_click(move |_, window, cx| run(window, cx))
            });
            let rows = unstaged.iter().map(|e| self.change_row(&root, e, List::Unstaged, cx)).collect();
            sections.push(self.section("unstaged", tr!("changesList.modified").into(), unstaged.len(), action, rows, false, cx));
        }
        if !untracked.is_empty() {
            let run = runner(&self.wb, GitOp::Stage { paths: untracked.iter().map(|e| e.path.clone()).collect() });
            let action = link("git-stage-untracked", tr!("changesList.stage_all").into()).on_click(move |_, window, cx| run(window, cx));
            let rows = untracked.iter().map(|e| self.change_row(&root, e, List::Untracked, cx)).collect();
            sections.push(self.section("untracked", tr!("changesList.untracked").into(), untracked.len(), Some(action), rows, false, cx));
        }
        let t = style::tokens(cx);
        let truncated = status.truncated.then(|| div().px_2().py_1().text_size(px(11.)).text_color(t.accent_2).child(tr!("changesList.more_than_10_000_changes")));
        if !self.stashes.is_empty() {
            let rows = self.stash_rows(cx);
            sections.push(self.section("stash", "Stash".into(), self.stashes.len(), None, rows, false, cx));
        }
        {
            let rows = self.worktree_rows(&root, cx);
            let (me, root) = (self.me.clone(), root.clone());
            let action = link("git-worktree-add", tr!("worktreeList.add_2").into()).on_click(move |_, window, cx| drop(me.update(cx, |p, cx| p.add_worktree(&root, window, cx))));
            sections.push(self.section("worktrees", "Worktrees".into(), self.worktrees.len(), Some(action), rows, false, cx));
        }

        let theme = cx.theme();
        let lists = div()
            .relative()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(theme.border)
            .child(v_flex().id("git-lists").size_full().overflow_y_scroll().track_scroll(&self.scroll).px(px(6.)).py_2().children(sections).children(truncated))
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll));
        v_flex()
            .flex_1()
            .min_h_0()
            .child(v_flex().gap_2().px_3().pb_3().child(h_flex().child(branch)).child(actions).child(commit_box))
            .children(banner)
            .children(failure)
            .child(lists)
            .into_any_element()
    }

    fn branch_button(&self, status: &absinthe_git::status::Status, remote: Option<String>, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let wb = self.wb.clone();
        let name = status.branch.clone().unwrap_or_else(|| tr!("gitPanel.detached_head", value = status.oid.as_deref().map_or("?", |o| &o[..7.min(o.len())])));
        menu::dropdown(
            small("git-branch", false, cx)
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .h(px(34.))
                .justify_start()
                .gap_2()
                .child(icon(IconName::GitBranch, 14.).flex_shrink_0())
                .child(div().min_w_0().flex_1().truncate().text_size(px(12.5)).child(name))
                .children(remote.map(|r| div().max_w(px(72.)).truncate().font_family("JetBrains Mono").text_size(px(11.)).text_color(muted).child(r)))
                .child(icon(IconName::ChevronDown, 14.).flex_shrink_0().text_color(muted)),
            false,
            move |_, cx| wb.update(cx, |w, cx| w.branch_items(cx)).unwrap_or_default(),
        )
        .flex_1()
    }

    fn op_buttons(&self, status: &absinthe_git::status::Status, busy: bool, cx: &App) -> Div {
        let lease = self.wb.upgrade().map(|w| w.read(cx).project.shell().store.load_settings().git_force_with_lease).unwrap_or_default();
        let op_button = |id: &'static str, op: GitOp| {
            let run = runner(&self.wb, op);
            small(id, busy, cx).flex_1().when(!busy, |s| s.on_click(move |_, window, cx| run(window, cx)))
        };
        let pull_tip = if status.behind > 0 { absinthe_i18n::trn!("gitPanel.pull_behind_one", "gitPanel.pull_behind_other", status.behind as usize).to_string() } else { "Pull".into() };
        let push_tip: String = if status.upstream.is_some() { "Push".into() } else { tr!("gitPanel.push_no_remote_branch_yet").into() };
        h_flex()
            .gap(px(6.))
            .child(
                op_button("git-pull", GitOp::Pull { remote: None, strategy: None })
                    .tip(Side::Top, pull_tip, None::<&str>)
                    .child(icon(IconName::ArrowDown, 14.).flex_shrink_0())
                    .child("Pull")
                    .when(status.behind > 0, |s| s.child(count(status.behind as usize, cx))),
            )
            .child(
                op_button("git-push", GitOp::Push { remote: None, set_upstream: false, force_with_lease: lease })
                    .tip(Side::Top, push_tip, None::<&str>)
                    .child(icon(IconName::ArrowUp, 14.).flex_shrink_0())
                    .child("Push")
                    .when(status.ahead > 0, |s| s.child(count(status.ahead as usize, cx))),
            )
            .child(op_button("git-stash", GitOp::StashPush { message: None, include_untracked: false, paths: Vec::new() }).tip(Side::Top, tr!("gitPanel.stash_changes"), None::<&str>).child("Stash"))
    }

    /// « Message du commit » (`Ctrl+Entrée` commits), « Commit (n fichiers) » (« Amend » in its menu),
    /// « Commit et push ».
    fn commit_box(&self, staged: usize, busy: bool, errors: usize, warnings: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let message = self.message.read(cx).value().to_string();
        let subject = message.lines().next().unwrap_or_default().chars().count();
        let held = errors > 0 && !self.forced;
        let can = !message.trim().is_empty() && (staged > 0 || self.amend) && !busy && !held;
        let focused = self.message.read(cx).focus_handle(cx).is_focused(window);
        let files = absinthe_i18n::trn!("count.file_one", "count.file_other", staged).to_string();
        let commit_label = format!("{} ({files})", if self.amend { "Amend" } else { "Commit" });
        let amend_menu = {
            let (me, amend) = (self.me.clone(), self.amend);
            move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let me = me.clone();
                let items = vec![Entry::check(tr!("commitBox.amend_change_the_last_commit"), amend, move |_, cx| {
                    drop(me.update(cx, |p, cx| {
                        p.amend = !p.amend;
                        cx.notify();
                    }))
                })];
                menu::show(items, e.position, false, window, cx);
                cx.stop_propagation();
            }
        };
        let primary_hover = theme.primary_hover;
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .mt(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child(tr!("commitBox.commit_message").to_uppercase())
                    .when(self.amend, |s| s.child(div().ml(px(6.)).text_color(t.accent_2).child(tr!("commitBox.changes_the_last_commit")))),
            )
            .child(
                div()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if focused { theme.primary } else { theme.border })
                    .bg(t.surface_raised)
                    .px(px(2.))
                    .py(px(6.))
                    .text_size(px(12.5))
                    .child(Textarea::new(&self.message).appearance(false).small().text_size(px(12.5)).line_height(px(15.75))),
            )
            // « Rédiger le message avec un agent »: the staged patch goes to a session, its answer comes back here.
            .child({
                let fg = theme.foreground;
                h_flex()
                    .id("commit-ask-agent")
                    .mt(px(-2.))
                    .gap(px(6.))
                    .items_center()
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child(icon(IconName::Sparkles, 13.).flex_shrink_0())
                    .child(tr!("commitBox.write_the_message_with_an"))
                    .when(staged == 0, |s| s.opacity(0.5))
                    .when(staged > 0, |s| {
                        let wb = self.wb.clone();
                        s.hover(move |s| s.text_color(fg).underline()).on_click(move |_, window, cx| {
                            if let Some(w) = wb.upgrade() {
                                let project = w.read(cx).project.clone();
                                let view = crate::agents::AgentsView::of(&project, cx);
                                crate::agents::ask_commit_message(&view, window, cx);
                            }
                        })
                    })
            })
            .when(subject > SUBJECT, |s| {
                s.child(div().mt(px(-4.)).text_size(px(11.)).text_color(t.accent_2).child(format!("{} {subject} {}{SUBJECT} {}", tr!("commitBox.first_line"), tr!("commitBox.characters"), tr!("commitBox.advised"))))
            })
            .map(|s| {
                if errors > 0 {
                    let wb = self.wb.clone();
                    let count = absinthe_i18n::trn!("count.error_in_project_one", "count.error_in_project_other", errors).to_string();
                    s.child(
                        h_flex()
                            .mt(px(-2.))
                            .items_start()
                            .gap(px(6.))
                            .text_size(px(11.))
                            .text_color(theme.danger)
                            .child(icon(IconName::CircleAlert, 13.).mt(px(1.)).flex_shrink_0())
                            .child(
                                h_flex()
                                    .flex_1()
                                    .flex_wrap()
                                    .child(div().id("git-errors").hover(|s| s.underline()).child(count).on_click(move |_, window, cx| drop(wb.update(cx, |w, cx| w.show_problems(window, cx)))))
                                    .child(if self.forced { tr!("commitBox.commit_allowed_anyway") } else { tr!("commitBox.commit_blocked") })
                                    .when(!self.forced, |s| {
                                        s.child(div().id("git-force").font_weight(FontWeight::MEDIUM).underline().child(tr!("commitBox.commit_anyway")).on_click(cx.listener(|this, _, _, cx| {
                                            this.forced = true;
                                            cx.notify();
                                        })))
                                    }),
                            ),
                    )
                } else if warnings > 0 {
                    let wb = self.wb.clone();
                    s.child(
                        h_flex()
                            .id("git-warnings")
                            .mt(px(-2.))
                            .gap(px(6.))
                            .items_center()
                            .text_size(px(11.))
                            .text_color(t.accent_2)
                            .hover(|s| s.underline())
                            .child(icon(IconName::TriangleAlert, 13.).flex_shrink_0())
                            .child(absinthe_i18n::trn!("count.warning_in_project_one", "count.warning_in_project_other", warnings).to_string())
                            .on_click(move |_, window, cx| drop(wb.update(cx, |w, cx| w.show_problems(window, cx)))),
                    )
                } else {
                    s
                }
            })
            .child(
                h_flex()
                    .gap(px(6.))
                    .on_mouse_down(MouseButton::Right, amend_menu)
                    .child(
                        h_flex()
                            .id("git-commit")
                            .min_w_0()
                            .flex_1()
                            .h_8()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .rounded(px(8.))
                            .px_2()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .whitespace_nowrap()
                            .bg(theme.primary)
                            .text_color(theme.title_bar)
                            .tip(Side::Top, if self.amend { tr!("commitBox.change_the_last_commit_amend") } else { tr!("commitBox.commit_staged_files") }, Some(keymap::label("commit")))
                            .child(icon(IconName::Check, 14.).flex_shrink_0())
                            .child(div().truncate().child(commit_label))
                            .map(|s| if can { s.hover(move |s| s.bg(primary_hover)).on_click(cx.listener(|this, _, window, cx| this.commit(false, window, cx))) } else { s.opacity(0.5) }),
                    )
                    .child(
                        small("git-commit-push", !can, cx)
                            .h_8()
                            .min_w_0()
                            .px_2()
                            .child(div().truncate().child(tr!("commitBox.commit_and_push")))
                            .when(can, |s| s.on_click(cx.listener(|this, _, window, cx| this.commit(true, window, cx)))),
                    ),
            )
    }

    /// The repository's state (merge, rebase n/m, cherry-pick): Continuer / Abandonner / Passer.
    /// `GitBanner`'s second banner: the last write that failed, in a line (git's own words stay in « Sortie › Git »),
    /// with what fixes it; conflicts are the state banner's.
    fn failure_banner(&self, state_shown: bool, cx: &App) -> Option<Div> {
        use absinthe_git::errors::GitError;
        use absinthe_git::write::PullStrategy;
        let w = self.wb.upgrade()?;
        let (op, e) = w.read(cx).git_failure.clone()?;
        if matches!(e, GitError::Conflict { .. }) && state_shown {
            return None;
        }
        let t = style::tokens(cx);
        let danger = cx.theme().danger;
        let message: String = failure_text(&e);
        let command = match &e {
            GitError::AuthRequired { command, .. } => Some(command.clone()),
            _ => None,
        };
        let warning = matches!(e, GitError::Diverged | GitError::NoUpstream);
        let (fg, border, bg) = if warning { (t.accent_2, t.accent_2.opacity(0.45), t.accent_2_muted) } else { (danger, danger.opacity(0.45), t.danger_muted) };
        let wb = self.wb.clone();
        let sm = |id: &'static str, label: SharedString, run: Box<dyn Fn(&mut Window, &mut App)>| button(id, label, Variant::Secondary, true, cx).on_click(move |_, window, cx| run(window, cx));
        let op_run = |op: GitOp| -> Box<dyn Fn(&mut Window, &mut App)> { Box::new(runner(&wb, op)) };
        let mut actions: Vec<Stateful<Div>> = Vec::new();
        match &e {
            GitError::AuthRequired { .. } => actions.push(sm("git-retry-term", tr!("gitBanner.retry_in_a_terminal").into(), {
                let (wb, op) = (wb.clone(), op.clone());
                Box::new(move |window, cx| drop(wb.update(cx, |w, cx| w.retry_in_terminal(op.clone(), window, cx))))
            })),
            GitError::Diverged => {
                actions.push(sm("git-merge", tr!("gitBanner.merge").into(), op_run(GitOp::Pull { remote: None, strategy: Some(PullStrategy::Merge) })));
                actions.push(sm("git-rebase", tr!("gitBanner.rebase").into(), op_run(GitOp::Pull { remote: None, strategy: Some(PullStrategy::Rebase) })));
            }
            GitError::NoUpstream => {
                let remote = match &op {
                    GitOp::Push { remote, .. } => remote.clone(),
                    _ => None,
                };
                actions.push(sm("git-publish", tr!("gitBanner.publish_branch").into(), op_run(GitOp::Push { remote, set_upstream: true, force_with_lease: false })));
            }
            GitError::Rejected { .. } if matches!(op, GitOp::Push { .. }) => actions.push(sm("git-pull-push", tr!("gitBanner.pull_then_push").into(), {
                let (wb, op) = (wb.clone(), op.clone());
                Box::new(move |window, cx| {
                    let push = op.clone();
                    drop(wb.update(cx, |w, cx| {
                        w.run_op_then(GitOp::Pull { remote: None, strategy: None }, window, cx, move |w, ok, window, cx| {
                            if ok {
                                w.run_op(push, window, cx);
                            }
                        })
                    }))
                })
            })),
            _ => {}
        }
        actions.push(sm("git-failure-output", tr!("gitBanner.git_output").into(), {
            let wb = wb.clone();
            Box::new(move |window, cx| drop(wb.update(cx, |w, cx| w.show_output(Some("Git".into()), window, cx))))
        }));
        actions.push(sm("git-failure-close", tr!("gitBanner.close").into(), {
            let wb = wb.clone();
            Box::new(move |_, cx| {
                drop(wb.update(cx, |w, cx| {
                    w.git_failure = None;
                    cx.notify();
                }))
            })
        }));
        Some(
            v_flex()
                .mx_3()
                .mb_2()
                .gap_2()
                .rounded(px(8.))
                .border_1()
                .border_color(border)
                .bg(bg)
                .px(px(10.))
                .py_2()
                .text_size(px(12.))
                .child(
                    v_flex()
                        .gap_1()
                        .child(div().text_color(fg).child(message))
                        .children(command.map(|c| div().font_family("JetBrains Mono").text_size(px(11.5)).text_color(cx.theme().muted_foreground).child(c))),
                )
                .child(h_flex().flex_wrap().gap(px(6.)).children(actions)),
        )
    }

    fn state_banner(&self, status: &absinthe_git::status::Status, conflicts: usize, cx: &App) -> Option<Div> {
        let t = style::tokens(cx);
        let suffix = if conflicts > 0 {
            tr!("gitBanner.state_conflicts", conflicts = absinthe_i18n::trn!("count.conflict_one", "count.conflict_other", conflicts).to_string()).to_string()
        } else {
            String::new()
        };
        let base: String = match &status.state {
            RepoState::Clean => return None,
            RepoState::Merging => tr!("gitBanner.merge_in_progress").into(),
            RepoState::Rebasing { step, total } => tr!("gitBanner.rebase_in_progress", value = if *total > 0 { format!(" ({step}/{total})") } else { String::new() }),
            RepoState::CherryPicking => tr!("gitBanner.cherry_pick_in_progress").into(),
            RepoState::Reverting => tr!("gitBanner.revert_in_progress").into(),
            RepoState::Bisecting => tr!("gitBanner.bisect_in_progress").into(),
        };
        let line = format!("{base}{suffix}");
        let bisect = status.state == RepoState::Bisecting;
        let merging = status.state == RepoState::Merging;
        let sm = |id: &'static str, label: String, op: GitOp| {
            let run = runner(&self.wb, op);
            button(id, label, Variant::Secondary, true, cx).on_click(move |_, window, cx| run(window, cx))
        };
        Some(
            v_flex()
                .mx_3()
                .mb_2()
                .gap_2()
                .rounded(px(8.))
                .border_1()
                .border_color(t.accent_2.opacity(0.45))
                .bg(t.accent_2_muted)
                .px(px(10.))
                .py_2()
                .text_size(px(12.))
                .child(div().text_color(t.accent_2).child(if bisect { format!("{line}{} git bisect reset", tr!("gitBanner.finish_it_in_a_terminal")) } else { line }))
                .when(!bisect, |s| {
                    s.child(
                        h_flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(sm("git-continue", tr!("gitBanner.continue").into(), GitOp::Continue))
                            .child(sm("git-abort", tr!("gitBanner.abort").into(), GitOp::Abort))
                            .when(!merging, |s| s.child(sm("git-skip", tr!("gitBanner.skip").into(), GitOp::Skip))),
                    )
                }),
        )
    }

    /// `stash@{0}` then its message; appliquer, extraire, supprimer (confirmed).
    fn stash_rows(&self, cx: &App) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (hover, muted) = (theme.list_hover, theme.muted_foreground);
        self.stashes
            .iter()
            .map(|s| {
                let index = s.index;
                let shown = s.message.split_once(": ").filter(|(head, _)| head.starts_with("On ")).map_or(s.message.as_str(), |(_, m)| m).to_string();
                let apply = runner(&self.wb, GitOp::StashApply { index, pop: false });
                let (wb, oid) = (self.wb.clone(), s.oid.clone());
                h_flex()
                    .id(SharedString::from(format!("git-stash-{}", s.oid)))
                    .h(px(26.))
                    .items_center()
                    .gap(px(6.))
                    .whitespace_nowrap()
                    .rounded(px(6.))
                    .pl_7()
                    .pr(px(10.))
                    .text_size(px(12.5))
                    .text_color(muted)
                    .hover(move |s| s.bg(hover))
                    .tip(Side::Right, tr!("stashList.right_click_apply_pop_compare"), None::<&str>)
                    .child(div().font_family("JetBrains Mono").text_size(px(11.)).child(format!("stash@{{{index}}}")))
                    .child(div().min_w_0().truncate().child(shown))
                    .on_click(move |e, window, cx| {
                        if e.click_count() == 2 {
                            apply(window, cx);
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let items = vec![
                            Entry::item(tr!("stashList.apply"), runner(&wb, GitOp::StashApply { index, pop: false })).icon(IconName::ArchiveRestore),
                            Entry::item(tr!("stashList.pop_apply_and_drop"), runner(&wb, GitOp::StashApply { index, pop: true })).icon(IconName::PackageOpen),
                            // The stash's files against the commit it was made on.
                            Entry::item(tr!("stashList.compare"), {
                                let (wb, oid) = (wb.clone(), oid.clone());
                                move |window, cx| {
                                    let oid = oid.clone();
                                    drop(wb.update(cx, |w, cx| {
                                        let load = w.project.git_show(oid.clone());
                                        let load = async move { load.await.map(|d| d.files.into_iter().map(|f| f.path).collect()) };
                                        w.compare_files(format!("stash@{{{index}}}"), load, move |path| (DiffSide::rev(&format!("{oid}^"), path), DiffSide::rev(&oid, path)), window, cx);
                                    }))
                                }
                            })
                            .icon(IconName::GitCompareArrows),
                            Entry::Separator,
                            Entry::item(tr!("stashList.drop"), runner(&wb, GitOp::StashDrop { index })).svg("brand/trash-2.svg").danger(),
                        ];
                        menu::show(items, e.position, false, window, cx);
                        cx.stop_propagation();
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// A dot, the folder's name, « actuel »; open in a new window, add, remove. A worktree an agent
    /// session works in shows the agent's badge, and its session instead of « Supprimer ».
    fn worktree_rows(&self, root: &Path, cx: &App) -> Vec<AnyElement> {
        use absinthe_agents::workspace::CopyKind;
        // (copy, session id, tooltip, badge)
        let sessions: Vec<(PathBuf, String, String, String)> = self
            .wb
            .upgrade()
            .map(|w| {
                let agents = w.read(cx).agents.read(cx);
                agents
                    .all
                    .iter()
                    .filter(|s| matches!(s.copy.kind, CopyKind::Worktree { .. }))
                    .map(|s| (s.copy.root.clone(), s.id.0.clone(), tr!("worktreeList.session", title = agents.title(s), value = agents.agent_name(&s.agent)), agents.agent_badge(&s.agent)))
                    .collect()
            })
            .unwrap_or_default();
        let theme = cx.theme();
        let t = style::tokens(cx);
        let (hover, muted, primary) = (theme.list_hover, theme.muted_foreground, theme.primary);
        let same = |a: &Path, b: &Path| a == b || (a.canonicalize().ok().is_some() && a.canonicalize().ok() == b.canonicalize().ok());
        self.worktrees
            .iter()
            .map(|w| {
                let current = same(&w.path, root);
                let name = w.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let (path, wb, me, root) = (w.path.clone(), self.wb.clone(), self.me.clone(), root.to_path_buf());
                let open = {
                    let (wb, path) = (wb.clone(), path.clone());
                    move |cx: &mut App| drop(wb.update(cx, |w, cx| crate::windows::open_project(w.project.shell(), path.clone(), cx).detach()))
                };
                let open_click = open.clone();
                let session = sessions.iter().find(|s| crate::agents::same_root(&s.0, &w.path)).cloned();
                let badge = session.clone().map(|(_, _, tip, badge)| {
                    div()
                        .id(SharedString::from(format!("git-worktree-agent-{}", w.path.display())))
                        .flex_shrink_0()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(theme.border)
                        .px_1()
                        .font_family("JetBrains Mono")
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted)
                        .tip(Side::Top, tip, None::<&str>)
                        .child(badge)
                });
                let session = session.map(|s| s.1);
                h_flex()
                    .id(SharedString::from(format!("git-worktree-{}", w.path.display())))
                    .h(px(26.))
                    .items_center()
                    .gap(px(6.))
                    .whitespace_nowrap()
                    .rounded(px(6.))
                    .pl_7()
                    .pr(px(10.))
                    .text_size(px(12.5))
                    .hover(move |s| s.bg(hover))
                    .tip(Side::Right, w.path.display().to_string(), None::<&str>)
                    .child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(if current { primary } else { t.accent_2 }))
                    .child(div().min_w_0().truncate().child(name))
                    .children(badge)
                    .map(|s| {
                        if current {
                            s.child(div().text_size(px(11.)).text_color(muted).child(tr!("worktreeList.current")))
                        } else {
                            s.children(w.branch.clone().map(|b| div().min_w_0().truncate().text_size(px(11.)).text_color(muted).child(b)))
                        }
                    })
                    .on_click(move |e, _, cx| {
                        if e.click_count() == 2 && !current {
                            open_click(cx);
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let open = open.clone();
                        let (me, root) = (me.clone(), root.clone());
                        let mut items = vec![
                            Entry::item(tr!("worktreeList.open_in_a_new_window"), move |_, cx| open(cx)).icon(IconName::AppWindow).disabled(current),
                            Entry::item(tr!("worktreeList.add_a_worktree_2"), move |window, cx| drop(me.update(cx, |p, cx| p.add_worktree(&root, window, cx)))).icon(IconName::FolderPlus),
                        ];
                        if let Some(id) = session.clone() {
                            let wb = wb.clone();
                            items.push(Entry::Separator);
                            items.push(
                                Entry::item(tr!("worktreeList.open_the_agent_session"), move |window, cx| {
                                    if let Some(w) = wb.upgrade() {
                                        let agents = w.read(cx).agents.clone();
                                        agents.update(cx, |a, cx| a.select(Some(id.clone()), cx));
                                        crate::agents::show_conversation(window, cx);
                                    }
                                })
                                .icon(IconName::Sparkles),
                            );
                        } else if !current {
                            items.push(Entry::Separator);
                            items.push(Entry::item(tr!("worktreeList.remove"), runner(&wb, GitOp::WorktreeRemove { path: path.clone(), force: true })).svg("brand/trash-2.svg").danger());
                        }
                        menu::show(items, e.position, false, window, cx);
                        cx.stop_propagation();
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// « Ajouter un worktree… »: a new branch, checked out in a folder next to the repository.
    fn add_worktree(&self, root: &Path, window: &mut Window, cx: &mut App) {
        let prompt = Prompt { title: tr!("worktreeList.add_a_worktree").into(), body: Some(tr!("worktreeList.a_new_branch_checked_out").into()), label: Some(tr!("worktreeList.branch").into()), confirm_label: tr!("worktreeList.next").into(), ..Default::default() };
        let answer = dialog::prompt(prompt, window, cx);
        let (wb, root) = (self.wb.clone(), root.to_path_buf());
        window
            .spawn(cx, async move |cx| {
                let Ok(Some(branch)) = answer.await else { return };
                let base = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let initial = root.parent().unwrap_or(&root).join(format!("{base}-{}", branch.replace(['/', '\\'], "-")));
                let Ok(asked) = cx.update(|window, cx| {
                    let prompt = Prompt { title: tr!("worktreeList.worktree_folder").into(), label: Some(tr!("worktreeList.path").into()), initial: initial.display().to_string(), confirm_label: tr!("worktreeList.add").into(), ..Default::default() };
                    dialog::prompt(prompt, window, cx)
                }) else {
                    return;
                };
                if let Ok(Some(path)) = asked.await {
                    wb.update_in(cx, |w, window, cx| w.run_op(GitOp::WorktreeAdd { path: PathBuf::from(path), branch, create: true, start: None, detach: false }, window, cx)).ok();
                }
            })
            .detach();
    }
}

/// What went wrong, in a line: the Git banner's text, and the notification's.
pub(crate) fn failure_text(e: &absinthe_git::errors::GitError) -> String {
    use absinthe_git::errors::GitError;
    match e {
            GitError::AuthRequired { .. } => tr!("gitBanner.git_asks_for_credentials_that").into(),
            GitError::Diverged => tr!("gitBanner.the_local_and_remote_branches").into(),
            GitError::NoUpstream => tr!("gitBanner.the_branch_has_no_remote").into(),
            GitError::Rejected { .. } => tr!("gitBanner.push_rejected_the_remote_branch").into(),
            GitError::Locked { .. } => tr!("gitBanner.another_git_operation_is_running").into(),
            GitError::Conflict { .. } => tr!("gitBanner.conflicts_resolve_them_then_continue").into(),
            GitError::NotARepo => tr!("gitBanner.this_folder_is_not_in").into(),
            GitError::Missing => tr!("gitBanner.git_was_not_found").into(),
            GitError::Failed { command, stderr, code } => stderr.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string).unwrap_or_else(|| tr!("gitBanner.failed_code", command = command.as_str(), code = *code).to_string()),
            GitError::Cancelled => tr!("gitBanner.cancelled").into(),
    }
}

