//! Open projects (workspaces), their windows, and what closing a window means.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::document::Documents;
use crate::geometry::pick_fallback;
use crate::ids::{PanelId, WindowId, WorkspaceId};
use crate::registry::Registry;

pub struct Workspace {
    pub id: WorkspaceId,
    pub root: PathBuf,
    pub name: String,
    pub registry: Registry,
    /// Open documents of this project, shared by all its windows.
    pub docs: Documents,
    /// Where the project's files and processes are (this machine for now).
    pub host: std::sync::Arc<crate::host::ProjectHost>,
}

#[derive(Debug, PartialEq)]
pub enum CloseOutcome {
    /// Another window of the same project stays open: the panels go there.
    MovePanelsTo(WindowId),
    /// Last window of the project: closing it closes the project.
    CloseWorkspace(WorkspaceId),
    /// A window without a project (home).
    CloseWindowOnly,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Platform {
    Windows,
    MacOs,
    Other,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Other
        }
    }
}

/// macOS apps stay alive with no window; elsewhere closing the last window quits.
pub fn quits_when_no_window(platform: Platform) -> bool {
    platform != Platform::MacOs
}

#[derive(Default)]
pub struct App {
    workspaces: BTreeMap<WorkspaceId, Workspace>,
    window_ws: HashMap<WindowId, Option<WorkspaceId>>,
    /// Most recently focused first.
    focus: Vec<WindowId>,
    next_ws: u64,
    next_window: u64,
    next_panel: u64,
    /// Per-process nonce in panel ids, so ids restored from a saved layout never collide with new ones.
    nonce: u32,
}

impl App {
    pub fn new() -> Self {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ d.as_secs() as u32).unwrap_or(0);
        Self { nonce, ..Self::default() }
    }

    pub fn new_window_id(&mut self) -> WindowId {
        self.next_window += 1;
        WindowId(format!("w{}", self.next_window))
    }

    pub fn new_panel_id(&mut self) -> PanelId {
        self.next_panel += 1;
        PanelId(format!("p{:x}-{}", self.nonce, self.next_panel))
    }

    pub fn register_window(&mut self, w: WindowId, ws: Option<WorkspaceId>) {
        self.window_ws.insert(w, ws);
    }

    pub fn forget_window(&mut self, w: &WindowId) {
        self.window_ws.remove(w);
        self.focus.retain(|f| f != w);
    }

    pub fn focus(&mut self, w: &WindowId) {
        self.focus.retain(|f| f != w);
        self.focus.insert(0, w.clone());
    }

    /// Where to ask the user about the whole app: the most recently focused window showing a project.
    pub fn last_focused_project_window(&self) -> Option<WindowId> {
        let focused = self.focus.iter().find(|w| self.workspace_of(w).is_some()).cloned();
        focused.or_else(|| self.windows().into_iter().find(|w| self.workspace_of(w).is_some()))
    }

    pub fn windows(&self) -> Vec<WindowId> {
        let mut v: Vec<WindowId> = self.window_ws.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn windows_of(&self, ws: WorkspaceId) -> Vec<WindowId> {
        let mut v: Vec<WindowId> = self.window_ws.iter().filter(|(_, s)| **s == Some(ws)).map(|(w, _)| w.clone()).collect();
        v.sort();
        v
    }

    /// Opens a project, or returns the already-open one with the same root.
    pub fn open_workspace(&mut self, root: PathBuf) -> WorkspaceId {
        if let Some(id) = self.workspace_by_root(&root) {
            return id;
        }
        self.next_ws += 1;
        let id = WorkspaceId(self.next_ws);
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.display().to_string());
        self.workspaces.insert(id, Workspace { id, root, name, registry: Registry::default(), docs: Documents::default(), host: crate::host::ProjectHost::local() });
        id
    }

    pub fn workspace_of(&self, w: &WindowId) -> Option<WorkspaceId> {
        self.window_ws.get(w).copied().flatten()
    }

    pub fn workspace_by_root(&self, root: &Path) -> Option<WorkspaceId> {
        self.workspaces.values().find(|ws| ws.root == root).map(|ws| ws.id)
    }

    pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.get(&id)
    }

    pub fn workspace_mut(&mut self, id: WorkspaceId) -> Option<&mut Workspace> {
        self.workspaces.get_mut(&id)
    }

    pub fn registries_mut(&mut self) -> impl Iterator<Item = &mut Registry> {
        self.workspaces.values_mut().map(|w| &mut w.registry)
    }

    pub fn workspaces(&self) -> impl Iterator<Item = &Workspace> {
        self.workspaces.values()
    }

    pub fn close_workspace(&mut self, id: WorkspaceId) -> Option<Workspace> {
        self.workspaces.remove(&id)
    }

    pub fn on_window_close(&self, w: &WindowId) -> CloseOutcome {
        let Some(ws) = self.workspace_of(w) else { return CloseOutcome::CloseWindowOnly };
        match pick_fallback(&self.focus, &self.windows_of(ws), w) {
            Some(to) => CloseOutcome::MovePanelsTo(to),
            None => CloseOutcome::CloseWorkspace(ws),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> WindowId {
        s.into()
    }

    #[test]
    fn opening_same_root_twice_returns_same_workspace() {
        let mut app = App::new();
        let a = app.open_workspace(PathBuf::from("/p/a"));
        assert_eq!(app.open_workspace(PathBuf::from("/p/a")), a);
        assert_ne!(app.open_workspace(PathBuf::from("/p/b")), a);
    }

    #[test]
    fn close_window_with_sibling_moves_panels_to_last_focused_sibling() {
        let mut app = App::new();
        let a = app.open_workspace(PathBuf::from("/p/a"));
        for id in ["w1", "w2", "w3"] {
            app.register_window(w(id), Some(a));
        }
        app.focus(&w("w3"));
        app.focus(&w("w2"));
        app.focus(&w("w1"));
        assert_eq!(app.on_window_close(&w("w1")), CloseOutcome::MovePanelsTo(w("w2")));
    }

    #[test]
    fn close_window_of_other_project_is_not_a_fallback() {
        let mut app = App::new();
        let a = app.open_workspace(PathBuf::from("/p/a"));
        let b = app.open_workspace(PathBuf::from("/p/b"));
        app.register_window(w("w1"), Some(a));
        app.register_window(w("w2"), Some(b));
        app.focus(&w("w2"));
        assert_eq!(app.on_window_close(&w("w1")), CloseOutcome::CloseWorkspace(a));
    }

    #[test]
    fn close_last_window_of_workspace_closes_workspace() {
        let mut app = App::new();
        let a = app.open_workspace(PathBuf::from("/p/a"));
        app.register_window(w("w1"), Some(a));
        assert_eq!(app.on_window_close(&w("w1")), CloseOutcome::CloseWorkspace(a));
        assert!(app.close_workspace(a).is_some());
        assert_eq!(app.workspace_by_root(Path::new("/p/a")), None);
    }

    #[test]
    fn close_home_window_closes_window_only() {
        let mut app = App::new();
        app.register_window(w("home"), None);
        assert_eq!(app.on_window_close(&w("home")), CloseOutcome::CloseWindowOnly);
    }

    #[test]
    fn forgotten_window_is_no_longer_a_fallback() {
        let mut app = App::new();
        let a = app.open_workspace(PathBuf::from("/p/a"));
        app.register_window(w("w1"), Some(a));
        app.register_window(w("w2"), Some(a));
        app.forget_window(&w("w2"));
        assert_eq!(app.on_window_close(&w("w1")), CloseOutcome::CloseWorkspace(a));
    }

    #[test]
    fn last_focused_project_window_skips_home_windows() {
        let mut app = App::new();
        assert_eq!(app.last_focused_project_window(), None);
        let a = app.open_workspace(PathBuf::from("/p/a"));
        app.register_window(w("w1"), Some(a));
        app.register_window(w("w2"), Some(a));
        app.register_window(w("home"), None);
        assert_eq!(app.last_focused_project_window(), Some(w("w1")), "never focused: any project window");
        app.focus(&w("w2"));
        app.focus(&w("home"));
        assert_eq!(app.last_focused_project_window(), Some(w("w2")));
    }

    #[test]
    fn ids_are_unique() {
        let mut app = App::new();
        assert_ne!(app.new_window_id(), app.new_window_id());
        assert_ne!(app.new_panel_id(), app.new_panel_id());
    }

    #[test]
    fn quits_when_no_window_depends_on_platform() {
        assert!(quits_when_no_window(Platform::Windows));
        assert!(!quits_when_no_window(Platform::MacOs));
    }
}
