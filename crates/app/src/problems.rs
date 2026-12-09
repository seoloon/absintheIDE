//! « Problems »: the diagnostics of the project's files, errors first; a click opens the file at the line.
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use crate::explorer::OpenFile;
use crate::shell::{Problem, Project};

pub struct ProblemsPanel {
    project: Project,
    open_file: OpenFile,
    rows: Vec<Problem>,
    focus: FocusHandle,
    _follow: Task<()>,
}

impl EventEmitter<PanelEvent> for ProblemsPanel {}

impl ProblemsPanel {
    pub fn new(project: Project, open_file: OpenFile, cx: &mut Context<Self>) -> Self {
        let mut changed = project.diagnostics_changed();
        let follow = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        Self { rows: project.problems(), project, open_file, focus: cx.focus_handle(), _follow: follow }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.rows = self.project.problems();
        cx.notify();
    }
}

/// (errors, warnings) among `problems`.
pub fn counts(problems: &[Problem]) -> (usize, usize) {
    (problems.iter().filter(|p| p.severity == 1).count(), problems.iter().filter(|p| p.severity == 2).count())
}

impl Focusable for ProblemsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ProblemsPanel {
    fn panel_name(&self) -> &'static str {
        "problems"
    }
}

impl Panel for ProblemsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (errors, warnings) = counts(&self.rows);
        match errors + warnings {
            0 => absinthe_i18n::tr!("problemsPanel.problems").to_string(),
            n => format!("{} ({n})", absinthe_i18n::tr!("problemsPanel.problems")),
        }
    }
}

impl Render for ProblemsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        if self.rows.is_empty() {
            return div().p_3().text_color(theme.muted_foreground).child(absinthe_i18n::tr!("problemsPanel.no_problem_in_the_project")).into_any_element();
        }
        let root = self.project.root.clone();
        let rows = self.rows.iter().enumerate().map(|(i, p)| {
            let color = match p.severity {
                1 => theme.danger,
                2 => theme.warning,
                _ => theme.muted_foreground,
            };
            let shown = p.path.strip_prefix(&root).unwrap_or(&p.path).display().to_string();
            let (path, at, open) = (p.path.clone(), (p.line, p.column), self.open_file.clone());
            h_flex()
                .id(("problem", i))
                .gap_3()
                .px_3()
                .py_1()
                .items_start()
                .hover(|s| s.bg(theme.list_hover))
                .cursor_pointer()
                .child(div().mt_1().size_2().flex_shrink_0().rounded_full().bg(color))
                .child(div().flex_1().min_w_0().child(p.message.lines().next().unwrap_or_default().to_string()))
                .child(div().flex_shrink_0().text_color(theme.muted_foreground).child(format!("{shown}:{}", p.line + 1)))
                .on_click(move |_, window, cx| open(path.clone(), Some(at), window, cx))
        });
        v_flex().id("problems").size_full().overflow_y_scroll().children(rows).into_any_element()
    }
}
