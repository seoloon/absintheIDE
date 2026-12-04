//! The palette's files (conception phase 3 §5): each open project's index, walked on the palette's first query (not
//! when the project opens: a project nobody searches costs nothing), then kept up to date by the watcher's changes.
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
pub struct FileIndexes(Mutex<HashMap<WorkspaceId, Slot>>);

impl FileIndexes {
    fn slot(&self, ws: WorkspaceId) -> Slot {
        self.0.lock().unwrap().entry(ws).or_default().clone()
    }

    /// The project closed.
    pub fn close(&self, ws: WorkspaceId) {
        self.0.lock().unwrap().remove(&ws);
    }

    /// The watcher's changes (a burst, grouped): applied in the background to an index already walked.
    pub fn on_changes(&self, ws: WorkspaceId, changed: &[PathBuf]) {
        let Some(slot) = self.0.lock().unwrap().get(&ws).cloned() else { return };
        let changed = changed.to_vec();
        tauri::async_runtime::spawn_blocking(move || {
            if let Some(index) = slot.lock().unwrap().as_mut() {
                index.apply_changes(&changed);
            }
        });
    }
}

/// The `limit` (at most 200) files of `window`'s project that best match `query`, with the letters to highlight.
#[tauri::command]
pub async fn palette_files(core: State<'_, Core>, window: WindowId, query: String, limit: usize) -> Result<Vec<Hit>, String> {
    let (ws, root) = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or("fenêtre sans projet")?;
        (ws, a.workspace(ws).map(|w| w.root.clone()).ok_or("projet fermé")?)
    };
    let slot = core.palette.slot(ws);
    tauri::async_runtime::spawn_blocking(move || {
        let mut index = slot.lock().unwrap();
        index.get_or_insert_with(|| FilesIndex::build(&root)).query(&query, limit.min(200))
    })
    .await
    .map_err(|e| e.to_string())
}
