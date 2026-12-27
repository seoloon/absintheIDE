//! « Détacher dans une nouvelle fenêtre » and « Envoyer vers la fenêtre… » (`detachPanel`): a tab leaves its
//! window for a new one of the project, or for another of its windows. The tab is rebuilt there from its saved state
//! (as a restored layout builds it): an editor finds its document in the core (unsaved text included), a terminal keeps
//! its shell.
use absinthe_core::ids::TermId;
use gpui_kit::component::dock::{group_of, DockPlacement, Panel, PanelBuildContext, PanelId, PanelRegistry, PanelState, TabGroupContext};
use gpui_kit::*;

use super::{Benches, Restoring, Workbench};
use crate::editor::EditorPanel;
use crate::terminal::TerminalPanel;

/// A tab on its way to another window.
pub struct Moved {
    state: PanelState,
    /// A terminal's shell (`TerminalPanel::release`) and name.
    term: Option<(TermId, Option<String>)>,
}

/// The shell the « terminal » builder takes instead of starting one, while a moved terminal is rebuilt.
#[derive(Default)]
pub(super) struct MovingTerm(pub Option<(TermId, Option<String>)>);

impl Global for MovingTerm {}

/// The project's other windows, with their place (« Fenêtre 2 »).
pub fn other_windows(window: &Window, cx: &App) -> Vec<(AnyWindowHandle, usize)> {
    let Some(wb) = super::of_window(window, cx).upgrade() else { return Vec::new() };
    others(&wb.read(cx).project.root, window.window_handle(), cx)
}

/// `other_windows` for the window's own workbench, which cannot be read while it is updated.
fn others(root: &std::path::Path, me: AnyWindowHandle, cx: &App) -> Vec<(AnyWindowHandle, usize)> {
    let Some(benches) = cx.try_global::<Benches>() else { return Vec::new() };
    let mut out: Vec<_> = benches
        .0
        .iter()
        .filter(|(h, _)| **h != me)
        .filter_map(|(h, w)| w.upgrade().filter(|w| w.read(cx).project.root.as_path() == root).map(|w| (*h, w.read(cx).window_place(cx).0)))
        .collect();
    out.sort_by_key(|(_, n)| *n);
    out
}

impl Workbench {
    /// A tab let go outside this window: to the project's window under the pointer, else to a new one.
    pub(super) fn tear_out(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.dragged.take() else { return };
        if Bounds::new(Point::default(), window.viewport_size()).contains(&e.position) {
            return;
        }
        let Some(group) = group_of(id, cx) else { return };
        if !group.panels().iter().any(|p| p.panel_id(cx) == id && p.closable(cx)) {
            return;
        }
        let on_screen = window.bounds().origin + e.position;
        let to = others(&self.project.root, window.window_handle(), cx).into_iter().map(|(h, _)| h).find(|h| h.update(cx, |_, w, _| w.bounds().contains(&on_screen)).unwrap_or(false));
        self.send_to_window(&group, id, to, window, cx);
    }

    /// Takes the tab `id` out of `group` and shows it in `to` (a window of this project), or in a new window.
    pub(crate) fn send_to_window(&mut self, group: &TabGroupContext, id: PanelId, to: Option<AnyWindowHandle>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = group.panels().iter().find(|p| p.panel_id(cx) == id).cloned() else { return };
        let view = panel.view();
        // The core document gets the editor's text now: the other window's editor reads it there.
        if let Ok(editor) = view.clone().downcast::<EditorPanel>() {
            editor.update(cx, |e, cx| e.sync_now(cx));
        }
        let term = view.downcast::<TerminalPanel>().ok().map(|t| t.update(cx, |t, _| t.release()));
        let moved = Moved { state: panel.dump(cx), term };
        // Not `group.close`: it refuses a region's last tab, which would then be in both windows.
        self.area.update(cx, |a, cx| a.remove_panel_id(id, window, cx));
        match to.and_then(|h| cx.try_global::<Benches>()?.0.get(&h).cloned().map(|w| (h, w))) {
            Some((handle, wb)) => {
                cx.defer(move |cx| {
                    handle
                        .update(cx, |_, window, cx| {
                            wb.update(cx, |w, cx| w.adopt(moved, window, cx)).ok();
                            window.activate_window();
                        })
                        .ok();
                });
            }
            None => crate::windows::open_moved(self.project.shell(), self.project.root.clone(), moved, cx),
        }
    }

    /// `panel` (one this window holds) to a new window of the project.
    pub(crate) fn detach_view<P: Panel>(&mut self, panel: Entity<P>, window: &mut Window, cx: &mut Context<Self>) {
        let moved = Moved { state: panel.read(cx).dump(cx), term: None };
        self.area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
        crate::windows::open_moved(self.project.shell(), self.project.root.clone(), moved, cx);
    }

    /// Builds a moved tab in this window's centre, as its saved layout would.
    pub(crate) fn adopt(&mut self, moved: Moved, window: &mut Window, cx: &mut Context<Self>) {
        // The builders read this window's slots, whichever window was made last.
        cx.set_global(Restoring {
            project: self.project.clone(),
            open_file: self.open_file.clone(),
            editors: self.editors.clone(),
            search: self.search.clone(),
            problems: self.problems.clone(),
            explorer: self.explorer.clone(),
            output: self.output.clone(),
            git: self.git_panel.clone(),
            deps: self.deps_panel.clone(),
            docker: self.docker_panel.clone(),
            history: self.history_panel.clone(),
            debug: self.debug_panel.clone(),
            console: self.debug_console.clone(),
            diffs: self.diffs.clone(),
            media: self.media.clone(),
            workbench: cx.weak_entity(),
            profile: self.profile.clone(),
        });
        cx.set_global(MovingTerm(moved.term));
        let state = moved.state;
        let built = PanelRegistry::build_panel(&state.panel_name, PanelBuildContext::new(self.area.downgrade(), &state, &state.info), window, cx);
        cx.set_global(MovingTerm(None));
        if let Some(panel) = built {
            self.area.update(cx, |a, cx| a.add_panel_view(panel, DockPlacement::Center, None, window, cx));
        }
    }
}
