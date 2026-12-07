//! The palette's files (conception phase 3 §5): each open project's index, walked on the palette's first query (the
//! palette asks with an empty query when it opens, after its first frame: a project nobody searches costs nothing),
//! then kept up to date by the watcher's changes.
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_search::files_index::{FilesIndex, Hit};
use tauri::State;

use crate::state::Core;

/// `None` until the first query walks the project.
type Slot = Arc<Mutex<Option<FilesIndex>>>;

#[derive(Default)]
pub struct FileIndexes {
    slots: Mutex<HashMap<WorkspaceId, Slot>>,
    /// Each window's latest query: an older one still waiting for the index is skipped (one per keystroke).
    latest: Arc<Mutex<HashMap<WindowId, u64>>>,
}

impl FileIndexes {
    /// The project closed.
    pub fn close(&self, ws: WorkspaceId) {
        self.slots.lock().unwrap().remove(&ws);
    }

    /// The window closed.
    pub fn forget_window(&self, window: &WindowId) {
        self.latest.lock().unwrap().remove(window);
    }

    /// The watcher's changes (a burst, grouped): applied in the background to an index already walked.
    pub fn on_changes(&self, ws: WorkspaceId, changed: &[PathBuf]) {
        let Some(slot) = self.slots.lock().unwrap().get(&ws).cloned() else { return };
        // A remote project's list is made again on the next query (it is read from the host, not walked here).
        if changed.first().is_some_and(|p| absinthe_core::host::split_virtual(p).is_some()) {
            *slot.lock().unwrap() = None;
            return;
        }
        let changed = changed.to_vec();
        tauri::async_runtime::spawn_blocking(move || {
            if let Some(index) = slot.lock().unwrap().as_mut() {
                index.apply_changes(&changed);
            }
        });
    }
}

/// The `limit` (at most 200) files of `window`'s project that best match `query`, with the letters to highlight. A
/// query overtaken by a newer one of the window before it ran answers nothing (the window has moved on).
#[tauri::command]
pub async fn palette_files(core: State<'_, Core>, window: WindowId, query: String, limit: usize) -> Result<Vec<Hit>, String> {
    let (slot, root) = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or(tr!("rs.app.palette.window_without_a_project"))?;
        let root = a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.palette.project_closed"))?;
        // Taken with the project known open (`app` held): closing it removes the slot after, never before.
        (core.palette.slots.lock().unwrap().entry(ws).or_default().clone(), root)
    };
    let latest = core.palette.latest.clone();
    let seq = {
        let mut l = latest.lock().unwrap();
        let n = l.entry(window.clone()).or_default();
        *n += 1;
        *n
    };
    if let Some((alias, posix)) = absinthe_core::host::split_virtual(&root) {
        let missing = slot.lock().unwrap().is_none();
        if missing {
            let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.palette.the_host_is_not_connected", alias = alias))?;
            let list = absinthe_remote::search::files(&conn, &posix).await?;
            *slot.lock().unwrap() = Some(FilesIndex::from_list(&root, list));
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut index = slot.lock().unwrap();
        let index = index.get_or_insert_with(|| FilesIndex::build(&root));
        if latest.lock().unwrap().get(&window) != Some(&seq) {
            return Vec::new();
        }
        index.query(&query, limit.min(200))
    })
    .await
    .map_err(|e| e.to_string())
}
