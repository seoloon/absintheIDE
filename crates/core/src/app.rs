//! Open projects (workspaces) and their documents.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::document::Documents;
use crate::ids::WorkspaceId;

pub struct Workspace {
    pub id: WorkspaceId,
    pub root: PathBuf,
    pub name: String,
    /// Open documents of this project, shared by all its windows.
    pub docs: Documents,
    /// Where the project's files and processes are (this machine for now).
    pub host: std::sync::Arc<crate::host::ProjectHost>,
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
    next_ws: u64,
}

impl App {
    /// Opens a project, or returns the already-open one with the same root.
    pub fn open_workspace(&mut self, root: PathBuf) -> WorkspaceId {
        if let Some(id) = self.workspace_by_root(&root) {
            return id;
        }
        self.next_ws += 1;
        let id = WorkspaceId(self.next_ws);
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.display().to_string());
        self.workspaces.insert(id, Workspace { id, root, name, docs: Documents::default(), host: crate::host::ProjectHost::local() });
        id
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

    pub fn workspaces(&self) -> impl Iterator<Item = &Workspace> {
        self.workspaces.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_same_root_twice_returns_same_workspace() {
        let mut app = App::default();
        let a = app.open_workspace(PathBuf::from("/p/a"));
        assert_eq!(app.open_workspace(PathBuf::from("/p/a")), a);
        assert_ne!(app.open_workspace(PathBuf::from("/p/b")), a);
    }

    #[test]
    fn quits_when_no_window_depends_on_platform() {
        assert!(quits_when_no_window(Platform::Windows));
        assert!(!quits_when_no_window(Platform::MacOs));
    }
}
