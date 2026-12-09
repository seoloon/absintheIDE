//! The window's frame around the dock, as the Tauri app draws it: the title row (`TitleRow.tsx`, `DebugToolbar.tsx`), the
//! activity bar (`ActivityBar.tsx`) and the status bar (`StatusBar.tsx`).
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CommandPalette, NewTerminal, Workbench};
use crate::ui::{self, icon, tip};
use crate::welcome::mark;
use crate::{style, windows};

/// The Tauri app's shortcut labels (`keymap.ts`, Windows and Linux).
const PALETTE_KEYS: &str = "Ctrl+K";

impl Workbench {
    /// Every title-row island: 40 px high, radius 12, the panels' border, the float shadow.
    fn island(cx: &App) -> Div {
        let theme = cx.theme();
        h_flex()
            .occlude()
            .h(px(40.))
            .min_w_0()
            .flex_shrink_0()
            .items_center()
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(style::tokens(cx).shadow_float())
    }

    /// A 28 px text button of the title row: `h-7 px-2 gap-1.5 rounded-md`, muted until hovered.
    fn row_button(id: &'static str, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (hover, fg) = (theme.list_hover, theme.foreground);
        h_flex()
            .id(id)
            .h_7()
            .min_w_0()
            .px_2()
            .gap(px(6.))
            .items_center()
            .rounded(px(8.))
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .hover(move |s| s.bg(hover).text_color(fg))
    }

    /// The window's title row (jet-01: 10 px from the top, 12 px from the sides, 8 px between islands); the free pixels
    /// around the islands drag the window.
    pub(super) fn title_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let shell = self.project.shell().clone();
        let chevron = || icon(IconName::ChevronDown, 14.).flex_shrink_0().text_color(theme.muted_foreground);

        // Sign, project, branch.
        let project = Self::island(cx)
            .flex_shrink(1.)
            .pl(px(10.))
            .pr(px(6.))
            .gap(px(2.))
            .child(
                div()
                    .id("home")
                    .flex()
                    .size_7()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .hover(|s| s.bg(theme.list_hover))
                    .tooltip(tip(absinthe_i18n::tr!("titleRow.open_home"), None))
                    .on_click({
                        let shell = shell.clone();
                        move |_, _, cx| windows::open_home(shell.clone(), cx)
                    })
                    .child(mark(px(24.), theme.foreground, theme.primary)),
            )
            .child(div().mx(px(6.)).child(ui::rule_v(18., cx)))
            .child(
                h_flex()
                    .id("project")
                    .h_7()
                    .min_w_0()
                    .px_2()
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.bg(theme.list_hover))
                    .tooltip(tip(self.project.root.display().to_string(), None))
                    .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.project_menu(ev.position(), window, cx)))
                    .child(div().min_w_0().truncate().child(self.project.name.clone()))
                    .child(chevron()),
            )
            .children(self.branch.clone().map(|branch| {
                Self::row_button("branch", cx)
                    .tooltip(tip(absinthe_i18n::tr!("titleRow.branch_switch_create_merge", branch = branch.as_str()), None))
                    .child(icon(IconName::GitBranch, 14.).flex_shrink_0())
                    .child(div().max_w(px(200.)).truncate().child(branch))
                    .child(icon(IconName::ChevronDown, 14.).flex_shrink_0())
            }));

        // The run configuration (`DebugToolbar`): its menu, ▶, the insect, ■.
        let task = self.profile.read(cx).as_ref().and_then(|p| p.scripts.first()).map(|s| s.label.clone());
        let name = task.clone().unwrap_or_else(|| absinthe_i18n::tr!("debugToolbar.no_configuration").to_string());
        let run_icon = |id: &'static str, path: Option<&'static str>, lucide: Option<IconName>, color: Hsla, label: &str| {
            let label = label.to_string();
            div()
                .id(id)
                .flex()
                .size_7()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_color(color)
                .hover(|s| s.bg(theme.list_hover))
                .tooltip(tip(label, None))
                .map(|s| match (path, lucide) {
                    (Some(p), _) => s.child(svg().path(p).size_4().text_color(color)),
                    (None, Some(i)) => s.child(icon(i, 16.)),
                    _ => s,
                })
        };
        let run = Self::island(cx)
            .flex_shrink(1.)
            .px(px(6.))
            .gap(px(2.))
            .child(
                h_flex()
                    .id("run-config")
                    .h_7()
                    .min_w_0()
                    .max_w(px(220.))
                    .px_2()
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(8.))
                    .text_size(px(12.5))
                    .hover(|s| s.bg(theme.list_hover))
                    .tooltip(tip(format!("{name} — {}", absinthe_i18n::tr!("debugToolbar.run_configuration")), None))
                    .child(svg().path("brand/run-config.svg").size(px(14.)).flex_shrink_0().text_color(t.syntax_type))
                    .child(div().min_w_0().truncate().child(name.clone()))
                    .child(chevron()),
            )
            .child(run_icon("run", Some("brand/play.svg"), None, theme.primary, absinthe_i18n::tr!("debugToolbar.run_2")))
            .child(run_icon("debug", None, Some(IconName::Bug), theme.muted_foreground, absinthe_i18n::tr!("debugToolbar.debug_2")))
            .child(run_icon("stop", Some("brand/stop.svg"), None, theme.danger, absinthe_i18n::tr!("debugToolbar.stop")));

        // The palette's visible entry: centred in the free space, which still drags the window.
        let palette = h_flex().flex_1().min_w(px(240.)).justify_center().child(
            h_flex()
                .occlude()
                .id("palette-field")
                .h(px(40.))
                .w_full()
                .min_w_0()
                .max_w(px(460.))
                .items_center()
                .gap(px(10.))
                .pl(px(14.))
                .pr_2()
                .rounded(px(12.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .shadow(t.shadow_float())
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .hover(|s| s.text_color(theme.foreground))
                .tooltip(tip(absinthe_i18n::tr!("titleRow.palette_hint"), Some(PALETTE_KEYS)))
                .on_click(cx.listener(|this, _, window, cx| this.palette(&CommandPalette, window, cx)))
                .child(icon(IconName::Search, 16.).flex_shrink_0())
                .child(div().flex_1().min_w_0().truncate().child(absinthe_i18n::tr!("titleRow.search_or_run_a_command")))
                .child(ui::keys(PALETTE_KEYS, cx)),
        );

        // Layout and windows.
        let (_, count) = self.window_place(cx);
        let windows_label = if count > 1 { absinthe_i18n::tr!("titleRow.windows", windowCount = count).to_string() } else { absinthe_i18n::tr!("titleRow.1_window").to_string() };
        let layout = Self::island(cx)
            .px(px(6.))
            .gap(px(2.))
            .child(
                Self::row_button("layout", cx)
                    .tooltip(tip(absinthe_i18n::tr!("titleRow.layout_code_the_editors_or"), None))
                    .child(icon(IconName::LayoutPanelLeft, 14.).flex_shrink_0())
                    .child(div().whitespace_nowrap().child(format!("{} Code", absinthe_i18n::tr!("titleRow.layout_2"))))
                    .child(icon(IconName::ChevronDown, 14.).flex_shrink_0()),
            )
            .child(
                Self::row_button("new-window", cx)
                    .tooltip(tip(if count > 1 { absinthe_i18n::tr!("titleRow.new_window_open", windowCount = count).to_string() } else { absinthe_i18n::tr!("titleRow.new_window").to_string() }, None))
                    .on_click(cx.listener(|this, _, _, cx| this.new_window(cx)))
                    .child(icon(if count > 1 { IconName::Copy } else { IconName::AppWindow }, 14.).flex_shrink_0())
                    .child(div().whitespace_nowrap().child(windows_label)),
            );

        // Minimise, maximise, close (cscl-ui `WindowControls`: 44 px wide, Lucide at stroke 2).
        let control = |id: &'static str, path: &'static str, size: f32, area: WindowControlArea, label: &str, close: bool| {
            let label = label.to_string();
            div()
                .id(id)
                .flex()
                .w(px(44.))
                .h_full()
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .map(|s| if close { s.hover(|s| s.bg(theme.danger).text_color(gpui_kit::white())) } else { s.hover(|s| s.bg(theme.list_hover).text_color(theme.foreground)) })
                .tooltip(tip(label, None))
                .window_control_area(area)
                .child(svg().path(path).size(px(size)).text_color(theme.muted_foreground))
        };
        let maximized = window.is_maximized();
        let controls = Self::island(cx)
            .overflow_hidden()
            .items_stretch()
            .p(px(0.))
            .child(control("win-min", "icons-2/minus.svg", 14., WindowControlArea::Min, absinthe_i18n::tr!("titleRow.minimize"), false))
            .child(control("win-max", "icons-2/square.svg", 12., WindowControlArea::Max, if maximized { absinthe_i18n::tr!("titleRow.restore") } else { absinthe_i18n::tr!("titleRow.maximize") }, false))
            .child(control("win-close", "icons-2/x.svg", 14., WindowControlArea::Close, absinthe_i18n::tr!("titleRow.close"), true));

        h_flex()
            .h(px(50.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .pt(px(10.))
            .window_control_area(WindowControlArea::Drag)
            .child(project)
            .child(run)
            .child(palette)
            .child(layout)
            .child(controls)
    }

    /// The 48 px bar (`ActivityBar.tsx`): explorer, search, Git | dependencies, databases, Docker, Next.js routes | run and
    /// debug, new terminal | agents; settings at the bottom. The shown tool's button sits on the accent tint.
    pub(super) fn activity_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let tool = |id: &'static str, name: IconName, label: &str, shortcut: Option<&'static str>, active: bool| {
            let (hover, fg) = (theme.list_hover, theme.foreground);
            div()
                .id(id)
                .relative()
                .flex()
                .size_8()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .map(|s| {
                    if active {
                        s.bg(theme.list_active).text_color(theme.primary)
                    } else {
                        s.text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg))
                    }
                })
                .tooltip(tip(label.to_string(), shortcut))
                .child(icon(name, 16.))
        };
        let sep = || div().my_1().child(ui::rule_h(20., cx));
        let (files, search) = (self.explorer_shown(cx), self.search_shown(cx));
        v_flex()
            .w(px(48.))
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .py_2()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(style::tokens(cx).shadow_float())
            .child(tool("act-files", IconName::Files, absinthe_i18n::tr!("activityBar.explorer"), None, files).on_click(cx.listener(|this, _, window, cx| this.toggle_explorer(window, cx))))
            .child(tool("act-search", IconName::Search, absinthe_i18n::tr!("activityBar.search_in_project"), Some("Ctrl+Shift+F"), search).on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx))))
            .child(tool("act-git", IconName::GitBranch, "Git", Some("Ctrl+Shift+G"), false))
            .child(sep())
            .child(tool("act-deps", IconName::Package, absinthe_i18n::tr!("activityBar.dependencies"), None, false))
            .child(tool("act-db", IconName::Database, absinthe_i18n::tr!("activityBar.databases"), None, false))
            .child(tool("act-docker", IconName::Container, "Docker", None, false))
            .child(tool("act-routes", IconName::Route, absinthe_i18n::tr!("activityBar.next_js_routes"), None, false))
            .child(sep())
            .child(tool("act-debug", IconName::Play, absinthe_i18n::tr!("activityBar.run_and_debug"), None, false))
            .child(tool("act-terminal", IconName::SquareTerminal, absinthe_i18n::tr!("activityBar.new_terminal"), Some("Ctrl+Shift+T"), false).on_click(cx.listener(|this, _, window, cx| this.new_terminal(&NewTerminal, window, cx))))
            .child(sep())
            .child(tool("act-agents", IconName::Sparkles, "Agents", None, false))
            .child(div().flex_1())
            .child(tool("act-settings", IconName::Settings2, absinthe_i18n::tr!("activityBar.settings"), Some("Ctrl+,"), false))
    }

    /// The status bar (`StatusBar.tsx`): 32 px, 12 px from the sides, items of 24 px, 11.5 px text in the muted color.
    pub(super) fn status_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (errors, warnings) = self.counts;
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let item = || h_flex().h_6().px_2().gap(px(6.)).items_center().flex_shrink_0().whitespace_nowrap().rounded(px(6.)).text_size(px(11.5)).text_color(theme.muted_foreground);
        let button = |id: &'static str| item().id(id).hover(|s| s.bg(theme.list_hover).text_color(theme.foreground));
        let (index, count) = self.window_place(cx);
        let displays = cx.displays();
        let monitor = window.display(cx).and_then(|d| displays.iter().position(|o| o.id() == d.id())).map(|i| i + 1);
        let screen = match monitor {
            Some(n) => absinthe_i18n::tr!("statusBar.screen", monitorIndex = n).to_string(),
            None => absinthe_i18n::tr!("statusBar.screen_2").to_string(),
        };
        h_flex()
            .h_8()
            .flex_shrink_0()
            .mx_3()
            .gap_1()
            .items_center()
            .overflow_hidden()
            .when(self.restricted, |s| {
                s.child(
                    button("status-restricted")
                        .text_color(t.accent_2)
                        .tooltip(tip(absinthe_i18n::tr!("statusBar.the_project_s_code_is"), None))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dismissed = false;
                            cx.notify();
                        }))
                        .child(icon(IconName::ShieldAlert, 14.))
                        .child(absinthe_i18n::tr!("statusBar.restricted_mode")),
                )
            })
            .children(self.branch.clone().map(|branch| {
                button("status-branch")
                    .tooltip(tip(absinthe_i18n::tr!("statusBar.branch_switch_create_merge"), None))
                    .child(icon(IconName::GitBranch, 14.))
                    .child(branch)
            }))
            .child(
                button("status-problems")
                    .tooltip(tip(absinthe_i18n::tr!("problemsPanel.problems"), None))
                    .on_click(cx.listener(|this, _, window, cx| this.show_problems(window, cx)))
                    .child(icon(IconName::CircleX, 14.).text_color(theme.danger))
                    .child(errors.to_string())
                    .child(icon(IconName::TriangleAlert, 14.).text_color(t.accent_2))
                    .child(warnings.to_string()),
            )
            .child(div().flex_1())
            .child(item().child(icon(IconName::Monitor, 14.)).child(format!("{screen} {} {index}/{count}", absinthe_i18n::tr!("statusBar.window"))))
            .children(self.memory.as_ref().map(|m| {
                let parts = m.parts.clone();
                button("status-memory")
                    .tooltip(move |window, cx| {
                        let parts = parts.clone();
                        gpui_kit::component::tooltip::Tooltip::element(move |_, cx| {
                            v_flex()
                                .child(v_flex().children(parts.iter().map(|(name, mb)| {
                                    h_flex().gap_4().justify_between().child(name.clone()).child(absinthe_i18n::tr!("statusBar.mb", mb = mb).to_string())
                                })))
                                .child(div().mt_1().text_color(cx.theme().muted_foreground).child(absinthe_i18n::tr!("statusBar.private_memory_of_the_application")))
                        })
                        .build(window, cx)
                    })
                    .child(icon(IconName::Cpu, 14.))
                    .child(format!("{} {}", m.total, absinthe_i18n::tr!("statusBar.mb_2")))
            }))
    }
}

