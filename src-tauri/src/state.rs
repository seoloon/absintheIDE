//! Shared state managed by Tauri, and the `EventSink` that forwards core events to windows.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use absinthe_core::app::App;
use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::fs::Fs;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::persist::Store;
use absinthe_core::trust::Trust;
use absinthe_lsp::resolve::{Dirs, PLATFORM};
use tauri::{AppHandle, Emitter, Manager};

pub struct Core {
    pub app: Mutex<App>,
    pub store: Arc<Store>,
    pub fs: Arc<dyn Fs>,
    /// This machine and the SSH hosts connected: where a project's files and processes are.
    pub hosts: Arc<absinthe_core::host::Hosts>,
    /// What `fs` changed lately: not an agent's change of the project (conception §4.7).
    pub written: Arc<crate::agents::outside::Written>,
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
    /// Language servers shipped with the app, and their updates (« Réglages › Modules »).
    pub servers: Dirs,
    /// Each project's latest `cargo build | check | clippy` (« Cargo »).
    pub cargo: crate::cargo::CargoJobs,
    /// Debugging sessions: the core's, they outlive the windows (stopped with their project or the app).
    pub dap: absinthe_dap::Dap,
    /// Each open project's breakpoints (lock order: `app`, then these).
    pub breakpoints: Arc<crate::debug::ProjectBreakpoints>,
    /// Each open project's Git (lock order: `app`, then this; never both held).
    pub git: crate::git::Gits,
    /// Each open project's profile and tasks.
    pub project: crate::project::Projects,
    /// Each window's search under way.
    pub search: crate::search::Searches,
    /// Each open project's file list for the palette.
    pub palette: crate::palette::FileIndexes,
    /// Each project's dependencies, once a window listed them (« Dépendances »).
    pub deps: crate::deps::Deps,
    /// The Docker engine's watcher and the followed log (« Docker »), once a window opened it.
    pub docker: crate::docker::Docker,
    /// The open database connections (« Bases de données »), closed after 10 minutes without use.
    pub db: crate::db::Dbs,
    /// The trusted folders (conception phase 3 §12). Held briefly, never while taking another lock.
    pub trust: Arc<Mutex<Trust>>,
}

impl Core {
    pub fn new(app: AppHandle, data_dir: std::path::PathBuf, config_dir: &std::path::Path) -> Self {
        let written = Arc::new(crate::agents::outside::Written::default());
        let hosts = absinthe_core::host::Hosts::new();
        let fs: Arc<dyn Fs> = Arc::new(crate::agents::outside::RecordingFs { inner: absinthe_core::host::RoutingFs(hosts.clone()), written: written.clone() });
        let sink: Arc<dyn EventSink> = Arc::new(TauriSink(app.clone()));
        let servers = Dirs { updated: Some(data_dir.join("servers")), bundled: app.path().resource_dir().ok().map(|r| r.join("servers").join(PLATFORM)) };
        let store = Arc::new(Store::new(data_dir));
        // Read before any project opens: the first launch of this version trusts the recent projects.
        let trust = Arc::new(Mutex::new(Trust::load(&store)));
        let (lsp, lsp_config_error) = crate::lsp::create(app, config_dir, &servers, fs.clone(), sink.clone(), trust.clone());
        crate::settings::apply_to_servers(&lsp, &store.load_settings());
        Self {
            app: Mutex::new(App::new()),
            store: store.clone(),
            fs,
            hosts,
            written,
            sink: sink.clone(),
            docks: Mutex::new(HashMap::new()),
            save_pending: Mutex::new(HashSet::new()),
            lsp,
            doc_servers: Mutex::default(),
            lsp_config_error,
            servers,
            cargo: Default::default(),
            dap: absinthe_dap::Dap::new(sink.clone(), Arc::new(absinthe_lsp::process::LocalLauncher::default())),
            breakpoints: crate::debug::ProjectBreakpoints::new(store.clone()),
            git: Default::default(),
            project: Default::default(),
            search: Default::default(),
            palette: Default::default(),
            deps: Default::default(),
            docker: Default::default(),
            db: Default::default(),
            trust,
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
