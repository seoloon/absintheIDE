//! The home, drawn (`docs/design/jet-03/screens/home.html`: its `h-*` classes give the values).
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;

use super::*;
use crate::style;
use crate::ui::{button, icon, kbd, Side, Tipped as _, Variant};
use crate::welcome::mark;
use model::{Typed, Why};

/// Under this width, « Next up » and the activity go.
const SIDE: f32 = 1080.;
/// Under this width, the actions are their icons alone and the wordmark goes.
const WIDE: f32 = 920.;

/// A row under the pointer, on its way to a folder.
#[derive(Clone)]
struct DraggedProject(String);

struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().rounded(px(9.)).border_1().border_color(theme.primary).bg(theme.background).text_color(theme.foreground).px(px(10.)).py(px(5.)).text_size(px(13.)).child(self.0.clone())
    }
}

fn panel(cx: &App) -> Div {
    let theme = cx.theme();
    div().rounded(px(14.)).border_1().border_color(theme.border).bg(theme.background)
}

fn truncated(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}

fn to_review(count: usize, name: &str) -> String {
    if count == 1 { tr!("rs.app.home.review_one", name = name, count = count) } else { tr!("rs.app.home.review_other", name = name, count = count) }
}

/// The project's own icon, else its main technology's (as in the Explorer), else its initials.
fn project_mark(home: &Home, r: &RecentProject, size: f32, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let name = initials(&r.name);
    let fallback = move || div().text_size(px(size * 0.6)).font_weight(FontWeight::SEMIBOLD).child(name.clone()).into_any_element();
    if let Some(file) = home.icons.get(&r.path) {
        return img(file.clone()).size(px(size)).object_fit(ObjectFit::Contain).with_fallback(fallback).into_any_element();
    }
    let kind = home.profiles.get(&r.path).and_then(|p| p.technologies.iter().find(|t| t.id != "compose")).and_then(|t| {
        let sample = match t.id.as_str() {
            "rust" => "a.rs",
            "tauri" | "slint" => "cargo.toml",
            "react" => "a.tsx",
            "next" => "next.config.js",
            "vite" => "vite.config.js",
            "tailwind" => "tailwind.config.js",
            "python" => "a.py",
            "lua" => "a.lua",
            other => return style::file_type(&format!("a.{other}"), &style::tokens(cx), theme.muted_foreground, theme.primary),
        };
        style::file_type(sample, &style::tokens(cx), theme.muted_foreground, theme.primary)
    });
    match kind {
        Some((path, color)) => style::badge(path, color, size).into_any_element(),
        None => fallback(),
    }
}

/// One of the islands' actions.
fn action(id: &'static str, name: IconName, accent: bool, label: &'static str, tip: &'static str, key: Option<&'static str>, wide: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover = theme.list_hover;
    let keys = key.map(|k| format!("{}+{k}", if crate::keymap::MAC { "⌘" } else { "Ctrl" }));
    h_flex()
        .id(id)
        .h_7()
        .flex_shrink_0()
        .items_center()
        .gap(px(7.))
        .rounded(px(8.))
        .px(px(if wide { 9. } else { 7. }))
        .text_size(px(12.5))
        .whitespace_nowrap()
        .hover(move |s| s.bg(hover))
        .child(icon(name, 15.).flex_shrink_0().when(accent, |i| i.text_color(theme.primary)))
        .when(wide && !label.is_empty(), |s| s.child(label))
        .tip(Side::Bottom, tip, keys)
}

/// A button of the top panel.
fn plain(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (hover, muted) = (theme.list_hover, theme.muted_foreground);
    h_flex()
        .id(id)
        .h(px(32.))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .px(px(12.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(style::tokens(cx).surface_raised)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .hover(move |s| s.bg(hover).border_color(muted))
}

/// The accent button, with the Enter key in it.
fn go(label: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (fill, on) = (theme.primary, theme.primary_foreground);
    h_flex()
        .id("go")
        .h(px(32.))
        .flex_shrink_0()
        .items_center()
        .gap(px(10.))
        .pl(px(14.))
        .pr(px(8.))
        .rounded(px(9.))
        .bg(fill)
        .text_color(on)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .hover(move |s| s.bg(fill.opacity(0.86)))
        .child(label.into())
        .child(div().rounded(px(5.)).bg(on.opacity(0.14)).px(px(4.)).py(px(2.)).child(icon(IconName::CornerDownLeft, 12.)))
}

impl Home {
    /// « Pick up where you left off »: the highlighted project (or what the field asks for), and « Next up ».
    pub(super) fn top(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = f32::from(window.viewport_size().width);
        let hero = match model::typed(&self.field.read(cx).value()) {
            Typed::Words(words) => {
                let found = self.recent.iter().find(|r| Some(&r.path) == self.selected.as_ref() && self.score(r, &words) > 0).cloned();
                match found {
                    Some(r) => self.project_hero(&r, width >= SIDE, cx),
                    None => self.intent_hero(IconName::Search, tr!("rs.app.home.no_project_named", name = words.as_str()), tr!("rs.app.home.looked_in").into(), tr!("rs.app.home.maybe_folder").into(), tr!("rs.app.home.open_a_folder").into(), cx),
                }
            }
            Typed::Clone { url, name } => self.intent_hero(IconName::Download, tr!("rs.app.home.clone_name", name = name.as_str()), url, tr!("rs.app.home.clone_where").into(), tr!("rs.app.home.clone_and_open").into(), cx),
            Typed::Ssh(host) => self.intent_hero(IconName::Server, tr!("rs.app.home.connect_to", host = host.as_str()), self.field.read(cx).value().trim().to_string(), tr!("rs.app.home.connect_then").into(), tr!("rs.app.home.connect").into(), cx),
            Typed::Path(path) => {
                let name = expand(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                self.intent_hero(IconName::FolderOpen, tr!("rs.app.home.open_name", name = name.as_str()), path, tr!("rs.app.home.path_added").into(), tr!("rs.app.home.open").into(), cx)
            }
        };
        h_flex()
            .size_full()
            .items_stretch()
            .gap(px(8.))
            .child(panel(cx).flex_1().min_w_0().h(px(158.)).px(px(20.)).pt(px(18.)).pb(px(16.)).child(hero))
            .when(width >= SIDE, |s| s.child(self.next_panel((width - 48.) / 4., cx)))
            .into_any_element()
    }

    fn intent_hero(&self, name: IconName, title: impl Into<SharedString>, path: String, note: String, verb: String, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .justify_between()
            .child(
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .child(self.tile(icon(name, 20.).text_color(theme.primary).into_any_element(), cx))
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(px(3.))
                            .child(div().truncate().text_size(px(21.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                            .child(truncated(path).font_family("JetBrains Mono").text_size(px(11.5)).text_color(theme.muted_foreground)),
                    ),
            )
            .child(truncated(note).text_size(px(12.5)).text_color(theme.muted_foreground))
            .child(h_flex().child(go(verb, cx).on_click(cx.listener(|this, _, window, cx| this.enter(false, window, cx)))))
    }

    fn tile(&self, child: AnyElement, cx: &App) -> Div {
        div().flex().size(px(42.)).flex_shrink_0().items_center().justify_center().rounded(px(11.)).border_1().border_color(cx.theme().border).bg(style::tokens(cx).surface_raised).child(child)
    }

    fn project_hero(&self, r: &RecentProject, side: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let is_remote = remote(&r.path);
        let git = self.git.get(&r.path);
        let state = git.and_then(|g| g.state.as_ref());
        let profile = self.profiles.get(&r.path);
        let trusted = !is_remote && self.shell.is_trusted(Path::new(&r.path));
        let stack: Vec<&str> = profile.map(|p| p.technologies.iter().filter(|t| t.id != "compose").take(3).map(|t| t.label.as_str()).collect()).unwrap_or_default();

        let mut facts: Vec<String> = Vec::new();
        if let Some(a) = self.agents.get(Path::new(&r.path)) {
            if let Some(name) = &a.permission {
                facts.push(tr!("rs.app.home.waits_permission", name = name.as_str()));
            }
            if a.review > 0 {
                facts.push(to_review(a.review, &a.reviewer));
            }
        }
        if let Some(s) = state {
            if s.changed > 0 {
                facts.push(trn!("rs.app.home.files_one", "rs.app.home.files_other", s.changed));
            }
            if s.ahead > 0 {
                facts.push(trn!("rs.app.home.push_one", "rs.app.home.push_other", s.ahead));
            }
            if s.behind > 0 {
                facts.push(trn!("rs.app.home.pull_one", "rs.app.home.pull_other", s.behind));
            }
        }
        let (last, at) = match state.and_then(|s| s.commit.as_ref()) {
            Some((subject, time)) => (subject.clone(), when((*time).max(0) as u64)),
            None => (if r.opened_at > 0 { tr!("rs.app.home.last_opened").to_string() } else { String::new() }, when(r.opened_at)),
        };
        let running = window_of(Path::new(&r.path), cx).is_some();
        let (p1, p2, p3) = (r.path.clone(), r.path.clone(), r.path.clone());

        let runs = profile.filter(|_| trusted).map(|p| p.scripts.iter().take(4).cloned().collect::<Vec<_>>()).unwrap_or_default();
        let info = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .justify_between()
            .child(
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .min_w_0()
                    .child(self.tile(project_mark(self, r, 28., cx), cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                h_flex()
                                    .gap(px(10.))
                                    .min_w_0()
                                    .items_center()
                                    .child(div().min_w_0().truncate().text_size(px(21.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).child(r.name.clone()))
                                    .children(git.map(|g| h_flex().min_w_0().h(px(22.)).px(px(8.)).gap(px(5.)).items_center().rounded(px(7.)).border_1().border_color(theme.border).text_size(px(11.5)).child(icon(IconName::GitBranch, 12.).flex_shrink_0()).child(truncated(g.branch.clone())))),
                            )
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap(px(6.))
                                    .text_size(px(12.))
                                    .text_color(muted)
                                    .child(truncated(r.path.clone()).font_family("JetBrains Mono").text_size(px(11.5)))
                                    .children((!stack.is_empty()).then(|| div().flex_shrink_0().child(format!("· {}", stack.join(" · "))))),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(14.))
                    .min_w_0()
                    .text_size(px(12.5))
                    .text_color(muted)
                    .children(facts.into_iter().map(|f| div().flex_shrink_0().text_color(t.accent_2).child(f)))
                    .child(truncated(last))
                    .child(div().flex_shrink_0().child(at)),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .min_w_0()
                    .items_center()
                    .child(go(if running { tr!("rs.app.home.go_to_window") } else { tr!("rs.app.home.open") }, cx).on_click(cx.listener(move |this, _, window, cx| this.open(PathBuf::from(&p1), false, Then::Nothing, window, cx))))
                    .child(plain("go-new", cx).child(tr!("home.new_window")).on_click(cx.listener(move |this, _, window, cx| this.open(PathBuf::from(&p2), true, Then::Nothing, window, cx))))
                    .when(!is_remote, |s| {
                        s.child(plain("go-terminal", cx).w(px(32.)).px_0().child(icon(IconName::SquareTerminal, 15.)).tip(Side::Top, tr!("rs.app.home.terminal_here"), None::<&str>).on_click(cx.listener(move |this, _, window, cx| this.open(PathBuf::from(&p3), false, Then::Terminal, window, cx))))
                    })
                    .child(h_flex().flex_1().min_w_0().h(px(32.)).ml(px(8.)).gap(px(2.)).overflow_hidden().children(runs.into_iter().map(|s| {
                        let (path, id) = (r.path.clone(), s.id.clone());
                        let tip = tr!("rs.app.home.open_and_run", name = r.name.as_str(), script = s.label.as_str());
                        let (hover, accent) = (theme.list_hover, theme.primary);
                        h_flex()
                            .id(SharedString::from(format!("run-{}", s.id)))
                            .h(px(32.))
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(7.))
                            .px(px(9.))
                            .rounded(px(9.))
                            .font_family("JetBrains Mono")
                            .text_size(px(12.))
                            .text_color(muted)
                            .hover(move |s| s.bg(hover).text_color(accent))
                            .child(icon(IconName::Play, 10.))
                            .child(s.label.rsplit(':').next().unwrap_or(&s.label).to_string())
                            .tip(Side::Top, tip, None::<&str>)
                            .on_click(cx.listener(move |this, _, window, cx| this.open(PathBuf::from(&path), false, Then::Run(id.clone()), window, cx)))
                    }))),
            );
        let activity = self.activity.get(&r.path).filter(|_| side).map(|days| {
            let total: u32 = days.iter().sum();
            let colors = days
                .iter()
                .enumerate()
                .map(|(i, &n)| match n {
                    0 => theme.border,
                    _ if i + 1 == days.len() => theme.primary,
                    1 => theme.foreground.opacity(0.45),
                    2 | 3 => theme.foreground.opacity(0.68),
                    _ => theme.foreground.opacity(0.95),
                })
                .collect();
            v_flex().w(px(246.)).flex_shrink_0().h_full().justify_end().gap(px(12.)).child(backdrop::slots(colors)).child(
                h_flex()
                    .justify_between()
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child(tr!("rs.app.home.four_weeks"))
                    .child(if total == 0 { tr!("rs.app.home.no_commits").to_string() } else { trn!("rs.app.home.commits_one", "rs.app.home.commits_other", total) }),
            )
        });
        h_flex().size_full().gap(px(32.)).child(info).children(activity)
    }

    fn next_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let next = model::next_up(&self.recent, self.first.as_deref(), |path| {
            let agents = self.agents.get(Path::new(path));
            if agents.is_some_and(|a| a.permission.is_some()) {
                return Some(Why::Permission);
            }
            if let Some(a) = agents.filter(|a| a.review > 0) {
                return Some(Why::Review(a.review));
            }
            self.git.get(path).and_then(|g| g.state.as_ref()).filter(|s| s.behind > 0).map(|s| Why::Pull(s.behind))
        });
        panel(cx)
            .flex()
            .flex_col()
            .w(px(width))
            .flex_shrink_0()
            .h(px(158.))
            .px(px(6.))
            .pt(px(8.))
            .pb(px(6.))
            .child(div().h(px(28.)).px(px(10.)).flex().items_center().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(tr!("rs.app.home.next_up")))
            .children(next.into_iter().map(|(r, why)| {
                let agent = self.agents.get(Path::new(&r.path));
                let text = match why {
                    Why::Permission => tr!("rs.app.home.waits_permission", name = agent.and_then(|a| a.permission.as_deref()).unwrap_or_default()),
                    Why::Review(n) => to_review(n, agent.map_or("", |a| a.reviewer.as_str())),
                    Why::Pull(n) => trn!("rs.app.home.pull_one", "rs.app.home.pull_other", n),
                    Why::Recent => self.git.get(&r.path).map(|g| g.branch.clone()).filter(|b| !matches!(b.as_str(), "main" | "master")).unwrap_or_else(|| when(r.opened_at)),
                };
                let hover = theme.list_hover;
                let path = r.path.clone();
                h_flex()
                    .id(SharedString::from(format!("next-{}", r.path)))
                    .h(px(28.))
                    .flex_shrink_0()
                    .px(px(10.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(8.))
                    .text_size(px(12.5))
                    .hover(move |s| s.bg(hover))
                    .child(div().flex_shrink_0().max_w(px(130.)).truncate().font_weight(FontWeight::MEDIUM).child(r.name.clone()))
                    .child(truncated(text).flex_1().text_right().text_size(px(11.5)).text_color(if why == Why::Recent { theme.muted_foreground } else { t.accent_2 }))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| this.open(PathBuf::from(&path), e.modifiers().shift, Then::Nothing, window, cx)))
            }))
    }

    /// The grid: a panel per folder.
    pub(super) fn board(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = f32::from(window.viewport_size().width);
        let words = self.words(cx);
        let columns = self.layout(width, cx);
        let columns: Vec<Div> = columns
            .into_iter()
            .map(|groups| {
                let panels = groups.into_iter().map(|((folder, inside), open)| {
                    let rows: Vec<AnyElement> = if open { inside.iter().map(|r| self.row(r, &words, width, cx)).collect() } else { Vec::new() };
                    self.folder_panel(folder, inside.len(), open, rows, cx)
                });
                v_flex().flex_1().min_w_0().gap(px(8.)).children(panels.collect::<Vec<_>>())
            })
            .collect();
        div().id("home-board").size_full().overflow_y_scroll().child(h_flex().items_start().gap(px(8.)).pb(px(8.)).children(columns)).into_any_element()
    }

    fn folder_panel(&self, folder: Option<String>, count: usize, open: bool, rows: Vec<AnyElement>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let accent = theme.primary;
        let name: SharedString = folder.clone().map_or_else(|| tr!("rs.app.home.no_folder").into(), SharedString::from);
        let (f1, f2, target) = (folder.clone(), folder.clone(), folder.clone());
        let hover = theme.list_hover;
        let header = h_flex()
            .id(SharedString::from(format!("folder-{name}")))
            .h(px(30.))
            .px(px(9.))
            .gap(px(8.))
            .items_center()
            .rounded(px(8.))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .when(folder.is_some(), |s| {
                s.hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = f1.clone() {
                            this.toggle_folder(f, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        if let Some(f) = &f2 {
                            let items = this.folder_menu(f, cx);
                            menu::show(items, e.position, false, window, cx);
                        }
                    }))
            })
            .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 13.).flex_shrink_0().text_color(theme.muted_foreground))
            .child(truncated(name.clone()))
            .child(div().font_weight(FontWeight::NORMAL).text_color(theme.muted_foreground).child(count.to_string()));
        panel(cx)
            .id(SharedString::from(format!("column-{name}")))
            .flex()
            .flex_col()
            .px(px(5.))
            .pt(px(4.))
            .pb(px(5.))
            .drag_over::<DraggedProject>(move |s, _, _, _| s.border_color(accent))
            .on_drop(cx.listener(move |this, d: &DraggedProject, _, cx| this.drop_on(&d.0, target.clone(), cx)))
            .child(header)
            .children(rows)
    }

    /// Icon, name, branch, then only what is unusual.
    fn row(&self, r: &RecentProject, words: &str, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let on = self.selected.as_deref() == Some(r.path.as_str());
        let picked = self.picked.contains(&r.path);
        let old = !days_ago(r.opened_at as i64).is_some_and(|d| d.0 < 7);
        let off = self.score(r, words) == 0;
        let git = self.git.get(&r.path);
        let branch = if remote(&r.path) { Some(tr!("home.remote").to_uppercase()) } else { git.map(|g| g.branch.clone()).filter(|b| !matches!(b.as_str(), "main" | "master")) };
        let state = git.and_then(|g| g.state.as_ref());
        let review = self.agents.get(Path::new(&r.path)).is_some_and(|a| a.review > 0 || a.permission.is_some());
        let count = |name: Option<IconName>, n: usize| {
            (n > 0).then(|| {
                h_flex()
                    .gap(px(3.))
                    .items_center()
                    .map(|s| match name {
                        Some(name) => s.child(icon(name, 11.)),
                        None => s.child(div().size(px(5.)).rounded_full().bg(t.accent_2)),
                    })
                    .child(n.to_string())
            })
        };
        let group = SharedString::from(format!("row-{}", r.path));
        let marks = h_flex()
            .flex_shrink_0()
            .gap(px(8.))
            .items_center()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.accent_2)
            .group_hover(group.clone(), |s| s.invisible())
            .when(review, |s| s.child(icon(IconName::Sparkles, 13.)))
            .children(state.and_then(|s| count(None, s.changed)))
            .children(state.and_then(|s| count(Some(IconName::ArrowUp), s.ahead as usize)))
            .children(state.and_then(|s| count(Some(IconName::ArrowDown), s.behind as usize)));
        let mark_or_tick = if picked {
            div().flex().mx(px(4.)).size(px(20.)).flex_shrink_0().items_center().justify_center().rounded(px(6.)).bg(theme.primary).child(icon(IconName::Check, 13.).text_color(theme.primary_foreground))
        } else {
            div().flex().w(px(28.)).flex_shrink_0().items_center().justify_center().when(old && !on, |s| s.opacity(0.72)).child(project_mark(self, r, 18., cx))
        };
        let (p0, p1, p2) = (r.path.clone(), r.path.clone(), r.path.clone());
        let (row, row2) = (r.clone(), r.clone());
        let dragged_name = SharedString::from(r.name.clone());
        h_flex()
            .id(SharedString::from(format!("recent-{}", r.path)))
            .group(group.clone())
            .relative()
            .h(px(32.))
            .flex_shrink_0()
            .items_center()
            .gap(px(7.))
            .pl(px(4.))
            .pr(px(9.))
            .rounded(px(9.))
            .border_1()
            .text_size(px(13.))
            .map(|s| if on { s.bg(t.accent_muted).border_color(theme.primary.opacity(0.38)) } else { s.border_color(transparent_black()).hover(|s| s.bg(theme.list_hover)) })
            .when(off, |s| s.opacity(0.24))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover(p0.clone(), *over, cx)))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| this.click(&p1, e, width, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                this.select(Some(row.path.clone()), cx);
                let items = this.project_menu(&row, cx);
                menu::show(items, e.position, false, window, cx);
            }))
            .on_drag(DraggedProject(p2), move |_, _, _, cx| cx.new(|_| Ghost(dragged_name.clone())))
            .child(mark_or_tick)
            .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).when(old && !on, |s| s.text_color(muted)).child(r.name.clone()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(muted).children(branch))
            .child(marks)
            .child(
                div()
                    .id(SharedString::from(format!("more-{}", r.path)))
                    .absolute()
                    .right(px(3.))
                    .top(px(2.))
                    .flex()
                    .w(px(26.))
                    .h(px(24.))
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .text_color(muted)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                    .child(icon(IconName::Ellipsis, 15.))
                    .tip(Side::Top, tr!("home.actions_for", name = r.name.as_str()), None::<&str>)
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.select(Some(row2.path.clone()), cx);
                        let items = this.project_menu(&row2, cx);
                        menu::show(items, e.position(), false, window, cx);
                    })),
            )
            .tooltip({
                let path = SharedString::from(r.path.clone());
                move |window, cx| gpui_kit::component::tooltip::Tooltip::new(path.clone()).build(window, cx)
            })
            .into_any_element()
    }

    /// No project yet.
    fn first_run(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let card = |id: &'static str, name: IconName, accent: bool, title: &'static str, text: &'static str| {
            v_flex()
                .id(id)
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .p(px(18.))
                .rounded(px(14.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .hover(move |s| s.border_color(muted))
                .child(h_flex().gap(px(14.)).items_center().child(icon(name, 20.).when(accent, |i| i.text_color(theme.primary))).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title)))
                .child(div().pl(px(34.)).text_size(px(12.5)).line_height(px(19.)).text_color(muted).child(text))
        };
        let first = h_flex()
            .gap(px(8.))
            .items_stretch()
            .child(card("first-folder", IconName::FolderOpen, true, tr!("home.open_a_folder"), tr!("rs.app.home.first_folder")).on_click(cx.listener(|this, _, window, cx| this.open_folder(false, window, cx))))
            .child(card("first-many", IconName::LayoutGrid, false, tr!("rs.app.home.add_all"), tr!("rs.app.home.first_many")).on_click(cx.listener(|this, _, window, cx| this.add_repositories(window, cx))));
        let second = h_flex()
            .gap(px(8.))
            .items_stretch()
            .child(card("first-clone", IconName::GitBranch, false, tr!("home.clone_a_repository"), tr!("rs.app.home.first_clone")).on_click(cx.listener(|this, _, window, cx| this.clone_repository("", window, cx))))
            .child(card("first-ssh", IconName::Server, false, tr!("home.connect_over_ssh"), tr!("rs.app.home.first_ssh")).on_click(cx.listener(|this, _, window, cx| this.connect_ssh("", window, cx))));
        div().id("home-first").flex().flex_1().min_h_0().justify_center().overflow_y_scroll().child(
            v_flex()
                .w_full()
                .max_w(px(760.))
                .justify_center()
                .gap(px(24.))
                .py(px(24.))
                .child(v_flex().gap(px(8.)).child(div().text_size(px(30.)).line_height(px(38.)).font_weight(FontWeight::SEMIBOLD).child(tr!("rs.app.home.first_title"))).child(div().text_size(px(14.)).text_color(muted).child(tr!("rs.app.home.first_body"))))
                .child(v_flex().gap(px(8.)).child(first).child(second)),
        )
    }

    /// The keys, or the grouped actions while projects are picked; the version.
    fn footer(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let ctrl = if crate::keymap::MAC { "⌘" } else { "Ctrl" };
        let arrow = |name: IconName, cx: &App| kbd("", cx).child(icon(name, 11.));
        let bar = h_flex().flex_1().min_w_0().gap(px(if self.picked.is_empty() { 18. } else { 8. })).items_center().overflow_hidden().whitespace_nowrap();
        let bar = if !self.picked.is_empty() {
            let n = self.picked.len();
            let paths: Vec<String> = self.picked.iter().cloned().collect();
            let bar = bar.child(div().flex_shrink_0().text_color(theme.foreground).font_weight(FontWeight::MEDIUM).child(trn!("rs.app.home.selected_one", "rs.app.home.selected_other", n)));
            let folders = self.folders();
            // A few folders are buttons; more would push the other actions out of the window: one menu.
            let bar = if folders.len() <= 3 && width >= WIDE {
                let targets: Vec<_> = folders
                    .into_iter()
                    .map(|f| {
                        let (paths, folder) = (paths.clone(), f.clone());
                        button(SharedString::from(format!("to-{f}")), f, Variant::Secondary, true, cx).h(px(26.)).on_click(cx.listener(move |this, _, _, cx| {
                            this.picked.clear();
                            this.file(paths.clone(), Some(folder.clone()), cx);
                        }))
                    })
                    .collect();
                bar.child(tr!("rs.app.home.move_to")).children(targets).child(button("picked-folder", tr!("home.new_folder"), Variant::Secondary, true, cx).h(px(26.)).on_click(cx.listener(move |this, _, window, cx| this.ask_new_folder(paths.clone(), window, cx))))
            } else {
                bar.child(button("picked-move", tr!("home.move_to_folder"), Variant::Secondary, true, cx).h(px(26.)).child(icon(IconName::ChevronUp, 13.)).on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    let home = cx.weak_entity();
                    let mut items: Vec<Entry> = this
                        .folders()
                        .into_iter()
                        .map(|f| {
                            let (home, paths, folder) = (home.clone(), paths.clone(), f.clone());
                            Entry::item(f, move |_, cx| {
                                home.update(cx, |h, cx| {
                                    h.picked.clear();
                                    h.file(paths.clone(), Some(folder.clone()), cx)
                                })
                                .ok();
                            })
                            .icon(IconName::Folder)
                        })
                        .collect();
                    let paths = paths.clone();
                    items.push(Entry::item(tr!("home.new_folder"), move |window, cx| drop(home.update(cx, |h, cx| h.ask_new_folder(paths.clone(), window, cx)))).icon(IconName::FolderPlus));
                    menu::show(items, e.position(), false, window, cx);
                })))
            };
            bar
                .child(button("picked-forget", tr!("home.remove_from_recent_projects"), Variant::Secondary, true, cx).h(px(26.)).on_click(cx.listener(|this, _, window, cx| this.forget_picked(window, cx))))
                .child(button("picked-clear", tr!("rs.app.home.cancel"), Variant::Ghost, true, cx).h(px(26.)).on_click(cx.listener(|this, _, _, cx| {
                    this.picked.clear();
                    cx.notify();
                })))
        } else if self.recent.is_empty() {
            bar
        } else {
            let hint = || h_flex().gap(px(4.)).items_center();
            bar.child(hint().child(arrow(IconName::ArrowUp, cx)).child(arrow(IconName::ArrowDown, cx)).child(arrow(IconName::ArrowLeft, cx)).child(arrow(IconName::ArrowRight, cx)).child(tr!("rs.app.home.hint_move")))
                .child(hint().child(arrow(IconName::CornerDownLeft, cx)).child(tr!("rs.app.home.open")))
                .child(hint().child(kbd(ctrl, cx)).child(arrow(IconName::CornerDownLeft, cx)).child(tr!("home.new_window")))
                .when(width >= WIDE, |s| s.child(hint().child(kbd(ctrl, cx)).child(tr!("rs.app.home.hint_select"))))
        };
        // The grouped actions are buttons: they need room under them, the key hints do not.
        let (height, under) = if self.picked.is_empty() { (32., 0.) } else { (44., 8.) };
        h_flex()
            .h(px(height))
            .pb(px(under))
            .flex_shrink_0()
            .mx(px(-12.))
            .px(px(18.))
            .gap(px(14.))
            .items_center()
            .bg(theme.title_bar)
            .text_size(px(11.5))
            .text_color(muted)
            .child(bar)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap(px(4.))
                    .child(format!("{} ·", env!("CARGO_PKG_VERSION")))
                    .child(div().id("by").hover(|s| s.text_color(theme.foreground).underline()).on_click(|_, _, cx| cx.open_url("https://github.com/seoloon")).child("by Seoloon")),
            )
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::windows::remember_bounds(window, cx);
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let width = f32::from(window.viewport_size().width);
        let wide = width >= WIDE;
        let light = self.light(width, cx);
        self.dots.update(cx, |d, cx| d.aim(light, cx));

        let brand = Workbench::island(cx).pl(px(10.)).pr(px(if wide { 14. } else { 10. })).gap(px(8.)).child(mark(px(24.), theme.foreground, theme.primary)).when(wide, |s| {
            s.child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(75.))
                    .h(px(24.))
                    .child(svg().path("brand/wordmark-text.svg").size_full().absolute().text_color(theme.foreground))
                    .child(svg().path("brand/wordmark-drop.svg").size_full().absolute().text_color(theme.primary)),
            )
        });
        let typing = !self.field.read(cx).value().is_empty();
        let focused = self.field.read(cx).focus_handle(cx).is_focused(window);
        let search = Workbench::island(cx)
            .flex_1()
            .pl(px(14.))
            .pr(px(8.))
            .gap(px(10.))
            .when(focused, |s| s.border_color(theme.primary))
            .child(icon(IconName::Search, 15.).flex_shrink_0().text_color(muted))
            .child(div().flex_1().min_w_0().child(Input::new(&self.field).appearance(false).px_0().h(px(36.)).text_size(px(13.5))))
            .when(typing, |s| s.child(div().id("clear").child(kbd("Esc", cx)).on_click(cx.listener(|this, _, window, cx| this.clear_field(window, cx)))));
        let actions = Workbench::island(cx)
            .px(px(6.))
            .gap(px(2.))
            .child(action("open-folder", IconName::FolderOpen, true, tr!("rs.app.home.open_folder"), tr!("home.open_a_folder"), Some("O"), wide, cx).on_click(cx.listener(|this, _, window, cx| this.open_folder(false, window, cx))))
            .child(action("clone", IconName::GitBranch, false, tr!("rs.app.home.clone"), tr!("home.clone_a_repository"), None, wide, cx).on_click(cx.listener(|this, _, window, cx| this.clone_repository("", window, cx))))
            .child(action("ssh", IconName::Server, false, "SSH", tr!("home.connect_over_ssh"), None, wide, cx).on_click(cx.listener(|this, _, window, cx| this.connect_ssh("", window, cx))))
            .child(action("settings", IconName::Settings2, false, "", tr!("home.settings"), Some(","), wide, cx).on_click(cx.listener(|this, _, window, cx| this.settings(window, cx))));
        let header = h_flex()
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(8.))
            .items_center()
            .map(Workbench::drags_window)
            .child(brand)
            .child(search)
            .child(actions)
            .child(Workbench::window_controls(window, cx));

        let page = v_flex().relative().size_full().gap(px(8.)).pt(px(10.)).px(px(12.)).child(header);
        let page = if self.recent.is_empty() {
            page.child(self.first_run(cx))
        } else {
            page.child(AnyView::from(self.top.clone()).cached(StyleRefinement::default().w_full().h(px(158.)).flex_shrink_0()))
                .child(div().flex_1().min_h_0().child(AnyView::from(self.board.clone()).cached(StyleRefinement::default().size_full())))
        };

        div()
            .id("home")
            .key_context("AbHome")
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if this.key(e, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| this.open_folder(false, window, cx)))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| windows::open_home(this.shell.clone(), cx)))
            .on_action(cx.listener(|this, _: &Settings, window, cx| this.settings(window, cx)))
            .on_action(|_: &crate::help::ShowHelp, window, cx| crate::help::open(window, cx))
            // A folder dropped anywhere opens.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(dir) = paths.paths().iter().find(|p| p.is_dir()) {
                    this.open(dir.clone(), false, Then::Nothing, window, cx);
                }
            }))
            .relative()
            .size_full()
            .line_height(px(18.))
            .text_size(px(13.))
            .text_color(theme.foreground)
            .bg(theme.title_bar)
            .child(self.dots.clone())
            .child(page.child(self.footer(width, cx)))
            .children(menu::overlay(window, cx))
            .children(crate::ui::modal::overlay(window, cx))
            .children(dialog::overlay(window, cx))
    }
}
