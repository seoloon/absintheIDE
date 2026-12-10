//! « Problèmes » (`ProblemsPanel.tsx`): every diagnostic of the project's files, by file, filtered by severity and text;
//! a click opens the file at the problem, a right click copies it.
use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::explorer::OpenFile;
use crate::shell::{Problem, Project};
use crate::style;
use crate::ui::icon;
use crate::ui::menu::{self, Entry};

/// `severityOf`: 1 error, 2 warning, the rest (information, hint) info.
#[derive(Clone, Copy, PartialEq)]
enum Severity {
    Error,
    Warning,
    Info,
}

fn severity(p: &Problem) -> Severity {
    match p.severity {
        2 => Severity::Warning,
        s if s >= 3 => Severity::Info,
        _ => Severity::Error,
    }
}

pub struct ProblemsPanel {
    project: Project,
    open_file: OpenFile,
    rows: Vec<Problem>,
    /// The severities shown (error, warning, info).
    shown: [bool; 3],
    filter: Entity<InputState>,
    focus: FocusHandle,
    _follow: Task<()>,
    _typing: Subscription,
}

impl EventEmitter<PanelEvent> for ProblemsPanel {}

/// `diagnosticText`: `src/main.rs:12:5: erreur[E0308] (rustc) message`, one line each, by file then position.
fn diagnostic_text(problems: &[&Problem], root: &Path) -> String {
    let mut all = problems.to_vec();
    all.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    all.iter()
        .map(|p| {
            let path = p.path.strip_prefix(root).ok().filter(|r| !r.as_os_str().is_empty()).map_or_else(|| p.path.display().to_string(), |r| r.to_string_lossy().replace('\\', "/"));
            let level = match severity(p) {
                Severity::Error => absinthe_i18n::tr!("severity.error"),
                Severity::Warning => absinthe_i18n::tr!("severity.warning"),
                Severity::Info => "info",
            };
            let code = if p.code.is_empty() { String::new() } else { format!("[{}]", p.code) };
            let source = if p.source.is_empty() { String::new() } else { format!(" ({})", p.source) };
            let message = p.message.trim().lines().map(str::trim).collect::<Vec<_>>().join(" · ");
            format!("{path}:{}:{}: {level}{code}{source} {message}", p.line + 1, p.column + 1)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// « Afficher les corrections »: once the file's editor is there (opened by the caller), its corrections at the cursor.
fn show_fixes_when_open(path: std::path::PathBuf, window: &mut Window, cx: &mut App) {
    let wb = crate::workbench::of_window(window, cx);
    window
        .spawn(cx, async move |cx| {
            // shortcut: waits for the editor to be there and its text read (2 s at most), as the Tauri app awaits its view.
            for _ in 0..40 {
                cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                let ready = cx.update(|_, cx| wb.upgrade().and_then(|w| w.read(cx).editor_of(&path)).filter(|e| !e.read(cx).text(cx).is_empty())).ok().flatten();
                if let Some(e) = ready {
                    cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                    cx.update(|window, cx| {
                        let f = e.focus_handle(cx);
                        window.focus(&f, cx);
                        f.dispatch_action(&gpui_kit::component::input::ToggleCodeActions, window, cx);
                    })
                    .ok();
                    return;
                }
            }
        })
        .detach();
}

impl ProblemsPanel {
    pub fn new(project: Project, open_file: OpenFile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut changed = project.diagnostics_changed();
        let follow = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(absinthe_i18n::tr!("problemsPanel.filter")));
        let typing = cx.subscribe(&filter, |_: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        Self { rows: project.problems(), project, open_file, shown: [true; 3], filter, focus: cx.focus_handle(), _follow: follow, _typing: typing }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.rows = self.project.problems();
        cx.notify();
    }

    /// `groupProblems`: the files and their problems kept by severity and by text (message, code, source or the file's
    /// path, case ignored).
    fn files(&self, cx: &App) -> Vec<(std::path::PathBuf, Vec<&Problem>)> {
        let text = self.filter.read(cx).value().trim().to_lowercase();
        let mut files: Vec<(std::path::PathBuf, Vec<&Problem>)> = Vec::new();
        for p in &self.rows {
            let in_path = p.path.to_string_lossy().to_lowercase().contains(&text);
            let kept = self.shown[severity(p) as usize] && (in_path || [&p.message, &p.code, &p.source].iter().any(|s| s.to_lowercase().contains(&text)));
            if !kept {
                continue;
            }
            match files.last_mut() {
                Some((path, list)) if *path == p.path => list.push(p),
                _ => files.push((p.path.clone(), vec![p])),
            }
        }
        files
    }
}

/// (errors, warnings) among `problems`.
pub fn counts(problems: &[Problem]) -> (usize, usize) {
    (problems.iter().filter(|p| severity(p) == Severity::Error).count(), problems.iter().filter(|p| severity(p) == Severity::Warning).count())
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
    /// `Tab.tsx`: « Problèmes », then its errors and warnings in pills (`ProblemCounts`), none at zero.
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (errors, warnings) = counts(&self.rows);
        let (theme, t) = (cx.theme(), style::tokens(cx));
        let pill = |n: usize, fg: Hsla, bg: Hsla| {
            h_flex()
                .h_4()
                .flex_shrink_0()
                .items_center()
                .px(px(6.))
                .rounded_full()
                .border_1()
                .border_color(fg.opacity(0.4))
                .bg(bg)
                .text_color(fg)
                .text_size(px(10.))
                .line_height(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(n.to_string())
        };
        h_flex()
            .gap_2()
            .child(absinthe_i18n::tr!("problemsPanel.problems"))
            .when(errors > 0, |s| s.child(pill(errors, theme.danger, t.danger_muted)))
            .when(warnings > 0, |s| s.child(pill(warnings, t.accent_2, t.accent_2_muted)))
    }
}

impl Render for ProblemsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let root = self.project.root.clone();
        let all: Vec<&Problem> = self.rows.iter().collect();
        let mut by = [0usize; 3];
        for p in &all {
            by[severity(p) as usize] += 1;
        }
        let kinds = [
            (IconName::CircleX, theme.danger, absinthe_i18n::tr!("problemsPanel.errors")),
            (IconName::TriangleAlert, t.accent_2, absinthe_i18n::tr!("problemsPanel.warnings")),
            (IconName::Info, theme.muted_foreground, "Infos"),
        ];
        let filters = kinds.into_iter().enumerate().map(|(i, (glyph, color, label))| {
            let on = self.shown[i];
            h_flex()
                .id(("severity", i))
                .h_6()
                .gap(px(6.))
                .px_2()
                .items_center()
                .whitespace_nowrap()
                .rounded(px(6.))
                .text_size(px(11.5))
                .map(|s| if on { s.bg(theme.list_hover).text_color(theme.foreground) } else { s.text_color(theme.muted_foreground).hover(|s| s.bg(theme.list_hover).text_color(theme.foreground)) })
                .child(icon(glyph, 14.).text_color(color))
                .child(format!("{label} {}", by[i]))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.shown[i] = !this.shown[i];
                    cx.notify();
                }))
        });
        let focused = self.filter.read(cx).focus_handle(cx).contains_focused(window, cx);
        let bar = h_flex()
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .pl_2()
            .pr(px(10.))
            .children(filters)
            .child(div().flex_1())
            .child(
                h_flex()
                    .h_7()
                    .w(px(224.))
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if focused { theme.primary } else { theme.border })
                    .bg(t.surface_raised)
                    .px_2()
                    .text_color(theme.muted_foreground)
                    .child(icon(IconName::Search, 14.).flex_shrink_0())
                    .child(Input::new(&self.filter).appearance(false).flex_1().min_w_0().px_0().text_size(px(12.))),
            );
        let files = self.files(cx);
        let mut list = v_flex().id("problems").flex_1().min_h_0().overflow_y_scroll().px_2().pb_2();
        if files.is_empty() {
            let text = if all.is_empty() { absinthe_i18n::tr!("problemsPanel.no_problem_in_the_project") } else { absinthe_i18n::tr!("problemsPanel.no_problem_matches_the_filter") };
            list = list.child(div().px_2().py_1().text_size(px(12.5)).text_color(theme.muted_foreground).child(text));
        }
        let shown_all: Vec<Problem> = files.iter().flat_map(|(_, l)| l.iter().map(|p| (*p).clone())).collect();
        for (fi, (path, problems)) in files.iter().enumerate() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = path.parent().and_then(|d| d.strip_prefix(&root).ok()).map(|d| d.display().to_string()).unwrap_or_default();
            let (label, color) = style::file_type(&name, &t, theme.muted_foreground, theme.primary).unwrap_or(("", theme.muted_foreground));
            let file_problems: Vec<Problem> = problems.iter().map(|p| (*p).clone()).collect();
            let file_menu = {
                let (open, path, root, mine, every) = (self.open_file.clone(), path.clone(), root.clone(), file_problems.clone(), shown_all.clone());
                let fix_project = self.project.clone();
                move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    let (open, path) = (open.clone(), path.clone());
                    let fix_list: Vec<(std::path::PathBuf, u32, String)> = mine.iter().map(|p| (p.path.clone(), p.line, p.message.clone())).collect();
                    let (fix_project, fix_restricted) = (fix_project.clone(), !fix_project.is_trusted());
                    let (mine, every, root) = (diagnostic_text(&mine.iter().collect::<Vec<_>>(), &root), diagnostic_text(&every.iter().collect::<Vec<_>>(), &root), root.clone());
                    let _ = root;
                    let items = vec![
                        Entry::item(absinthe_i18n::tr!("problemsPanel.open"), move |window, cx| open(path.clone(), None, window, cx)).icon(IconName::FileText),
                        Entry::Separator,
                        Entry::item(absinthe_i18n::tr!("problemsPanel.copy_the_file_s_problems"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(mine.clone()))).icon(IconName::Copy),
                        Entry::item(absinthe_i18n::tr!("problemsPanel.fix_the_file_s_problems"), move |window, cx| {
                            let view = crate::agents::AgentsView::of(&fix_project, cx);
                            crate::agents::fix_with_agent(&view, fix_list.clone(), window, cx);
                        })
                        .icon(IconName::Sparkles)
                        .disabled(fix_restricted),
                        Entry::item(absinthe_i18n::tr!("problemsPanel.copy_all_shown_problems"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(every.clone()))).icon(IconName::Copy),
                    ];
                    menu::show(items, e.position, false, window, cx);
                    cx.stop_propagation();
                }
            };
            list = list.child(
                h_flex()
                    .id(("problem-file", fi))
                    .h(px(26.))
                    .flex_shrink_0()
                    .gap(px(6.))
                    .px_2()
                    .items_center()
                    .whitespace_nowrap()
                    .text_size(px(12.5))
                    .child(style::badge(label, color, 14.))
                    .child(div().flex_shrink_0().child(name))
                    .child(div().min_w_0().truncate().text_size(px(11.5)).text_color(theme.muted_foreground).child(dir))
                    .child(div().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child(problems.len().to_string()))
                    .on_mouse_down(MouseButton::Right, file_menu),
            );
            for (pi, p) in problems.iter().enumerate() {
                let (glyph, color) = match severity(p) {
                    Severity::Error => (IconName::CircleX, theme.danger),
                    Severity::Warning => (IconName::TriangleAlert, t.accent_2),
                    Severity::Info => (IconName::Info, theme.muted_foreground),
                };
                let origin = [p.source.as_str(), p.code.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
                // `withCode`: text in backticks is code.
                let first = p.message.lines().next().unwrap_or_default().to_string();
                let message = h_flex().min_w_0().overflow_hidden().children(first.split('`').enumerate().map(|(k, part)| {
                    if k % 2 == 1 { div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(11.5)).child(part.to_string()) } else { div().flex_shrink_0().child(part.to_string()) }
                }));
                let (path, at, open) = (p.path.clone(), (p.line, p.column), self.open_file.clone());
                let problem_menu = {
                    let (open, path, one, mine, every) = (self.open_file.clone(), p.path.clone(), (*p).clone(), file_problems.clone(), shown_all.clone());
                    let root = root.clone();
                    let project = self.project.clone();
                    move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        let (open, path) = (open.clone(), path.clone());
                        let message = one.message.clone();
                        let located = diagnostic_text(&[&one], &root);
                        let (mine, every) = (diagnostic_text(&mine.iter().collect::<Vec<_>>(), &root), diagnostic_text(&every.iter().collect::<Vec<_>>(), &root));
                        let at = (one.line, one.column);
                        let (open2, path2) = (open.clone(), path.clone());
                        let (project, path3, one3, root3) = (project.clone(), path.clone(), one.clone(), root.clone());
                        let (fix_project, fix_one, fix_trusted) = (project.clone(), one.clone(), project.is_trusted());
                        let plugin_items = crate::workbench::plugin_menu("problems", &path, false, None, window, cx);
                        let mut items = vec![
                            Entry::item(absinthe_i18n::tr!("problemsPanel.go_to"), move |window, cx| open(path.clone(), Some(at), window, cx)).icon(IconName::ArrowDownToLine),
                            Entry::item(absinthe_i18n::tr!("problemsPanel.show_fixes"), move |window, cx| {
                                open2(path2.clone(), Some(at), window, cx);
                                show_fixes_when_open(path2.clone(), window, cx);
                            })
                            .icon(IconName::Wand)
                            .shortcut(crate::keymap::label("quickFix")),
                            Entry::item(absinthe_i18n::tr!("problemsPanel.fix_with_the_agent"), move |window, cx| {
                                let view = crate::agents::AgentsView::of(&fix_project, cx);
                                crate::agents::fix_with_agent(&view, vec![(fix_one.path.clone(), fix_one.line, fix_one.message.clone())], window, cx);
                            })
                            .icon(IconName::Sparkles)
                            .disabled(!fix_trusted),
                            Entry::Separator,
                            Entry::item(absinthe_i18n::tr!("problemsPanel.copy_message"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(message.clone()))).icon(IconName::Copy),
                            Entry::item(absinthe_i18n::tr!("problemsPanel.copy_with_location"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(located.clone()))).icon(IconName::Copy),
                            Entry::item(absinthe_i18n::tr!("problemsPanel.copy_with_the_code_line"), move |window, cx| {
                                // The open editor's text, else the file's.
                                let open = crate::workbench::of_window(window, cx).upgrade().and_then(|w| w.read(cx).editor_text(&path3, cx));
                                let reading = project.read_text(path3.clone());
                                let (one, root) = (one3.clone(), root3.clone());
                                cx.spawn(async move |cx| {
                                    let text = match open {
                                        Some(t) => Some(t),
                                        None => reading.await,
                                    };
                                    let line = text.and_then(|t| t.lines().nth(one.line as usize).map(|l| l.trim().to_string())).unwrap_or_default();
                                    let copied = format!("{}
    {line}", diagnostic_text(&[&one], &root));
                                    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(copied)));
                                })
                                .detach();
                            })
                            .icon(IconName::Copy),
                            Entry::Separator,
                            Entry::item(absinthe_i18n::tr!("problemsPanel.copy_the_file_s_problems"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(mine.clone()))).icon(IconName::Copy),
                            Entry::item(absinthe_i18n::tr!("problemsPanel.fix_the_file_s_problems"), |_, _| {}).icon(IconName::Sparkles).disabled(true),
                            Entry::item(absinthe_i18n::tr!("problemsPanel.copy_all_shown_problems"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(every.clone()))).icon(IconName::Copy),
                        ];
                        items.extend(plugin_items);
                        menu::show(items, e.position, false, window, cx);
                        cx.stop_propagation();
                    }
                };
                list = list.child(
                    h_flex()
                        .id(("problem", fi * 100_000 + pi))
                        .h(px(26.))
                        .flex_shrink_0()
                        .w_full()
                        .gap(px(6.))
                        .pl(px(28.))
                        .pr_2()
                        .items_center()
                        .whitespace_nowrap()
                        .rounded(px(6.))
                        .text_size(px(12.5))
                        .hover(|s| s.bg(theme.list_hover))
                        .child(icon(glyph, 14.).flex_shrink_0().text_color(color))
                        .child(message)
                        .when(!origin.is_empty(), |s| s.child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child(origin)))
                        .child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child(format!("[{}:{}]", p.line + 1, p.column + 1)))
                        .on_click(move |_, window, cx| open(path.clone(), Some(at), window, cx))
                        .on_mouse_down(MouseButton::Right, problem_menu),
                );
            }
        }
        v_flex().size_full().bg(theme.background).child(bar).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::diagnostic_text;
    use crate::shell::Problem;
    use std::path::Path;

    #[test]
    fn a_problem_is_copied_in_the_one_format() {
        absinthe_i18n::set_language("fr");
        let p = Problem { path: Path::new("/p/src/main.rs").into(), line: 11, column: 4, severity: 1, message: "mismatched\n  types".into(), source: "rustc".into(), code: "E0308".into() };
        assert_eq!(diagnostic_text(&[&p], Path::new("/p")), "src/main.rs:12:5: erreur[E0308] (rustc) mismatched · types");
    }
}
