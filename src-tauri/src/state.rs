//! Shared state managed by Tauri, and the `EventSink` that forwards core events to windows.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use absinthe_core::app::App;
use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::fs::{Fs, LocalFs};
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::persist::Store;
use tauri::{AppHandle, Emitter};

pub struct Core {
    pub app: Mutex<App>,
    pub store: Arc<Store>,
    pub fs: Arc<dyn Fs>,
    pub sink: Arc<dyn EventSink>,
    /// Latest dockview layout (`toJSON()`) reported by each window.
    pub docks: Mutex<HashMap<WindowId, serde_json::Value>>,
    /// Projects with a layout save already scheduled (coalesces bursts of changes).
    pub save_pending: Mutex<HashSet<WorkspaceId>>,
    pub lsp: absinthe_lsp::Lsp,
    /// Lock order: `app`, then `doc_servers`.
    pub doc_servers: Mutex<crate::lsp::DocServers>,
    /// Why the user's `languages.toml` was ignored, if it was.
    pub lsp_config_error: Option<String>,
}

impl Core {
    pub fn new(app: AppHandle, data_dir: std::path::PathBuf, config_dir: &std::path::Path) -> Self {
        let fs: Arc<dyn Fs> = Arc::new(LocalFs);
        let sink: Arc<dyn EventSink> = Arc::new(TauriSink(app.clone()));
        let (lsp, lsp_config_error) = crate::lsp::create(app, config_dir, &data_dir.join("servers"), fs.clone(), sink.clone());
        Self {
            app: Mutex::new(App::new()),
            store: Arc::new(Store::new(data_dir)),
            fs,
            sink,
            docks: Mutex::new(HashMap::new()),
            save_pending: Mutex::new(HashSet::new()),
            lsp,
            doc_servers: Mutex::default(),
            lsp_config_error,
        }
    }
}

/// Every core event reaches the UI as a single `"core"` event, discriminated by its `type`.
pub struct TauriSink(pub AppHandle);

impl EventSink for TauriSink {
    fn to_window(&self, window: &WindowId, ev: CoreEvent) {
        let _ = self.0.emit_to(window.0.as_str(), "core", ev);
    }
    fn to_all(&self, ev: CoreEvent) {
        let _ = self.0.emit("core", ev);
    }
}
