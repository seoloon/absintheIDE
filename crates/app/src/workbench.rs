//! The project window: the dock (explorer, an editor per opened file, terminals), restored as it was left.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dock::{register_panel, BasePanel, BasePanelView, DockArea, DockAreaState, DockEvent, DockPlacement, DockSkin, Panel, PanelEvent, PanelHandle, PanelId, PanelInfo};
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::notification::Notification;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, WindowExt as _};
use gpui_kit::*;

use crate::editor::EditorPanel;
use crate::explorer::{Explorer, OpenFile};
use crate::problems::{counts, ProblemsPanel};
use crate::search_panel::SearchPanel;
use crate::shell::Project;
use crate::terminal::TerminalPanel;
use crate::windows;

const LAYOUT: &str = "gpui-layout";

/// Adds `panel` with its presentation (title, tab): `DockArea::add_panel` alone shows the panel's internal name.
fn add<P: Panel>(area: &Entity<DockArea>, panel: Entity<P>, at: DockPlacement, size: Option<Pixels>, window: &mut Window, cx: &mut App) {
    area.update(cx, |a, cx| a.add_panel_view(Arc::new(PanelHandle::new(panel)), at, size, window, cx));
}

actions!(workbench, [NewTerminal, OpenFolder, CommandPalette, ShowSearch]);

/// The search panel of a window, once there is one.
type SearchSlot = Rc<RefCell<Option<(PanelId, WeakEntity<SearchPanel>)>>>;

/// The editors of a window by file: opening a file again shows its editor.
type Editors = Rc<RefCell<HashMap<PathBuf, (PanelId, WeakEntity<EditorPanel>)>>>;

/// What the panel builders need to recreate a window's panels: they are registered once for the app, and read the window being
/// restored from here (set just before the layout loads).
struct Restoring {
    project: Project,
    open_file: OpenFile,
    editors: Editors,
    /// The window's search and problems panels, restored ones included.
    search: SearchSlot,
    problems: Rc<RefCell<Option<PanelId>>>,
    explorer: Rc<RefCell<Option<PanelId>>>,
}

impl Global for Restoring {}

/// A panel that could not come back (its shell would not start, its file is not named): what went wrong, in the tab.
struct Notice(SharedString, FocusHandle);

impl EventEmitter<PanelEvent> for Notice {}

impl Focusable for Notice {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.1.clone()
    }
}

impl Render for Notice {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_3().child(self.0.clone())
    }
}

impl BasePanel for Notice {
    fn panel_name(&self) -> &'static str {
        "notice"
    }
}

impl Panel for Notice {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "!"
    }
}

fn handle<P: Panel>(panel: Entity<P>) -> Arc<dyn BasePanelView> {
    Arc::new(PanelHandle::new(panel))
}

pub fn init(cx: &mut App) {
    // Backquote needs AltGr on AZERTY: the second binding is the one that works on every layout.
    cx.bind_keys([KeyBinding::new("ctrl-`", NewTerminal, Some("Workbench")), KeyBinding::new("ctrl-shift-t", NewTerminal, Some("Workbench")),
        KeyBinding::new("ctrl-shift-p", CommandPalette, Some("Workbench")),
        KeyBinding::new("ctrl-o", OpenFolder, Some("Workbench")),
        KeyBinding::new("ctrl-shift-f", ShowSearch, Some("Workbench")),
    ]);
    register_panel(cx, "explorer", |_, _, cx| {
        let (project, open_file, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.open_file.clone(), r.explorer.clone())
        };
        let panel = cx.new(|cx| Explorer::new(project, open_file, cx));
        *slot.borrow_mut() = Some(PanelId::from(panel.entity_id()));
        handle(panel)
    });
    register_panel(cx, "editor", |ctx, window, cx| {
        let (project, editors) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.editors.clone())
        };
        let path = match ctx.info() {
            PanelInfo::Panel(v) => v.get("path").and_then(|p| p.as_str()).map(PathBuf::from),
            _ => None,
        };
        match path {
            Some(path) => {
                let panel = cx.new(|cx| EditorPanel::restore(project, path.clone(), window, cx));
                editors.borrow_mut().insert(path, (PanelId::from(panel.entity_id()), panel.downgrade()));
                handle(panel)
            }
            None => handle(cx.new(|cx| Notice("?".into(), cx.focus_handle()))),
        }
    });
    register_panel(cx, "problems", |_, _, cx| {
        let (project, open_file, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.open_file.clone(), r.problems.clone())
        };
        let panel = cx.new(|cx| ProblemsPanel::new(project, open_file, cx));
        *slot.borrow_mut() = Some(PanelId::from(panel.entity_id()));
        handle(panel)
    });
    register_panel(cx, "search", |_, window, cx| {
        let (project, open_file, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.open_file.clone(), r.search.clone())
        };
        let panel = cx.new(|cx| SearchPanel::new(project, open_file, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "terminal", |_, _, cx| {
        let project = cx.global::<Restoring>().project.clone();
        match TerminalPanel::open(&project, cx) {
            Ok(panel) => handle(panel),
            Err(e) => handle(cx.new(|cx| Notice(e.into(), cx.focus_handle()))),
        }
    });
}

pub struct Workbench {
    project: Project,
    area: Entity<DockArea>,
    editors: Editors,
    open_file: OpenFile,
    /// The problems list, once opened.
    problems: Rc<RefCell<Option<PanelId>>>,
    search: SearchSlot,
    explorer: Rc<RefCell<Option<PanelId>>>,
    /// (errors, warnings) of the project, for the status bar.
    counts: (usize, usize),
    _counting: Task<()>,
    /// Keeps the window's shortcuts working before anything inside it is clicked.
    focus: FocusHandle,
    /// Restricted mode: the project is not trusted yet, and says so above the dock.
    restricted: bool,
    /// "Stay in restricted mode" was chosen: the banner is not shown again in this window.
    dismissed: bool,
    /// The layout write waiting out the burst of changes it follows.
    saving: Option<Task<()>>,
    _layout: Subscription,
}

impl Workbench {
    pub fn new(project: Project, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let area = cx.new(|cx| DockArea::new("main", Some(1), window, cx).with_renderer(DockSkin::new(cx)));
        let editors = Editors::default();
        let weak = cx.weak_entity();
        let open_file: OpenFile = Rc::new(move |path, at, window, cx| {
            weak.update(cx, |this, cx| this.open(path, at, window, cx)).ok();
        });
        let (search, problems, explorer): (SearchSlot, Rc<RefCell<Option<PanelId>>>, Rc<RefCell<Option<PanelId>>>) = (Rc::default(), Rc::default(), Rc::default());
        cx.set_global(Restoring { project: project.clone(), open_file: open_file.clone(), editors: editors.clone(), search: Rc::clone(&search), problems: Rc::clone(&problems), explorer: Rc::clone(&explorer) });

        let saved = project.shell().store.load_project::<DockAreaState>(&project.root, LAYOUT);
        let restored = saved.is_some_and(|state| area.update(cx, |a, cx| a.load(state, window, cx)).is_ok());
        if !restored {
            let panel = cx.new(|cx| Explorer::new(project.clone(), open_file.clone(), cx));
            *explorer.borrow_mut() = Some(PanelId::from(panel.entity_id()));
            add(&area, panel, DockPlacement::Left, Some(px(260.)), window, cx);
        }

        let layout = cx.subscribe(&area, |this: &mut Self, _, ev: &DockEvent, cx| {
            if matches!(ev, DockEvent::LayoutChanged) {
                this.save_soon(cx);
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let restricted = !project.is_trusted();
        let mut changed = project.diagnostics_changed();
        let counting = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                if this.update(cx, |this, cx| this.count(cx)).is_err() {
                    break;
                }
            }
        });
        Self { project, area, editors, open_file, problems, search, explorer, counts: (0, 0), _counting: counting, focus, restricted, dismissed: false, saving: None, _layout: layout }
    }

    /// Writes the layout once the changes stop for a moment (a drag fires one per frame).
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |this, cx| {
                let state = this.area.read(cx).dump(cx);
                // A layout that cannot be written is only lost for the next start: nothing to tell the user now.
                let _ = this.project.shell().store.save_project(&this.project.root, LAYOUT, &state);
            })
            .ok();
        }));
    }

    fn new_terminal(&mut self, _: &NewTerminal, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.project.clone();
        match TerminalPanel::open(&project, cx) {
            Ok(panel) => add(&self.area, panel, DockPlacement::Bottom, Some(px(280.)), window, cx),
            Err(e) => window.push_notification(Notification::error(e).title(absinthe_i18n::tr!("terminal.cannot_start_the_shell")), cx),
        }
    }

    /// What restricted mode means, with the way out: trust the project (or its parent folder), or stay as is.
    fn banner(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let trust = |parent: bool| {
            cx.listener(move |this, _, _, cx| {
                this.project.trust(parent);
                this.restricted = false;
                cx.notify();
            })
        };
        h_flex()
            .gap_3()
            .px_3()
            .py_2()
            .items_center()
            .bg(cx.theme().warning.opacity(0.15))
            .child(div().flex_1().min_w_0().child(absinthe_i18n::tr!("trustBanner.this_project_can_run_code")))
            .child(h_flex().flex_shrink_0().gap_2().child(Button::new("trust").primary().small().label(absinthe_i18n::tr!("trustBanner.trust")).on_click(trust(false)))
            .children(self.project.parent().map(|parent| {
                Button::new("trust-parent").small().label(absinthe_i18n::tr!("trustBanner.trust_the_parent_folder")).tooltip(absinthe_i18n::tr!("trustBanner.all_projects_in", parent = parent)).on_click(trust(true))
            }))
            .child(Button::new("stay").ghost().small().label(absinthe_i18n::tr!("trustBanner.stay_in_restricted_mode")).on_click(cx.listener(|this, _, _, cx| {
                this.dismissed = true;
                cx.notify();
            }))))
    }

    /// The bar under the dock (jet-01): 32 px, 12 px from the sides, items of 24 px, 11.5 px text in the muted color.
    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (errors, warnings) = self.counts;
        let theme = cx.theme().clone();
        let item = || h_flex().h_6().px_2().gap(px(6.)).items_center().flex_shrink_0().rounded(px(6.)).text_size(px(11.5)).text_color(theme.muted_foreground);
        let button = |id: &'static str| item().id(id).cursor_pointer().hover(|s| s.bg(theme.list_hover).text_color(theme.foreground));
        let restricted = self.restricted;
        h_flex()
            .h_8()
            .flex_shrink_0()
            .mx_3()
            .gap_1()
            .items_center()
            .overflow_hidden()
            .children(restricted.then(|| {
                button("status-restricted")
                    .text_color(theme.warning)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dismissed = false;
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::ShieldAlert).size_3p5())
                    .child(absinthe_i18n::tr!("statusBar.restricted_mode"))
            }))
            .child(
                button("status-problems")
                    .on_click(cx.listener(|this, _, window, cx| this.show_problems(window, cx)))
                    .child(Icon::new(IconName::CircleX).size_3p5().text_color(theme.danger))
                    .child(errors.to_string())
                    .child(Icon::new(IconName::TriangleAlert).size_3p5().text_color(theme.warning))
                    .child(warnings.to_string()),
            )
    }

    fn open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        windows::pick_and_open(self.project.shell().clone(), None, cx);
        let _ = window;
    }

    /// Search over the commands, run with Enter; Escape closes it.
    fn palette(&mut self, _: &CommandPalette, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let state = cx.new(|cx| CommandState::new(window, cx));
        // The commands, in the order of the list below.
        let labels = [absinthe_i18n::tr!("activityBar.new_terminal"), absinthe_i18n::tr!("home.open_a_folder"), absinthe_i18n::tr!("problemsPanel.problems"), absinthe_i18n::tr!("searchPanel.search")];
        window.open_dialog(cx, move |dialog, _, _| {
            let (this, state, labels) = (this.clone(), state.clone(), labels);
            dialog.w(px(560.)).close_button(false).content(move |content, _, _| {
                let this = this.clone();
                let items = labels.iter().map(|l| CommandItem::new().label(l.to_string())).collect::<Vec<_>>();
                content.child(
                    Command::new(&state)
                        .items(items)
                        .placeholder(absinthe_i18n::tr!("palette.search_or_run_a_command"))
                        .empty(|_, _, _| absinthe_i18n::tr!("palette.no_result"))
                        .on_confirm(move |at, window, cx| {
                            window.close_dialog(cx);
                            this.update(cx, |this, cx| match at.row {
                                0 => this.new_terminal(&NewTerminal, window, cx),
                                1 => this.open_folder(&OpenFolder, window, cx),
                                2 => this.show_problems(window, cx),
                                _ => this.show_search(&ShowSearch, window, cx),
                            })
                            .ok();
                        }),
                )
            })
        });
    }

    /// Shows the search (the one already open, or a new one in the left dock) and focuses its field.
    fn show_search(&mut self, _: &ShowSearch, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.search.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        let panel = match shown {
            Some((id, panel)) => {
                self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
                panel.upgrade()
            }
            None => {
                let (project, open_file) = (self.project.clone(), self.open_file.clone());
                let panel = cx.new(|cx| SearchPanel::new(project, open_file, window, cx));
                *self.search.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&self.area, panel.clone(), DockPlacement::Left, Some(px(300.)), window, cx);
                Some(panel)
            }
        };
        if let Some(panel) = panel {
            panel.update(cx, |p, cx| p.focus_input(window, cx));
        }
    }

    /// Shows the explorer (the one already open, or a new one in the left dock).
    fn show_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = (*self.explorer.borrow()).filter(|id| self.area.read(cx).panel(*id).is_some());
        if let Some(id) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let panel = cx.new(|cx| Explorer::new(self.project.clone(), self.open_file.clone(), cx));
        *self.explorer.borrow_mut() = Some(PanelId::from(panel.entity_id()));
        add(&self.area, panel, DockPlacement::Left, Some(px(260.)), window, cx);
    }

    /// The title row of the design (jet-01): 10 px from the top, 12 px from the sides, 8 px between 40 px islands (sign and project,
    /// palette field, window buttons). The free pixels around the islands drag the window.
    fn title_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let island = || h_flex().occlude().h(px(40.)).flex_shrink_0().items_center().rounded(px(12.)).border_1().border_color(theme.border).bg(theme.background).shadow_sm();
        let shell = self.project.shell().clone();
        let name = self.project.name.clone();
        let keys = ["Ctrl", "Shift", "P"].map(|k| div().px_1p5().py_0p5().rounded(px(4.)).border_1().border_color(theme.border).text_size(px(10.)).font_family("JetBrains Mono").child(k));
        let control = |id: &'static str, icon: gpui_kit::component::IconName, area: WindowControlArea, danger: bool| {
            div()
                .id(id)
                .w(px(44.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.foreground)
                .hover(|s| if danger { s.bg(theme.danger).text_color(theme.danger_foreground) } else { s.bg(theme.list_hover) })
                .window_control_area(area)
                .child(Icon::new(icon).size_4())
        };
        let maximized = window.is_maximized();
        h_flex()
            .h(px(50.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .pt(px(10.))
            .window_control_area(WindowControlArea::Drag)
            .child(
                island()
                    .pl(px(10.))
                    .pr(px(6.))
                    .gap(px(2.))
                    .child(
                        div()
                            .id("home")
                            .size_7()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.list_hover))
                            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(absinthe_i18n::tr!("titleRow.open_home")).build(window, cx))
                            .on_click({
                                let shell = shell.clone();
                                move |_, _, cx| windows::open_home(shell.clone(), cx)
                            })
                            .child(
                                div()
                                    .relative()
                                    .size(px(24.))
                                    .text_color(theme.foreground)
                                    .child(svg().path("brand/mark-lines.svg").size_full().absolute().text_color(theme.foreground))
                                    .child(svg().path("brand/mark-drop.svg").size_full().absolute().text_color(theme.primary)),
                            ),
                    )
                    .child(div().mx(px(6.)).h(px(18.)).w(px(1.)).bg(theme.border))
                    .child(
                        h_flex()
                            .id("project")
                            .h_7()
                            .px_2()
                            .gap(px(6.))
                            .items_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .hover(|s| s.bg(theme.list_hover))
                            .tooltip({
                                let root: SharedString = self.project.root.display().to_string().into();
                                move |window, cx| gpui_kit::component::tooltip::Tooltip::new(root.clone()).build(window, cx)
                            })
                            .on_click(move |_, _, cx| windows::pick_and_open(shell.clone(), None, cx))
                            .child(name)
                            .child(Icon::new(IconName::ChevronDown).size_3p5().text_color(theme.muted_foreground)),
                    ),
            )
            .child(
                h_flex().flex_1().min_w_0().justify_center().child(
                    h_flex()
                        .occlude()
                        .id("palette-field")
                        .h(px(40.))
                        .w_full()
                        .max_w(px(460.))
                        .items_center()
                        .gap(px(10.))
                        .pl(px(14.))
                        .pr_2()
                        .rounded(px(12.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .shadow_sm()
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.text_color(theme.foreground))
                        .on_click(cx.listener(|this, _, window, cx| this.palette(&CommandPalette, window, cx)))
                        .child(Icon::new(IconName::Search).size_4())
                        .child(div().flex_1().min_w_0().truncate().child(absinthe_i18n::tr!("titleRow.search_or_run_a_command")))
                        .child(h_flex().gap_1().children(keys)),
                ),
            )
            .child(
                island()
                    .overflow_hidden()
                    .items_stretch()
                    .child(control("win-min", gpui_kit::component::IconName::WindowMinimize, WindowControlArea::Min, false))
                    .child(control("win-max", if maximized { gpui_kit::component::IconName::WindowRestore } else { gpui_kit::component::IconName::WindowMaximize }, WindowControlArea::Max, false))
                    .child(control("win-close", gpui_kit::component::IconName::WindowClose, WindowControlArea::Close, true)),
            )
    }

    /// The 48 px bar of the design (jet-01): one icon per tool that exists, the active one on the accent tint.
    fn activity_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let tool = |id: &'static str, icon: IconName, label: SharedString, on: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            div()
                .id(id)
                .size_9()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(theme.muted_foreground)
                .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, window, cx| on(this, window, cx)))
                .child(Icon::new(icon).size_5())
        };
        v_flex()
            .w(px(48.))
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .py_2()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(tool("act-files", IconName::Files, absinthe_i18n::tr!("activityBar.explorer").into(), Self::show_explorer))
            .child(tool("act-search", IconName::Search, absinthe_i18n::tr!("activityBar.search_in_project").into(), |t, w, cx| t.show_search(&ShowSearch, w, cx)))
            .child(div().my_1().h(px(1.)).w(px(20.)).bg(theme.border))
            .child(tool("act-terminal", IconName::SquareTerminal, absinthe_i18n::tr!("activityBar.new_terminal").into(), |t, w, cx| t.new_terminal(&NewTerminal, w, cx)))
    }

    fn count(&mut self, cx: &mut Context<Self>) {
        self.counts = counts(&self.project.problems());
        cx.notify();
    }

    /// Shows the problems list (the one already open, or a new one at the bottom).
    fn show_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = (*self.problems.borrow()).filter(|id| self.area.read(cx).panel(*id).is_some());
        if let Some(id) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let (project, open_file) = (self.project.clone(), self.open_file.clone());
        let panel = cx.new(|cx| ProblemsPanel::new(project, open_file, cx));
        *self.problems.borrow_mut() = Some(PanelId::from(panel.entity_id()));
        add(&self.area, panel, DockPlacement::Bottom, Some(px(280.)), window, cx);
    }

    fn open(&mut self, path: PathBuf, at: Option<(u32, u32)>, window: &mut Window, cx: &mut Context<Self>) {
        // A closed tab leaves its entry: only a panel still in the dock is shown again.
        let shown = self.editors.borrow().get(&path).cloned().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, editor)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            if let (Some(editor), Some((line, column))) = (editor.upgrade(), at) {
                editor.update(cx, |e, cx| e.goto(line, column, window, cx));
            }
            return;
        }
        let opening = self.project.open_doc(path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let snapshot = match opening.await {
                Some(Ok(snapshot)) => snapshot,
                Some(Err(e)) => {
                    this.update_in(cx, |_, window, cx| window.push_notification(Notification::error(e).title(absinthe_i18n::tr!("workbench.cannot_open_the_file")), cx)).ok();
                    return;
                }
                None => return,
            };
            this.update_in(cx, |this, window, cx| {
                let project = this.project.clone();
                let panel = cx.new(|cx| EditorPanel::new(project, &path, snapshot, window, cx));
                this.editors.borrow_mut().insert(path.clone(), (PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&this.area, panel.clone(), DockPlacement::Center, None, window, cx);
                if let Some((line, column)) = at {
                    panel.update(cx, |e, cx| e.goto(line, column, window, cx));
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = self.title_row(window, cx);
        v_flex()
            .key_context("Workbench")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::new_terminal))
            .on_action(cx.listener(Self::open_folder))
            .on_action(cx.listener(Self::palette))
            .on_action(cx.listener(Self::show_search))
            .size_full()
            .bg(cx.theme().title_bar)
            .child(bar)
            .children((self.restricted && !self.dismissed).then(|| self.banner(cx)))
            .child(h_flex().flex_1().min_h_0().items_stretch().gap_2().px_3().child(self.activity_bar(cx)).child(div().flex_1().min_w_0().h_full().child(self.area.clone())))
            .child(self.status_bar(cx))
    }
}
