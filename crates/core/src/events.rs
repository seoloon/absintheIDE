//! Core → UI notifications. The Tauri shell implements `EventSink`; tests use `RecordingSink`.
use std::sync::Mutex;

use serde::Serialize;

use crate::ids::{DocId, PanelId, WindowId, WorkspaceId};
use crate::registry::{DropTarget, PanelInfo};
use crate::settings::Settings;

pub trait EventSink: Send + Sync {
    fn to_window(&self, window: &WindowId, ev: CoreEvent);
    fn to_all(&self, ev: CoreEvent);
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CoreEvent {
    PanelAdded { panel: PanelInfo, drop: Option<DropTarget> },
    PanelRemoved { id: PanelId },
    DocChanged { doc: DocId, version: u64 },
    DocStatus { doc: DocId, dirty: bool, conflict: bool },
    FsChanged { workspace: WorkspaceId, paths: Vec<String> },
    /// Closing this project (`None`: quitting the app) would lose unsaved work or stop running processes: ask the user.
    ConfirmClose { workspace: Option<WorkspaceId>, dirty: Vec<String>, running: Vec<String> },
    /// Settings changed (in any window): every window applies them.
    SettingsChanged { settings: Settings },
}

/// Test double: records every event with its target window (`None` = all windows).
#[derive(Default)]
pub struct RecordingSink(pub Mutex<Vec<(Option<WindowId>, CoreEvent)>>);

impl EventSink for RecordingSink {
    fn to_window(&self, window: &WindowId, ev: CoreEvent) {
        self.0.lock().unwrap().push((Some(window.clone()), ev));
    }
    fn to_all(&self, ev: CoreEvent) {
        self.0.lock().unwrap().push((None, ev));
    }
}
