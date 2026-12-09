//! « Historique » (`HistoryPanel.tsx`, jet-01 Git right column): the commits of HEAD or of every branch, their graph laid
//! out by the core page by page, refs, `auteur · date · hash`; a filter; one file's history; a click shows the commit's
//! details (`CommitDetails.tsx`), the row's menu acts on it. The list is virtual (thousands of commits).
use std::ops::Range;

use absinthe_git::graph::{EdgeKind, GraphRow};
use absinthe_git::log::{Commit, CommitDetail, LogPages, LogQuery, RefKind};
use absinthe_git::write::{GitOp, ResetMode};
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::diff_panel::DiffSide;
use super::Workbench;
use crate::keymap;
use crate::style;
use crate::ui::dialog::{self, Prompt};
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, icon_button, Side, Tipped as _};

/// A row's height (6 px around the subject and its line), the lanes' spacing, a page of commits, the most read again.
const ROW: f32 = 46.;
const LANE: f32 = 14.;
const PAGE: usize = 500;
const MAX: usize = 5000;

actions!(history, [Up, Down, Unselect, CopyHash]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", Up, Some("HistoryList")),
        KeyBinding::new("down", Down, Some("HistoryList")),
        KeyBinding::new("escape", Unselect, Some("HistoryList")),
        KeyBinding::new("ctrl-c", CopyHash, Some("HistoryList")),
    ]);
}

/// A reload reads as many commits as were shown, by whole pages and bounded (the list keeps its scroll).
fn reload_limit(loaded: usize) -> usize {
    MAX.min(PAGE.max(loaded.div_ceil(PAGE) * PAGE))
}

fn lane_x(lane: usize) -> f32 {
    10. + lane as f32 * LANE
}

/// Lanes the graph column needs (capped: a wider history is cut on the right).
fn lanes_of(rows: &[GraphRow]) -> usize {
    let max = rows.iter().flat_map(|r| std::iter::once(r.lane).chain(r.edges.iter().flat_map(|e| [e.from_lane, e.to_lane]))).max().unwrap_or(0);
    (max + 1).min(16)
}

/// The filter: subject or author (any case), or the start of the hash.
fn matches(c: &Commit, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    q.is_empty() || c.subject.to_lowercase().contains(&q) || c.author.to_lowercase().contains(&q) || c.oid.starts_with(&q)
}

/// jet-01: « à l’instant », « 12 min », « 3 h » (today), « hier », « lun. » (this week), « 12 nov. », « 12 nov. 2025 ».
fn relative_date(time: i64, now: jiff::Zoned) -> String {
    use jiff::Timestamp;
    let ago = now.timestamp().as_second() - time;
    if ago < 60 {
        return tr!("history.just_now").into();
    }
    if ago < 3600 {
        return format!("{} min", ago / 60);
    }
    let Ok(at) = Timestamp::from_second(time) else { return String::new() };
    let at = at.to_zoned(now.time_zone().clone());
    let days = (now.date() - at.date()).get_days();
    if days <= 0 {
        return format!("{} h", ago / 3600);
    }
    if days == 1 {
        return tr!("history.yesterday").into();
    }
    if days < 7 {
        let names: Vec<&str> = tr!("rs.app.home.weekdays").split(',').collect();
        return names.get(at.weekday().to_sunday_zero_offset() as usize).copied().unwrap_or_default().to_string();
    }
    let months: Vec<&str> = tr!("rs.app.home.months").split(',').collect();
    let month = months.get(at.month() as usize - 1).copied().unwrap_or_default();
    if at.year() == now.year() {
        tr!("rs.app.home.day_month", day = at.day(), month = month).into()
    } else {
        tr!("rs.app.history.day_month_year", day = at.day(), month = month, year = at.year()).into()
    }
}

/// The details' date (`dateStyle: medium, timeStyle: short`): « 12 nov. 2025, 14:03 », « Nov 12, 2025, 2:03 PM ».
fn full_date(time: i64) -> String {
    let Ok(at) = jiff::Timestamp::from_second(time) else { return String::new() };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let months: Vec<&str> = tr!("rs.app.home.months").split(',').collect();
    let date = tr!("rs.app.history.day_month_year", day = at.day(), month = months.get(at.month() as usize - 1).copied().unwrap_or_default(), year = at.year());
    let time = if absinthe_i18n::language().starts_with("en") {
        let h = at.hour() % 12;
        format!("{}:{:02} {}", if h == 0 { 12 } else { h }, at.minute(), if at.hour() < 12 { "AM" } else { "PM" })
    } else {
        format!("{:02}:{:02}", at.hour(), at.minute())
    };
    format!("{date}, {time}")
}

/// `https://github.com/o/r` → GitHub, else the forge's host.
pub(super) fn forge_name(web: &str) -> String {
    if web.starts_with("https://github.com/") || web.starts_with("http://github.com/") {
        return "GitHub".into();
    }
    web.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(web).to_string()
}

/// `crates/app/x.rs` → (`x.rs`, `crates/app`).
fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => (&path[i + 1..], &path[..i]),
        None => (path, ""),
    }
}

pub struct HistoryPanel {
    wb: WeakEntity<Workbench>,
    all: bool,
    filtering: bool,
    filter: Entity<InputState>,
    commits: Vec<Commit>,
    graph: Vec<GraphRow>,
    more: bool,
    loading: bool,
    error: Option<String>,
    selected: Option<String>,
    detail: Option<(String, Result<CommitDetail, String>)>,
    web: Option<String>,
    /// One file's history (from the repository root).
    path: Option<String>,
    /// Where the graph stands between pages; taken while a page is read.
    pages: Option<LogPages>,
    /// The latest request: an older answer is dropped.
    request: u64,
    /// What the list was read for (HEAD, branch, ahead, behind, writes done): read again when it changes.
    read_for: Option<(Option<String>, Option<String>, u32, u32, usize)>,
    web_for: Option<Option<String>>,
    pr: super::pull_request::PrCard,
    scroll: UniformListScrollHandle,
    pub shown: bool,
    focus: FocusHandle,
    list_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for HistoryPanel {}

impl HistoryPanel {
    pub fn new(wb: WeakEntity<Workbench>, path: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("historyPanel.subject_author_or_hash")));
        let mut subscriptions = vec![cx.subscribe_in(&filter, window, |this, _, e: &InputEvent, _, cx| {
            if matches!(e, InputEvent::Change) {
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        })];
        if let Some(w) = wb.upgrade() {
            subscriptions.push(cx.observe(&w, |this, _, cx| this.read_again(cx)));
        }
        // The workbench is being updated while it makes the panel: read after.
        let me = cx.weak_entity();
        cx.defer(move |cx| drop(me.update(cx, |this, cx| this.read_again(cx))));
        Self {
            wb,
            all: false,
            filtering: false,
            filter,
            commits: Vec::new(),
            graph: Vec::new(),
            more: false,
            loading: false,
            error: None,
            selected: None,
            detail: None,
            web: None,
            path,
            pages: None,
            request: 0,
            read_for: None,
            web_for: None,
            pr: Default::default(),
            scroll: UniformListScrollHandle::new(),
            shown: false,
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// « Historique du fichier »: that file's commits; `None`: the whole history.
    pub fn set_path(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        if self.path != path {
            self.path = path;
            // Called from the workbench's update too: the reading reads the workbench, so after it.
            let me = cx.weak_entity();
            cx.defer(move |cx| drop(me.update(cx, |p, cx| p.restart(cx))));
        }
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.detail = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.fetch(0, reload_limit(self.commits.len()), cx);
    }

    /// From the first commit again when the refs move or a write ends, as many commits as were shown.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        let w = w.read(cx);
        let Some(status) = &w.git else { return };
        let key = (status.oid.clone(), status.branch.clone(), status.ahead, status.behind, w.git_done);
        let upstream = Some(status.upstream.clone());
        let web = (self.web_for.as_ref() != Some(&upstream.clone().flatten())).then(|| w.project.git_web_url());
        // The pull request: on another branch, after a push (no commit ahead any more).
        let pr_key = (status.branch.clone(), status.ahead);
        let pr_stale = self.pr.read_for.as_ref().is_none_or(|(b, ahead)| *b != pr_key.0 || (*ahead > 0 && pr_key.1 == 0));
        if self.read_for.as_ref() != Some(&key) {
            self.read_for = Some(key);
            self.fetch(0, reload_limit(self.commits.len()), cx);
        }
        if pr_stale {
            self.pr.read_for = Some(pr_key);
            self.load_pr(cx);
        } else if let Some(r) = self.pr.read_for.as_mut() {
            r.1 = pr_key.1;
        }
        if let Some(web) = web {
            self.web_for = upstream;
            cx.spawn(async move |this, cx| {
                let web = web.await;
                this.update(cx, |this, cx| {
                    this.web = web;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    fn load_pr(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        let w = w.read(cx);
        if w.git.as_ref().and_then(|s| s.branch.as_ref()).is_none() {
            return;
        }
        let reading = w.project.git_pr();
        self.pr.loading = true;
        cx.spawn(async move |this, cx| {
            let info = reading.await;
            this.update(cx, |this, cx| {
                this.pr.loading = false;
                // A failure to read the remote: the card says nothing (`setPr(null)`).
                this.pr.info = info.ok();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn fetch(&mut self, skip: usize, limit: usize, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        self.request += 1;
        let id = self.request;
        self.loading = true;
        let query = LogQuery { all: self.all, path: self.path.clone(), skip, limit };
        let reading = w.read(cx).project.git_log(self.pages.take().unwrap_or_default(), query);
        cx.spawn(async move |this, cx| {
            let (pages, page) = reading.await;
            this.update(cx, |this, cx| {
                this.pages.get_or_insert(pages);
                if id != this.request {
                    return;
                }
                this.loading = false;
                match page {
                    // The history moved since the last page: read again from its first commit.
                    Ok(page) if page.stale => this.fetch(0, reload_limit(skip + limit), cx),
                    Ok(page) => {
                        this.error = None;
                        this.more = page.commits.len() == limit;
                        if skip == 0 {
                            this.commits = page.commits;
                            this.graph = page.graph;
                        } else {
                            this.commits.extend(page.commits);
                            this.graph.extend(page.graph);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The commits shown (their indexes), `None` without a filter.
    fn shown_rows(&self, cx: &App) -> Option<Vec<usize>> {
        let q = self.filter.read(cx).value().trim().to_string();
        (!q.is_empty()).then(|| self.commits.iter().enumerate().filter(|(_, c)| matches(c, &q)).map(|(i, _)| i).collect())
    }

    fn select(&mut self, oid: Option<String>, cx: &mut Context<Self>) {
        if self.selected == oid {
            return;
        }
        self.selected = oid.clone();
        self.detail = None;
        if let (Some(oid), Some(w)) = (oid, self.wb.upgrade()) {
            let showing = w.read(cx).project.git_show(oid.clone());
            cx.spawn(async move |this, cx| {
                let detail = showing.await;
                this.update(cx, |this, cx| {
                    if this.selected.as_ref() == Some(&oid) {
                        this.detail = Some((oid, detail));
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.shown_rows(cx).unwrap_or_else(|| (0..self.commits.len()).collect());
        if rows.is_empty() {
            return;
        }
        let at = self.selected.as_ref().and_then(|s| rows.iter().position(|&i| &self.commits[i].oid == s));
        let n = match at {
            Some(n) => (n as isize + by).clamp(0, rows.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(Some(self.commits[rows[n]].oid.clone()), cx);
        self.scroll.scroll_to_item(n, ScrollStrategy::Nearest);
    }

    fn run(&self, op: GitOp, window: &mut Window, cx: &mut App) {
        self.wb.update(cx, |w, cx| w.run_op(op, window, cx)).ok();
    }

    fn row_menu(&mut self, c: &Commit, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Some(c.oid.clone()), cx);
        let me = cx.weak_entity();
        let merge = c.parents.len() > 1;
        let branch = self.wb.upgrade().and_then(|w| w.read(cx).git.as_ref().and_then(|s| s.branch.clone())).unwrap_or_else(|| "HEAD".into());
        let op = |op: GitOp| {
            let me = me.clone();
            move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.run(op.clone(), window, cx)))
        };
        let reset = |mode: ResetMode, label: SharedString| {
            let entry = Entry::item(label, op(GitOp::Reset { to: c.oid.clone(), mode }));
            match mode {
                ResetMode::Soft => entry.icon(IconName::Layers),
                ResetMode::Mixed => entry.icon(IconName::Files),
                ResetMode::Hard => entry.svg("brand/trash-2.svg").danger(),
            }
        };
        let (oid, subject) = (c.oid.clone(), c.subject.clone());
        let items = vec![
            Entry::item(tr!("historyPanel.copy_hash"), {
                let oid = oid.clone();
                move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(oid.clone()))
            })
            .icon(IconName::Copy)
            .shortcut(keymap::label("copy")),
            Entry::item(tr!("historyPanel.copy_message"), {
                let (me, oid) = (me.clone(), oid.clone());
                move |_, cx| drop(me.update(cx, |p, cx| p.copy_message(oid.clone(), subject.clone(), cx)))
            })
            .icon(IconName::Copy),
            Entry::Separator,
            Entry::item(tr!("historyPanel.checkout_detached_head"), op(GitOp::Checkout { target: oid.clone(), create: None })).icon(IconName::ArrowRightLeft),
            Entry::item(tr!("historyPanel.create_a_branch_here"), {
                let (me, oid) = (me.clone(), oid.clone());
                move |window, cx| drop(me.update(cx, |p, cx| p.create_branch(oid.clone(), window, cx)))
            })
            .icon(IconName::GitBranchPlus),
            Entry::item(if merge { tr!("historyPanel.cherry_pick_not_for_a").into() } else { SharedString::from("Cherry-pick") }, op(GitOp::CherryPick { oid: oid.clone() })).icon(IconName::Cherry).disabled(merge),
            Entry::item(if merge { tr!("historyPanel.revert_not_for_a_merge").into() } else { SharedString::from("Revert") }, op(GitOp::Revert { oid: oid.clone() })).icon(IconName::RotateCcw).disabled(merge),
            Entry::submenu(
                tr!("historyPanel.reset_here", branch = branch),
                Some(IconName::Rewind),
                vec![reset(ResetMode::Soft, tr!("historyPanel.soft_keeps_the_index_and").into()), reset(ResetMode::Mixed, tr!("historyPanel.mixed_keeps_the_files").into()), reset(ResetMode::Hard, tr!("historyPanel.hard_discards_changes").into())],
            ),
            Entry::Separator,
            Entry::item(tr!("historyPanel.compare_with_the_working_tree"), {
                let (wb, oid) = (self.wb.clone(), oid.clone());
                move |window, cx| drop(wb.update(cx, |w, cx| w.compare_worktree(oid.clone(), window, cx)))
            })
            .icon(IconName::GitCompareArrows),
            Entry::item(tr!("historyPanel.open_on", value = self.web.as_deref().map_or("GitHub".into(), forge_name)), {
                let url = self.web.clone().map(|w| format!("{w}/commit/{oid}"));
                move |_, cx| {
                    if let Some(url) = &url {
                        cx.open_url(url)
                    }
                }
            })
            .icon(IconName::ExternalLink)
            .disabled(self.web.is_none()),
        ];
        menu::show(items, at, false, window, cx);
    }

    fn copy_message(&self, oid: String, subject: String, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        let showing = w.read(cx).project.git_show(oid);
        cx.spawn(async move |_, cx| {
            if let Ok(d) = showing.await {
                let text = if d.body.is_empty() { subject } else { format!("{subject}\n\n{}", d.body) };
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    fn create_branch(&self, oid: String, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = Prompt { title: tr!("historyPanel.new_branch_on", value = &oid[..7.min(oid.len())]).into(), label: Some(tr!("historyPanel.name").into()), confirm_label: tr!("historyPanel.create").into(), ..Default::default() };
        let answer = dialog::prompt(prompt, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(name)) = answer.await else { return };
            this.update_in(cx, |p, window, cx| p.run(GitOp::CreateBranch { name, from: Some(oid) }, window, cx)).ok();
        })
        .detach();
    }

    fn toggle_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filtering = !self.filtering;
        if self.filtering {
            self.filter.update(cx, |i, cx| i.focus(window, cx));
        } else {
            self.filter.update(cx, |i, cx| i.set_value("", window, cx));
        }
        cx.notify();
    }
}

impl Workbench {
    /// « Comparer avec la copie de travail » of a commit: its changed files listed, the one chosen opened in a diff.
    pub(super) fn compare_worktree(&mut self, oid: String, window: &mut Window, cx: &mut Context<Self>) {
        let title = tr!("historyPanel.working_tree", value = &oid[..7.min(oid.len())]).to_string();
        let root = self.git_root.clone();
        let rev = oid.clone();
        let load = self.project.git_changed_from(oid);
        self.compare_files(title, load, move |path| (DiffSide::rev(&rev, path), DiffSide::Worktree { path: root.clone().unwrap_or_default().join(path) }), window, cx);
    }

    /// `useCompareFiles`: the files `load` lists; none says so, one opens, more are picked from.
    pub(super) fn compare_files(&mut self, title: String, load: impl std::future::Future<Output = Result<Vec<String>, String>> + 'static, sides: impl Fn(&str) -> (DiffSide, DiffSide) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::picker::{pick, PickItem};
        cx.spawn_in(window, async move |w, cx| {
            let files = match load.await {
                Ok(files) => files,
                Err(e) => return drop(cx.update(|window, cx| dialog::fail(e, window, cx))),
            };
            let path = match files.len() {
                0 => {
                    let c = dialog::Confirm { title, body: Some(tr!("compare.no_file_differs").into()), confirm_label: tr!("compare.close").into(), primary: true, ..Default::default() };
                    return drop(cx.update(|window, cx| drop(dialog::confirm(c, window, cx))));
                }
                1 => files[0].clone(),
                _ => {
                    let items = files.iter().map(|f| PickItem::new(f, f, None)).collect();
                    let Ok(chosen) = cx.update(|window, cx| pick(title, tr!("compare.file_to_compare").into(), items, None, window, cx)) else { return };
                    match chosen.await {
                        Ok(Some(path)) => path,
                        _ => return,
                    }
                }
            };
            let (l, r) = sides(&path);
            w.update_in(cx, |w, window, cx| w.open_diff(l, r, window, cx)).ok();
        })
        .detach();
    }
}

impl Focusable for HistoryPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for HistoryPanel {
    fn panel_name(&self) -> &'static str {
        "history"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for HistoryPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(svg().path("brand/history.svg").size(px(14.)).flex_shrink_0()).child(tr!("historyPanel.history"))
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

/// One row of the graph: the lines reaching it from the row above (`row.edges`), those leaving it toward the next
/// (`next.edges`), the commit's dot (filled for HEAD); cut to the row.
fn graph_cell(row: GraphRow, next: Option<GraphRow>, lanes: usize, head: bool, colors: [Hsla; 7], surface: Hsla) -> impl IntoElement {
    let width = (lanes as f32 * LANE + 4.).max(32.);
    let color = move |c: usize| colors[c % colors.len()];
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let o = b.origin;
            let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                let h = ROW / 2.;
                let edges = row.edges.iter().map(|e| (e, -h)).chain(next.iter().flat_map(|n| n.edges.iter().map(|e| (e, h))));
                for (e, y0) in edges {
                    let (x0, x1, y1) = (lane_x(e.from_lane), lane_x(e.to_lane), y0 + ROW);
                    let mut p = PathBuilder::stroke(px(2.));
                    p.move_to(at(x0, y0));
                    if x0 == x1 {
                        p.line_to(at(x0, y1));
                    } else if e.kind == EdgeKind::Merge {
                        p.cubic_bezier_to(at(x1, y0 + h), at(x0, y0 + h / 2.), at(x1, y0 + h / 2.));
                        p.line_to(at(x1, y1));
                    } else {
                        p.line_to(at(x0, y1 - h));
                        p.cubic_bezier_to(at(x1, y1), at(x0, y1 - h / 2.), at(x1, y1 - h / 2.));
                    }
                    if let Ok(path) = p.build() {
                        window.paint_path(path, color(e.color));
                    }
                }
                let (x, y) = (lane_x(row.lane), h);
                let r = if head { 5. } else { 5.5 };
                let dot = Bounds::new(at(x - r, y - r), size(px(2. * r), px(2. * r)));
                let c = color(row.color);
                window.paint_quad(if head { quad(dot, px(r), c, px(0.), c, BorderStyle::Solid) } else { quad(dot, px(r), surface, px(2.), c, BorderStyle::Solid) });
            });
        },
    )
    .w(px(width))
    .h(px(ROW))
    .my(px(-6.))
    .flex_shrink_0()
}

impl Render for HistoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let (status, ready) = self.wb.upgrade().map_or((None, false), |w| {
            let w = w.read(cx);
            (w.git.clone(), w.git_ready)
        });
        let close = {
            let wb = self.wb.clone();
            icon_button("history-close", IconName::X, 28., 14., cx).tip(Side::Bottom, tr!("historyPanel.close_history"), Some(keymap::label("gitHistory"))).on_click(move |_, window, cx| drop(wb.update(cx, |w, cx| w.toggle_history(window, cx))))
        };
        let heading = h_flex()
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .child(div().flex_1().truncate().child(tr!("historyPanel.history").to_uppercase()))
            .when(status.is_some(), |s| {
                let hover = theme.list_hover;
                let fg = theme.foreground;
                s.child(icon_button("history-filter", IconName::Search, 28., 14., cx).when(self.filtering, |b| b.bg(hover)).tip(Side::Bottom, tr!("historyPanel.filter_subject_author_hash"), None::<&str>).on_click(cx.listener(|this, _, window, cx| this.toggle_filter(window, cx))))
                    .child(icon_button("history-refresh", IconName::RefreshCw, 28., 14., cx).tip(Side::Bottom, tr!("historyPanel.refresh"), None::<&str>).on_click(cx.listener(|this, _, _, cx| {
                        let n = reload_limit(this.commits.len());
                        this.fetch(0, n, cx)
                    })))
                    .child(
                        div()
                            .id("history-all")
                            .flex()
                            .h(px(22.))
                            .items_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .px_2()
                            .text_size(px(11.))
                            .whitespace_nowrap()
                            .map(|s| if self.all { s.bg(t.accent_muted).text_color(theme.primary) } else { s.bg(t.surface_raised).hover(move |s| s.text_color(fg)) })
                            .child(tr!("historyPanel.all_branches"))
                            .tip(Side::Bottom, if self.all { tr!("historyPanel.show_head_only") } else { tr!("historyPanel.show_all_branches_remotes_and") }, None::<&str>)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.all = !this.all;
                                this.restart(cx);
                            })),
                    )
            })
            .child(close);

        let note = |text: SharedString, color: Hsla| div().px(px(14.)).py_2().text_size(px(12.)).text_color(color).child(text);
        let body: AnyElement = if !ready {
            note(tr!("historyPanel.loading").into(), muted).into_any_element()
        } else if status.is_none() {
            note(tr!("historyPanel.this_project_is_not_in").into(), muted).into_any_element()
        } else {
            self.body(status.as_ref().and_then(|s| s.oid.clone()), window, cx).into_any_element()
        };

        v_flex().size_full().bg(theme.background).track_focus(&self.focus).child(heading).child(body)
    }
}

impl HistoryPanel {
    fn body(&mut self, head: Option<String>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (muted, fg) = (theme.muted_foreground, theme.foreground);
        let shown = self.shown_rows(cx);
        let count = shown.as_ref().map_or(self.commits.len(), Vec::len);
        let filtered = shown.is_some();
        let colors = [theme.primary, t.syntax_type, t.syntax_keyword, t.syntax_function, t.syntax_macro, t.syntax_number, t.syntax_string];
        let lanes = lanes_of(&self.graph);
        let (commits, graph) = (self.commits.clone(), self.graph.clone());
        let selected = self.selected.clone();
        let surface = theme.background;
        let (hover, accent_muted, accent, border) = (theme.list_hover, t.accent_muted, theme.primary, theme.border);
        let me = cx.weak_entity();
        let (more, loading, error) = (self.more, self.loading, self.error.is_some());
        let now = jiff::Zoned::now();
        let list = uniform_list("history-rows", count, {
            let (shown, head) = (shown.clone(), head.clone());
            move |range: Range<usize>, _, cx| {
                // The next page when the end comes near (not with a filter: one matching nothing would read it all).
                if !filtered && more && !loading && !error && range.end + 40 >= count {
                    let me = me.clone();
                    cx.defer(move |cx| drop(me.update(cx, |p, cx| if !p.loading { p.fetch(p.commits.len(), PAGE, cx) })));
                }
                range
                    .map(|n| {
                        let i = shown.as_ref().map_or(n, |s| s[n]);
                        let c = &commits[i];
                        let row = graph.get(i).cloned().unwrap_or(GraphRow { lane: 0, color: 0, edges: Vec::new() });
                        let is_head = head.as_ref() == Some(&c.oid);
                        // With a filter the rows are not adjacent: no lines, the dot only.
                        let cell = if filtered { graph_cell(GraphRow { lane: 0, edges: Vec::new(), ..row }, None, 1, is_head, colors, surface) } else { graph_cell(row.clone(), graph.get(i + 1).cloned(), lanes, is_head, colors, surface) };
                        let on = selected.as_ref() == Some(&c.oid);
                        let badge = |text: String, tag: bool| {
                            h_flex().h_4().max_w(px(180.)).flex_shrink_0().items_center().gap(px(2.)).overflow_hidden().whitespace_nowrap().rounded_full().border_1().px(px(6.)).text_size(px(9.)).font_weight(FontWeight::SEMIBOLD).when(tag, |s| s.child(icon(IconName::Tag, 9.).flex_shrink_0())).child(div().truncate().child(text))
                        };
                        let refs = c.refs.iter().map(|r| match r.kind {
                            RefKind::Head => badge("HEAD".into(), false).border_color(accent.opacity(0.45)).bg(accent_muted).text_color(accent),
                            RefKind::Branch => badge(r.name.clone(), false).border_color(border).text_color(colors[row.color % colors.len()]),
                            RefKind::Tag => badge(r.name.clone(), true).border_color(border),
                            RefKind::Remote => badge(r.name.clone(), false).border_color(border),
                        });
                        let date = relative_date(c.time, now.clone());
                        let line = h_flex().min_w_0().items_center().gap(px(6.)).overflow_hidden().whitespace_nowrap().text_size(px(11.)).line_height(px(16.)).text_color(muted).children(refs).map(|s| {
                            if c.refs.is_empty() {
                                s.child(div().min_w_0().truncate().child(format!("{} · {} · ", c.author, date))).child(div().flex_shrink_0().font_family("JetBrains Mono").child(c.oid[..7.min(c.oid.len())].to_string()))
                            } else {
                                s.child(div().flex_shrink_0().child(date))
                            }
                        });
                        let (oid, menu_c) = (c.oid.clone(), c.clone());
                        let me_click = me.clone();
                        let me_menu = me.clone();
                        div()
                            .id(("history-row", i))
                            .h(px(ROW))
                            .px(px(6.))
                            .child(
                                h_flex()
                                    .size_full()
                                    .gap(px(6.))
                                    .overflow_hidden()
                                    .rounded(px(8.))
                                    .px_2()
                                    .py(px(6.))
                                    .map(|s| if on { s.bg(accent_muted) } else { s.hover(move |s| s.bg(hover)) })
                                    .child(cell)
                                    .child(v_flex().flex_1().min_w_0().gap(px(3.)).child(div().truncate().text_size(px(12.5)).line_height(px(16.)).text_color(fg).child(c.subject.clone())).child(line)),
                            )
                            .on_click(move |_, window, cx| {
                                let oid = oid.clone();
                                drop(me_click.update(cx, |p, cx| {
                                    window.focus(&p.list_focus, cx);
                                    let next = (p.selected.as_ref() != Some(&oid)).then_some(oid);
                                    p.select(next, cx)
                                }))
                            })
                            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                drop(me_menu.update(cx, |p, cx| p.row_menu(&menu_c, e.position, window, cx)))
                            })
                            .into_any_element()
                    })
                    .collect()
            }
        })
        .track_scroll(&self.scroll)
        .size_full();

        let path_line = self.path.clone().map(|path| {
            let (name, _) = split_path(&path);
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.))
                .px(px(14.))
                .pb(px(6.))
                .text_size(px(11.5))
                .text_color(muted)
                .child(div().flex_shrink_0().child(tr!("historyPanel.history_of")))
                .child(div().text_color(fg).child(name.to_string()))
                .child(icon_button("history-whole", IconName::X, 16., 12., cx).tip(Side::Bottom, tr!("historyPanel.whole_history"), None::<&str>).on_click(cx.listener(|this, _, _, cx| this.set_path(None, cx))))
        });
        let focused = self.filter.read(cx).focus_handle(cx).is_focused(window);
        let filter_row = (self.filtering || !self.filter.read(cx).value().is_empty()).then(|| {
            h_flex().flex_shrink_0().px(px(10.)).pb(px(6.)).child(
                h_flex()
                    .h_7()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if focused { theme.primary } else { theme.border })
                    .bg(t.surface_raised)
                    .px_2()
                    .child(Input::new(&self.filter).appearance(false).px_0().py_0().h(px(26.)).flex_1().text_size(px(12.))),
            )
        });
        let overlay_note = if let Some(e) = &self.error {
            Some(div().absolute().left(px(14.)).right(px(14.)).top_2().text_size(px(12.)).text_color(theme.danger).child(e.clone()))
        } else if !self.loading && count == 0 {
            Some(div().absolute().left(px(14.)).right(px(14.)).top_2().text_size(px(12.)).text_color(muted).child(if filtered { tr!("historyPanel.no_matching_commit") } else { tr!("historyPanel.no_commit") }))
        } else {
            None
        };
        let next = (filtered && self.more).then(|| {
            let label = if self.loading { tr!("historyPanel.reading").to_string() } else { tr!("historyPanel.search_the_next_commits_read", PAGE = PAGE, length = self.commits.len()).to_string() };
            div()
                .id("history-next")
                .flex_shrink_0()
                .mx(px(14.))
                .my_2()
                .text_size(px(12.))
                .text_color(muted)
                .hover(move |s| s.text_color(fg))
                .child(label)
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.loading {
                        this.fetch(this.commits.len(), PAGE, cx)
                    }
                }))
        });
        let details = self.selected.clone().and_then(|oid| self.commits.iter().find(|c| c.oid == oid).cloned()).map(|c| self.details(c, cx));
        let branch = self.wb.upgrade().and_then(|w| w.read(cx).git.as_ref().and_then(|s| s.branch.clone()));
        let head_subject = head.as_ref().and_then(|h| self.commits.iter().find(|c| &c.oid == h)).map(|c| c.subject.clone()).unwrap_or_default();
        let reload = {
            let me = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.load_pr(cx)))
        };
        let pr = super::pull_request::card(&self.pr, branch, head_subject, self.wb.clone(), reload, cx);

        v_flex()
            .flex_1()
            .min_h_0()
            .children(filter_row)
            .children(path_line)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.list_focus)
                    .key_context("HistoryList")
                    .on_action(cx.listener(|this, _: &Up, _, cx| this.step(-1, cx)))
                    .on_action(cx.listener(|this, _: &Down, _, cx| this.step(1, cx)))
                    .on_action(cx.listener(|this, _: &Unselect, _, cx| this.select(None, cx)))
                    .on_action(cx.listener(|this, _: &CopyHash, _, cx| {
                        if let Some(oid) = &this.selected {
                            cx.write_to_clipboard(ClipboardItem::new_string(oid.clone()));
                        }
                    }))
                    .child(list)
                    .children(overlay_note),
            )
            .children(next)
            .children(details)
            .child(pr)
    }

    /// `CommitDetails`: the message, author and date, the files with `+a −b` (a merge: against its first parent); a
    /// click on a file opens its diff `commit^ ↔ commit`.
    fn details(&self, c: Commit, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (muted, fg, hover) = (theme.muted_foreground, theme.foreground, theme.list_hover);
        let detail = self.detail.as_ref().filter(|(oid, _)| *oid == c.oid).map(|(_, d)| d.clone());
        let wb = self.wb.clone();
        let root = wb.upgrade().and_then(|w| w.read(cx).git_root.clone()).unwrap_or_default();
        let header = h_flex()
            .items_start()
            .gap_2()
            .px(px(14.))
            .pt(px(10.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(fg).child(c.subject.clone()))
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(11.))
                            .text_color(muted)
                            .child(format!("{} <{}> · {} · {}{}", c.author, c.email, full_date(c.time), &c.oid[..10.min(c.oid.len())], if c.parents.len() > 1 { tr!("commitDetails.merge_compared_with_the_first").to_string() } else { String::new() })),
                    ),
            )
            .child(icon_button("details-close", IconName::X, 28., 14., cx).tip(Side::Bottom, tr!("commitDetails.close_details"), None::<&str>).on_click(cx.listener(|this, _, _, cx| this.select(None, cx))));
        let files: AnyElement = match &detail {
            None => div().px_2().pt_2().text_size(px(12.)).text_color(muted).child(tr!("commitDetails.loading")).into_any_element(),
            Some(Err(e)) => div().px_2().pt_2().text_size(px(12.)).text_color(theme.danger).child(e.clone()).into_any_element(),
            Some(Ok(d)) => v_flex()
                .when(!d.body.is_empty(), |s| s.child(div().px_2().pt_2().text_size(px(12.)).text_color(muted).child(d.body.clone())))
                .child(
                    v_flex()
                        .pt(px(6.))
                        .when(d.files.is_empty(), |s| s.child(div().px_2().text_size(px(12.)).text_color(muted).child(tr!("commitDetails.no_file_changed"))))
                        .children(d.files.iter().enumerate().map(|(i, f)| {
                            let (name, dir) = split_path(&f.path);
                            let kind = style::file_type(name, &t, muted, theme.primary);
                            let left = DiffSide::rev(&format!("{}^", c.oid), f.orig_path.as_deref().unwrap_or(&f.path));
                            let right = DiffSide::rev(&c.oid, &f.path);
                            let (wb_c, wb_m) = (wb.clone(), wb.clone());
                            let (l, r) = (left.clone(), right.clone());
                            let (oid, path, abs) = (c.oid.clone(), f.path.clone(), root.join(&f.path));
                            let me = cx.weak_entity();
                            h_flex()
                                .id(("commit-file", i))
                                .h(px(26.))
                                .w_full()
                                .items_center()
                                .gap(px(6.))
                                .whitespace_nowrap()
                                .rounded(px(6.))
                                .pl_2()
                                .pr(px(10.))
                                .text_size(px(12.5))
                                .hover(move |s| s.bg(hover))
                                .child(style::badge(kind.map_or("·", |k| k.0), kind.map_or(muted, |k| k.1), 14.))
                                .child(div().flex_shrink_0().text_color(fg).child(name.to_string()))
                                .child(div().min_w_0().truncate().text_size(px(11.)).text_color(muted).child(dir.to_string()))
                                .child(div().flex_1())
                                .child(if f.binary {
                                    div().flex_shrink_0().text_size(px(11.)).text_color(muted).child(tr!("commitDetails.binary")).into_any_element()
                                } else {
                                    h_flex().flex_shrink_0().gap(px(4.)).font_family("JetBrains Mono").text_size(px(11.)).child(div().text_color(theme.primary).child(format!("+{}", f.added))).child(div().text_color(theme.danger).child(format!("−{}", f.removed))).into_any_element()
                                })
                                .tip(Side::Right, if let Some(o) = &f.orig_path { format!("{o} → {}", f.path) } else { tr!("commitDetails.open_diff_2", path = f.path.as_str()).to_string() }, None::<&str>)
                                .on_click(move |_, window, cx| drop(wb_c.update(cx, |w, cx| w.open_diff(l.clone(), r.clone(), window, cx))))
                                .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    let diff = {
                                        let (wb, l, r) = (wb_m.clone(), left.clone(), right.clone());
                                        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.open_diff(l.clone(), r.clone(), window, cx)))
                                    };
                                    let open = {
                                        let (wb, abs) = (wb_m.clone(), abs.clone());
                                        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.open_path(abs.clone(), window, cx)))
                                    };
                                    let cmp = {
                                        let (wb, oid, path, abs) = (wb_m.clone(), oid.clone(), path.clone(), abs.clone());
                                        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.open_diff(DiffSide::rev(&oid, &path), DiffSide::Worktree { path: abs.clone() }, window, cx)))
                                    };
                                    let history = {
                                        let (me, path) = (me.clone(), path.clone());
                                        move |_: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.set_path(Some(path.clone()), cx)))
                                    };
                                    let copy = {
                                        let path = path.clone();
                                        move |_: &mut Window, cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
                                    };
                                    // shortcut: the explorer is shown, not yet scrolled to the file (`revealFile`), until the explorer can select a path.
                                    let reveal = {
                                        let wb = wb_m.clone();
                                        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.show_explorer(window, cx)))
                                    };
                                    let items = vec![
                                        Entry::item(tr!("commitDetails.open_diff"), diff).icon(IconName::FileDiff).shortcut(tr!("keys.enter")),
                                        Entry::item(tr!("commitDetails.open_file"), open).icon(IconName::FileText),
                                        Entry::item(tr!("commitDetails.compare_with_the_working_tree"), cmp).icon(IconName::GitCompareArrows),
                                        Entry::item(tr!("commitDetails.file_history"), history).svg("brand/history.svg"),
                                        Entry::Separator,
                                        Entry::item(tr!("commitDetails.copy_path"), copy).icon(IconName::Copy).shortcut(keymap::label("copy")),
                                        Entry::item(tr!("commitDetails.reveal_in_file_manager"), reveal).icon(IconName::ListTree),
                                    ];
                                    menu::show(items, e.position, false, window, cx);
                                })
                        })),
                )
                .into_any_element(),
        };
        v_flex()
            .flex_shrink_0()
            .max_h(relative(0.5))
            .min_h_0()
            .border_t_1()
            .border_color(theme.border)
            .child(header)
            .child(div().id("commit-files").flex_1().min_h_0().overflow_y_scroll().px(px(6.)).pb_2().child(files))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{forge_name, reload_limit};

    #[test]
    fn pages_and_forges() {
        assert_eq!((reload_limit(0), reload_limit(501), reload_limit(99_999)), (500, 1000, 5000));
        assert_eq!(forge_name("https://github.com/o/r"), "GitHub");
        assert_eq!(forge_name("https://gitlab.example.com/o/r"), "gitlab.example.com");
    }
}
