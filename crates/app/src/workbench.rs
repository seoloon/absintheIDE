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
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _, WindowExt as _};
use gpui_kit::*;

use crate::editor::EditorPanel;
use crate::explorer::{Explorer, OpenFile, Profile};
use crate::welcome::Welcome;
use crate::problems::{counts, ProblemsPanel};
use crate::search_panel::SearchPanel;
use crate::shell::Project;
use crate::terminal::TerminalPanel;
use crate::windows;

mod chrome;
pub mod group;
pub mod tab_menu;

const LAYOUT: &str = "gpui-layout";

/// Adds `panel` with its presentation (title, tab): `DockArea::add_panel` alone shows the panel's internal name.
fn add<P: Panel>(area: &Entity<DockArea>, panel: Entity<P>, at: DockPlacement, size: Option<Pixels>, window: &mut Window, cx: &mut App) {
    area.update(cx, |a, cx| a.add_panel_view(Arc::new(PanelHandle::new(panel)), at, size, window, cx));
}

actions!(workbench, [NewTerminal, OpenFolder, CommandPalette, ShowSearch, ShowExplorer]);

/// The search panel of a window, once there is one.
type SearchSlot = Rc<RefCell<Option<(PanelId, WeakEntity<SearchPanel>)>>>;

/// The explorer of a window, once there is one.
type ExplorerSlot = Rc<RefCell<Option<(PanelId, WeakEntity<Explorer>)>>>;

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
    explorer: ExplorerSlot,
    profile: Profile,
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
        KeyBinding::new("ctrl-k", CommandPalette, Some("Workbench")), KeyBinding::new("ctrl-shift-p", CommandPalette, Some("Workbench")),
        KeyBinding::new("ctrl-o", OpenFolder, Some("Workbench")),
        KeyBinding::new("ctrl-shift-f", ShowSearch, Some("Workbench")),
    ]);
    register_panel(cx, "explorer", |_, _, cx| {
        let (project, open_file, slot, profile) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.open_file.clone(), r.explorer.clone(), r.profile.clone())
        };
        let panel = cx.new(|cx| Explorer::new(project, open_file, profile, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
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
    register_panel(cx, "welcome", |_, _, cx| handle(cx.new(Welcome::new)));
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
    explorer: ExplorerSlot,
    profile: Profile,
    /// The repository's status (branch, upstream, changes): at the start and each time the window comes back to front.
    pub(super) git: Option<absinthe_git::status::Status>,
    _git: Subscription,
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
    /// The app's memory (status bar), polled.
    memory: Option<crate::status::AppMemory>,
    _memory: Task<()>,
    /// This window's place among its project's windows (`OpenWindows`).
    place: Rc<()>,
    /// The run configuration chosen in the title row (a script's id); the first one when none is.
    pub(super) chosen: Option<String>,
}

/// The windows of each project, in the order they opened: « fenêtre 1/2 », « 2 fenêtres ».
#[derive(Default)]
pub struct OpenWindows(HashMap<PathBuf, Vec<std::rc::Weak<()>>>);

impl Global for OpenWindows {}

impl Workbench {
    pub fn new(project: Project, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A single panel shows its tab too, as dockview does.
        let (area, skin) = DockSkin::dock_area("main", Some(1), window, cx);
        skin.set_panel_style(gpui_kit::component::dock::PanelStyle::TabBar, cx);
        // dockview has neither the collapse buttons nor a line between panels: they sit 8 px apart.
        skin.set_toggle_button_visible(false, cx);
        skin.set_close_button_visible(true, cx);
        skin.set_split_divider_line_visible(false, cx);
        let profile: Profile = cx.new(|_| None);
        let detecting = project.detect();
        let filling = profile.downgrade();
        cx.spawn(async move |_, cx| {
            if let Some(found) = detecting.await {
                filling.update(cx, |p, cx| {
                    *p = Some(found);
                    cx.notify();
                }).ok();
            }
        })
        .detach();
        let editors = Editors::default();
        let weak = cx.weak_entity();
        let open_file: OpenFile = Rc::new(move |path, at, window, cx| {
            weak.update(cx, |this, cx| this.open(path, at, window, cx)).ok();
        });
        let (search, problems, explorer): (SearchSlot, Rc<RefCell<Option<PanelId>>>, ExplorerSlot) = (Rc::default(), Rc::default(), Rc::default());
        cx.set_global(Restoring { project: project.clone(), open_file: open_file.clone(), editors: editors.clone(), search: Rc::clone(&search), problems: Rc::clone(&problems), explorer: Rc::clone(&explorer), profile: profile.clone() });

        let saved = project.shell().store.load_project::<DockAreaState>(&project.root, LAYOUT);
        let restored = saved.is_some_and(|state| area.update(cx, |a, cx| a.load(state, window, cx)).is_ok());
        if !restored {
            default_layout(&area, &project, &open_file, &profile, &explorer, window, cx);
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
        let git = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                this.read_git(cx);
            }
        });
        cx.observe(&profile, |_, _, cx| cx.notify()).detach();
        // The status bar's memory, every 3 s as in the Tauri app (`core.appMemory`).
        let polling = cx.spawn(async move |this, cx| loop {
            let memory = cx.background_executor().spawn(async { crate::status::app_memory().ok() }).await;
            let alive = this
                .update(cx, |this, cx| {
                    this.memory = memory;
                    cx.notify();
                })
                .is_ok();
            if !alive {
                break;
            }
            cx.background_executor().timer(Duration::from_secs(3)).await;
        });
        cx.default_global::<Areas>().0.insert(window.window_handle(), area.downgrade());
        let place = Rc::new(());
        cx.default_global::<OpenWindows>().0.entry(project.root.clone()).or_default().push(Rc::downgrade(&place));
        let mut this = Self { project, area, editors, open_file, problems, search, explorer, profile, git: None, _git: git, counts: (0, 0), _counting: counting, focus, restricted, dismissed: false, saving: None, _layout: layout, memory: None, _memory: polling, place, chosen: None };
        this.read_git(cx);
        this
    }

    fn read_git(&mut self, cx: &mut Context<Self>) {
        let reading = self.project.git_status();
        cx.spawn(async move |this, cx| {
            let status = reading.await;
            this.update(cx, |this, cx| {
                if this.git != status {
                    this.git = status;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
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
        let shown = self.explorer.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let panel = cx.new(|cx| Explorer::new(self.project.clone(), self.open_file.clone(), self.profile.clone(), cx));
        *self.explorer.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Left, Some(px(254.)), window, cx);
    }

    /// The explorer is on screen (its group shows it): its activity bar button looks pressed.
    fn explorer_shown(&self, cx: &App) -> bool {
        self.explorer.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    fn search_shown(&self, cx: &App) -> bool {
        self.search.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    /// Activity bar: shows the explorer, or closes it when it is already shown (`toggle` in `Workbench.tsx`).
    fn toggle_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.explorer.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_explorer(window, cx),
        }
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.search.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_search(&ShowSearch, window, cx),
        }
    }

    fn close_panel<P: Panel>(&mut self, panel: WeakEntity<P>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = panel.upgrade() {
            self.area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
        }
    }

    /// (1-based position of this window among its project's open windows, how many there are).
    fn window_place(&self, cx: &App) -> (usize, usize) {
        let alive: Vec<_> = cx.try_global::<OpenWindows>().and_then(|w| w.0.get(&self.project.root)).into_iter().flatten().filter_map(|w| w.upgrade()).collect();
        let index = alive.iter().position(|p| Rc::ptr_eq(p, &self.place)).map_or(1, |i| i + 1);
        (index, alive.len().max(1))
    }

    /// « Nouvelle fenêtre »: another window on the same project.
    fn new_window(&mut self, cx: &mut Context<Self>) {
        windows::open_project(self.project.shell(), self.project.root.clone(), cx).detach_and_log_err(cx);
    }

    /// The project's menu (`TitleRow.tsx`): open a project, recent projects, close.
    fn reset_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.area.update(cx, |a, cx| {
            for at in [DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom] {
                a.remove_dock(at, window, cx);
            }
            a.set_center(gpui_kit::component::dock::DockLayout::tabs(), window, cx);
        });
        *self.problems.borrow_mut() = None;
        default_layout(&self.area, &self.project, &self.open_file, &self.profile, &self.explorer, window, cx);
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
            .on_action(cx.listener(|this, _: &ShowExplorer, window, cx| this.show_explorer(window, cx)))
            .size_full()
            // The webview's `body` line height (Tailwind preflight): text without its own takes 1.5 em.
            .line_height(relative(1.5))
            .bg(cx.theme().title_bar)
            .child(bar)
            .children((self.restricted && !self.dismissed).then(|| self.banner(cx)))
            .child(h_flex().flex_1().min_h_0().items_stretch().gap_2().px_3().pt_2().child(self.activity_bar(cx)).child(div().flex_1().min_w_0().h_full().child(self.area.clone())))
            .child(self.status_bar(window, cx))
            .relative()
            .children(crate::ui::menu::overlay(window, cx))
            .children(crate::ui::dialog::overlay(window, cx))
    }
}

/// The layout of a project opened for the first time (and « Réinitialiser la disposition »): the explorer, then welcome.
fn default_layout(area: &Entity<DockArea>, project: &Project, open_file: &OpenFile, profile: &Profile, explorer: &ExplorerSlot, window: &mut Window, cx: &mut App) {
    let panel = cx.new(|cx| Explorer::new(project.clone(), open_file.clone(), profile.clone(), cx));
    *explorer.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
    add(area, panel, DockPlacement::Left, Some(px(254.)), window, cx);
    add(area, cx.new(Welcome::new), DockPlacement::Center, None, window, cx);
}

/// Each window's dock, for the tab bars' actions (`GroupActions`), which only know their group.
#[derive(Default)]
pub struct Areas(pub HashMap<AnyWindowHandle, WeakEntity<DockArea>>);

impl Global for Areas {}

pub fn area_of(window: &Window, cx: &App) -> Option<Entity<DockArea>> {
    cx.try_global::<Areas>()?.0.get(&window.window_handle())?.upgrade()
}
