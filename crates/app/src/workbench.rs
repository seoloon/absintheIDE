//! The project window: the dock, with the explorer on the left and an editor per opened file in the middle.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::dock::{DockArea, DockPlacement, DockSkin, Panel, PanelHandle, PanelId};
use gpui_kit::*;

use crate::editor::EditorPanel;
use crate::terminal::TerminalPanel;
use crate::explorer::{Explorer, OpenFile};
use crate::shell::Project;
use crate::windows;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _, TitleBar};

/// Adds `panel` with its presentation (title, tab): `DockArea::add_panel` alone shows the panel's internal name.
fn add<P: Panel>(area: &Entity<DockArea>, panel: Entity<P>, at: DockPlacement, size: Option<Pixels>, window: &mut Window, cx: &mut App) {
    area.update(cx, |a, cx| a.add_panel_view(Arc::new(PanelHandle::new(panel)), at, size, window, cx));
}

actions!(workbench, [NewTerminal]);

pub fn bind_keys(cx: &mut App) {
    // Backquote needs AltGr on AZERTY: the second binding is the one that works on every layout.
    cx.bind_keys([KeyBinding::new("ctrl-`", NewTerminal, Some("Workbench")), KeyBinding::new("ctrl-shift-t", NewTerminal, Some("Workbench"))]);
}

pub struct Workbench {
    project: Project,
    area: Entity<DockArea>,
    /// The editor of each opened file: opening it again shows that one.
    editors: HashMap<PathBuf, PanelId>,
    /// Keeps the window's shortcuts working before anything inside it is clicked.
    focus: FocusHandle,
    _explorer: Subscription,
}

impl Workbench {
    pub fn new(project: Project, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let area = cx.new(|cx| DockArea::new("main", Some(1), window, cx).with_renderer(DockSkin::new(cx)));
        let explorer = cx.new(|cx| Explorer::new(project.clone(), cx));
        let sub = cx.subscribe_in(&explorer, window, |this: &mut Self, _, ev: &OpenFile, window, cx| this.open(ev.0.clone(), window, cx));
        add(&area, explorer, DockPlacement::Left, Some(px(260.)), window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { project, area, editors: HashMap::new(), focus, _explorer: sub }
    }

    fn new_terminal(&mut self, _: &NewTerminal, window: &mut Window, cx: &mut Context<Self>) {
        // A shell that cannot start has no place to be told yet: the notification area comes with the status bar.
        let project = self.project.clone();
        match TerminalPanel::open(&project, cx) {
            Ok(panel) => add(&self.area, panel, DockPlacement::Bottom, Some(px(280.)), window, cx),
            Err(e) => eprintln!("terminal: {e}"),
        }
    }

    fn open(&mut self, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // A closed tab leaves its entry: only a panel still in the dock is shown again.
        if let Some(id) = self.editors.get(&path).copied().filter(|id| self.area.read(cx).panel(*id).is_some()) {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
            return;
        }
        let opening = self.project.open_doc(path.clone());
        cx.spawn_in(window, async move |this, cx| {
            // A failure (binary file, unreadable) has no place to be shown yet: the notification area comes with the status bar.
            let Some(Ok(snapshot)) = opening.await else { return };
            this.update_in(cx, |this, window, cx| {
                let project = this.project.clone();
                let panel = cx.new(|cx| EditorPanel::new(project, &path, snapshot, window, cx));
                this.editors.insert(path.clone(), PanelId::from(panel.entity_id()));
                add(&this.area, panel, DockPlacement::Center, None, window, cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.project.shell().clone();
        let bar = TitleBar::new().child(h_flex().occlude().gap_3().items_center().child(self.project.name.clone()).child(Button::new("open-folder").ghost().small().label(absinthe_i18n::tr!("home.open_a_folder")).on_click(cx.listener(move |_, _, _, cx| windows::pick_and_open(shell.clone(), None, cx)))).child(Button::new("new-terminal").ghost().small().label(absinthe_i18n::tr!("activityBar.new_terminal")).on_click(cx.listener(|this, _, window, cx| this.new_terminal(&NewTerminal, window, cx)))));
        v_flex().key_context("Workbench").track_focus(&self.focus).on_action(cx.listener(Self::new_terminal)).size_full().bg(cx.theme().background).child(bar).child(div().flex_1().min_h_0().child(self.area.clone()))
    }
}
