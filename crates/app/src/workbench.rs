//! The project window: the dock (explorer, an editor per opened file, terminals), restored as it was left.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{register_panel, BasePanel, BasePanelView, DockArea, DockAreaState, DockEvent, DockPlacement, DragPanel, LoneDrag, DockSkin, Panel, PanelEvent, PanelHandle, PanelId, PanelInfo};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use crate::editor::EditorPanel;
use crate::explorer::{Explorer, OpenFile, Profile};
use crate::welcome::Welcome;
use absinthe_git::write::GitOp;
use crate::problems::{counts, ProblemsPanel};
use crate::search_panel::SearchPanel;
use crate::shell::{Project, Started};
use crate::terminal::TerminalPanel;
use crate::windows;

mod agents;
mod cargo;
mod db;
mod preview;
pub mod detach;
mod plugins;
pub(crate) use plugins::Offer;
pub(crate) use plugins::{document_event as plugin_document_event, menu as plugin_menu};
mod branches;
pub(crate) mod inbox;
pub(crate) use inbox::Level;
mod chrome;
mod deps_panel;
pub mod diff_panel;
mod history_panel;
mod layouts;
mod pull_request;
mod remotes;
pub use history_panel::bind_keys as history_bind_keys;
pub(crate) mod docker_panel;
mod git_panel;
pub mod group;
pub mod tab_menu;
mod retired;
mod toolbar;


/// The bottom panels' height (248 px in the design, less the gaps between groups).
const BOTTOM_HEIGHT: f32 = 246.;

/// « Diviser à droite / en bas », « Ouvrir à côté »: the tab moved to a new group beside `node`. `DockArea::split_at`
/// inserts it without taking it out of its group, which left the same tab in both.
pub(crate) fn split_tab(area: &mut DockArea, node: gpui_kit::component::dock::NodeId, panel: PanelId, placement: gpui_kit::component::Placement, window: &mut Window, cx: &mut Context<DockArea>) {
    area.move_panel(panel, gpui_kit::component::dock::InsertTarget::Split { node, placement, size: None }, window, cx);
}

/// Adds `panel` with its presentation (title, tab): `DockArea::add_panel` alone shows the panel's internal name.
fn add<P: Panel>(area: &Entity<DockArea>, panel: Entity<P>, at: DockPlacement, size: Option<Pixels>, window: &mut Window, cx: &mut App) {
    area.update(cx, |a, cx| a.add_panel_view(Arc::new(PanelHandle::new(panel)), at, size, window, cx));
}

/// A side whose last panel left gives its room back to the others.
fn drop_empty_docks(area: &Entity<DockArea>, window: &mut Window, cx: &mut App) {
    area.update(cx, |a, cx| {
        for at in [DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom] {
            if a.has_dock(at) && a.is_empty(at, cx) {
                a.remove_dock(at, window, cx);
            }
        }
    });
}

actions!(workbench, [NewTerminal, OpenFolder, CommandPalette, QuickOpen, ShowCommands, GoToLine, ShowSearch, ShowExplorer, ShowSettings, ShowGit, ShowDeps, ShowDocker, ShowHistory, RunTask, StopTask, NextTab, PrevTab, DebugStart, DebugRun, DebugStop, DebugPause, StepOver, StepInto, StepOut, ShowAgents, AskAgent, ShowDb, CargoBuild, Preview, CloseTab, NewWindow, ShowProblems, ShowPlugins]);


/// The dependencies panel of a window, once there is one.
type DepsSlot = Rc<RefCell<Option<(PanelId, WeakEntity<deps_panel::DepsPanel>)>>>;

/// The Docker panel of a window, once there is one.
type DockerSlot = Rc<RefCell<Option<(PanelId, WeakEntity<docker_panel::DockerPanel>)>>>;
type HistorySlot = Rc<RefCell<Option<(PanelId, WeakEntity<history_panel::HistoryPanel>)>>>;
/// « Débogage » and « Console de débogage » of a window, once there are.
type DebugSlot = Rc<RefCell<Option<(PanelId, WeakEntity<crate::debug::DebugPanel>)>>>;
type ConsoleSlot = Rc<RefCell<Option<(PanelId, WeakEntity<crate::debug::DebugConsole>)>>>;

/// The Git panel of a window, once there is one.
type GitSlot = Rc<RefCell<Option<(PanelId, WeakEntity<git_panel::GitPanel>)>>>;

/// The output panel of a window, once there is one.
type OutputSlot = Rc<RefCell<Option<(PanelId, WeakEntity<crate::output::OutputPanel>)>>>;

/// The search panel of a window, once there is one.
type SearchSlot = Rc<RefCell<Option<(PanelId, WeakEntity<SearchPanel>)>>>;

/// The explorer of a window, once there is one.
type ExplorerSlot = Rc<RefCell<Option<(PanelId, WeakEntity<Explorer>)>>>;

/// The editors of a window by file: opening a file again shows its editor.
type Editors = Rc<RefCell<HashMap<PathBuf, (PanelId, WeakEntity<EditorPanel>)>>>;

/// What the panel builders need to recreate a window's panels: they are registered once for the app, and read the window being
/// restored from here (set just before the layout loads).
type Diffs = Rc<RefCell<Vec<(PanelId, WeakEntity<diff_panel::DiffPanel>)>>>;
type Media = Rc<RefCell<Vec<(PanelId, WeakEntity<crate::media::MediaPanel>)>>>;

struct Restoring {
    project: Project,
    open_file: OpenFile,
    editors: Editors,
    /// The window's search and problems panels, restored ones included.
    search: SearchSlot,
    problems: Rc<RefCell<Option<PanelId>>>,
    explorer: ExplorerSlot,
    output: OutputSlot,
    git: GitSlot,
    deps: DepsSlot,
    docker: DockerSlot,
    history: HistorySlot,
    debug: DebugSlot,
    console: ConsoleSlot,
    /// The window's diffs, restored ones included: opening one again shows it.
    diffs: Diffs,
    /// Its pictures and videos, the same way.
    media: Media,
    workbench: WeakEntity<Workbench>,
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

/// What closing a panel would lose (`panel_close_risk`): an editor's unsaved changes, a terminal's running command.
fn close_risk(panel: &Arc<dyn BasePanelView>, cx: &App) -> Option<crate::ui::dialog::Confirm> {
    use absinthe_i18n::tr;
    use crate::ui::dialog::Confirm;
    if let Ok(e) = panel.view().downcast::<EditorPanel>() {
        let e = e.read(cx);
        return e.unsaved().then(|| Confirm { title: tr!("closePanel.close_without_saving", name = e.name().as_ref()), body: Some(tr!("closePanel.unsaved_changes_will_be_lost").into()), confirm_label: tr!("closePanel.close_without_saving_2").into(), ..Default::default() });
    }
    // A diff's working copy whose file has no editor tab open (`kind.edits(doc)` of the last panel).
    if let Ok(d) = panel.view().downcast::<diff_panel::DiffPanel>() {
        return d.read(cx).unsaved_name(cx).map(|name| Confirm { title: tr!("closePanel.close_without_saving", name = name.as_str()), body: Some(tr!("closePanel.unsaved_changes_will_be_lost").into()), confirm_label: tr!("closePanel.close_without_saving_2").into(), ..Default::default() });
    }
    if let Ok(t) = panel.view().downcast::<TerminalPanel>() {
        let t = t.read(cx);
        return t.busy().then(|| Confirm { title: tr!("closePanel.close_terminal", name = t.name().as_str()), body: Some(tr!("closePanel.a_command_is_running_it").into()), confirm_label: tr!("closePanel.stop_and_close").into(), ..Default::default() });
    }
    None
}

/// `closePanelSafely` for every way a tab closes: the safe ones close, each one at risk asks first.
fn close_guarded(group: &gpui_kit::component::dock::TabGroupContext, ids: Vec<PanelId>, window: &mut Window, cx: &mut App) {
    let mut asks = Vec::new();
    for id in ids {
        match group.panels().iter().find(|p| p.panel_id(cx) == id).and_then(|p| close_risk(p, cx)) {
            Some(c) => asks.push((id, c)),
            None => group.close(id, window, cx),
        }
    }
    if asks.is_empty() {
        return;
    }
    let group = group.clone();
    window
        .spawn(cx, async move |cx| {
            for (id, c) in asks {
                let Ok(asked) = cx.update(|window, cx| crate::ui::dialog::confirm(c, window, cx)) else { return };
                if asked.await == Ok(crate::ui::dialog::Answer::Yes) {
                    cx.update(|window, cx| group.close(id, window, cx)).ok();
                }
            }
        })
        .detach();
}

/// The workbench's own keys besides the shortcuts (`keymap::bind`): Ctrl+Maj+T opens a terminal on every layout.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-shift-t", NewTerminal, Some("Workbench"))]);
}

pub fn init(cx: &mut App) {
    cx.set_global(gpui_kit::component::dock::CloseGuard(Rc::new(close_guarded)));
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
    register_panel(cx, "problems", |_, window, cx| {
        let (project, open_file, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.open_file.clone(), r.problems.clone())
        };
        let panel = cx.new(|cx| ProblemsPanel::new(project, open_file, window, cx));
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
    register_panel(cx, "git", |_, window, cx| {
        let (workbench, slot) = {
            let r = cx.global::<Restoring>();
            (r.workbench.clone(), r.git.clone())
        };
        let panel = cx.new(|cx| git_panel::GitPanel::new(workbench, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "dependencies", |_, window, cx| {
        let (workbench, slot) = {
            let r = cx.global::<Restoring>();
            (r.workbench.clone(), r.deps.clone())
        };
        let panel = cx.new(|cx| deps_panel::DepsPanel::new(workbench, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "docker", |_, window, cx| {
        let (workbench, slot) = {
            let r = cx.global::<Restoring>();
            (r.workbench.clone(), r.docker.clone())
        };
        let panel = cx.new(|cx| docker_panel::DockerPanel::new(workbench, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "history", |_, window, cx| {
        let (workbench, slot) = {
            let r = cx.global::<Restoring>();
            (r.workbench.clone(), r.history.clone())
        };
        let panel = cx.new(|cx| history_panel::HistoryPanel::new(workbench, None, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "diff", |ctx, window, cx| {
        let (workbench, diffs) = {
            let r = cx.global::<Restoring>();
            (r.workbench.clone(), r.diffs.clone())
        };
        let sides = match ctx.info() {
            PanelInfo::Panel(v) => serde_json::from_value::<diff_panel::DiffSide>(v["left"].clone()).ok().zip(serde_json::from_value::<diff_panel::DiffSide>(v["right"].clone()).ok()),
            _ => None,
        };
        match sides {
            Some((l, r)) => {
                let panel = cx.new(|cx| diff_panel::DiffPanel::new(workbench, l, r, window, cx));
                diffs.borrow_mut().push((PanelId::from(panel.entity_id()), panel.downgrade()));
                handle(panel)
            }
            None => handle(cx.new(|cx| Notice("?".into(), cx.focus_handle()))),
        }
    });
    register_panel(cx, "media", |ctx, _, cx| {
        let media = cx.global::<Restoring>().media.clone();
        let path = match ctx.info() {
            PanelInfo::Panel(v) => v.get("path").and_then(|p| p.as_str()).map(PathBuf::from),
            _ => None,
        };
        let wb = cx.global::<Restoring>().workbench.clone();
        match path.and_then(|p| crate::media::kind(&p).map(|k| (p, k))) {
            Some((path, kind)) => {
                let panel = cx.new(|cx| crate::media::MediaPanel::new(path, kind, wb, cx));
                media.borrow_mut().push((PanelId::from(panel.entity_id()), panel.downgrade()));
                handle(panel)
            }
            None => handle(cx.new(|cx| Notice("?".into(), cx.focus_handle()))),
        }
    });
    register_panel(cx, "output", |_, window, cx| {
        let (project, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.output.clone())
        };
        let panel = cx.new(|cx| crate::output::OutputPanel::new(project, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "debug", |_, _, cx| {
        let (project, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.debug.clone())
        };
        let view = crate::debug::DebugView::of(&project, cx);
        let panel = cx.new(|cx| crate::debug::DebugPanel::new(view, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "debugConsole", |_, window, cx| {
        let (project, slot) = {
            let r = cx.global::<Restoring>();
            (r.project.clone(), r.console.clone())
        };
        let view = crate::debug::DebugView::of(&project, cx);
        let panel = cx.new(|cx| crate::debug::DebugConsole::new(view, window, cx));
        *slot.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    agents::register(cx);
    db::register(cx);
    cargo::register(cx);
    preview::register(cx);
    plugins::register(cx);
    register_panel(cx, "welcome", |_, _, cx| handle(cx.new(Welcome::new)));
    register_panel(cx, "terminal", |_, _, cx| {
        let project = cx.global::<Restoring>().project.clone();
        // A terminal moved from another window keeps its shell.
        if let Some((id, title)) = cx.try_global::<detach::MovingTerm>().and_then(|m| m.0.clone()) {
            return handle(TerminalPanel::adopt(&project, id, title, cx));
        }
        match TerminalPanel::open(&project, &project.root, None, cx) {
            Ok(panel) => handle(panel),
            Err(e) => handle(cx.new(|cx| Notice(e.into(), cx.focus_handle()))),
        }
    });
}

pub struct Workbench {
    pub(crate) project: Project,
    area: Entity<DockArea>,
    editors: Editors,
    open_file: OpenFile,
    /// The problems list, once opened.
    problems: Rc<RefCell<Option<PanelId>>>,
    search: SearchSlot,
    explorer: ExplorerSlot,
    output: OutputSlot,
    git_panel: GitSlot,
    deps_panel: DepsSlot,
    docker_panel: DockerSlot,
    history_panel: HistorySlot,
    profile: Profile,
    /// Git's status was read once (the Git panel says « Chargement… » before).
    git_ready: bool,
    /// The repository's work tree (the status's paths are relative to it).
    git_root: Option<PathBuf>,
    /// Writes running, and ended since the window opened (the Git panel's lists read again after one).
    git_running: usize,
    /// Cancels the Git writes under way (« Annuler ») and those started after it until it is replaced.
    pub(crate) git_cancel: tokio_util::sync::CancellationToken,
    /// Why there is no repository when Git itself is missing or too old (the Git panel says so and offers to install it).
    pub(crate) git_missing: Option<absinthe_git::locate::GitMissing>,
    git_done: usize,
    /// « Notifications » (the status bar's bell).
    inbox: inbox::Inbox,
    /// The SSH hosts' links (`SshStatusItem`), read again each time one changes; a remote project only.
    pub(super) ssh_hosts: Vec<crate::shell::HostState>,
    _ssh: Option<Task<()>>,
    /// The last write that failed and why (`GitBanner`): cleared by the next write or « Fermer ».
    git_failure: Option<(GitOp, absinthe_git::errors::GitError)>,
    /// The repository's status (branch, upstream, changes): at the start, after each burst of the project's changes
    /// and each write.
    pub(super) git: Option<absinthe_git::status::Status>,
    /// Its branches, read with it (the branch menu shows them as they were then).
    branches: Vec<absinthe_git::refs::Branch>,
    /// A read under way, and whether another was asked meanwhile (read once more after it).
    git_reading: bool,
    git_stale: bool,
    /// The project's files watched while the window lives, and the task that takes their changes.
    _watch: (crate::shell::Watching, Task<()>),
    /// (errors, warnings) of the project, for the status bar.
    counts: (usize, usize),
    _counting: Task<()>,
    /// Keeps the window's shortcuts working before anything inside it is clicked.
    focus: FocusHandle,
    /// Restricted mode: the project is not trusted yet, and says so above the dock.
    restricted: bool,
    /// "Stay in restricted mode" was chosen: the banner is not shown again in this window.
    dismissed: bool,
    /// The last crash not yet acknowledged (`CrashBanner`): its report's file and text.
    crash: Option<(String, String)>,
    /// The layout write waiting out the burst of changes it follows.
    saving: Option<Task<()>>,
    _layout: Subscription,
    /// The app's memory (status bar), polled; shared with its tooltip, which follows it while shown.
    memory: Rc<RefCell<Option<crate::status::AppMemory>>>,
    _memory: Task<()>,
    /// This window's place among its project's windows (`OpenWindows`).
    place: Rc<()>,
    /// The run configuration chosen in the title row (a script's id); the first one when none is.
    pub(super) chosen: Option<String>,
    /// The tasks started from this window, the last one last (■ stops it when the chosen one doesn't run).
    started: Vec<String>,
    /// Each task's terminal tab in this window (« Afficher le terminal »).
    task_tabs: HashMap<String, PanelId>,
    /// `.absinthe/run.toml`'s configurations, read again as the run menu opens.
    pub(super) runs: Vec<absinthe_project::run_config::RunConfig>,
    /// The project's debugging (sessions, configurations, the line where it stopped).
    pub(super) debug: Entity<crate::debug::DebugView>,
    debug_panel: DebugSlot,
    debug_console: ConsoleSlot,
    _debug: Vec<Subscription>,
    /// The project's agent sessions, and this window's agents panels.
    pub(crate) agents: Entity<crate::agents::AgentsView>,
    agent_slots: agents::AgentSlots,
    _agents: Vec<Subscription>,
    /// The diff panels opened from this window (one per comparison).
    diffs: Diffs,
    /// The pictures and videos opened in this window (one per file).
    media: Media,
    /// The user chose to close despite unsaved files: the window closes without asking again.
    leaving: bool,
    /// The palette, while open, and the focus it gives back when it closes.
    palette: Option<Entity<crate::palette::Palette>>,
    palette_return: Option<FocusHandle>,
    _palette: Option<Subscription>,
    /// The plugins' link to this window: their panels, their notices.
    plugins: plugins::WindowPlugins,
    /// The plugins' state the profile was read with: a change of theirs reads it again.
    stack_generation: u64,
    /// The tab being dragged, if one is (`tear_out`).
    dragged: Option<PanelId>,
    /// Opened for a moved tab: its layout is not the project's to save.
    moved_window: bool,
}

/// The windows of each project, in the order they opened: « fenêtre 1/2 », « 2 fenêtres ».
#[derive(Default)]
pub struct OpenWindows(HashMap<PathBuf, Vec<std::rc::Weak<()>>>);

impl Global for OpenWindows {}

/// How many windows show the project at `root` (the home's « 1 fenêtre »).
pub fn windows_of(root: &std::path::Path, cx: &App) -> usize {
    cx.try_global::<OpenWindows>().and_then(|w| w.0.get(root)).map_or(0, |w| w.iter().filter(|w| w.upgrade().is_some()).count())
}

impl Workbench {
    pub fn new(project: Project, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with(project, None, window, cx)
    }

    /// A window opened for a tab moved out of another one (`detach`): that tab alone, and the project's saved layout
    /// left as the other windows keep it.
    pub fn with(project: Project, moved: Option<detach::Moved>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Its language servers run while it is in front, or for a while after (`shell/background.rs`).
        project.shell().project_in_front(&project.root);
        cx.observe_window_activation(window, |w, window, _| {
            if window.is_window_active() {
                w.project.shell().project_in_front(&w.project.root);
            }
        })
        .detach();
        // A single panel shows its tab too.
        let (area, skin) = DockSkin::dock_area("main", Some(1), window, cx);
        skin.set_panel_style(gpui_kit::component::dock::PanelStyle::TabBar, cx);
        // Neither collapse buttons nor a line between panels: they sit 8 px apart.
        skin.set_toggle_button_visible(false, cx);
        skin.set_close_button_visible(true, cx);
        skin.set_split_divider_line_visible(false, cx);
        let profile: Profile = cx.new(|_| None);
        detect(&project, &profile, cx);
        let editors = Editors::default();
        let weak = cx.weak_entity();
        let open_file: OpenFile = Rc::new(move |path, at, window, cx| {
            weak.update(cx, |this, cx| this.open(path, at, window, cx)).ok();
        });
        let (search, problems, explorer, output, git_panel): (SearchSlot, Rc<RefCell<Option<PanelId>>>, ExplorerSlot, OutputSlot, GitSlot) = Default::default();
        let deps_panel = DepsSlot::default();
        let docker_panel = DockerSlot::default();
        let history_panel = HistorySlot::default();
        let diffs = Diffs::default();
        let media = Media::default();
        let (debug_panel, debug_console) = (DebugSlot::default(), ConsoleSlot::default());
        let plugins = plugins::WindowPlugins::new(&project, window, cx);
        plugins::check_requires(&project, cx);
        cx.set_global(Restoring { project: project.clone(), open_file: open_file.clone(), editors: editors.clone(), search: Rc::clone(&search), problems: Rc::clone(&problems), explorer: Rc::clone(&explorer), output: Rc::clone(&output), git: Rc::clone(&git_panel), deps: Rc::clone(&deps_panel), docker: Rc::clone(&docker_panel), history: Rc::clone(&history_panel), debug: Rc::clone(&debug_panel), console: Rc::clone(&debug_console), diffs: Rc::clone(&diffs), media: Rc::clone(&media), workbench: cx.weak_entity(), profile: profile.clone() });

        let saved = if moved.is_some() { None } else { project.shell().store.load_project::<serde_json::Value>(&project.root, absinthe_core::persist::LAYOUTS) };
        let saved = saved.and_then(|mut layout| {
            retired::retire(&mut layout);
            serde_json::from_value::<DockAreaState>(layout).ok()
        });
        let restored = moved.is_some() || saved.is_some_and(|state| area.update(cx, |a, cx| a.load(state, window, cx)).is_ok());
        if !restored {
            default_layout(&area, &project, &open_file, &profile, &explorer, window, cx);
        }

        let layout = cx.subscribe_in(&area, window, |this: &mut Self, area, ev: &DockEvent, window, cx| {
            if matches!(ev, DockEvent::LayoutChanged) {
                drop_empty_docks(area, window, cx);
                this.save_soon(cx);
            }
        });
        // One saved before its last panel left.
        drop_empty_docks(&area, window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let restricted = !project.is_trusted();
        let mut changed = project.diagnostics_changed();
        let counting = cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.count(cx);
                    this.watch_servers(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let (watching, mut changes) = project.watch();
        let following = cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(batch) = changes.next().await {
                if this.update_in(cx, |this, window, cx| this.files_changed(batch, window, cx)).is_err() {
                    break;
                }
            }
        });
        cx.observe(&profile, |_, _, cx| cx.notify()).detach();
        let debug = crate::debug::DebugView::of(&project, cx);
        let debug_subs = vec![
            cx.observe(&debug, |_, _, cx| cx.notify()),
            cx.subscribe_in(&debug, window, |w, _, ev: &crate::debug::DebugEvent, window, cx| w.on_debug(ev, window, cx)),
        ];
        let agents = crate::agents::AgentsView::of(&project, cx);
        let agent_slots = agents::slots_of(window, cx);
        let agents_subs = vec![cx.observe(&agents, |_, _, cx| cx.notify()), cx.subscribe_in(&agents, window, |w, _, ev: &crate::agents::AgentsViewEvent, window, cx| w.on_agents(ev, window, cx))];
        // The status bar's memory, every 3 s.
        let memory = Rc::new(RefCell::new(None));
        let shared = memory.clone();
        let shell = project.shell().clone();
        let polling = cx.spawn(async move |this, cx| loop {
            let shell = shell.clone();
            let memory = cx.background_executor().spawn(async move { crate::status::app_memory(&shell.process_owners()).ok() }).await;
            let alive = this
                .update(cx, |_, cx| {
                    *shared.borrow_mut() = memory;
                    cx.notify();
                })
                .is_ok();
            if !alive {
                break;
            }
            cx.background_executor().timer(Duration::from_secs(3)).await;
        });
        cx.default_global::<Areas>().0.insert(window.window_handle(), area.downgrade());
        let me = cx.weak_entity();
        cx.default_global::<Benches>().0.insert(window.window_handle(), me);
        let place = Rc::new(());
        cx.default_global::<OpenWindows>().0.entry(project.root.clone()).or_default().push(Rc::downgrade(&place));
        // The window's close button and Alt+F4: unsaved files ask first, what the project runs stops.
        let asking = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            asking
                .update(cx, |w, cx| {
                    if !w.leaving {
                        w.close_window(false, window, cx);
                    }
                    w.leaving
                })
                .unwrap_or(true)
        });
        let ssh = crate::shell::ssh_alias(&project.root.display().to_string()).map(|_| {
            let shell = project.shell().clone();
            let mut changed = shell.ssh_changed();
            cx.spawn(async move |this, cx| loop {
                use futures::StreamExt as _;
                let hosts = shell.ssh_status().await;
                let alive = this
                    .update(cx, |this, cx| {
                        this.ssh_hosts = hosts;
                        cx.notify();
                    })
                    .is_ok();
                if !alive || changed.next().await.is_none() {
                    break;
                }
            })
        });
        let stack_generation = project.shell().plugins_generation();
        let mut this = Self { project, area, editors, open_file, problems, search, explorer, output, git_panel, deps_panel, docker_panel, history_panel, profile, git_ready: false, git_root: None, git_running: 0, git_done: 0, git_failure: None, git: None, branches: Vec::new(), git_reading: false, git_stale: false, _watch: (watching, following), counts: (0, 0), _counting: counting, focus, restricted, dismissed: false, crash: crate::logs::last_crash(), saving: None, _layout: layout, memory, _memory: polling, place, chosen: None, started: Vec::new(), task_tabs: HashMap::new(), runs: Vec::new(), debug, debug_panel, debug_console, _debug: debug_subs, agents, agent_slots, _agents: agents_subs, diffs, media, leaving: false, palette: None, palette_return: None, _palette: None, plugins, moved_window: moved.is_some(), stack_generation, dragged: None, git_cancel: Default::default(), git_missing: None, ssh_hosts: Vec::new(), _ssh: ssh, inbox: Default::default() };
        if let Some(moved) = moved {
            this.adopt(moved, window, cx);
        }
        this.read_git(cx);
        this.read_runs(cx);
        // The restored editors are opened documents for the plugins too.
        for path in this.editors.borrow().keys() {
            this.plugin_event("document-opened", path);
        }
        this
    }

    /// `.absinthe/run.toml` read again (the run menu, after « Enregistrer comme configuration… »).
    pub(super) fn read_runs(&mut self, cx: &mut Context<Self>) {
        let reading = self.project.run_configs();
        cx.spawn(async move |this, cx| {
            let runs = reading.await;
            this.update(cx, |w, cx| {
                if w.runs != runs {
                    w.runs = runs;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn read_git(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.git_reading, true) {
            self.git_stale = true;
            return;
        }
        let reading = self.project.git_status();
        let shell = self.project.shell().clone();
        let remote = absinthe_core::host::split_virtual(&self.project.root).is_some();
        cx.spawn(async move |this, cx| {
            let (status, branches, root) = reading.await.map_or((None, Vec::new(), None), |(s, b, r)| (Some(s), b, Some(r)));
            // No repository: Git itself may be what is missing (this machine's; a remote project's git is the host's).
            let missing = if status.is_none() && !remote { shell.locate_git().await.and_then(Result::err) } else { None };
            this.update(cx, |this, cx| {
                if this.git_missing != missing {
                    this.git_missing = missing;
                    cx.notify();
                }
                this.branches = branches;
                if !this.git_ready || this.git_root != root {
                    this.git_ready = true;
                    this.git_root = root.clone();
                    cx.notify();
                }
                if this.git != status {
                    // The explorer colours the changed files.
                    if let Some(explorer) = this.explorer.borrow().as_ref().and_then(|(_, e)| e.upgrade()) {
                        let shown = status.clone().zip(root);
                        explorer.update(cx, |e, cx| e.set_git(shown, cx));
                    }
                    this.git = status;
                    cx.notify();
                }
                this.git_reading = false;
                if std::mem::take(&mut this.git_stale) {
                    this.read_git(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A burst of changes of the project's files: what shows them reads them again.
    fn files_changed(&mut self, mut batch: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_core::watch::is_git_signal;
        // Any change may change the Git status; the git dir's own only that.
        self.read_git(cx);
        batch.retain(|p| !is_git_signal(p));
        if batch.is_empty() {
            return;
        }
        if let Some(explorer) = self.explorer.borrow().as_ref().and_then(|(_, e)| e.upgrade()) {
            explorer.update(cx, |e, cx| e.files_changed(&batch, cx));
        }
        let manifests = batch.iter().any(|p| crate::shell::is_manifest(p));
        let stacks = self.project.shell().plugins_merged(Some(&self.project.root));
        let found = self.profile.read(cx).clone().unwrap_or_default();
        if manifests || batch.iter().any(|p| absinthe_project::detect::stack::concerns(&stacks.stacks, &found, p)) {
            detect(&self.project, &self.profile, cx);
        }
        if manifests {
            self.read_runs(cx);
        }
        if batch.iter().any(|p| crate::shell::is_dep_file(p))
            && let Some(deps) = self.deps_panel.borrow().as_ref().and_then(|(_, p)| p.upgrade()) {
                // It reads the workbench, which is being updated here.
                cx.defer(move |cx| deps.update(cx, |d, cx| d.relist(cx)));
            }
        self.project.plugin_event(self.plugins.id, "files-changed", Path::new(""), String::new(), None);
        // The open documents: what is typed reaches them first, then they take their files, then the editors show them.
        let editors: Vec<Entity<EditorPanel>> = batch.iter().filter_map(|p| self.editor_of(p)).collect();
        let diffs: Vec<Entity<diff_panel::DiffPanel>> = self.diffs.borrow().iter().filter_map(|(_, d)| d.upgrade()).collect();
        for e in &editors {
            e.update(cx, |e, cx| e.sync_now(cx));
        }
        for d in &diffs {
            d.update(cx, |d, cx| d.sync_bound(cx));
        }
        let reading = self.project.disk_changes(batch.clone());
        cx.spawn_in(window, async move |_, cx| {
            reading.await;
            cx.update(|window, cx| {
                for e in editors {
                    e.update(cx, |e, cx| e.from_disk(window, cx));
                }
                for d in diffs {
                    d.update(cx, |d, cx| d.from_disk(&batch, window, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Writes the layout once the changes stop for a moment (a drag fires one per frame).
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        // shortcut: a window opened for a moved tab saves no layout (one per project).
        if self.moved_window {
            return;
        }
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |this, cx| this.save_layout(cx)).ok();
        }));
    }

    pub(crate) fn save_layout(&self, cx: &App) {
        if self.moved_window {
            return;
        }
        let state = self.area.read(cx).dump(cx);
        // A layout that cannot be written is only lost for the next start: nothing to tell the user now.
        let _ = self.project.shell().store.save_project(&self.project.root, absinthe_core::persist::LAYOUTS, &state);
    }

    fn new_terminal(&mut self, _: &NewTerminal, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.project.root.clone();
        self.terminal_in(&root, window, cx);
    }

    /// A new terminal in `dir` (« Ouvrir un terminal ici » of the explorer).
    pub(crate) fn terminal_in(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_with(dir, None, window, cx);
    }

    /// The same in `program` (a shell of `launch::shells`); `None`: « Réglages › Terminal »'s.
    pub(crate) fn terminal_with(&mut self, dir: &Path, program: Option<&Path>, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.project.clone();
        match TerminalPanel::open(&project, dir, program, cx) {
            Ok(panel) => {
                let focus = panel.read(cx).focus_handle(cx);
                add(&self.area, panel, DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx);
                window.focus(&focus, cx);
            }
            Err(e) => self.notify(inbox::Level::Error, absinthe_i18n::tr!("terminal.cannot_start_the_shell"), e, window, cx),
        }
    }

    /// « Faire confiance » (to the project, or its parent folder): Git and the tasks come back.
    pub(super) fn grant_trust(&mut self, parent: bool, cx: &mut Context<Self>) {
        self.project.trust(parent);
        self.restricted = false;
        self.read_git(cx);
        cx.notify();
    }

    /// « Retirer la confiance » (`untrust`): the folders that trust the project, named first when one is a parent; the
    /// window goes back to restricted mode.
    fn revoke_trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_i18n::tr;
        let root = self.project.root.clone();
        let others: Vec<String> = self.project.covering().into_iter().filter(|p| !p.as_os_str().eq_ignore_ascii_case(root.as_os_str())).map(|p| p.display().to_string()).collect();
        let asked = (!others.is_empty()).then(|| {
            let which = if others.len() > 1 { tr!("builtin.these_folders") } else { tr!("builtin.this_folder") };
            let body = tr!("builtin.this_project_is_trusted_through", value = others.join(", "), value2 = which);
            crate::ui::dialog::confirm(crate::ui::dialog::Confirm { title: tr!("builtin.also_remove_trust_from_these").into(), body: Some(body), confirm_label: tr!("builtin.remove_trust").into(), ..Default::default() }, window, cx)
        });
        let wb = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                if let Some(asked) = asked
                    && asked.await != Ok(crate::ui::dialog::Answer::Yes) {
                        return;
                    }
                wb.update_in(cx, |w, window, cx| {
                    if let Err(e) = w.project.shell().change_trust(&root, false) {
                        return crate::ui::dialog::fail(e, window, cx);
                    }
                    w.restricted = true;
                    w.dismissed = false;
                    w.read_git(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
    }

    /// The focused editor's status (`editorStatus`), when the focused tab is an editor.
    pub(super) fn editor_status(&self, window: &Window, cx: &App) -> Option<(u32, u32, String, &'static str, String)> {
        let last = cx.try_global::<group::LastEditor>().and_then(|l| l.0.get(&window.window_handle()).cloned());
        let editor = last.filter(|p| self.area.read(cx).panel(p.panel_id(cx)).is_some())?.view().downcast::<EditorPanel>().ok()?;
        Some(editor.read(cx).status(cx))
    }

    /// Restricted mode: what it cuts, and the choice; a strip above the panels, not a dialog.
    /// « Rester en mode restreint » closes it, the status bar's badge stays.
    /// `CrashBanner`: after a crash, said once with its report; a strip like the trust banner, nothing waits for it.
    fn crash_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        use crate::ui::{button, icon, Variant};
        let (file, text) = self.crash.clone()?;
        let t = crate::style::tokens(cx);
        Some(
            h_flex()
                .mx_3()
                .mt_2()
                .flex_wrap()
                .items_center()
                .gap_x_3()
                .gap_y_2()
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(t.accent_2.opacity(0.45))
                .bg(t.accent_2_muted)
                .px(px(10.))
                .py_2()
                .text_size(px(12.))
                .line_height(px(18.))
                .child(icon(IconName::TriangleAlert, 16.).flex_shrink_0().text_color(t.accent_2))
                .child(div().min_w_0().flex_1().text_color(t.accent_2).child(absinthe_i18n::tr!("crashBanner.absinthe_closed_unexpectedly")))
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap(px(6.))
                        .child(button("crash-report", absinthe_i18n::tr!("crashBanner.view_report"), Variant::Secondary, true, cx).on_click(move |_, window, cx| crate::logs::show_report(file.clone(), text.clone(), window, cx)))
                        .child(button("crash-diagnostics", absinthe_i18n::tr!("crashBanner.create_a_diagnostic_bundle"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| crate::settings::diagnostics::open(this.project.shell().clone(), window, cx))))
                        .child(button("crash-dismiss", absinthe_i18n::tr!("crashBanner.dismiss"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, _, cx| {
                            this.crash = None;
                            crate::logs::dismiss_crash();
                            cx.notify();
                        }))),
                ),
        )
    }

    fn banner(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use crate::ui::{button, icon, Side, Tipped as _, Variant};
        let t = crate::style::tokens(cx);
        let muted = cx.theme().muted_foreground;
        let trust = |parent: bool| cx.listener(move |this, _, _, cx| this.grant_trust(parent, cx));
        let rust = self.profile.read(cx).as_ref().is_some_and(|p| p.package_managers.iter().any(|m| matches!(m.kind, absinthe_project::detect::PmKind::Cargo)));
        let rest = format!(
            " {}{} {}",
            absinthe_i18n::tr!("trustBanner.git_and_dependencies"),
            if rust { absinthe_i18n::tr!("trustBanner.and_rust_support_rust_analyzer") } else { "" },
            absinthe_i18n::tr!("trustBanner.wait_for_trust")
        );
        let lead = absinthe_i18n::tr!("trustBanner.this_project_can_run_code");
        let text = format!("{lead}{rest}");
        let muted_part = HighlightStyle { color: Some(muted), ..Default::default() };
        h_flex()
            .mx_3()
            .mt_2()
            .flex_wrap()
            .items_center()
            .gap_x_3()
            .gap_y_2()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(t.accent_2.opacity(0.45))
            .bg(t.accent_2_muted)
            .px(px(10.))
            .py_2()
            .text_size(px(12.))
            .line_height(px(18.))
            .child(icon(IconName::ShieldAlert, 16.).flex_shrink_0().text_color(t.accent_2))
            .child(div().min_w_0().flex_1().text_color(t.accent_2).child(StyledText::new(text).with_highlights([(lead.len()..lead.len() + rest.len(), muted_part)])))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(button("trust", absinthe_i18n::tr!("trustBanner.trust"), Variant::Primary, true, cx).on_click(trust(false)))
                    .children(self.project.parent().map(|parent| {
                        button("trust-parent", absinthe_i18n::tr!("trustBanner.trust_the_parent_folder"), Variant::Secondary, true, cx)
                            .tip(Side::Top, absinthe_i18n::tr!("trustBanner.all_projects_in", parent = parent), None::<&str>)
                            .on_click(trust(true))
                    }))
                    .child(button("stay", absinthe_i18n::tr!("trustBanner.stay_in_restricted_mode"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, _, cx| {
                        this.dismissed = true;
                        cx.notify();
                    }))),
            )
    }

    fn open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        windows::pick_and_open(self.project.shell().clone(), None, cx);
        let _ = window;
    }

    /// The palette (`openPalette`) on `tab`, its field holding `text`.
    pub fn open_palette(&mut self, tab: &'static str, text: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let group = group::focused(window, cx).filter(|g| g.active_panel().is_some_and(|p| p.focus_handle(cx).contains_focused(window, cx)));
        let active = group.as_ref().and_then(|g| g.active_panel().cloned());
        let file = active.as_ref().and_then(|p| p.view().downcast::<EditorPanel>().ok()).map(|e| e.read(cx).path().to_path_buf());
        // The file shown in the group last used, focused or not (the title row's field takes the focus): « @ »'s own symbols.
        let shown = group::focused(window, cx).and_then(|g| g.active_panel().cloned()).and_then(|p| p.view().downcast::<EditorPanel>().ok()).map(|e| e.read(cx).path().to_path_buf());
        let profile = self.profile.read(cx).clone().unwrap_or_default();
        let ctx = crate::commands::Ctx {
            editor: file.is_some(),
            file,
            has_tab: active.is_some(),
            several_tabs: group.as_ref().is_some_and(|g| g.panels().len() > 1),
            restricted: self.restricted,
            cargo: profile.package_managers.iter().any(|m| matches!(m.kind, absinthe_project::detect::PmKind::Cargo)),
            repo: self.git.is_some(),
            staged: self.git.as_ref().is_some_and(|g| g.entries.iter().any(|e| !matches!(e.index, absinthe_git::status::Change::None | absinthe_git::status::Change::Untracked))),
            chosen_task: self.chosen_script(cx).is_some(),
            errors: self.counts.0 > 0,
            servers: !self.project.servers().is_empty(),
            session: self.debug.read(cx).current().is_some(),
            stopped: self.debug.read(cx).stopped(),
            agent_session: self.agents.read(cx).shown().map(|s| (crate::agents::can_stop(s), crate::agents::can_resume(s))),
            agents: self.agents.read(cx).specs.iter().map(|s| (s.id.clone(), s.name.clone())).collect(),
            plugins: self.project.shell().plugins_merged(Some(&self.project.root)),
        };
        let open_files: Vec<PathBuf> = self.editors.borrow().iter().filter(|(_, (id, _))| self.area.read(cx).panel(*id).is_some()).map(|(p, _)| p.clone()).collect();
        let opening = crate::palette::Opening {
            workbench: cx.weak_entity(),
            project: self.project.clone(),
            shown: ctx.file.clone().or(shown),
            root: self.project.root.clone(),
            project_name: self.project.name.clone(),
            shell: self.project.shell().clone(),
            ctx,
            scripts: if self.restricted { Vec::new() } else { self.tasks(cx) },
            open_files,
            tab,
            text,
        };
        if self.palette.is_none() {
            self.palette_return = window.focused(cx);
        }
        let palette = cx.new(|cx| crate::palette::Palette::new(opening, window, cx));
        self._palette = Some(cx.subscribe_in(&palette, window, |this, _, _: &DismissEvent, window, cx| this.close_palette(window, cx)));
        self.palette = Some(palette);
        cx.notify();
    }

    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.take().is_none() {
            return;
        }
        self._palette = None;
        match self.palette_return.take() {
            Some(f) => window.focus(&f, cx),
            None => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    /// What a palette command does (`commands.rs`).
    /// « Ouvrir à côté »: the file, then its tab moved to a new group on the right (when it is not alone in its group).
    pub(crate) fn open_beside(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, None, true, window, cx);
    }

    /// Moves `path`'s tab to a new group on the right, when it is not alone in its group. A new tab joins the dock's
    /// tree when the area commits its edit: looked up after.
    fn split_beside(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::dock::PaneRef;
        cx.defer_in(window, move |w, window, cx| {
            let Some(editor) = w.editor_of(&path) else { return };
            let id = PanelId::from(editor.entity_id());
            let area = w.area.read(cx);
            let Some(tree) = area.layout(DockPlacement::Center) else { return };
            let Some(node) = tree.find_panel_node(id) else { return };
            let crowded = tree.find_node(node).is_some_and(|n| matches!(n.kind(), PaneRef::Tabs { panels, .. } if panels.len() > 1));
            if crowded {
                w.area.update(cx, |a, cx| split_tab(a, node, id, gpui_kit::component::Placement::Right, window, cx));
            }
        });
    }

    pub fn run_act(&mut self, act: crate::commands::Act, window: &mut Window, cx: &mut Context<Self>) {
        use crate::commands::Act;
        let group = group::focused(window, cx);
        let active = group.as_ref().and_then(|g| g.active_panel().cloned());
        let file = active.as_ref().and_then(|p| p.view().downcast::<EditorPanel>().ok()).map(|e| e.read(cx).path().to_path_buf());
        let ids: Vec<PanelId> = group.as_ref().map(|g| g.panels().iter().map(|p| p.panel_id(cx)).collect()).unwrap_or_default();
        let active_id = active.as_ref().map(|p| p.panel_id(cx));
        let close = |which: Vec<PanelId>, window: &mut Window, cx: &mut Context<Self>| {
            if let Some(g) = &group {
                gpui_kit::component::dock::close_tabs(g, which, window, cx);
            }
        };
        match act {
            Act::Palette(tab, text) => self.open_palette(tab, text, window, cx),
            Act::Save => {
                if let Some(p) = &active {
                    p.focus_handle(cx).dispatch_action(&crate::editor::Save, window, cx);
                }
            }
            Act::Lsp(what) => {
                if let Some(p) = &active {
                    use gpui_kit::component::input::{GoToDefinition, ToggleCodeActions};
                    let action: Box<dyn gpui_kit::Action> = match what {
                        "quickFix" => Box::new(ToggleCodeActions),
                        "rename" => Box::new(crate::editor::RenameSymbol),
                        "definition" => Box::new(GoToDefinition),
                        "references" => Box::new(crate::editor::FindReferences),
                        "completion" => Box::new(gpui_kit::component::input::ShowCompletions),
                        "signature" => Box::new(crate::editor::SignatureHelp),
                        _ => Box::new(crate::editor::FormatDocument),
                    };
                    let f = p.focus_handle(cx);
                    window.focus(&f, cx);
                    f.dispatch_action(action.as_ref(), window, cx);
                }
            }
            Act::ToggleComment => {
                if let Some(p) = &active {
                    p.focus_handle(cx).dispatch_action(&crate::editor::ToggleComment, window, cx);
                }
            }
            Act::Find => {
                if let Some(p) = &active {
                    p.focus_handle(cx).dispatch_action(&gpui_kit::component::input::Search, window, cx);
                }
            }
            Act::Reveal => match file {
                Some(f) => self.reveal_file(f, window, cx),
                None => self.show_explorer(window, cx),
            },
            Act::Explorer => self.show_explorer(window, cx),
            Act::Diagnostics => crate::settings::diagnostics::open(self.project.shell().clone(), window, cx),
            Act::Logs => crate::logs::open_folder(cx),
            Act::RevealOs => {
                if let Some(f) = file {
                    cx.reveal_path(&f);
                }
            }
            Act::CopyPath => {
                if let Some(f) = file {
                    cx.write_to_clipboard(ClipboardItem::new_string(f.display().to_string()));
                }
            }
            Act::CloseTab => close(active_id.into_iter().collect(), window, cx),
            Act::CloseOthers => close(ids.into_iter().filter(|i| Some(*i) != active_id).collect(), window, cx),
            Act::CloseAll => close(ids, window, cx),
            Act::SplitRight | Act::SplitBelow => {
                if let (Some(g), Some(id)) = (&group, active_id) {
                    let at = if act == Act::SplitRight { gpui_kit::component::Placement::Right } else { gpui_kit::component::Placement::Bottom };
                    let node = g.node();
                    self.area.update(cx, |a, cx| split_tab(a, node, id, at, window, cx));
                }
            }
            Act::OpenProject => self.open_folder(&OpenFolder, window, cx),
            Act::CloseProject => self.close_window(true, window, cx),
            Act::ResetLayout => self.reset_layout(window, cx),
            Act::Agents(what) => self.run_agents(what, window, cx),
            Act::Db(what) => self.run_db(what, window, cx),
            Act::Cargo(what) => self.run_cargo(what, window, cx),
            Act::Toolbar => self.toolbar_menu(None, None, window, cx),
            Act::Plugin(id) => self.run_plugin(id, window, cx),
            Act::PluginPanel(plugin, panel) => self.show_plugin_panel(plugin, panel, window, cx),
            Act::NewSession(i) => {
                if let Some(id) = self.agents.read(cx).specs.get(i).map(|s| s.id.clone()) {
                    crate::agents::start_session(&self.agents.clone(), id, None, |_, window, cx| crate::agents::show_conversation(window, cx), window, cx);
                }
            }
            Act::Home => windows::open_home(self.project.shell().clone(), cx),
            Act::NewWindow => self.new_window(cx),
            Act::NewTerminal => self.new_terminal(&NewTerminal, window, cx),
            Act::Search => self.show_search(&ShowSearch, window, cx),
            Act::Problems => self.show_problems(window, cx),
            Act::Output(entry) => self.show_output(entry.map(str::to_string), window, cx),
            Act::Git(what) => {
                let lease = self.project.shell().store.load_settings().git_force_with_lease;
                let op = match what {
                    "fetch" => Some(GitOp::Fetch { remote: None, prune: false }),
                    "pull" => Some(GitOp::Pull { remote: None, strategy: None }),
                    "push" => Some(GitOp::Push { remote: None, set_upstream: false, force_with_lease: lease }),
                    "stash" => Some(GitOp::StashPush { message: None, include_untracked: false, paths: Vec::new() }),
                    _ => None,
                };
                match op {
                    Some(op) => self.run_op(op, window, cx),
                    None => self.show_git(window, cx),
                }
            }
            Act::Settings(tab) => {
                self.show_settings(tab, window, cx);
                // « Rechercher les mises à jour » does it, not only its page.
                if tab == crate::settings::Tab::Updates {
                    drop(self.project.shell().update_check(true));
                }
            }
            Act::Deps => self.show_deps(window, cx),
            Act::Docker => self.show_docker(window, cx),
            Act::History => self.toggle_history(window, cx),
            Act::RunTask => self.run_task(None, window, cx),
            Act::Debug(what) => match what {
                "start" => self.debug_bug(window, cx),
                "run" => self.debug_or_continue(true, window, cx),
                "stop" => self.debug.read(cx).stop_current(),
                "pause" => self.debug.read(cx).pause(),
                "view" => self.show_debug(window, cx),
                "console" => self.show_debug_console(window, cx),
                "breakpoint" => {
                    if let Some(e) = file.as_ref().and_then(|f| self.editor_of(f)) {
                        let h = e.read(cx).focus_handle(cx);
                        window.focus(&h, cx);
                        h.dispatch_action(&crate::editor::ToggleBreakpoint, window, cx);
                    }
                }
                step => self.debug.read(cx).step(step),
            },
            Act::Trust => self.grant_trust(false, cx),
            Act::Untrust => self.revoke_trust(window, cx),
            Act::NextTab => self.cycle_tab(1, window, cx),
            Act::PrevTab => self.cycle_tab(-1, window, cx),
            Act::Help => crate::help::open(window, cx),
            Act::Detach => {
                if let (Some(g), Some(id)) = (&group, active_id) {
                    self.send_to_window(g, id, None, window, cx);
                }
            }
            // Workbench.tsx's `preview`: Markdown to the right, or slint-lsp's window (nothing in other tabs).
            Act::Preview => {
                if let Some(f) = file {
                    if crate::editor::is_slint(&f) {
                        if let Some(p) = &active {
                            p.focus_handle(cx).dispatch_action(&crate::editor::SlintPreview, window, cx);
                        }
                    } else {
                        self.open_preview(f, window, cx);
                    }
                }
            }
            Act::KeybindingsFile => crate::settings::keys::open_file(self.project.shell(), window, cx),
            Act::DepsCheck => {
                self.show_deps(window, cx);
                if let Some(panel) = self.deps_panel.borrow().as_ref().and_then(|(_, p)| p.upgrade()) {
                    // After the panel's own first listing (deferred in its `new`).
                    cx.defer(move |cx| panel.update(cx, |p, cx| p.check(cx)));
                }
            }
        }
    }

    /// `:N` of the palette: the active editor's line N.
    pub fn go_to_line(&mut self, line: u32, window: &mut Window, cx: &mut Context<Self>) {
        let editor = group::focused(window, cx).and_then(|g| g.active_panel().cloned()).and_then(|p| p.view().downcast::<EditorPanel>().ok());
        if let Some(e) = editor {
            e.update(cx, |e, cx| e.goto(line.saturating_sub(1), 0, window, cx));
        }
    }

    /// A file of the palette, opened (or shown) in the editor.
    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open(path, None, window, cx);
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
        // « Rechercher » is 300 px wide in jet-01 (the explorer 256): its side column widens, never narrows.
        self.area.update(cx, |a, cx| {
            if a.dock_size(DockPlacement::Left).is_some_and(|w| w < px(298.)) {
                a.set_dock_size(DockPlacement::Left, px(298.), window, cx);
            }
        });
    }

    /// « Réglages », on `tab` (`askSettingsTab`).
    pub(super) fn show_settings(&mut self, tab: crate::settings::Tab, window: &mut Window, cx: &mut Context<Self>) -> Entity<crate::settings::SettingsTabs> {
        let (shell, root) = (self.project.shell().clone(), self.project.root.clone());
        crate::settings::SettingsDialog::open(shell, tab, Some(root), window, cx)
    }

    /// The project's debugging asks: a stopped frame's file opens here (in the window that started the session, else
    /// the active one); a session this window started failed.
    fn on_debug(&mut self, ev: &crate::debug::DebugEvent, window: &mut Window, cx: &mut Context<Self>) {
        use crate::debug::DebugEvent;
        let mine = |w: &Option<AnyWindowHandle>, window: &Window| w.map_or(window.is_window_active(), |w| w == window.window_handle());
        match ev {
            DebugEvent::Reveal { path, line, window: w } if mine(w, window) => self.open(path.clone(), Some((line.saturating_sub(1), 0)), window, cx),
            DebugEvent::Failed { error, window: w } if w.is_some_and(|w| w == window.window_handle()) => crate::ui::dialog::fail(error, window, cx),
            _ => {}
        }
    }

    /// Shows « Débogage » (the one already open, or a new one in the side column).
    pub(crate) fn show_debug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.debug_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let panel = cx.new(|cx| crate::debug::DebugPanel::new(self.debug.clone(), cx));
        *self.debug_panel.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Left, None, window, cx);
    }

    pub(super) fn debug_shown(&self, cx: &App) -> bool {
        self.debug_panel.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    pub(super) fn toggle_debug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.debug_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_debug(window, cx),
        }
    }

    /// Shows « Console de débogage » (at the bottom, with the terminals).
    pub(crate) fn show_debug_console(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.debug_console.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let panel = cx.new(|cx| crate::debug::DebugConsole::new(self.debug.clone(), window, cx));
        *self.debug_console.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx);
    }

    /// The launch configuration the debugger starts: the chosen one, or the one the chosen task links to (`debug` of
    /// `run.toml`).
    pub(super) fn debug_name(&self, cx: &App) -> Option<String> {
        if let Some(name) = self.chosen_launch(cx) {
            return Some(name);
        }
        let task = self.chosen_script(cx)?;
        self.runs.iter().find(|r| format!("run:{}", r.name) == task.id).and_then(|r| r.debug.clone())
    }

    /// The chosen `.absinthe/launch.toml` configuration (`launch:<name>`), or the first one when there is no task.
    pub(super) fn chosen_launch(&self, cx: &App) -> Option<String> {
        let configs = &self.debug.read(cx).launch.configurations;
        let named = |n: &str| configs.iter().any(|c| c.name == n);
        match self.chosen.as_deref().and_then(|c| c.strip_prefix("launch:")) {
            Some(n) if named(n) => Some(n.to_string()),
            _ if self.tasks(cx).is_empty() => configs.first().map(|c| c.name.clone()),
            _ => None,
        }
    }

    /// `F5` (`debugOrContinue`): continues a stopped program; else starts the chosen configuration (or the open Node script's).
    pub(crate) fn debug_or_continue(&mut self, no_debug: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::dialog::{self, Confirm};
        let v = self.debug.read(cx);
        if !no_debug && v.stopped() {
            return v.step("continue");
        }
        if !v.sessions.is_empty() {
            return;
        }
        // Restricted mode: a session started before goes on (above), no new one.
        if self.restricted {
            return dialog::fail(absinthe_core::trust::restricted_reason(), window, cx);
        }
        if let Some(name) = self.debug_name(cx).or_else(|| self.debug.read(cx).chosen.clone().filter(|_| self.tasks(cx).is_empty())) {
            self.show_debug_panels(window, cx);
            return crate::debug::DebugView::start(&self.debug, name, no_debug, window, cx);
        }
        if let Some(script) = self.active_node_script(window, cx) {
            return self.debug_file(script, no_debug, window, cx);
        }
        let error = self.debug.read(cx).launch.error.clone();
        let c = Confirm { title: absinthe_i18n::tr!("debugToolbar.no_debug_configuration").into(), body: Some(error.unwrap_or_else(|| absinthe_i18n::tr!("debugToolbar.open_a_node_script_js").into())), confirm_label: absinthe_i18n::tr!("debugToolbar.close").into(), primary: true, ..Default::default() };
        drop(dialog::confirm(c, window, cx));
    }

    /// `show` of DebugToolbar.tsx: the console, then « Débogage », as a session starts.
    fn show_debug_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_debug_console(window, cx);
        self.show_debug(window, cx);
    }

    /// The insect (`bug`): debugs the chosen launch configuration, or the task's; a task without one says how to make one.
    pub(super) fn debug_bug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::dialog::{self, Answer, Confirm};
        let task = self.chosen_script(cx);
        if !self.debug.read(cx).sessions.is_empty() || task.is_none() || self.debug_name(cx).is_some() {
            return self.debug_or_continue(false, window, cx);
        }
        let display = task.map(|t| t.label).unwrap_or_default();
        let c = Confirm { title: absinthe_i18n::tr!("debugToolbar.no_linked_debug_configuration").into(), body: Some(absinthe_i18n::tr!("debugToolbar.names_no_configuration_of_absinthe", display = display.as_str())), confirm_label: absinthe_i18n::tr!("debugToolbar.create_a_debug_configuration").into(), primary: true, ..Default::default() };
        let asked = dialog::confirm(c, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if asked.await == Ok(Answer::Yes) {
                this.update_in(cx, |w, window, cx| w.create_debug(window, cx)).ok();
            }
        })
        .detach();
    }

    /// The active editor's file when js-debug runs it with Node (`nodeScript`).
    pub(super) fn active_node_script(&self, window: &Window, cx: &App) -> Option<PathBuf> {
        let active = group::focused(window, cx).and_then(|g| g.active_panel().cloned());
        let path = active.and_then(|p| p.view().downcast::<EditorPanel>().ok()).map(|e| e.read(cx).path().to_path_buf())?;
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        ["js", "mjs", "cjs", "ts", "mts", "cts"].contains(&ext.as_str()).then_some(path)
    }

    /// « Créer une configuration de débogage » : the open Node script's, else `.absinthe/launch.toml` to write by hand.
    pub(super) fn create_debug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_node_script(window, cx) {
            Some(script) => self.debug_file(script, false, window, cx),
            None => self.edit_absinthe_file("launch.toml", window, cx),
        }
    }

    /// « Déboguer <fichier> »: the script's configuration, written to `.absinthe/launch.toml` once the user saw it, then started.
    pub(super) fn debug_file(&mut self, path: PathBuf, no_debug: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::dialog::{self, Answer, Confirm};
        if self.restricted {
            return dialog::fail(absinthe_core::trust::restricted_reason(), window, cx);
        }
        let (proposing, project, view) = (self.project.debug_propose(&path), self.project.clone(), self.debug.clone());
        cx.spawn_in(window, async move |this, cx| {
            let p = match proposing.await {
                Ok(p) => p,
                Err(e) => {
                    cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
                    return;
                }
            };
            if !p.exists {
                let Ok(asked) = cx.update(|window, cx| {
                    use absinthe_i18n::tr;
                    let c = Confirm {
                        title: if p.creates { tr!("debugToolbar.create_absinthe_launch_toml") } else { tr!("debugToolbar.add_this_configuration_to_absinthe") }.into(),
                        body: Some(if p.creates { tr!("debugToolbar.this_file_will_be_created") } else { tr!("debugToolbar.these_lines_will_be_added") }.into()),
                        code: Some(p.text.clone()),
                        confirm_label: if no_debug { tr!("debugToolbar.write_and_run") } else { tr!("debugToolbar.write_and_debug") }.into(),
                        primary: true,
                        ..Default::default()
                    };
                    dialog::confirm(c, window, cx)
                }) else { return };
                if asked.await != Ok(Answer::Yes) {
                    return;
                }
                if let Err(e) = project.add_launch(p.config.clone()).await {
                    cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
                    return;
                }
                view.update(cx, |v, cx| v.refresh(cx));
            }
            this.update_in(cx, |w, window, cx| {
                w.show_debug_panels(window, cx);
                crate::debug::DebugView::start(&w.debug, p.config.name.clone(), no_debug, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows « Dépendances » (the one already open, or a new one in the left dock).
    fn show_deps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.deps_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let wb = cx.weak_entity();
        let panel = cx.new(|cx| deps_panel::DepsPanel::new(wb, window, cx));
        *self.deps_panel.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        // 360 px (its columns need it): the side column widens, never narrows.
        add(&self.area, panel, DockPlacement::Left, Some(px(360.)), window, cx);
        self.area.update(cx, |a, cx| {
            if a.dock_size(DockPlacement::Left).is_some_and(|w| w < px(358.)) {
                a.set_dock_size(DockPlacement::Left, px(358.), window, cx);
            }
        });
    }

    fn deps_shown(&self, cx: &App) -> bool {
        self.deps_panel.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    fn toggle_deps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.deps_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_deps(window, cx),
        }
    }

    /// Shows « Docker » (the one already open, or a new one in the right dock, 360 px).
    fn show_docker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.docker_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let wb = cx.weak_entity();
        let panel = cx.new(|cx| docker_panel::DockerPanel::new(wb, window, cx));
        *self.docker_panel.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Right, Some(px(360.)), window, cx);
    }

    fn docker_shown(&self, cx: &App) -> bool {
        self.docker_panel.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    fn toggle_docker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.docker_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_docker(window, cx),
        }
    }

    /// « Historique » (`Ctrl+Maj+H`): the right column; `path` shows that file's history (« Historique du fichier »).
    pub(crate) fn show_history(&mut self, path: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.history_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, panel)) = shown {
            if let Some(panel) = panel.upgrade() {
                panel.update(cx, |p, cx| p.set_path(path, cx));
            }
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let wb = cx.weak_entity();
        let panel = cx.new(|cx| history_panel::HistoryPanel::new(wb, path, window, cx));
        *self.history_panel.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Right, Some(px(360.)), window, cx);
    }

    pub(crate) fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.history_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_history(None, window, cx),
        }
    }

    /// The home's script buttons: the window has just opened, its tasks may not be read yet.
    pub(crate) fn run_task_when_read(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile.read(cx).is_some() {
            return self.run_task(Some(id), window, cx);
        }
        let mut id = Some(id);
        cx.observe_in(&self.profile.clone(), window, move |w, profile, window, cx| {
            if profile.read(cx).is_some()
                && let Some(id) = id.take()
            {
                w.run_task(Some(id), window, cx);
            }
        })
        .detach();
    }

    /// ▶ (`Maj+F10`, the palette): the task `id`, else the chosen one, in a new terminal at the bottom. Already running:
    /// asks to restart it. Restricted mode: the reason, not a run.
    pub(crate) fn run_task(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::dialog::{self, Answer, Confirm};
        if self.restricted {
            return dialog::fail(absinthe_core::trust::restricted_reason(), window, cx);
        }
        let Some(profile) = self.profile.read(cx).clone() else { return };
        let Some(script) = id.and_then(|id| self.tasks(cx).into_iter().find(|s| s.id == id)).or_else(|| self.chosen_script(cx)) else { return };
        let asked = self.project.task_running(&script.id).map(|_| {
            let c = Confirm { title: absinthe_i18n::tr!("runWidget.is_already_running", display = script.label.as_str()), body: Some(absinthe_i18n::tr!("runWidget.stop_it_and_run_it").into()), confirm_label: absinthe_i18n::tr!("runWidget.rerun").into(), primary: true, ..Default::default() };
            dialog::confirm(c, window, cx)
        });
        let (project, wb, id) = (self.project.clone(), cx.weak_entity(), script.id.clone());
        window
            .spawn(cx, async move |cx| {
                if let Some(asked) = asked
                    && asked.await != Ok(Answer::Yes) {
                        return;
                    }
                let started = match project.run_task(profile.clone(), id.clone()).await {
                    // `approve`: what the configuration runs, before it runs.
                    Ok(Started::Approve { hash, command }) => {
                        let Ok(asked) = cx.update(|window, cx| {
                            use absinthe_i18n::tr;
                            let lines = chrome::command_lines(&command.command, &command.cwd.display().to_string(), &command.env);
                            let c = Confirm { title: tr!("runWidget.allow_to_run", name = command.name.as_str()), body: Some(tr!("runWidget.this_configuration_of_absinthe_run").into()), code: Some(lines), note: Some(tr!("runWidget.it_will_be_asked_again").into()), confirm_label: tr!("runWidget.allow_and_run").into(), primary: true, ..Default::default() };
                            dialog::confirm(c, window, cx)
                        }) else { return };
                        if asked.await != Ok(Answer::Yes) {
                            return;
                        }
                        let again = match project.approve_run(&hash) {
                            Ok(()) => project.run_task(profile, id.clone()).await,
                            Err(e) => Err(e),
                        };
                        if let Ok(Started::Approve { .. }) = again {
                            // The file changed between the question and the answer: what was allowed is not what it runs now.
                            let display = script.label.clone();
                            cx.update(|window, cx| {
                                use absinthe_i18n::tr;
                                let c = Confirm { title: tr!("runWidget.has_changed", display = display.as_str()), body: Some(tr!("runWidget.the_configuration_was_changed_during").into()), confirm_label: tr!("runWidget.close").into(), primary: true, ..Default::default() };
                                drop(dialog::confirm(c, window, cx));
                            })
                            .ok();
                            return;
                        }
                        again
                    }
                    other => other,
                };
                wb.update_in(cx, |w, window, cx| match started {
                    Ok(Started::Approve { .. }) => {}
                    Ok(Started::Term(term, name)) => {
                        let panel = TerminalPanel::open_task(&w.project, term, name, cx);
                        w.task_tabs.insert(id.clone(), PanelId::from(panel.entity_id()));
                        add(&w.area, panel, DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx);
                        w.started.retain(|t| t != &id);
                        w.started.push(id.clone());
                        w.watch_task(id, cx);
                    }
                    Err(e) => dialog::fail(e, window, cx),
                })
                .ok();
            })
            .detach();
    }

    /// Redraws the run island and the status bar when the task prints its address and when it ends (its dot, ■).
    fn watch_task(&mut self, id: String, cx: &mut Context<Self>) {
        cx.notify();
        let mut url = None;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let Ok((running, now)) = this.update(cx, |w, _| (w.project.task_running(&id).is_some(), w.project.task_url(&id))) else { return };
            if !running || now != url {
                url = now;
                this.update(cx, |_, cx| cx.notify()).ok();
            }
            if !running {
                return;
            }
        })
        .detach();
    }

    /// « Afficher le terminal » of a task started from this window: its tab, if still here.
    pub(super) fn show_task_terminal(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.task_tabs.get(id).copied().filter(|p| self.area.read(cx).panel(*p).is_some()) {
            Some(tab) => self.area.update(cx, |a, cx| a.select_panel(tab, window, cx)),
            None => crate::ui::dialog::fail(absinthe_i18n::tr!("taskStatus.this_task_s_terminal_is"), window, cx),
        }
    }

    /// What ■ stops (`stopTarget`): the chosen task when it runs, else the last one started that still runs.
    pub(super) fn stop_target(&self, cx: &App) -> Option<String> {
        let chosen = self.chosen_script(cx).map(|s| s.id).filter(|id| self.project.task_running(id).is_some());
        chosen.or_else(|| self.started.iter().rev().find(|id| self.project.task_running(id).is_some()).cloned())
    }

    /// `Ctrl+Tab` / `Ctrl+Maj+Tab`: the next (or previous) tab of the active group, round.
    fn cycle_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = group::focused(window, cx) else { return };
        let n = g.panels().len() as isize;
        if n < 2 {
            return;
        }
        let ix = (g.active_ix() as isize + step).rem_euclid(n) as usize;
        let id = g.panels()[ix].panel_id(cx);
        self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        if let Some(p) = g.panels().get(ix) {
            p.focus_handle(cx).focus(window, cx);
        }
    }

    /// ■ (`Ctrl+F2`).
    pub(super) fn stop_task(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.stop_target(cx) {
            self.project.stop_task(&id);
        }
    }

    /// The text of `path` as its open editor has it, when one is open in this window.
    pub(crate) fn editor_text(&self, path: &Path, cx: &App) -> Option<String> {
        self.editor_of(path).map(|e| e.read(cx).text(cx))
    }

    /// The editor open on `path` in this window.
    pub(crate) fn editor_of(&self, path: &Path) -> Option<Entity<EditorPanel>> {
        self.editors.borrow().get(path).and_then(|(_, e)| e.upgrade())
    }

    /// « Ouvrir le diff » (`openDiff`): `left` ↔ `right` in the centre; the same comparison already open is shown.
    pub(crate) fn open_diff(&mut self, left: diff_panel::DiffSide, right: diff_panel::DiffSide, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.area.read(cx);
        self.diffs.borrow_mut().retain(|(id, p)| p.upgrade().is_some() && area.panel(*id).is_some());
        let open = self.diffs.borrow().iter().find(|(_, p)| p.upgrade().is_some_and(|p| p.read(cx).sides() == (&left, &right))).map(|(id, _)| *id);
        if let Some(id) = open {
            return self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
        let wb = cx.weak_entity();
        let panel = cx.new(|cx| diff_panel::DiffPanel::new(wb, left, right, window, cx));
        self.diffs.borrow_mut().push((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Center, None, window, cx);
    }

    /// « Installer… » a recommended tool (`DetectedProject`): asked, then typed in a new terminal of the project, in view.
    /// Refused in restricted mode (`cargo install` follows the project's configuration).
    pub(crate) fn install_tool(&mut self, label: &str, line: String, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::dialog::{self, Answer, Confirm};
        if self.restricted {
            return dialog::fail(absinthe_core::trust::restricted_reason(), window, cx);
        }
        let c = Confirm {
            title: absinthe_i18n::tr!("detectedProject.install", label = label),
            body: Some(absinthe_i18n::tr!("detectedProject.this_command_will_be_typed").into()),
            code: Some(line.clone()),
            note: Some(absinthe_i18n::tr!("detectedProject.it_installs_the_tool_on").into()),
            confirm_label: absinthe_i18n::tr!("detectedProject.install_2").into(),
            primary: true,
            ..Default::default()
        };
        let (asked, root) = (dialog::confirm(c, window, cx), self.project.root.clone());
        cx.spawn_in(window, async move |this, cx| {
            if asked.await == Ok(Answer::Yes) {
                this.update_in(cx, |w, window, cx| w.typed_terminal(&root, line, window, cx)).ok();
            }
        })
        .detach();
    }

    /// A picture or a video (`media`) in the centre; the same file already open is shown.
    // shortcut: « Ouvrir à côté » opens a picture as a tab of the current group; `split_beside` follows editors only.
    fn open_media(&mut self, path: PathBuf, kind: crate::media::Kind, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.area.read(cx);
        self.media.borrow_mut().retain(|(id, p)| p.upgrade().is_some() && area.panel(*id).is_some());
        let open = self.media.borrow().iter().find(|(_, p)| p.upgrade().is_some_and(|p| p.read(cx).path() == path)).map(|(id, _)| *id);
        match open {
            Some(id) => self.area.update(cx, |a, cx| a.select_panel(id, window, cx)),
            None => {
                let wb = cx.weak_entity();
                let panel = cx.new(|cx| crate::media::MediaPanel::new(path.clone(), kind, wb, cx));
                self.media.borrow_mut().push((PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&self.area, panel, DockPlacement::Center, None, window, cx);
            }
        }
    }

    /// `path` (absolute) from the repository root, `/`-separated, when it lies in the repository.
    pub(crate) fn repo_path(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(self.git_root.as_ref()?).ok()?;
        Some(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
    }

    /// A new terminal in `cwd` where `line` is typed (the dependency managers' commands), shown at the bottom.
    pub(crate) fn typed_terminal(&mut self, cwd: &Path, line: String, window: &mut Window, cx: &mut Context<Self>) {
        self.typed_terminal_told(cwd, line, None, window, cx);
    }

    /// `typed` gets the terminal's id once the line is typed.
    fn typed_terminal_told(&mut self, cwd: &Path, line: String, typed: Option<std::sync::mpsc::SyncSender<absinthe_core::ids::TermId>>, window: &mut Window, cx: &mut Context<Self>) {
        match TerminalPanel::open_typed(&self.project, cwd, line, typed, cx) {
            Ok(panel) => add(&self.area, panel, DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx),
            Err(e) => crate::ui::dialog::fail(e, window, cx),
        }
    }

    /// Shows « Git » (the one already open, or a new one in the left dock, 300 px as in jet-01).
    fn show_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.git_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let wb = cx.weak_entity();
        let panel = cx.new(|cx| git_panel::GitPanel::new(wb, window, cx));
        *self.git_panel.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Left, Some(px(300.)), window, cx);
        // « Git » is 300 px wide in jet-01: its side column widens, never narrows.
        self.area.update(cx, |a, cx| {
            if a.dock_size(DockPlacement::Left).is_some_and(|w| w < px(298.)) {
                a.set_dock_size(DockPlacement::Left, px(298.), window, cx);
            }
        });
    }

    fn git_shown(&self, cx: &App) -> bool {
        self.git_panel.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    fn toggle_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.git_panel.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_git(window, cx),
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

    /// `revealFile`: the explorer shown, the file's folders opened, the file selected and scrolled to.
    pub(crate) fn reveal_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_explorer(window, cx);
        if let Some(e) = self.explorer.borrow().as_ref().and_then(|(_, e)| e.upgrade()) {
            e.update(cx, |e, cx| e.reveal(path, cx));
        }
    }

    /// The explorer is on screen (its group shows it): its activity bar button looks pressed.
    fn explorer_shown(&self, cx: &App) -> bool {
        self.explorer.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    fn search_shown(&self, cx: &App) -> bool {
        self.search.borrow().as_ref().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    /// Activity bar: shows the explorer, or closes it when it is already shown.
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

    /// The window's unsaved files (`confirmLoss`'s `dirty`).
    fn unsaved(&self, cx: &App) -> Vec<String> {
        let editors = self.editors.borrow();
        let mut names: Vec<String> = editors.values().filter_map(|(_, e)| e.upgrade()).filter(|e| e.read(cx).unsaved()).map(|e| e.read(cx).name().to_string()).collect();
        names.extend(self.diffs.borrow().iter().filter_map(|(_, d)| d.upgrade()?.read(cx).unsaved_name(cx)));
        names.sort();
        names
    }

    /// `unsaved`, each name after its project's when several are open (`close_check`).
    pub(crate) fn unsaved_in_project(&self, cx: &App) -> Vec<String> {
        let several = cx.try_global::<OpenWindows>().is_some_and(|w| w.0.values().filter(|w| w.iter().any(|w| w.upgrade().is_some())).count() > 1);
        let prefix = if several { format!("{} : ", self.project.name) } else { String::new() };
        self.unsaved(cx).into_iter().map(|name| format!("{prefix}{name}")).collect()
    }

    /// Closes the window (back to the home when `home`), asking first when files are unsaved (`confirmLoss`).
    // shortcut: the processes still running in the project's terminals are not named; the window's own
    // terminals are not listed here yet (each tab asks when closed).
    pub(super) fn close_window(&mut self, home: bool, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.unsaved(cx);
        let shell = self.project.shell().clone();
        // The project's agent sessions stop with its last window (`Watching`); those in a turn are named.
        let mut running = if windows_of(&self.project.root, cx) <= 1 { self.project.agents_running() } else { Vec::new() };
        // Its Cargo run ends with its last window too (`cargo::stop_project`).
        let cargo = if windows_of(&self.project.root, cx) <= 1 { self.project.cargo_running() } else { None };
        let cargo_stop = cargo.is_some().then(|| self.project.clone());
        running.extend(cargo);
        // Its temporary test databases go with the project's last window (`remove_temporary`).
        let last = (windows_of(&self.project.root, cx) <= 1).then(|| self.project.clone());
        let leave = move |window: &mut Window, cx: &mut App| {
            if let Some(p) = &last {
                p.db_remove_temporary();
            }
            if let Some(p) = &cargo_stop {
                p.cargo_stop();
            }
            if home {
                windows::open_home(shell.clone(), cx);
            }
            window.remove_window();
        };
        if dirty.is_empty() && running.is_empty() {
            return leave(window, cx);
        }
        let body = dirty.iter().map(|d| absinthe_i18n::tr!("openProject.not_saved", d = d.as_str()).to_string()).chain(running).collect::<Vec<_>>().join("\n");
        let c = crate::ui::dialog::Confirm { title: absinthe_i18n::tr!("openProject.close_the_project_anyway").into(), body: Some(body), confirm_label: absinthe_i18n::tr!("openProject.close_without_saving").into(), ..Default::default() };
        let asked = crate::ui::dialog::confirm(c, window, cx);
        let wb = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                if asked.await == Ok(crate::ui::dialog::Answer::Yes) {
                    wb.update(cx, |w, _| w.leaving = true).ok();
                    cx.update(|window, cx| leave(window, cx)).ok();
                }
            })
            .detach();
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

    /// The project's menu: open a project, recent projects, close.
    fn reset_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_layout_state();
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

    /// Shows « Sortie » (the one already open, or a new one at the bottom), on `entry` when given.
    pub(super) fn show_output(&mut self, entry: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.output.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(id, p)| Some((id, p.upgrade()?)));
        let panel = match shown {
            Some((id, panel)) => {
                self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
                panel
            }
            None => {
                let project = self.project.clone();
                let panel = cx.new(|cx| crate::output::OutputPanel::new(project, window, cx));
                *self.output.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&self.area, panel.clone(), DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx);
                panel
            }
        };
        if let Some(entry) = entry {
            panel.update(cx, |p, cx| p.select(entry, cx));
        }
    }

    /// Shows the problems list (the one already open, or a new one at the bottom).
    fn show_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = (*self.problems.borrow()).filter(|id| self.area.read(cx).panel(*id).is_some());
        if let Some(id) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let (project, open_file) = (self.project.clone(), self.open_file.clone());
        let panel = cx.new(|cx| ProblemsPanel::new(project, open_file, window, cx));
        *self.problems.borrow_mut() = Some(PanelId::from(panel.entity_id()));
        add(&self.area, panel, DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx);
    }

    pub(crate) fn open(&mut self, path: PathBuf, at: Option<(u32, u32)>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, at, false, window, cx);
    }

    /// `open`, `beside`: then moved to a group on the right (« Ouvrir à côté »).
    fn open_at(&mut self, path: PathBuf, at: Option<(u32, u32)>, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A closed tab leaves its entry: only a panel still in the dock is shown again.
        let shown = self.editors.borrow().get(&path).cloned().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, editor)) = shown {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            if let (Some(editor), Some((line, column))) = (editor.upgrade(), at) {
                editor.update(cx, |e, cx| e.goto(line, column, window, cx));
            }
            if beside {
                self.split_beside(path, window, cx);
            }
            return;
        }
        // A place to go to in an SVG (a search result, a problem) is in its text.
        if let Some(kind) = crate::media::kind(&path).filter(|_| at.is_none() || !crate::media::is_svg(&path)) {
            return self.open_media(path, kind, window, cx);
        }
        self.open_editor(path, at, beside, window, cx);
    }

    /// The SVG shown by `picture`, its tab replaced by an editor.
    pub(crate) fn open_as_text(&mut self, picture: WeakEntity<crate::media::MediaPanel>, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.editors.borrow().get(&path).map(|(id, _)| *id).filter(|id| self.area.read(cx).panel(*id).is_some());
        match shown {
            Some(id) => self.area.update(cx, |a, cx| a.select_panel(id, window, cx)),
            None => self.open_editor(path, None, false, window, cx),
        }
        self.close_panel(picture, window, cx);
    }

    fn open_editor(&mut self, path: PathBuf, at: Option<(u32, u32)>, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.project.open_doc(path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let snapshot = match opening.await {
                Some(Ok(snapshot)) => snapshot,
                Some(Err(e)) => {
                    this.update_in(cx, |this, window, cx| this.notify(inbox::Level::Error, absinthe_i18n::tr!("workbench.cannot_open_the_file"), e, window, cx)).ok();
                    return;
                }
                None => return,
            };
            this.update_in(cx, |this, window, cx| {
                let project = this.project.clone();
                let panel = cx.new(|cx| EditorPanel::new(project, &path, snapshot, window, cx));
                this.editors.borrow_mut().insert(path.clone(), (PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&this.area, panel.clone(), DockPlacement::Center, None, window, cx);
                this.plugin_event("document-opened", &path);
                if let Some((line, column)) = at {
                    panel.update(cx, |e, cx| e.goto(line, column, window, cx));
                }
                if beside {
                    this.split_beside(path, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::windows::remember_bounds(window, cx);
        self.plugin_watch(window, cx);
        let generation = self.project.shell().plugins_generation();
        if std::mem::replace(&mut self.stack_generation, generation) != generation {
            detect(&self.project, &self.profile, cx);
        }
        let bar = self.title_row(window, cx);
        v_flex()
            .key_context("Workbench")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::new_terminal))
            .on_action(|_: &crate::help::ShowHelp, window, cx| crate::help::open(window, cx))
            .on_action(cx.listener(|this, _: &Preview, window, cx| this.run_act(crate::commands::Act::Preview, window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.run_act(crate::commands::Act::CloseTab, window, cx)))
            .on_action(cx.listener(|this, _: &NewWindow, window, cx| this.run_act(crate::commands::Act::NewWindow, window, cx)))
            .on_action(cx.listener(|this, _: &ShowProblems, window, cx| this.run_act(crate::commands::Act::Problems, window, cx)))
            .on_action(cx.listener(|this, _: &ShowPlugins, window, cx| this.run_act(crate::commands::Act::Settings(crate::settings::Tab::Plugins), window, cx)))
            .on_action(cx.listener(Self::open_folder))
            .on_action(cx.listener(|this, _: &CommandPalette, window, cx| this.open_palette("all", "", window, cx)))
            .on_action(cx.listener(|this, _: &QuickOpen, window, cx| this.open_palette("files", "", window, cx)))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| this.open_palette("commands", "", window, cx)))
            .on_action(cx.listener(|this, _: &GoToLine, window, cx| this.open_palette("all", ":", window, cx)))
            .on_action(cx.listener(Self::show_search))
            .on_action(cx.listener(|this, _: &ShowExplorer, window, cx| this.show_explorer(window, cx)))
            .on_action(cx.listener(|this, _: &ShowSettings, window, cx| drop(this.show_settings(crate::settings::Tab::General, window, cx))))
            .on_action(cx.listener(|this, _: &ShowGit, window, cx| this.show_git(window, cx)))
            .on_action(cx.listener(|this, _: &ShowHistory, window, cx| this.toggle_history(window, cx)))
            .on_action(cx.listener(|this, _: &ShowDeps, window, cx| this.show_deps(window, cx)))
            .on_action(cx.listener(|this, _: &ShowDocker, window, cx| this.show_docker(window, cx)))
            .on_action(cx.listener(|this, _: &RunTask, window, cx| this.run_task(None, window, cx)))
            .on_action(cx.listener(|this, _: &StopTask, _, cx| this.stop_task(cx)))
            .on_action(cx.listener(|this, _: &DebugStart, window, cx| this.debug_bug(window, cx)))
            .on_action(cx.listener(|this, _: &DebugRun, window, cx| this.debug_or_continue(true, window, cx)))
            .on_action(cx.listener(|this, _: &DebugStop, _, cx| this.debug.read(cx).stop_current()))
            .on_action(cx.listener(|this, _: &DebugPause, _, cx| this.debug.read(cx).pause()))
            .on_action(cx.listener(|this, _: &StepOver, _, cx| this.debug.read(cx).step("next")))
            .on_action(cx.listener(|this, _: &StepInto, _, cx| this.debug.read(cx).step("stepIn")))
            .on_action(cx.listener(|this, _: &StepOut, _, cx| this.debug.read(cx).step("stepOut")))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.cycle_tab(1, window, cx)))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| this.cycle_tab(-1, window, cx)))
            .on_action(cx.listener(|this, _: &ShowAgents, window, cx| this.toggle_agents(window, cx)))
            .on_action(cx.listener(|this, _: &ShowDb, window, cx| this.toggle_db(window, cx)))
            .on_action(cx.listener(|this, _: &CargoBuild, window, cx| this.run_cargo("build", window, cx)))
            .on_action(cx.listener(|this, _: &AskAgent, window, cx| this.ask_agent(window, cx)))
            // A tab dragged out of the window leaves it.
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<DragPanel>, _, cx| this.dragged = Some(e.drag(cx).panel())))
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<LoneDrag>, _, cx| this.dragged = Some(e.drag(cx).0)))
            .capture_any_mouse_up(cx.listener(|this, e: &MouseUpEvent, window, cx| this.tear_out(e, window, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::tear_out))
            // The tool bar arranges while Shift is held.
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if this.plugin_key(e, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .size_full()
            // The design's line height: text without its own takes 1.5 em.
            .line_height(relative(1.5))
            .bg(cx.theme().title_bar)
            .child(bar)
            .children(self.crash_banner(cx))
            .children((self.restricted && !self.dismissed).then(|| self.banner(cx)))
            .child(h_flex().flex_1().min_h_0().items_stretch().gap_2().px_3().pt_2().child(self.activity_bar(window, cx)).child(div().flex_1().min_w_0().h_full().relative().child(self.area.clone()).children(self.empty_centre(cx))))
            .child(self.status_bar(window, cx))
            .relative()
            .children(self.plugin_notices(cx))
            .children(self.inbox_overlay(cx))
            .children(crate::palette::overlay(&self.palette))
            .children(crate::ui::menu::overlay(window, cx))
            .children(crate::ui::modal::overlay(window, cx))
            .children(crate::ui::dialog::overlay(window, cx))
    }
}

impl Workbench {
    /// Every tab of the centre closed: the ways in, over the dock's empty centre.
    fn empty_centre(&self, cx: &App) -> Option<Div> {
        let area = self.area.read(cx);
        if !area.is_empty(DockPlacement::Center, cx) {
            return None;
        }
        let side = |p| area.dock_size(p).filter(|_| area.is_dock_open(p)).unwrap_or_default();
        Some(div().absolute().top_0().left(side(DockPlacement::Left)).right(side(DockPlacement::Right)).bottom(side(DockPlacement::Bottom)).child(crate::welcome::empty(cx)))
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

/// Each window's workbench, for menus built outside it (the explorer's, a tab's).
#[derive(Default)]
pub struct Benches(pub HashMap<AnyWindowHandle, WeakEntity<Workbench>>);

impl Global for Benches {}

/// The workbench of `window` (an invalid handle in a window without one).
/// Detects the project's profile (« Projet détecté », the run menu), the newer detection replacing the shown one.
fn detect(project: &Project, profile: &Profile, cx: &mut App) {
    let (detecting, filling) = (project.detect(), profile.downgrade());
    cx.spawn(async move |cx| {
        if let Some(found) = detecting.await {
            filling
                .update(cx, |p, cx| {
                    *p = Some(found);
                    cx.notify();
                })
                .ok();
        }
    })
    .detach();
}

pub fn of_window(window: &Window, cx: &App) -> WeakEntity<Workbench> {
    cx.try_global::<Benches>().and_then(|b| b.0.get(&window.window_handle()).cloned()).unwrap_or_else(WeakEntity::new_invalid)
}

/// « Comparer avec… » (`useCompareWith().menu`) for the file `abs`: HEAD, a branch or a commit, another file, the
/// clipboard, against its working copy.
pub fn compare_menu(abs: PathBuf, window: &Window, cx: &App) -> crate::ui::menu::Entry {
    use crate::ui::menu::Entry;
    use absinthe_i18n::tr;
    use diff_panel::DiffSide;
    let wb = cx.try_global::<Benches>().and_then(|b| b.0.get(&window.window_handle()).cloned()).unwrap_or_else(WeakEntity::new_invalid);
    let in_repo = wb.upgrade().is_some_and(|w| w.read(cx).git.is_some() && w.read(cx).repo_path(&abs).is_some());
    let with = |f: fn(&mut Workbench, PathBuf, &mut Window, &mut Context<Workbench>)| {
        let (wb, abs) = (wb.clone(), abs.clone());
        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| f(w, abs.clone(), window, cx)))
    };
    Entry::submenu(
        tr!("compare.compare_with"),
        Some(IconName::GitCompareArrows),
        vec![
            Entry::item("HEAD", with(|w, abs, window, cx| {
                if let Some(path) = w.repo_path(&abs) {
                    w.open_diff(DiffSide::rev("HEAD", &path), DiffSide::Worktree { path: abs }, window, cx);
                }
            }))
            .icon(IconName::GitCommitHorizontal)
            .disabled(!in_repo),
            Entry::item(tr!("compare.a_branch_or_a_commit"), with(|w, abs, window, cx| {
                use crate::ui::picker::{pick, PickItem};
                let items = w.branches.iter().map(|b| PickItem::new(&b.name, &b.name, if b.head { Some(tr!("compare.current").into()) } else if b.remote.is_some() { Some(tr!("compare.remote").into()) } else { None })).collect();
                let typed: fn(&str) -> Option<PickItem> = |q| (q.len() >= 4 && q.len() <= 40 && q.chars().all(|c| c.is_ascii_hexdigit())).then(|| PickItem::new(q, format!("Commit {q}"), None));
                let chosen = pick(tr!("compare.branches").into(), tr!("compare.branch_or_a_commit_hash").into(), items, Some(typed), window, cx);
                cx.spawn_in(window, async move |w, cx| {
                    let Ok(Some(rev)) = chosen.await else { return };
                    w.update_in(cx, |w, window, cx| {
                        if let Some(path) = w.repo_path(&abs) {
                            w.open_diff(DiffSide::rev(&rev, &path), DiffSide::Worktree { path: abs }, window, cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }))
            .icon(IconName::GitBranch)
            .disabled(!in_repo),
            Entry::Separator,
            Entry::item(tr!("compare.a_file"), with(|_, abs, window, cx| {
                let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                cx.spawn_in(window, async move |w, cx| {
                    if let Ok(Ok(Some(mut paths))) = asked.await
                        && let Some(other) = paths.pop() {
                            w.update_in(cx, |w, window, cx| w.open_diff(DiffSide::File { path: other }, DiffSide::Worktree { path: abs }, window, cx)).ok();
                        }
                })
                .detach();
            }))
            .icon(IconName::FileText),
            Entry::item(tr!("compare.the_clipboard"), with(|w, abs, window, cx| {
                let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                w.open_diff(DiffSide::Text { label: tr!("compare.clipboard").into(), text }, DiffSide::Worktree { path: abs }, window, cx);
            }))
            .icon(IconName::Clipboard),
        ],
    )
}

/// « Historique du fichier » (`useCompareWith().history`): « Historique » on the commits of `abs`.
pub fn history_entry(abs: PathBuf, window: &Window, cx: &App) -> crate::ui::menu::Entry {
    let wb = cx.try_global::<Benches>().and_then(|b| b.0.get(&window.window_handle()).cloned()).unwrap_or_else(WeakEntity::new_invalid);
    let path = wb.upgrade().and_then(|w| w.read(cx).git.as_ref().and(w.read(cx).repo_path(&abs)));
    let enabled = path.is_some();
    crate::ui::menu::Entry::item(absinthe_i18n::tr!("compare.file_history"), move |window, cx| drop(wb.update(cx, |w, cx| w.show_history(path.clone(), window, cx)))).svg("brand/history.svg").disabled(!enabled)
}

/// « Comparer avec HEAD » of the editor's menu: the file at HEAD against its working copy.
pub fn compare_head_entry(abs: PathBuf, window: &Window, cx: &App) -> crate::ui::menu::Entry {
    let wb = of_window(window, cx);
    let path = wb.upgrade().and_then(|w| w.read(cx).git.as_ref().and(w.read(cx).repo_path(&abs)));
    let enabled = path.is_some();
    crate::ui::menu::Entry::item(absinthe_i18n::tr!("editorPanel.compare_with_head"), move |window, cx| {
        if let Some(path) = path.clone() {
            drop(wb.update(cx, |w, cx| w.open_diff(diff_panel::DiffSide::rev("HEAD", &path), diff_panel::DiffSide::Worktree { path: abs.clone() }, window, cx)));
        }
    })
    .icon(IconName::GitCompareArrows)
    .disabled(!enabled)
}

pub fn area_of(window: &Window, cx: &App) -> Option<Entity<DockArea>> {
    cx.try_global::<Areas>()?.0.get(&window.window_handle())?.upgrade()
}
