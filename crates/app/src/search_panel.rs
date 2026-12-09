//! « Search »: the project's files for a text, as ripgrep finds them; a click on a match opens the file at its line.
use std::path::PathBuf;

use absinthe_search::{FileMatches, Query};
use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Selectable as _, Sizable as _};
use gpui_kit::*;
use tokio_util::sync::CancellationToken;

use crate::explorer::OpenFile;
use crate::shell::{Project, SearchEvent};

pub struct SearchPanel {
    /// Shown in its group (the activity bar's pressed button).
    pub shown: bool,
    project: Project,
    open_file: OpenFile,
    input: Entity<InputState>,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    files: Vec<FileMatches>,
    matches: usize,
    state: State,
    cancel: Option<CancellationToken>,
    task: Option<Task<()>>,
    _typing: Subscription,
}

enum State {
    Idle,
    Searching,
    Done { truncated: bool },
    Failed(String),
}

impl EventEmitter<PanelEvent> for SearchPanel {}

impl SearchPanel {
    pub fn new(project: Project, open_file: OpenFile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(absinthe_i18n::tr!("searchPanel.search")));
        let typing = cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.run(cx);
            }
        });
        Self { project, open_file, input, case_sensitive: false, whole_word: false, regex: false, files: Vec::new(), matches: 0, state: State::Idle, cancel: None, task: None, _typing: typing, shown: false }
    }

    /// The window focuses the search field when the panel is brought forward.
    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.focus(window, cx));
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
        let query = Query { pattern, regex: self.regex, case_sensitive: self.case_sensitive, whole_word: self.whole_word, ..Query::default() };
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

    fn toggle(&mut self, flag: fn(&mut Self) -> &mut bool, cx: &mut Context<Self>) {
        let v = flag(self);
        *v = !*v;
        self.run(cx);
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
        gpui_kit::component::h_flex().gap_2().child(crate::ui::icon(gpui_kit::assets::IconName::Search, 14.).flex_shrink_0()).child(absinthe_i18n::tr!("searchPanel.search"))
    }
}

impl Render for SearchPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let root = self.project.root.clone();
        let toggles = h_flex()
            .gap_1()
            .child(Button::new("case").ghost().small().label("Aa").selected(self.case_sensitive).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.case_sensitive, cx))))
            .child(Button::new("word").ghost().small().label("ab").selected(self.whole_word).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.whole_word, cx))))
            .child(Button::new("regex").ghost().small().label(".*").selected(self.regex).on_click(cx.listener(|this, _, _, cx| this.toggle(|s| &mut s.regex, cx))));
        let status = match &self.state {
            State::Idle => String::new(),
            State::Searching => absinthe_i18n::tr!("searchPanel.searching").to_string(),
            State::Done { truncated } => format!("{} / {}{}", self.matches, self.files.len(), if *truncated { format!(" {}", absinthe_i18n::tr!("searchPanel.results_truncated_over_10_000")) } else { String::new() }),
            State::Failed(e) => e.clone(),
        };
        let (fg, muted, hover) = (theme.foreground, theme.muted_foreground, theme.list_hover);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, f) in self.files.iter().enumerate() {
            let path = PathBuf::from(&f.path);
            let shown = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
            rows.push(div().px_3().pt_2().text_color(fg).child(format!("{shown}  ({})", f.matches.len())).into_any_element());
            for (j, m) in f.matches.iter().enumerate() {
                let (path, open) = (path.clone(), self.open_file.clone());
                let at = (m.line, m.ranges.first().map_or(0, |r| r.0));
                rows.push(
                    h_flex()
                        .id(("match", i * 100_000 + j))
                        .gap_2()
                        .px_3()
                        .pl_6()
                        .cursor_pointer()
                        .hover(|s| s.bg(hover))
                        .child(div().flex_shrink_0().text_color(muted).child(format!("{}", m.line + 1)))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(m.text.trim().to_string()))
                        .on_click(move |_, window, cx| open(path.clone(), Some(at), window, cx))
                        .into_any_element(),
                );
            }
        }
        v_flex()
            .size_full()
            .child(h_flex().gap_2().p_2().items_center().child(div().flex_1().child(Input::new(&self.input))).child(toggles))
            .child(div().px_3().pb_1().text_color(muted).child(status))
            .child(v_flex().id("search-results").flex_1().min_h_0().overflow_y_scroll().children(rows))
    }
}
