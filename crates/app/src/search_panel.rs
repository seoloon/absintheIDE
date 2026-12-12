//! « Rechercher »: the side column's search, the pattern and its options, « Remplacer » folded, the
//! include / exclude globs, the ignored files; the results by file, each line with its matches marked; a click on a line
//! opens the file there.
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use absinthe_search::{FileMatches, LineMatch, Query};
use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tokio_util::sync::CancellationToken;

use crate::explorer::OpenFile;
use crate::shell::{Project, SearchEvent};
use crate::style;
use crate::ui::{icon, icon_button, Side, Tipped as _};

/// `--absinthe-row`, and the list's padding above and below.
const ROW: f32 = 26.;
const PAD: f32 = 8.;

// Alt+C, Alt+W, Alt+R in the search's fields (`searchCase`, `searchWord`, `searchRegex`; `keymap::bind`).
actions!(search_panel, [SearchCase, SearchWord, SearchRegex]);

pub fn bind_keys(_: &mut App) {}

pub struct SearchPanel {
    /// Shown in its group (the activity bar's pressed button).
    pub shown: bool,
    project: Project,
    open_file: OpenFile,
    input: Entity<InputState>,
    replace: Entity<InputState>,
    include: Entity<InputState>,
    exclude: Entity<InputState>,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    include_ignored: bool,
    show_replace: bool,
    files: Vec<FileMatches>,
    matches: usize,
    folded: HashSet<String>,
    state: State,
    cancel: Option<CancellationToken>,
    task: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    _typing: Vec<Subscription>,
}

enum State {
    Idle,
    Searching,
    Done { truncated: bool },
    Failed(String),
}

/// A row of the list: a file (its index), or one of its lines.
#[derive(Clone, Copy)]
enum Row {
    File(usize),
    Line(usize, usize),
}

impl EventEmitter<PanelEvent> for SearchPanel {}

/// `snippetStart`: where a result line starts to be shown (UTF-16 units): its indentation dropped, and a long text before
/// the first match cut so that the match is in view.
pub(crate) fn snippet_start(text: &str, first: usize) -> usize {
    let len = text.encode_utf16().count();
    let indent = len - text.trim_start().encode_utf16().count();
    if first.saturating_sub(indent) > 40 { first - 24 } else { indent.min(first) }
}

/// The byte offset of a UTF-16 position in `text` (its end when past it).
fn byte_at(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// `Highlighted`: the line from its snippet start (« … » when text is cut), its matches as byte ranges in that string.
fn highlighted(m: &LineMatch) -> (String, Vec<std::ops::Range<usize>>) {
    let from = snippet_start(&m.text, m.ranges.first().map_or(0, |r| r.0 as usize));
    let cut = byte_at(&m.text, from);
    let prefix = if cut > 0 && !m.text[..cut].trim().is_empty() { "…" } else { "" };
    let shown = format!("{prefix}{}", &m.text[cut..]);
    let shift = |b: usize| b - cut + prefix.len();
    let marks = m
        .ranges
        .iter()
        .filter_map(|&(s, e)| {
            let (s, e) = (byte_at(&m.text, (s as usize).max(from)), byte_at(&m.text, e as usize));
            (e > s).then(|| shift(s)..shift(e))
        })
        .collect();
    (shown, marks)
}

/// Comma-separated globs (`include` / `exclude` fields).
fn globs(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|g| !g.is_empty()).map(String::from).collect()
}

impl SearchPanel {
    pub fn new(project: Project, open_file: OpenFile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_string();
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let input = field(absinthe_i18n::tr!("searchPanel.search"), window, cx);
        let replace = field(absinthe_i18n::tr!("searchPanel.replace"), window, cx);
        let include = field(absinthe_i18n::tr!("searchPanel.include_e_g_ts_src"), window, cx);
        let exclude = field(absinthe_i18n::tr!("searchPanel.exclude_e_g_test_ts"), window, cx);
        let rerun = |this: &mut Self, _: Entity<InputState>, ev: &InputEvent, cx: &mut Context<Self>| {
            if matches!(ev, InputEvent::Change) {
                this.run(cx);
            }
        };
        let typing = vec![cx.subscribe(&input, rerun), cx.subscribe(&include, rerun), cx.subscribe(&exclude, rerun)];
        Self {
            project,
            open_file,
            input,
            replace,
            include,
            exclude,
            case_sensitive: false,
            whole_word: false,
            regex: false,
            include_ignored: false,
            show_replace: false,
            files: Vec::new(),
            matches: 0,
            folded: HashSet::new(),
            state: State::Idle,
            cancel: None,
            task: None,
            scroll: UniformListScrollHandle::new(),
            _typing: typing,
            shown: false,
        }
    }

    /// The window focuses the search field when the panel is brought forward.
    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.focus(window, cx));
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        if matches!(self.state, State::Searching) {
            self.state = State::Done { truncated: false };
        }
        cx.notify();
    }

    /// A new search of what is typed; the one under way stops. An empty field only clears the results.
    fn run(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.files.clear();
        self.matches = 0;
        let pattern = self.input.read(cx).value().to_string();
        if pattern.is_empty() {
            self.state = State::Idle;
            self.task = None;
            cx.notify();
            return;
        }
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        self.state = State::Searching;
        let query = self.query(pattern, cx);
        let mut events = self.project.search(query, cancel);
        self.task = Some(cx.spawn(async move |this, cx| {
            while let Some(first) = events.next().await {
                // Everything that arrived meanwhile is shown in one go.
                let mut batch = vec![first];
                while let Ok(more) = events.try_recv() {
                    batch.push(more);
                }
                let alive = this.update(cx, |this, cx| {
                    for ev in batch {
                        match ev {
                            SearchEvent::File(f) => {
                                this.matches += f.matches.iter().map(|l| l.ranges.len().max(1)).sum::<usize>();
                                this.files.push(f);
                            }
                            SearchEvent::Done(s) => this.state = State::Done { truncated: s.truncated },
                            SearchEvent::Failed(e) => this.state = State::Failed(e),
                        }
                    }
                    this.files.sort_by(|a, b| a.path.cmp(&b.path));
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn query(&self, pattern: String, cx: &App) -> Query {
        Query {
            pattern,
            regex: self.regex,
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            include: globs(&self.include.read(cx).value()),
            exclude: globs(&self.exclude.read(cx).value()),
            include_ignored: self.include_ignored,
            ..Query::default()
        }
    }

    /// After a replacement: the same search again (`runSearch`).
    pub fn search_again(&mut self, cx: &mut Context<Self>) {
        self.run(cx);
    }

    /// « Remplacer tout » / « Remplacer dans ce fichier »: the preview of `files`.
    fn preview(&self, files: Vec<FileMatches>, window: &mut Window, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        let wb = crate::workbench::of_window(window, cx);
        let query = self.query(self.input.read(cx).value().to_string(), cx);
        let replacement = self.replace.read(cx).value().to_string();
        crate::replace::ReplacePreview::open(wb, self.project.clone(), cx.weak_entity(), files, query, replacement, window, cx);
    }

    /// « Exclure ce fichier / ce dossier »: the glob added to the exclusions (the search runs again).
    fn exclude(&mut self, glob: String, window: &mut Window, cx: &mut Context<Self>) {
        let mut all = globs(&self.exclude.read(cx).value());
        all.push(glob);
        let joined = all.join(", ");
        self.exclude.update(cx, |i, cx| i.set_value(joined, window, cx));
        self.run(cx);
    }

    /// The right click on a file or a line (`fileItems`).
    fn row_menu(&self, i: usize, line: Option<usize>, root: &Path, cx: &mut Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        use crate::ui::menu::{self, Entry};
        use absinthe_i18n::tr;
        let f = self.files[i].clone();
        let rel = Path::new(&f.path).strip_prefix(root).map_or_else(|_| f.path.clone(), |r| r.to_string_lossy().replace('\\', "/"));
        let dir = rel.rsplit_once('/').map(|(d, _)| d.to_string());
        let (open, me) = (self.open_file.clone(), cx.weak_entity());
        let at = line.map(|j| (f.matches[j].line, f.matches[j].ranges.first().map_or(0, |r| r.0)));
        let text = line.map(|j| f.matches[j].text.clone());
        move |e, window, cx| {
            let path = PathBuf::from(&f.path);
            let (o, p1) = (open.clone(), path.clone());
            let mut items = vec![Entry::item(tr!("searchPanel.open"), move |window, cx| o(p1.clone(), at, window, cx)).icon(IconName::FileText)];
            if let Some(t) = text.clone() {
                items.push(Entry::item(tr!("searchPanel.copy_line"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))).icon(IconName::Copy));
            }
            let full = f.path.clone();
            items.push(Entry::item(tr!("searchPanel.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(full.clone()))).icon(IconName::Copy));
            items.push(Entry::Separator);
            let (m1, r1) = (me.clone(), rel.clone());
            items.push(Entry::item(tr!("searchPanel.exclude_this_file"), move |window, cx| drop(m1.update(cx, |s, cx| s.exclude(r1.clone(), window, cx)))).icon(IconName::FileMinus));
            let (m2, d2) = (me.clone(), dir.clone());
            items.push(
                Entry::item(tr!("searchPanel.exclude_this_folder"), move |window, cx| {
                    if let Some(d) = &d2 {
                        drop(m2.update(cx, |s, cx| s.exclude(format!("{d}/"), window, cx)));
                    }
                })
                .icon(IconName::FolderMinus)
                .disabled(dir.is_none()),
            );
            items.push(Entry::Separator);
            let (m3, one) = (me.clone(), f.clone());
            items.push(Entry::item(tr!("searchPanel.replace_in_this_file"), move |window, cx| drop(m3.update(cx, |s, cx| s.preview(vec![one.clone()], window, cx)))).icon(IconName::Replace));
            menu::show(items, e.position, false, window, cx);
            cx.stop_propagation();
        }
    }

    fn toggle(&mut self, flag: fn(&mut Self) -> &mut bool, cx: &mut Context<Self>) {
        let v = flag(self);
        *v = !*v;
        self.run(cx);
    }

    /// `rowsOf`: each file, then its lines unless folded.
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (i, f) in self.files.iter().enumerate() {
            rows.push(Row::File(i));
            if !self.folded.contains(&f.path) {
                rows.extend((0..f.matches.len()).map(|j| Row::Line(i, j)));
            }
        }
        rows
    }

    fn render_row(&self, row: Row, root: &Path, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let base = |id: ElementId| {
            h_flex()
                .id(id)
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .h(px(ROW))
                .gap(px(6.))
                .pr(px(10.))
                .items_center()
                .whitespace_nowrap()
                .rounded(px(6.))
                .text_size(px(12.5))
                .line_height(px(20.))
                .hover(|s| s.bg(theme.list_hover))
        };
        match row {
            Row::File(i) => {
                let f = &self.files[i];
                let path = PathBuf::from(&f.path);
                let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let dir = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
                let open = !self.folded.contains(&f.path);
                let count: usize = f.matches.iter().map(|m| m.ranges.len()).sum();
                let badge = match style::file_type(&name, &t, theme.muted_foreground, theme.primary) {
                    Some((label, color)) => style::badge(label, color, 14.),
                    None => style::badge("icons/file.svg", theme.muted_foreground, 14.),
                };
                let key = f.path.clone();
                base(ElementId::Name(format!("file-{i}").into()))
                    .pl_1()
                    .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0().text_color(theme.muted_foreground))
                    .child(badge)
                    .child(div().flex_shrink_0().child(name))
                    .child(div().min_w_0().truncate().text_size(px(11.)).text_color(theme.muted_foreground).child(dir))
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .h_4()
                            .flex_shrink_0()
                            .items_center()
                            .px(px(6.))
                            .rounded_full()
                            .border_1()
                            .border_color(theme.border)
                            .text_size(px(10.))
                            .line_height(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(count.to_string()),
                    )
                    .on_mouse_down(MouseButton::Right, self.row_menu(i, None, root, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.folded.remove(&key) {
                            this.folded.insert(key.clone());
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Row::Line(i, j) => {
                let f = &self.files[i];
                let m = &f.matches[j];
                let (text, marks) = highlighted(m);
                let mark = HighlightStyle { color: Some(theme.primary), background_color: Some(t.accent_muted), ..Default::default() };
                let (path, open) = (PathBuf::from(&f.path), self.open_file.clone());
                let at = (m.line, m.ranges.first().map_or(0, |r| r.0));
                base(ElementId::Name(format!("line-{i}-{j}").into()))
                    .pl(px(28.))
                    .child(div().w(px(28.)).flex_shrink_0().text_right().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child((m.line + 1).to_string()))
                    .child(div().min_w_0().truncate().child(StyledText::new(text).with_highlights(marks.into_iter().map(|r| (r, mark)))))
                    .on_mouse_down(MouseButton::Right, self.row_menu(i, Some(j), root, cx))
                    .on_click(move |_, window, cx| open(path.clone(), Some(at), window, cx))
                    .into_any_element()
            }
        }
    }
}

impl Focusable for SearchPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl BasePanel for SearchPanel {
    fn panel_name(&self) -> &'static str {
        "search"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for SearchPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Search, 14.).flex_shrink_0()).child(absinthe_i18n::tr!("searchPanel.search"))
    }

    /// The side column shows no tab bar: the panel draws its heading.
    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let root = self.project.root.clone();
        let running = matches!(self.state, State::Searching);
        let all_folded = !self.files.is_empty() && self.files.iter().all(|f| self.folded.contains(&f.path));
        let field = |input: &Entity<InputState>, window: &Window, cx: &App| {
            let focused = input.read(cx).focus_handle(cx).contains_focused(window, cx);
            h_flex()
                .h(px(30.))
                .min_w_0()
                .items_center()
                .gap(px(2.))
                .rounded(px(6.))
                .border_1()
                .border_color(if focused { theme.primary } else { theme.border })
                .bg(t.surface_raised)
                .pl(px(10.))
                .pr_1()
                .child(Input::new(input).appearance(false).flex_1().min_w_0().px_0().text_size(px(12.5)))
        };
        let option = |id: &'static str, text: &'static str, label: &'static str, key: &'static str, on: bool| {
            let (hover, fg) = (theme.list_hover, theme.foreground);
            div()
                .id(id)
                .flex()
                .h(px(22.))
                .min_w(px(22.))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .px_1()
                .font_family("JetBrains Mono")
                .text_size(px(11.))
                .map(|s| if on { s.bg(t.accent_muted).text_color(theme.primary) } else { s.text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg)) })
                .tip(Side::Bottom, label, Some(crate::keymap::label(key)))
                .child(text)
        };
        let heading = h_flex()
            .id("search-heading")
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted_foreground)
            .child(div().flex_1().min_w_0().truncate().child(absinthe_i18n::tr!("searchPanel.search").to_uppercase()))
            .when(running, |s| {
                s.child(
                    h_flex()
                        .id("search-stop")
                        .h_6()
                        .gap_1()
                        .px(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                        .tip(Side::Bottom, absinthe_i18n::tr!("searchPanel.stop_search"), None::<&str>)
                        .child(
                            icon(IconName::LoaderCircle, 14.)
                                .with_animation("search-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d)))),
                        )
                        .child(absinthe_i18n::tr!("searchPanel.stop"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                )
            })
            .child({
                let label = if all_folded { absinthe_i18n::tr!("searchPanel.expand_all") } else { absinthe_i18n::tr!("searchPanel.collapse_all") };
                let none = self.files.is_empty();
                icon_button("search-fold", IconName::ChevronsDownUp, 16., 14., cx)
                    .when(none, |s| s.opacity(0.5))
                    .tip(Side::Bottom, label, None::<&str>)
                    .when(!none, |s| {
                        s.on_click(cx.listener(move |this, _, _, cx| {
                            if all_folded {
                                this.folded.clear();
                            } else {
                                this.folded = this.files.iter().map(|f| f.path.clone()).collect();
                            }
                            cx.notify();
                        }))
                    })
            })
            .child(
                icon_button("search-refresh", IconName::RefreshCw, 16., 14., cx)
                    .tip(Side::Bottom, absinthe_i18n::tr!("searchPanel.refresh"), None::<&str>)
                    .on_click(cx.listener(|this, _, _, cx| this.run(cx))),
            );
        let replace_toggle = div()
            .id("search-replace-toggle")
            .flex()
            .h(px(30.))
            .w_5()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_color(theme.muted_foreground)
            .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
            .tip(Side::Bottom, if self.show_replace { absinthe_i18n::tr!("searchPanel.hide_replace") } else { absinthe_i18n::tr!("searchPanel.replace") }, None::<&str>)
            .child(icon(if self.show_replace { IconName::ChevronDown } else { IconName::ChevronRight }, 14.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_replace = !this.show_replace;
                cx.notify();
            }));
        let pattern = field(&self.input, window, cx)
            .child(option("search-case", "Aa", absinthe_i18n::tr!("searchPanel.match_case"), "searchCase", self.case_sensitive).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.case_sensitive, cx))))
            .child(option("search-word", "ab|", absinthe_i18n::tr!("searchPanel.whole_word"), "searchWord", self.whole_word).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.whole_word, cx))))
            .child(option("search-regex", ".*", absinthe_i18n::tr!("searchPanel.regular_expression"), "searchRegex", self.regex).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.regex, cx))));
        let can_replace = !self.files.is_empty() && !matches!(self.state, State::Searching);
        let replace = self.show_replace.then(|| {
            field(&self.replace, window, cx).child(
                icon_button("search-replace-all", IconName::Replace, 22., 14., cx)
                    .rounded(px(6.))
                    .when(!can_replace, |b| b.opacity(0.4))
                    .when(can_replace, |b| b.on_click(cx.listener(|this, _, window, cx| this.preview(this.files.clone(), window, cx))))
                    .tip(Side::Bottom, absinthe_i18n::tr!("searchPanel.replace_all_preview_first"), None::<&str>),
            )
        });
        let switch = crate::ui::switch("search-ignored", self.include_ignored, cx)
            .tip(Side::Top, absinthe_i18n::tr!("searchPanel.also_search_ignored_files"), None::<&str>)
            .on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.include_ignored, cx)));
        let fields = v_flex()
            .key_context("SearchFields")
            .on_action(cx.listener(|this, _: &SearchCase, _, cx| this.toggle(|s| &mut s.case_sensitive, cx)))
            .on_action(cx.listener(|this, _: &SearchWord, _, cx| this.toggle(|s| &mut s.whole_word, cx)))
            .on_action(cx.listener(|this, _: &SearchRegex, _, cx| this.toggle(|s| &mut s.regex, cx)))
            .gap(px(6.))
            .px_3()
            .pb_2()
            .child(h_flex().gap_1().items_start().child(replace_toggle).child(v_flex().flex_1().min_w_0().gap(px(6.)).child(pattern).children(replace)))
            .child(field(&self.include, window, cx).ml_6())
            .child(field(&self.exclude, window, cx).ml_6())
            .child(
                h_flex()
                    .id("search-ignored-row")
                    .ml_6()
                    .h_6()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(switch)
                    .child(div().id("search-ignored-label").cursor_default().child(absinthe_i18n::tr!("searchPanel.ignored_files_gitignore")).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.include_ignored, cx)))),
            );
        let pattern_empty = self.input.read(cx).value().is_empty();
        let status = match &self.state {
            State::Failed(_) => None,
            State::Searching => Some((absinthe_i18n::tr!("searchPanel.searching").to_string(), false)),
            State::Done { truncated } if !pattern_empty => Some((
                if self.matches == 0 {
                    absinthe_i18n::tr!("searchStore.no_result").to_string()
                } else {
                    let results = absinthe_i18n::trn!("count.result_one", "count.result_other", self.matches);
                    let files = absinthe_i18n::trn!("count.file_one", "count.file_other", self.files.len());
                    absinthe_i18n::tr!("searchStore.in", results = results, files = files)
                },
                *truncated,
            )),
            _ => None,
        };
        let rows = self.rows();
        let count = rows.len();
        let viewport = self.scroll.0.borrow().base_handle.bounds().size.height;
        let overflows = viewport > px(0.) && px(count as f32 * ROW + 2. * PAD) > viewport;
        let view = cx.entity().downgrade();
        v_flex()
            .size_full()
            .bg(theme.background)
            .child(gpui_kit::component::dock::header_drag(heading, cx.entity_id(), cx))
            .child(fields)
            .when_some(if let State::Failed(e) = &self.state { Some(e.clone()) } else { None }, |s, e| {
                s.child(div().px(px(14.)).pb_2().font_family("JetBrains Mono").text_size(px(11.5)).text_color(theme.danger).child(e))
            })
            .when_some(status, |s, (text, truncated)| {
                s.child(
                    div()
                        .px(px(14.))
                        .pb_1()
                        .text_size(px(11.5))
                        .text_color(theme.muted_foreground)
                        .child(text)
                        .when(truncated, |s| s.child(div().text_color(t.accent_2).child(format!(" {}", absinthe_i18n::tr!("searchPanel.results_truncated_over_10_000"))))),
                )
            })
            .child(
                div().flex_1().min_h_0().border_t_1().border_color(theme.border).child(
                    uniform_list("search-results", count, move |range, _, cx| {
                        view.upgrade()
                            .map(|v| v.update(cx, |this, cx| range.map(|n| this.render_row(rows[n], &root, cx)).collect::<Vec<_>>()))
                            .unwrap_or_default()
                    })
                    .track_scroll(&self.scroll)
                    .py(px(PAD))
                    // `inset-x-1.5`: the rows 6 px from the sides; the scrollbar takes 10 px of the width when the
                    // list overflows (GPUI's is drawn over the rows).
                    .pl(px(6.))
                    .pr(px(if overflows { 16. } else { 6. }))
                    .size_full(),
                )
                .relative()
                .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{highlighted, snippet_start};
    use absinthe_search::LineMatch;

    #[test]
    fn a_line_drops_its_indentation_and_marks_its_matches() {
        let m = LineMatch { line: 0, text: "    let été = 1;".into(), ranges: vec![(8, 11)] };
        let (text, marks) = highlighted(&m);
        assert_eq!(text, "let été = 1;");
        assert_eq!(&text[marks[0].clone()], "été");
    }

    #[test]
    fn a_far_match_cuts_the_text_before_it() {
        let text = format!("{}needle", "x".repeat(60));
        assert_eq!(snippet_start(&text, 60), 36);
        let (shown, marks) = highlighted(&LineMatch { line: 0, text, ranges: vec![(60, 66)] });
        assert!(shown.starts_with('…'));
        assert_eq!(&shown[marks[0].clone()], "needle");
    }
}
