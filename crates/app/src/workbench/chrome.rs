//! The window's frame around the dock: the title row, the
//! activity bar and the status bar.
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{NewTerminal, Workbench};
use crate::ui::menu::{self, Entry};
use crate::ui::{self, icon, Side, Tipped as _};
use crate::welcome::mark;
use crate::{keymap, style, windows};

impl Workbench {
    /// Minimise, maximise, close (36 × 28 buttons rounded like the title row's, Lucide at stroke 2), in their island.
    /// macOS: the room of the system's own three, which follow it.
    pub(crate) fn window_controls(window: &mut Window, cx: &mut App) -> Div {
        #[cfg(target_os = "macos")]
        {
            // Full screen hides them: no empty island.
            if window.is_fullscreen() {
                return div();
            }
            let last = window.use_keyed_state("traffic-lights", cx, |_, _| None);
            let place = move |room: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                // Three buttons of 14 px, 22 px apart (as measured on screen), centred.
                let at = point(room.center().x - px(29.), room.center().y - px(6.));
                if *last.read(cx) != Some(at) {
                    last.update(cx, |l, _| *l = Some(at));
                    window.set_traffic_light_position(at);
                }
            };
            Self::island(cx).w(px(74.)).child(canvas(place, |_, _, _, _| ()).size_full())
        }
        #[cfg(not(target_os = "macos"))]
        Self::drawn_controls(window, cx)
    }

    #[cfg(not(target_os = "macos"))]
    fn drawn_controls(window: &Window, cx: &App) -> Div {
        let theme = cx.theme().clone();
        let control = |id: &'static str, path: &'static str, size: f32, area: WindowControlArea, label: &str, close: bool| {
            let label = label.to_string();
            div()
                .id(id)
                .flex()
                .w(px(36.))
                .h(px(28.))
                .rounded(px(8.))
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .map(|s| if close { s.hover(|s| s.bg(theme.danger).text_color(gpui_kit::white())) } else { s.hover(|s| s.bg(theme.list_hover).text_color(theme.foreground)) })
                .tip(Side::Bottom, label, None::<&str>)
                .window_control_area(area)
                .child(svg().path(path).size(px(size)).text_color(theme.muted_foreground))
        };
        let maximized = window.is_maximized();
        Self::island(cx)
            .px(px(4.))
            .gap(px(2.))
            .child(control("win-min", "icons-2/minus.svg", 14., WindowControlArea::Min, absinthe_i18n::tr!("titleRow.minimize"), false))
            .child(control("win-max", "icons-2/square.svg", 12., WindowControlArea::Max, if maximized { absinthe_i18n::tr!("titleRow.restore") } else { absinthe_i18n::tr!("titleRow.maximize") }, false))
            .child(control("win-close", "icons-2/x.svg", 14., WindowControlArea::Close, absinthe_i18n::tr!("titleRow.close"), true))
    }

    /// A bar that moves the window, and zooms it on a double click; what is on it takes its own clicks (`occlude`).
    pub(crate) fn drags_window<E: InteractiveElement>(bar: E) -> E {
        let bar = bar.window_control_area(WindowControlArea::Drag);
        if !cfg!(target_os = "macos") {
            return bar;
        }
        // macOS knows no caption area: the bar starts the move itself.
        bar.on_mouse_down(MouseButton::Left, |e, window, _| if e.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() })
    }

    /// Every title-row island: 40 px high, radius 12, the panels' border, the float shadow.
    pub(crate) fn island(cx: &App) -> Div {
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
    pub(super) fn title_row(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let shell = self.project.shell().clone();
        let chevron = || icon(IconName::ChevronDown, 14.).flex_shrink_0().text_color(theme.muted_foreground);
        // Narrow, the row folds.
        let width = window.viewport_size().width;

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
                    .tip(Side::Bottom, absinthe_i18n::tr!("titleRow.open_home"), None::<&str>)
                    .on_click({
                        let shell = shell.clone();
                        move |_, _, cx| windows::open_home(shell.clone(), cx)
                    })
                    .child(mark(px(24.), theme.foreground, theme.primary)),
            )
            .child(div().mx(px(6.)).child(ui::rule_v(18., cx)))
            .child({
                let trigger = h_flex()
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
                    .tip(Side::Bottom, self.project.root.display().to_string(), None::<&str>)
                    .child(div().min_w_0().truncate().child(self.project.name.clone()))
                    .child(chevron());
                let this = cx.weak_entity();
                menu::dropdown(trigger, true, move |_, cx| this.upgrade().map(|w| w.read(cx).project_items(&this)).unwrap_or_default())
            })
            .children(self.branch_name("titleRow").map(|branch| {
                let trigger = Self::row_button("branch", cx)
                    .tip(Side::Bottom, absinthe_i18n::tr!("titleRow.branch_switch_create_merge", branch = branch.as_str()), None::<&str>)
                    .child(icon(IconName::GitBranch, 14.).flex_shrink_0())
                    .when(width >= px(860.), |s| s.child(div().max_w(px(if width < px(1024.) { 110. } else { 200. })).truncate().child(branch)))
                    .child(icon(IconName::ChevronDown, 14.).flex_shrink_0());
                self.branch_menu(trigger, true, cx)
            }));

        // The run configuration (`DebugToolbar`): its menu, ▶, the insect, ■; while a session runs, the stepping buttons.
        let chosen = self.chosen_script(cx);
        let running = chosen.as_ref().is_some_and(|s| self.project.task_running(&s.id).is_some());
        let (session, stopped) = {
            let v = self.debug.read(cx);
            (v.current().map(|s| s.name.clone()), v.stopped())
        };
        let launch = self.chosen_launch(cx);
        let stoppable = session.is_some() || self.stop_target(cx).is_some();
        let task = chosen.map(|s| s.label);
        let name = session.clone().or(task.clone()).or(launch.clone()).unwrap_or_else(|| {
            if self.debug.read(cx).launch.error.is_some() { absinthe_i18n::tr!("debugToolbar.unreadable_configuration") } else { absinthe_i18n::tr!("debugToolbar.no_configuration") }.to_string()
        });
        let hint = match (&session, stopped) {
            (Some(_), true) => absinthe_i18n::tr!("debugToolbar.session_stopped"),
            (Some(_), false) => absinthe_i18n::tr!("debugToolbar.session_running"),
            _ if running => absinthe_i18n::tr!("debugToolbar.running"),
            _ => absinthe_i18n::tr!("debugToolbar.run_configuration"),
        };
        // `iconBtn`: 28 px, dimmed to 40 % and inert when disabled.
        let run_icon = |id: &'static str, path: &'static str, color: Hsla, label: String, shortcut: String, disabled: bool| {
            div()
                .id(id)
                .flex()
                .size_7()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_color(color)
                .when(disabled, |s| s.opacity(0.4))
                .when(!disabled, |s| s.hover(|s| s.bg(theme.list_hover)))
                .tip(Side::Bottom, label, Some(shortcut))
                .child(svg().path(path).size_4().text_color(color))
        };
        let blocked = self.restricted;
        let restricted_label = absinthe_i18n::tr!("projectStore.trust_the_project_to_run").to_string();
        let this = cx.weak_entity();
        let mut run = Self::island(cx)
            .flex_shrink(1.)
            .px(px(6.))
            .gap(px(2.))
            .child(menu::dropdown(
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
                    .tip(Side::Bottom, format!("{name} — {hint}"), None::<&str>)
                    .map(|s| {
                        if session.is_some() || running {
                            s.child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(if stopped { t.accent_2 } else { theme.primary }))
                        } else {
                            s.child(svg().path("brand/run-config.svg").size(px(14.)).flex_shrink_0().text_color(t.syntax_type))
                        }
                    })
                    .when(width >= px(860.), |s| s.child(div().min_w_0().truncate().child(name.clone())))
                    .child(chevron()),
                true,
                move |window, cx| this.update(cx, |w, cx| { w.read_runs(cx); w.debug.update(cx, |v, cx| v.refresh(cx)); w.run_items(&this, window, cx) }).unwrap_or_default(),
            ));
        // Restricted mode: shown, inert, dimmed, their tooltip says why (`blocked`).
        if session.is_some() {
            // Continuer while stopped, Pause while it runs (same place, as in VS Code).
            run = run
                .child(if stopped {
                    run_icon("debug-continue", "icons/play.svg", theme.primary, absinthe_i18n::tr!("debugToolbar.continue").into(), keymap::label("debugStart"), false).on_click(cx.listener(|this, _, window, cx| this.debug_or_continue(false, window, cx)))
                } else {
                    run_icon("debug-pause", "icons/pause.svg", theme.primary, absinthe_i18n::tr!("debugToolbar.pause").into(), keymap::label("debugPause"), false).on_click(cx.listener(|this, _, _, cx| this.debug.read(cx).pause()))
                })
                .child(run_icon("step-over", "icons/redo-2.svg", theme.muted_foreground, absinthe_i18n::tr!("debugToolbar.step_over").into(), keymap::label("stepOver"), !stopped).when(stopped, |b| b.on_click(cx.listener(|this, _, _, cx| this.debug.read(cx).step("next")))))
                .child(run_icon("step-into", "icons/arrow-down-to-dot.svg", theme.muted_foreground, absinthe_i18n::tr!("debugToolbar.step_into").into(), keymap::label("stepInto"), !stopped).when(stopped, |b| b.on_click(cx.listener(|this, _, _, cx| this.debug.read(cx).step("stepIn")))))
                .child(run_icon("step-out", "icons/arrow-up-from-dot.svg", theme.muted_foreground, absinthe_i18n::tr!("debugToolbar.step_out").into(), keymap::label("stepOut"), !stopped).when(stopped, |b| b.on_click(cx.listener(|this, _, _, cx| this.debug.read(cx).step("stepOut")))));
        } else {
            let can_run = task.is_some() || launch.is_some();
            let bug_label = match (&task, self.debug_name(cx)) {
                (Some(t), None) => absinthe_i18n::tr!("debugToolbar.no_debug_configuration_linked_to", display = t.as_str()).to_string(),
                _ => absinthe_i18n::tr!("debugToolbar.debug_2").to_string(),
            };
            run = run
                .child(
                    run_icon(
                        "run",
                        "brand/play.svg",
                        if blocked { theme.muted_foreground } else { theme.primary },
                        if blocked { restricted_label.clone() } else { task.as_ref().map_or_else(|| absinthe_i18n::tr!("debugToolbar.run_without_debugging").to_string(), |n| absinthe_i18n::tr!("runWidget.run_named", name = n.as_str()).to_string()) },
                        keymap::label(if task.is_some() { "runTask" } else { "debugRun" }),
                        blocked || !can_run,
                    )
                    .when(!blocked && can_run, |b| {
                        b.on_click(cx.listener(|this, _, window, cx| if this.chosen_script(cx).is_some() { this.run_task(None, window, cx) } else { this.debug_or_continue(true, window, cx) }))
                    }),
                )
                .child(run_icon("debug", "brand/bug.svg", theme.muted_foreground, if blocked { restricted_label.clone() } else { bug_label }, keymap::label("debugStart"), blocked).when(!blocked, |b| b.on_click(cx.listener(|this, _, window, cx| this.debug_bug(window, cx)))));
        }
        let run = run.child(
            run_icon("stop", "brand/stop.svg", theme.danger, absinthe_i18n::tr!("debugToolbar.stop").to_string(), keymap::label(if session.is_some() { "debugStop" } else { "stopTask" }), !stoppable).when(stoppable, |b| {
                b.on_click(cx.listener(|this, _, _, cx| if this.debug.read(cx).current().is_some() { this.debug.read(cx).stop_current() } else { this.stop_task(cx) }))
            }),
        );

        // The palette's visible entry: centred in the free space, which still drags the window.
        let palette_open = width >= px(1024.);
        let palette = h_flex().flex_1().min_w(px(if palette_open { 240. } else { 40. })).justify_center().child(
            h_flex()
                .occlude()
                .id("palette-field")
                .h(px(40.))
                .items_center()
                .map(|s| if palette_open { s.w_full().min_w_0().max_w(px(460.)).gap(px(10.)).pl(px(14.)).pr_2() } else { s.w(px(40.)).justify_center() })
                .rounded(px(12.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .shadow(t.shadow_float())
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .hover(|s| s.text_color(theme.foreground))
                .tip(Side::Bottom, absinthe_i18n::tr!("titleRow.palette_hint"), Some(keymap::label("palette")))
                .on_click(cx.listener(|this, _, window, cx| this.open_palette("all", "", window, cx)))
                .child(icon(IconName::Search, 16.).flex_shrink_0())
                .when(palette_open, |s| {
                    s.child(div().flex_1().min_w_0().truncate().child(absinthe_i18n::tr!("titleRow.search_or_run_a_command"))).child(ui::keys(&keymap::label("palette"), cx))
                }),
        );

        // Layout and windows.
        let (_, count) = self.window_place(cx);
        let windows_label = if count > 1 { absinthe_i18n::tr!("titleRow.windows", windowCount = count).to_string() } else { absinthe_i18n::tr!("titleRow.1_window").to_string() };
        let layout = Self::island(cx)
            .px(px(6.))
            .gap(px(2.))
            .child(menu::dropdown(
                Self::row_button("layout", cx)
                    .tip(Side::Bottom, absinthe_i18n::tr!("titleRow.layout_code_the_editors_or"), None::<&str>)
                    .child(icon(IconName::LayoutPanelLeft, 14.).flex_shrink_0())
                    .when(width >= px(1180.), |s| {
                        s.child(div().whitespace_nowrap().child(format!("{} {}", absinthe_i18n::tr!("titleRow.layout_2"), if self.agents_layout_on(cx) { "Agents" } else { "Code" })))
                            .child(icon(IconName::ChevronDown, 14.).flex_shrink_0())
                    }),
                true,
                {
                    let (a, b) = (cx.weak_entity(), cx.weak_entity());
                    move |_, _| {
                        let (a, b) = (a.clone(), b.clone());
                        vec![
                            Entry::item("Code", move |window, cx| drop(a.update(cx, |w, cx| w.code_layout(window, cx)))).icon(IconName::LayoutPanelLeft),
                            Entry::item("Agents", move |window, cx| drop(b.update(cx, |w, cx| w.agents_layout(window, cx)))).icon(IconName::Sparkles),
                        ]
                    }
                },
            ))
            .child(
                Self::row_button("new-window", cx)
                    .tip(Side::Bottom, if count > 1 { absinthe_i18n::tr!("titleRow.new_window_open", windowCount = count).to_string() } else { absinthe_i18n::tr!("titleRow.new_window").to_string() }, None::<&str>)
                    .on_click(cx.listener(|this, _, _, cx| this.new_window(cx)))
                    .child(icon(if count > 1 { IconName::Copy } else { IconName::AppWindow }, 14.).flex_shrink_0())
                    .when(width >= px(1180.), |s| s.child(div().whitespace_nowrap().child(windows_label))),
            );

        let controls = Self::window_controls(window, cx);

        h_flex()
            .h(px(50.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .pt(px(10.))
            .map(Self::drags_window)
            .child(project)
            .child(run)
            .child(palette)
            .child(layout)
            .child(controls)
    }

    /// The 48 px bar: explorer, search, Git | dependencies, databases, Docker, Next.js routes | run and
    /// debug, new terminal | agents; settings at the bottom. The shown tool's button sits on the accent tint.
    /// `db`: whether the window's « Bases de données » is shown (its slot is the window's).
    pub(super) fn activity_bar(&self, db: bool, routes: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let accent_muted = style::tokens(cx).accent_muted;
        let tool = |id: &'static str, name: IconName, label: &str, shortcut: Option<String>, active: bool| {
            let (hover, fg) = (theme.list_hover, theme.foreground);
            div()
                .id(id)
                .relative()
                .flex()
                .size_8()
                // In a short window the buttons shrink: « Réglages », the last one, must stay within reach.
                .min_h(px(16.))
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .map(|s| {
                    if active {
                        s.bg(accent_muted).text_color(theme.primary)
                    } else {
                        s.text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg))
                    }
                })
                .tip(Side::Right, label.to_string(), shortcut)
                .child(icon(name, 16.))
        };
        let sep = || div().my_1().child(ui::rule_h(20., cx));
        let primary = theme.primary;
        let (files, search, git, deps, docker) = (self.explorer_shown(cx), self.search_shown(cx), self.git_shown(cx), self.deps_shown(cx), self.docker_shown(cx));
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
            .child(tool("act-search", IconName::Search, absinthe_i18n::tr!("activityBar.search_in_project"), Some(keymap::label("searchPanel")), search).on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx))))
            .child({
                let changes = self.git_changes();
                let label = match changes {
                    0 => "Git".to_string(),
                    1 => format!("Git, {}", absinthe_i18n::tr!("count.change_one", count = changes)),
                    n => format!("Git, {}", absinthe_i18n::tr!("count.change_other", count = n)),
                };
                tool("act-git", IconName::GitBranch, &label, Some(keymap::label("gitPanel")), git)
                    .when(changes > 0, |b| b.child(ui::badge_dot(changes, primary, cx)))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_git(window, cx)))
            })
            .child(sep())
            .child(tool("act-deps", IconName::Package, absinthe_i18n::tr!("activityBar.dependencies"), Some(keymap::label("depsPanel")), deps).on_click(cx.listener(|this, _, window, cx| this.toggle_deps(window, cx))))
            .child(tool("act-db", IconName::Database, absinthe_i18n::tr!("activityBar.databases"), Some(keymap::label("dbPanel")), db).on_click(cx.listener(|this, _, window, cx| this.toggle_db(window, cx))))
            .child(tool("act-docker", IconName::Container, "Docker", Some(keymap::label("dockerPanel")), docker).on_click(cx.listener(|this, _, window, cx| this.toggle_docker(window, cx))))
            .child(tool("act-routes", IconName::Route, absinthe_i18n::tr!("activityBar.next_js_routes"), None, routes).on_click(cx.listener(|this, _, window, cx| this.toggle_routes(window, cx))))
            .child(sep())
            .child(tool("act-debug", IconName::Play, absinthe_i18n::tr!("activityBar.run_and_debug"), None, self.debug_shown(cx)).on_click(cx.listener(|this, _, window, cx| this.toggle_debug(window, cx))))
            .child(tool("act-terminal", IconName::SquareTerminal, absinthe_i18n::tr!("activityBar.new_terminal"), Some(keymap::label("newTerminal")), false).on_click(cx.listener(|this, _, window, cx| this.new_terminal(&NewTerminal, window, cx))))
            .child(sep())
            .child({
                let (label, n, waiting) = self.agents_badge(cx);
                let color = if waiting { style::tokens(cx).accent_2 } else { primary };
                tool("act-agents", IconName::Sparkles, &label, Some(keymap::label("agentsDashboard")), self.agents_shown(cx))
                    .when(n > 0, |b| b.child(ui::badge_dot(n, color, cx)))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_agents(window, cx)))
            })
            .child(div().flex_1())
            .child(tool("act-settings", IconName::Settings2, absinthe_i18n::tr!("activityBar.settings"), Some(keymap::label("settings")), false).on_click(cx.listener(|this, _, window, cx| drop(this.show_settings(crate::settings::Tab::General, window, cx)))))
    }

    /// The status bar: 32 px, 12 px from the sides, items of 24 px, 11.5 px text in the muted color.
    pub(super) fn status_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (errors, warnings) = self.counts;
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let item = || h_flex().h_6().px_2().gap(px(6.)).items_center().flex_shrink_0().whitespace_nowrap().rounded(px(6.)).text_size(px(11.5)).text_color(theme.muted_foreground);
        let button = |id: &str| item().id(SharedString::from(id.to_string())).hover(|s| s.bg(theme.list_hover).text_color(theme.foreground));
        let width = window.viewport_size().width;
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
            // « Mode restreint » (`TrustBadge`): the banner's choice, from the status bar.
            .when(self.restricted, |s| {
                let this = cx.weak_entity();
                let parent = self.project.parent();
                s.child(menu::dropdown(
                    button("status-restricted")
                        .text_color(t.accent_2)
                        .tip(Side::Top, absinthe_i18n::tr!("statusBar.the_project_s_code_is"), None::<&str>)
                        .child(icon(IconName::ShieldAlert, 14.))
                        .child(absinthe_i18n::tr!("statusBar.restricted_mode")),
                    false,
                    move |_, _| {
                        let trust = |parent: bool| {
                            let this = this.clone();
                            move |_: &mut Window, cx: &mut App| {
                                this.update(cx, |w, cx| w.grant_trust(parent, cx)).ok();
                            }
                        };
                        let mut items = vec![Entry::item(absinthe_i18n::tr!("statusBar.trust"), trust(false)).icon(IconName::ShieldCheck)];
                        if let Some(p) = &parent {
                            items.push(Entry::item(absinthe_i18n::tr!("statusBar.trust_the_parent_folder", parent = p), trust(true)).icon(IconName::ShieldCheck));
                        }
                        let this = this.clone();
                        items.push(
                            Entry::item(absinthe_i18n::tr!("statusBar.stay_in_restricted_mode"), move |_, cx| {
                                this.update(cx, |w, cx| {
                                    w.dismissed = true;
                                    cx.notify();
                                })
                                .ok();
                            })
                            .icon(IconName::Shield),
                        );
                        items
                    },
                ))
            })
            .children(self.branch_name("statusBar").map(|branch| {
                let trigger = button("status-branch")
                    .tip(Side::Top, absinthe_i18n::tr!("statusBar.branch_switch_create_merge"), None::<&str>)
                    .child(icon(IconName::GitBranch, 14.))
                    .child(branch);
                self.branch_menu(trigger, false, cx)
            }))
            // How far the branch is from its upstream (its menu: Pull, Push).
            .children(self.git.as_ref().filter(|g| g.upstream.is_some()).map(|g| {
                let (ahead, behind) = (g.ahead, g.behind);
                let upstream = g.upstream.clone().unwrap_or_default();
                let this = cx.weak_entity();
                let lease = self.project.shell().store.load_settings().git_force_with_lease;
                menu::dropdown(
                    button("status-sync")
                        .tip(Side::Top, absinthe_i18n::tr!("statusBar.commit_s_to_push_to", ahead = ahead, behind = behind, upstream = upstream), None::<&str>)
                        .child(icon(IconName::ArrowUp, 14.))
                        .child(ahead.to_string())
                        .child(icon(IconName::ArrowDown, 14.))
                        .child(behind.to_string()),
                    false,
                    move |_, _| {
                        let op = |op: absinthe_git::write::GitOp| {
                            let this = this.clone();
                            move |window: &mut Window, cx: &mut App| {
                                this.update(cx, |w, cx| w.run_op(op.clone(), window, cx)).ok();
                            }
                        };
                        vec![
                            Entry::item(absinthe_i18n::tr!("statusBar.pull_to_fetch", behind = behind), op(absinthe_git::write::GitOp::Pull { remote: None, strategy: None })).icon(IconName::ArrowDown),
                            Entry::item(absinthe_i18n::tr!("statusBar.push_to_send", ahead = ahead), op(absinthe_git::write::GitOp::Push { remote: None, set_upstream: false, force_with_lease: lease })).icon(IconName::ArrowUp),
                        ]
                    },
                )
            }))
            .children(self.task_items(cx))
            .children(self.plugin_status(cx))
            .child(
                button("status-problems")
                    .tip(Side::Top, absinthe_i18n::tr!("serverStatus.problems"), Some(crate::keymap::label("problems")))
                    .on_click(cx.listener(|this, _, window, cx| this.show_problems(window, cx)))
                    .on_mouse_down(MouseButton::Right, {
                        let this = cx.weak_entity();
                        move |e, window, cx| {
                            let this = this.clone();
                            let items = vec![Entry::item(absinthe_i18n::tr!("serverStatus.show_problems"), move |window, cx| {
                                this.update(cx, |w, cx| w.show_problems(window, cx)).ok();
                            })
                            .icon(IconName::CircleAlert)
                            .shortcut(crate::keymap::label("problems"))];
                            menu::show(items, e.position, false, window, cx);
                            cx.stop_propagation();
                        }
                    })
                    .child(icon(IconName::CircleX, 14.).text_color(theme.danger))
                    .child(errors.to_string())
                    .child(icon(IconName::TriangleAlert, 14.).text_color(t.accent_2))
                    .child(warnings.to_string()),
            )
            // Each language server of the project: its state, its menu (restart).
            .children(self.project.servers().into_iter().map(|(key, state)| {
                use absinthe_core::events::LspState as S;
                let id = key.split_once('@').map_or(key.as_str(), |(id, _)| id).to_string();
                let label = match &state {
                    S::Starting => absinthe_i18n::tr!("serverStatus.starting").to_string(),
                    S::Running { busy: true } => absinthe_i18n::tr!("serverStatus.analyzing").to_string(),
                    S::Running { busy: false } => absinthe_i18n::tr!("serverStatus.ready").to_string(),
                    S::Restarting { attempt } => absinthe_i18n::tr!("serverStatus.restarted_3", attempt = attempt).to_string(),
                    S::Failed { message, .. } => message.lines().next().unwrap_or_default().to_string(),
                    S::Stopped => absinthe_i18n::tr!("serverStatus.stopped").to_string(),
                    S::Restricted => absinthe_i18n::tr!("serverStatus.restricted_mode_not_started").to_string(),
                };
                let glyph = match state {
                    S::Failed { .. } => icon(IconName::X, 14.).text_color(theme.danger).into_any_element(),
                    S::Restricted => icon(IconName::ShieldOff, 14.).into_any_element(),
                    S::Running { busy: false } => icon(IconName::Check, 14.).text_color(theme.primary).into_any_element(),
                    _ => icon(IconName::LoaderCircle, 14.)
                        .with_animation(SharedString::from(format!("spin-{key}")), Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))
                        .into_any_element(),
                };
                let project = self.project.clone();
                let wb = cx.entity().downgrade();
                let (shown_key, shown_wb) = (key.clone(), wb.clone());
                button(&format!("status-server-{key}"))
                    .tip(Side::Top, absinthe_i18n::tr!("serverStatus.show_output_2", value = id, value2 = label), None::<&str>)
                    .on_click(move |_, window, cx| drop(shown_wb.update(cx, |w, cx| w.show_output(Some(shown_key.clone()), window, cx))))
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let (project, key, wb) = (project.clone(), key.clone(), wb.clone());
                        let output = key.clone();
                        let items = vec![
                            Entry::item(absinthe_i18n::tr!("serverStatus.restart"), move |_, _| project.restart_server(&key)).icon(IconName::RotateCw),
                            Entry::item(absinthe_i18n::tr!("serverStatus.show_output"), move |window, cx| drop(wb.update(cx, |w, cx| w.show_output(Some(output.clone()), window, cx)))).icon(IconName::ScrollText),
                        ];
                        menu::show(items, e.position, false, window, cx);
                        cx.stop_propagation();
                    })
                    .child(glyph)
                    .child(id)
            }))
            .children(self.agents_status(cx))
            // `SshStatusItem`: a project on an SSH host shows its host's link; a click, the hosts (connect, disconnect…).
            .children(crate::shell::ssh_alias(&self.project.root.display().to_string()).map(|alias| {
                let h = self.ssh_hosts.iter().find(|h| h.alias == alias);
                let (text, colour) = match h.map_or("offline", |h| h.state) {
                    "connected" => (alias.clone(), theme.primary),
                    "reconnecting" => (absinthe_i18n::tr!("sshStatusItem.reconnecting", alias = alias.as_str()), t.accent_2),
                    _ => (absinthe_i18n::tr!("ssh.offline", alias = alias.as_str()), theme.danger),
                };
                let tip = h.and_then(|h| h.message.clone()).unwrap_or_else(|| absinthe_i18n::tr!("sshStatusItem.project_s_ssh_host_manage").to_string());
                let shell = self.project.shell().clone();
                item()
                    .id("status-ssh")
                    .text_color(colour)
                    .hover(|s| s.bg(theme.list_hover))
                    .tip(Side::Top, tip, None::<&str>)
                    .on_click(move |_, window, cx| crate::ssh::SshHostsDialog::open(shell.clone(), window, cx))
                    .child(icon(IconName::Server, 13.))
                    .child(text)
            }))
            .child(div().flex_1())
            .children(self.update_status(cx))
            // The focused editor's cursor, indentation, encoding, line ending and language.
            .children(self.editor_status(window, cx).map(|(line, col, indent, eol, language)| {
                h_flex()
                    .gap_1()
                    .child(item().child(format!("Ln {line}, Col {col}")))
                    .when(width >= px(900.), |s| s.child(item().child(indent)).child(item().child("UTF-8")).child(item().child(eol)))
                    .child(item().child(language))
            }))
            .when(width >= px(1100.), |s| s.child(item().child(icon(IconName::Monitor, 14.)).child(format!("{screen} {} {index}/{count}", absinthe_i18n::tr!("statusBar.window")))))
            .child(self.inbox_button(cx))
            .children(self.memory.borrow().as_ref().map(|m| {
                let shared = self.memory.clone();
                let shell = self.project.shell().clone();
                let notice = shell.server_memory_notice();
                let gb = |mb: u64| absinthe_i18n::tr!("rs.app.memory.gb", value = crate::settings::decimal((mb as f64 / 102.4).round() / 10.));
                let trigger = button("status-memory")
                    .when(notice.is_some(), |b| b.text_color(t.accent_2))
                    // One line a part: its name on the left, its size on the right; then a muted line. Read as it is drawn, so
                    // the tooltip follows the polling while shown.
                    .tip_with(ui::Side::Top, move |_, cx| {
                        let parts = shared.borrow().as_ref().map(|m| m.parts.clone()).unwrap_or_default();
                        let row = |name: String, mb: u64| h_flex().w_full().gap_6().justify_between().child(name).child(div().font_family("JetBrains Mono").child(absinthe_i18n::tr!("statusBar.mb", mb = mb).to_string()));
                        let budget = u64::from(shell.store.load_settings().lsp_memory_mb);
                        v_flex()
                            .min_w(px(200.))
                            .children(parts.into_iter().map(|(name, mb)| row(name, mb)))
                            .when(budget > 0, |s| s.child(div().mt_1().child(absinthe_i18n::tr!("rs.app.memory.servers_of_budget", used = gb(shell.server_memory_mb()), budget = gb(budget)))))
                            .child(div().mt_1().text_color(cx.theme().muted_foreground).child(absinthe_i18n::tr!("statusBar.private_memory_of_the_application")))
                            .into_any_element()
                    })
                    .child(icon(IconName::Cpu, 14.))
                    .child(format!("{} {}", m.total, absinthe_i18n::tr!("statusBar.mb_2")));
                // Past the budget with `cargo check` already slowed: the user chooses, nothing restarts by itself.
                let Some(notice) = notice else { return trigger.into_any_element() };
                let this = cx.weak_entity();
                let project = self.project.clone();
                menu::dropdown(trigger, false, move |_, _| {
                    let key = notice.biggest.to_string();
                    let project = project.clone();
                    let this = this.clone();
                    vec![
                        Entry::item(absinthe_i18n::tr!("rs.app.memory.restart_server", server = notice.biggest.server.as_str()), move |_, _| project.restart_server(&key)).icon(IconName::RotateCw),
                        Entry::item(absinthe_i18n::tr!("rs.app.memory.raise_budget"), move |window, cx| drop(this.update(cx, |w, cx| w.show_settings(crate::settings::Tab::General, window, cx)))).icon(IconName::Settings2),
                    ]
                })
                .into_any_element()
            }))
    }
}


impl Workbench {
    /// `UpdateStatus`: a version available, its download, or a failed installation, announced without a dialog. A click
    /// opens « Réglages › Mises à jour ».
    fn update_status(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        use crate::shell::update::Phase;
        use absinthe_i18n::tr;
        let spin = || crate::db::spinner("status-update-spin").into_any_element();
        let glyph = |name| icon(name, 14.).into_any_element();
        let (glyph, text, tip) = match self.project.shell().update_state().phase {
            Phase::Available { version, .. } => (glyph(IconName::CircleArrowUp), tr!("updateStatus.update", version = version), tr!("updateStatus.a_new_version_is_available")),
            Phase::Downloading { done, total: Some(total), .. } if total > 0 => (spin(), tr!("updateStatus.downloading", value = (done as f64 / total as f64 * 100.).round()), tr!("updateStatus.downloading_the_update")),
            Phase::Downloading { .. } => (spin(), tr!("updateStatus.downloading_2").into(), tr!("updateStatus.downloading_the_update")),
            Phase::Ready { version } => (glyph(IconName::CircleArrowUp), tr!("updateStatus.restart_for", version = version), tr!("updateStatus.update_ready_restart_to_install")),
            Phase::Installing { .. } => (spin(), tr!("updateStatus.installing").into(), tr!("updateStatus.the_ide_restarts_to_install")),
            Phase::Incomplete { version } => (glyph(IconName::TriangleAlert), tr!("updateStatus.update_not_completed", version = version), tr!("updateStatus.the_last_installation_did_not")),
            Phase::Idle | Phase::Checking | Phase::Error { .. } => return None,
        };
        let hover = cx.theme().list_hover;
        Some(
            h_flex()
                .id("status-update")
                .h_6()
                .px_2()
                .gap(px(6.))
                .items_center()
                .flex_shrink_0()
                .whitespace_nowrap()
                .rounded(px(6.))
                .text_size(px(11.5))
                .text_color(style::tokens(cx).accent_2)
                .hover(move |s| s.bg(hover))
                .tip(Side::Top, tip, None::<&str>)
                .on_click(cx.listener(|this, _, window, cx| drop(this.show_settings(crate::settings::Tab::Updates, window, cx))))
                .child(glyph)
                .child(text),
        )
    }

    /// The project menu: open a folder, the recent projects (and a submenu to forget them), reset the
    /// layout, close the project.
    fn project_items(&self, this: &WeakEntity<Self>) -> Vec<Entry> {
        use absinthe_i18n::tr;
        let shell = self.project.shell().clone();
        let root = absinthe_core::host::ProjectUri::from_path(&self.project.root).to_string();
        let others: Vec<_> = shell.store.load_recent().into_iter().filter(|r| r.path != root).collect();
        let mut items = vec![{
            let this = this.clone();
            Entry::item(tr!("keymap.open_a_folder"), move |window, cx| {
                this.update(cx, |this, cx| this.open_folder(&super::OpenFolder, window, cx)).ok();
            })
            .icon(IconName::FolderOpen)
            .shortcut(keymap::label("openProject"))
        }];
        if !others.is_empty() {
            items.push(Entry::Separator);
            items.push(Entry::label(tr!("titleRow.recent_projects")));
            for r in others.iter().take(8) {
                let (shell, path) = (shell.clone(), r.path.clone());
                items.push(
                    Entry::item(r.name.clone(), move |window, cx| windows::open_recent(&shell, path.clone(), Some(window.window_handle()), window, cx))
                        .icon(IconName::FolderClock),
                );
            }
            let forget = others
                .iter()
                .map(|r| {
                    let (shell, path) = (shell.clone(), r.path.clone());
                    Entry::item(r.name.clone(), move |_, _| {
                        // A recent entry that cannot be forgotten stays listed: nothing is lost.
                        let _ = shell.store.forget_recent(&path);
                    })
                    .icon(IconName::X)
                })
                .collect();
            items.push(Entry::submenu(tr!("titleRow.remove_from_recent_projects"), Some(IconName::X), forget));
        }
        items.push(Entry::Separator);
        let reset = this.clone();
        items.push(
            Entry::item(tr!("builtin.reset_layout"), move |window, cx| {
                reset.update(cx, |this, cx| this.reset_layout(window, cx)).ok();
            })
            .icon(IconName::LayoutDashboard),
        );
        let closing = this.clone();
        items.push(Entry::item(tr!("builtin.close_project"), move |window, cx| drop(closing.update(cx, |w, cx| w.close_window(true, window, cx)))).icon(IconName::FolderX));
        items
    }
}

impl Workbench {
    /// The chosen script, else the first (`resolveChoice`).
    /// `runItems`: `.absinthe/run.toml`'s configurations first (`run:<name>`, the user's own), then the detected scripts.
    /// shortcut: a configuration is carried as a `Script` whose id starts with `run:` (its source is not read), as long as
    /// nothing else needs to tell them apart.
    /// The status bar's running tasks (`TaskStatus`, jet-01 « ● tauri dev · :1420 »): a click opens the address the task
    /// printed (else shows its terminal); right click: Ouvrir, Afficher le terminal, Arrêter.
    fn task_items(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use absinthe_i18n::tr;
        let theme = cx.theme().clone();
        let tasks = self.tasks(cx);
        self.started
            .iter()
            .filter(|id| self.project.task_running(id).is_some())
            .map(|id| {
                let url = self.project.task_url(id);
                let name = tasks.iter().find(|s| &s.id == id).map_or_else(|| id.clone(), |s| s.label.clone());
                let label = match url.as_deref().and_then(port_of) {
                    Some(port) => format!("{name} · :{port}"),
                    None => name,
                };
                let tip = match &url {
                    Some(u) => tr!("taskStatus.open_in_the_browser_right", url = u.as_str()),
                    None => tr!("taskStatus.show_terminal_right_click_stop").to_string(),
                };
                let this = cx.weak_entity();
                let (open_id, open_url) = (id.clone(), url.clone());
                let (menu_id, menu_url) = (id.clone(), url);
                h_flex()
                    .id(SharedString::from(format!("status-task-{id}")))
                    .h_6()
                    .px_2()
                    .gap(px(6.))
                    .items_center()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .rounded(px(6.))
                    .text_size(px(11.5))
                    .text_color(theme.muted_foreground)
                    .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                    .tip(Side::Top, tip, None::<&str>)
                    .child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(theme.primary))
                    .child(label)
                    .on_click(cx.listener(move |w, _, window, cx| match &open_url {
                        Some(u) => cx.open_url(u),
                        None => w.show_task_terminal(&open_id, window, cx),
                    }))
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let mut items = Vec::new();
                        if let Some(u) = menu_url.clone() {
                            items.push(Entry::item(tr!("taskStatus.open", url = u.as_str()), move |_, cx| cx.open_url(&u)).icon(IconName::SquareArrowOutUpRight));
                        }
                        let (show, stop) = ((this.clone(), menu_id.clone()), (this.clone(), menu_id.clone()));
                        items.push(Entry::item(tr!("taskStatus.show_terminal"), move |window, cx| drop(show.0.update(cx, |w, cx| w.show_task_terminal(&show.1, window, cx)))).icon(IconName::SquareTerminal));
                        items.push(Entry::item(tr!("taskStatus.stop"), move |_, cx| drop(stop.0.update(cx, |w, _| w.project.stop_task(&stop.1)))).svg("brand/stop.svg").shortcut(crate::keymap::label("stopTask")));
                        menu::show(items, e.position, false, window, cx);
                        cx.stop_propagation();
                    })
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn tasks(&self, cx: &App) -> Vec<absinthe_project::detect::Script> {
        use absinthe_project::detect::{Script, ScriptSource};
        let runs = self.runs.iter().map(|r| Script { id: format!("run:{}", r.name), label: r.name.clone(), command: r.command.clone(), cwd: r.cwd.clone().unwrap_or_default(), source: ScriptSource::PackageJson });
        runs.chain(self.profile.read(cx).iter().flat_map(|p| p.scripts.clone())).collect()
    }

    pub(super) fn chosen_script(&self, cx: &App) -> Option<absinthe_project::detect::Script> {
        if self.chosen.as_deref().is_some_and(|c| c.strip_prefix("launch:").is_some_and(|n| self.debug.read(cx).launch.configurations.iter().any(|x| x.name == n))) {
            return None;
        }
        let tasks = self.tasks(cx);
        self.chosen.as_ref().and_then(|id| tasks.iter().find(|s| &s.id == id)).or(tasks.first()).cloned()
    }

    /// « Enregistrer comme configuration… » (`saveAs`): a detected script kept in `.absinthe/run.toml` under a name.
    fn save_as(&mut self, task: absinthe_project::detect::Script, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::dialog::{self, Prompt};
        use absinthe_i18n::tr;
        let p = Prompt { title: tr!("runWidget.save_as_configuration").into(), body: Some(tr!("runWidget.added_to_absinthe_run_toml").into()), code: Some(command_lines(&task.command, &task.cwd, &Default::default())), label: Some(tr!("runWidget.name").into()), initial: task.label.clone(), confirm_label: tr!("runWidget.save").into(), ..Default::default() };
        let asked = dialog::prompt(p, window, cx);
        let project = self.project.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(name)) = asked.await else { return };
            let config = absinthe_project::run_config::RunConfig { name: name.clone(), command: task.command, cwd: (!task.cwd.is_empty()).then_some(task.cwd), env: Default::default(), debug: None };
            let saved = project.save_run_config(config).await;
            this.update_in(cx, |w, window, cx| match saved {
                Ok(()) => {
                    w.chosen = Some(format!("run:{name}"));
                    w.read_runs(cx);
                }
                Err(e) => dialog::fail(e, window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// « Modifier les configurations… » (`editFile`): `.absinthe/<file>` in an editor, created empty if needed.
    pub(super) fn edit_absinthe_file(&mut self, file: &str, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.project.root.join(".absinthe");
        let path = dir.join(file);
        let (making_dir, project) = (self.project.create(&dir, true), self.project.clone());
        cx.spawn_in(window, async move |this, cx| {
            making_dir.await;
            if !path.exists() {
                project.create(&path, false).await;
            }
            this.update_in(cx, |w, window, cx| w.open(path, None, window, cx)).ok();
        })
        .detach();
    }

    /// The run configuration menu (`DebugToolbar` and `choiceEntries`): the detected scripts (Cargo's in a submenu, those
    /// of a sub-folder in one per folder), then run, stop and the configuration files.
    fn run_items(&self, this: &WeakEntity<Self>, window: &Window, cx: &App) -> Vec<Entry> {
        use absinthe_i18n::tr;
        use absinthe_project::detect::ScriptSource;
        let all = self.tasks(cx);
        let (runs, scripts): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|s| s.id.starts_with("run:"));
        let chosen = self.chosen_script(cx).map(|s| s.id);
        let entry = |s: &absinthe_project::detect::Script, label: String| {
            let (this, id) = (this.clone(), s.id.clone());
            Entry::check(label, chosen.as_deref() == Some(s.id.as_str()), move |_, cx| {
                this.update(cx, |w, cx| {
                    w.chosen = Some(id.clone());
                    cx.notify();
                })
                .ok();
            })
        };
        // `runItems`: a label found twice shows its folder.
        let display = |s: &absinthe_project::detect::Script| {
            if !s.cwd.is_empty() && scripts.iter().any(|o| o.id != s.id && o.label == s.label) { format!("{} · {}", s.label, s.cwd) } else { s.label.clone() }
        };
        let mut items = Vec::new();
        if !runs.is_empty() {
            items.push(Entry::label(tr!("rs.app.run.configurations")));
            items.extend(runs.iter().map(|s| entry(s, s.label.clone())));
        }
        let others: Vec<_> = scripts.iter().filter(|s| s.source != ScriptSource::Cargo).collect();
        let cargo: Vec<_> = scripts.iter().filter(|s| s.source == ScriptSource::Cargo).collect();
        if !scripts.is_empty() {
            if !items.is_empty() {
                items.push(Entry::Separator);
            }
            items.push(Entry::label(tr!("runWidget.detected_scripts")));
            items.extend(others.iter().filter(|s| s.cwd.is_empty()).map(|s| entry(s, display(s))));
            let mut folders: Vec<&str> = others.iter().map(|s| s.cwd.as_str()).filter(|c| !c.is_empty()).collect();
            folders.dedup();
            for f in folders {
                let sub = others.iter().filter(|s| s.cwd == f).map(|s| entry(s, s.label.clone())).collect();
                items.push(Entry::submenu(f.to_string(), Some(IconName::Folder), sub));
            }
            if !cargo.is_empty() {
                items.push(Entry::submenu("Cargo", Some(IconName::Hammer), cargo.iter().map(|s| entry(s, display(s))).collect()));
            }
        }
        // `.absinthe/launch.toml`: choosing one makes it the debugger's (and ▶ runs it without the debugger).
        let launches: Vec<String> = self.debug.read(cx).launch.configurations.iter().map(|c| c.name.clone()).collect();
        if !launches.is_empty() {
            if !items.is_empty() {
                items.push(Entry::Separator);
            }
            items.push(Entry::label(tr!("runWidget.debugging_absinthe_launch_toml")));
            let chosen_launch = self.chosen_launch(cx);
            for name in launches {
                let (this, id) = (this.clone(), format!("launch:{name}"));
                items.push(Entry::check(name.clone(), chosen_launch.as_deref() == Some(name.as_str()), move |_, cx| {
                    this.update(cx, |w, cx| {
                        w.chosen = Some(id.clone());
                        cx.notify();
                    })
                    .ok();
                }));
            }
        }
        items.push(Entry::Separator);
        let task = self.chosen_script(cx);
        let session = self.debug.read(cx).current().is_some();
        if let Some(task) = &task {
            let label = tr!("debugToolbar.run", display = display(task).as_str());
            let label = if self.restricted { tr!("projectStore.restricted_label", label = label.as_str()).to_string() } else { label.to_string() };
            let this = this.clone();
            items.push(Entry::item(label, move |window, cx| drop(this.update(cx, |w, cx| w.run_task(None, window, cx)))).icon(IconName::Play).shortcut(keymap::label("runTask")).disabled(self.restricted));
        }
        let stop = this.clone();
        items.push(
            Entry::item(tr!("debugToolbar.stop"), move |_, cx| drop(stop.update(cx, |w, cx| if w.debug.read(cx).current().is_some() { w.debug.read(cx).stop_current() } else { w.stop_task(cx) })))
                .icon(IconName::Square)
                .shortcut(keymap::label(if session { "debugStop" } else { "stopTask" }))
                .disabled(!session && self.stop_target(cx).is_none()),
        );
        items.push(Entry::Separator);
        if let Some(task) = task.filter(|t| !t.id.starts_with("run:")) {
            let this = this.clone();
            items.push(Entry::item(tr!("debugToolbar.save_as_configuration"), move |window, cx| drop(this.update(cx, |w, cx| w.save_as(task.clone(), window, cx)))).icon(IconName::Save));
        }
        let edit = this.clone();
        items.push(Entry::item(tr!("debugToolbar.edit_configurations"), move |window, cx| drop(edit.update(cx, |w, cx| w.edit_absinthe_file("run.toml", window, cx)))).icon(IconName::PenLine));
        let create = this.clone();
        items.push(Entry::item(tr!("debugToolbar.create_a_debug_configuration_2"), move |window, cx| drop(create.update(cx, |w, cx| w.create_debug(window, cx)))).icon(IconName::FilePlus));
        if let Some(script) = self.active_node_script(window, cx) {
            let (debug, name) = (this.clone(), script.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            items.push(Entry::item(tr!("debugToolbar.debug", value = name.as_str()), move |window, cx| drop(debug.update(cx, |w, cx| w.debug_file(script.clone(), false, window, cx)))).icon(IconName::Bug));
        }
        let reload = this.clone();
        items.push(Entry::item(tr!("debugToolbar.reload_absinthe_launch_toml"), move |_, cx| drop(reload.update(cx, |w, cx| w.debug.update(cx, |v, cx| v.refresh(cx))))).icon(IconName::RefreshCw));
        items
    }
}

impl Workbench {
    /// The branch shown in the title row and the status bar, from Git's status (none without it, as in restricted mode).
    fn branch_name(&self, area: &str) -> Option<String> {
        let g = self.git.as_ref()?;
        let oid = g.oid.as_deref().map(|o| o.chars().take(7).collect::<String>()).unwrap_or_else(|| "?".into());
        Some(g.branch.clone().unwrap_or_else(|| {
            if area == "titleRow" { absinthe_i18n::tr!("titleRow.detached_head", value = oid) } else { absinthe_i18n::tr!("statusBar.detached_head", value = oid) }
        }))
    }

    /// The branch menu under `trigger`; the branches are read again as it opens, for the next time.
    fn branch_menu(&self, trigger: Stateful<Div>, end: bool, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        menu::dropdown(trigger, end, move |_, cx| {
            this.update(cx, |w, cx| {
                w.read_git(cx);
                w.branch_items(cx)
            })
            .unwrap_or_default()
        })
    }

    /// The number of changed files (the Git button's badge).
    pub(super) fn git_changes(&self) -> usize {
        self.git.as_ref().map_or(0, |g| g.entries.len())
    }
}

/// `commandLines`: what a task runs, as shown before it runs (the confirmation of a `run.toml` configuration, saving one).
pub(super) fn command_lines(command: &str, cwd: &str, env: &std::collections::BTreeMap<String, String>) -> String {
    use absinthe_i18n::tr;
    let cwd = if cwd.is_empty() { tr!("runWidget.project_root").to_string() } else { cwd.to_string() };
    let mut lines = vec![tr!("run.command_line", command = command).to_string(), tr!("run.folder_line2", cwd = cwd.as_str()).to_string()];
    lines.extend(env.iter().map(|(k, v)| format!("env       {k}={v}")));
    lines.join("\n")
}

/// The port of a local address (`http://localhost:5173/` → `5173`), as the status bar shows it.
fn port_of(url: &str) -> Option<&str> {
    let host = url.split_once("://").map_or(url, |(_, rest)| rest).split('/').next()?;
    host.rsplit_once(':').map(|(_, port)| port).filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod task_tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::port_of;

    #[test]
    fn a_local_address_shows_its_port() {
        assert_eq!(port_of("http://localhost:5173/"), Some("5173"));
        assert_eq!(port_of("https://127.0.0.1:1420/app/x:y"), Some("1420"));
        assert_eq!(port_of("http://[::1]:3000"), Some("3000"));
        assert_eq!(port_of("http://localhost/"), None);
    }
}
