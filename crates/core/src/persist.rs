//! Layouts per project and recent projects, as JSON in the app data dir. A bad file never crashes:
//! it is set aside as `.bak` and the default layout is used.
//! Blocking I/O: call from a blocking task, never from the UI thread.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const LAYOUT_VERSION: u32 = 1;
const MAX_RECENT: usize = 20;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentProject {
    pub path: String,
    pub name: String,
    pub opened_at: u64,
    /// The home screen's folder it was filed under.
    #[serde(default)]
    pub folder: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SavedPanelKind {
    /// Path relative to the project root.
    Editor { path: String },
    Terminal,
    Files,
    Welcome,
    Settings,
    MarkdownPreview { path: String },
    Problems,
    Output,
    Plugin { plugin: String, panel: String, title: String },
    Cargo,
    Routes,
    Debug,
    DebugConsole,
    Git,
    History,
    Search,
    Dependencies,
    Docker,
    DbExplorer,
    /// A SQL console (`console`: its id, its text lives in `<données>/db/consoles/`).
    SqlConsole { console: String },
    AgentConversation,
    AgentSessions,
    AgentSettings,
    /// Paths of `worktree` / `file` sides relative to the project root when inside it; no `text` side, no document.
    Diff { left: crate::registry::DiffSide, right: crate::registry::DiffSide },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedPanel {
    pub id: String,
    pub kind: SavedPanelKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowLayout {
    pub bounds: Option<Bounds>,
    pub maximized: bool,
    /// dockview `toJSON()` of that window.
    pub dock: serde_json::Value,
    pub panels: Vec<SavedPanel>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceLayout {
    pub version: u32,
    pub windows: Vec<WindowLayout>,
}

/// Parses a layout file; refuses layouts written by a newer version.
pub fn parse_layout(bytes: &[u8]) -> Option<WorkspaceLayout> {
    serde_json::from_slice::<WorkspaceLayout>(bytes).ok().filter(|l| l.version <= LAYOUT_VERSION)
}

pub struct Store {
    dir: PathBuf,
}

/// What a file that came with the project (a clone) would run, allowed by the user once its command was shown: by
/// fingerprint, per project. `.absinthe/launch.toml` configurations, and `.absinthe/run.toml` ones.
pub const DEBUG_APPROVED: &str = "debug-approved";
pub const RUN_APPROVED: &str = "run-approved";

/// SHA-256 of `data`, in hex.
pub fn fingerprint(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes `data` to a temporary file beside `p`, then renames it: `p` is never left half-written.
pub fn write_atomic_sync(p: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = crate::fs::temp_path(p)?;
    let result = (|| {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, p)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Unreadable file: keep it aside as `<file>.bak` for diagnosis, then behave as if absent.
pub(crate) fn set_aside(p: &Path) {
    let mut bak = p.as_os_str().to_owned();
    bak.push(".bak");
    let _ = std::fs::rename(p, PathBuf::from(bak));
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The data folder (`<données>`): what the core keeps beside the settings (connections, histories, environments).
    pub fn data_dir(&self) -> &Path {
        &self.dir
    }

    pub fn layout_file(&self, root: &Path) -> PathBuf {
        self.project_file(root, "layouts")
    }

    /// The project's state kept in `folder` (`breakpoints`…); absent or unreadable (set aside): `None`.
    pub fn load_project<T: DeserializeOwned>(&self, root: &Path, folder: &str) -> Option<T> {
        let file = self.project_file(root, folder);
        let bytes = std::fs::read(&file).ok()?;
        let parsed = serde_json::from_slice(&bytes).ok();
        if parsed.is_none() {
            set_aside(&file);
        }
        parsed
    }

    pub fn save_project<T: Serialize>(&self, root: &Path, folder: &str, value: &T) -> io::Result<()> {
        write_atomic_sync(&self.project_file(root, folder), &serde_json::to_vec_pretty(value).map_err(io::Error::other)?)
    }

    /// `<data>/<folder>/<hash of the canonical root>.json`: one file per project for each kind of state.
    fn project_file(&self, root: &Path, folder: &str) -> PathBuf {
        let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let key = canonical.to_string_lossy().replace('\\', "/");
        self.dir.join(folder).join(format!("{}.json", fingerprint(key.as_bytes())))
    }

    /// Whether the user allowed what `hash` fingerprints in this project (`kind`: `DEBUG_APPROVED`, `RUN_APPROVED`).
    pub fn is_approved(&self, root: &Path, kind: &str, hash: &str) -> bool {
        !hash.is_empty() && self.load_project::<Vec<String>>(root, kind).unwrap_or_default().iter().any(|h| h == hash)
    }

    /// The user saw what `hash` fingerprints and allowed it in this project.
    pub fn approve(&self, root: &Path, kind: &str, hash: &str) -> io::Result<()> {
        let mut all = self.load_project::<Vec<String>>(root, kind).unwrap_or_default();
        if !all.iter().any(|h| h == hash) {
            all.push(hash.to_string());
            self.save_project(root, kind, &all)?;
        }
        Ok(())
    }

    pub fn load_layout(&self, root: &Path) -> Option<WorkspaceLayout> {
        let file = self.layout_file(root);
        let bytes = std::fs::read(&file).ok()?;
        let parsed = parse_layout(&bytes);
        if parsed.is_none() {
            set_aside(&file);
        }
        parsed
    }

    pub fn save_layout(&self, root: &Path, l: &WorkspaceLayout) -> io::Result<()> {
        write_atomic_sync(&self.layout_file(root), &serde_json::to_vec_pretty(l).map_err(io::Error::other)?)
    }

    pub fn settings_file(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    /// The trusted folders (`trust::Trust`).
    pub fn trust_file(&self) -> PathBuf {
        self.dir.join("trusted-projects.json")
    }

    /// Written once the recent projects were trusted (`trust::Trust::load`): never again.
    pub fn trust_marker(&self) -> PathBuf {
        self.dir.join("trust-migrated")
    }

    fn recent_file(&self) -> PathBuf {
        self.dir.join("recent.json")
    }

    pub fn load_recent(&self) -> Vec<RecentProject> {
        let file = self.recent_file();
        let Ok(bytes) = std::fs::read(&file) else { return Vec::new() };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            set_aside(&file);
            Vec::new()
        })
    }

    /// Most recent first, one entry per path, at most 20 outside folders (a filed project is never dropped).
    pub fn push_recent(&self, p: RecentProject) -> io::Result<()> {
        let mut v = self.load_recent();
        let folder = v.iter().find(|r| r.path == p.path).and_then(|r| r.folder.clone());
        v.retain(|r| r.path != p.path);
        v.insert(0, RecentProject { folder, ..p });
        let mut loose = 0;
        v.retain(|r| r.folder.is_some() || { loose += 1; loose <= MAX_RECENT });
        self.write_recent(&v)
    }

    pub fn set_recent_folder(&self, paths: &[String], folder: Option<String>) -> io::Result<()> {
        let folder = folder.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
        let mut v = self.load_recent();
        v.iter_mut().filter(|r| paths.contains(&r.path)).for_each(|r| r.folder = folder.clone());
        self.write_recent(&v)
    }

    fn write_recent(&self, v: &[RecentProject]) -> io::Result<()> {
        write_atomic_sync(&self.recent_file(), &serde_json::to_vec_pretty(v).map_err(io::Error::other)?)
    }

    /// Takes `path` off the recent projects (the folder itself is untouched).
    pub fn forget_recent(&self, path: &str) -> io::Result<()> {
        let mut v = self.load_recent();
        v.retain(|r| r.path != path);
        self.write_recent(&v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layout() -> WorkspaceLayout {
        WorkspaceLayout {
            version: LAYOUT_VERSION,
            windows: vec![WindowLayout {
                bounds: Some(Bounds { x: 10.0, y: 20.0, w: 800.0, h: 600.0 }),
                maximized: false,
                dock: json!({"grid": {}}),
                panels: vec![SavedPanel { id: "p1".into(), kind: SavedPanelKind::Editor { path: "src/main.rs".into() } }],
            }],
        }
    }

    #[test]
    fn layout_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        store.save_layout(Path::new("C:/proj"), &layout()).unwrap();
        assert_eq!(store.load_layout(Path::new("C:/proj")), Some(layout()));
    }

    #[test]
    fn corrupt_file_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let file = store.layout_file(Path::new("C:/proj"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{oops").unwrap();
        assert_eq!(store.load_layout(Path::new("C:/proj")), None);
        assert!(file.with_extension("json.bak").exists(), "corrupt file kept as .bak");
    }

    #[test]
    fn future_version_falls_back() {
        let mut v = serde_json::to_value(layout()).unwrap();
        v["version"] = json!(LAYOUT_VERSION + 1);
        assert_eq!(parse_layout(v.to_string().as_bytes()), None);
    }

    #[test]
    fn forget_recent_removes_only_that_path() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        for p in ["/a", "/b"] {
            store.push_recent(RecentProject { path: p.into(), name: p.into(), opened_at: 1 , folder: None }).unwrap();
        }
        store.forget_recent("/a").unwrap();
        assert_eq!(store.load_recent().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["/b"]);
    }

    #[test]
    fn a_filed_project_keeps_its_folder_and_is_never_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let project = |path: String| RecentProject { name: path.clone(), path, opened_at: 1, folder: None };
        store.push_recent(project("/kept".into())).unwrap();
        store.set_recent_folder(&["/kept".into()], Some(" CoreSys ".into())).unwrap();
        for i in 0..25 {
            store.push_recent(project(format!("/p{i}"))).unwrap();
        }
        assert_eq!(store.load_recent().len(), 21);
        store.push_recent(project("/kept".into())).unwrap();
        assert_eq!(store.load_recent()[0].folder.as_deref(), Some("CoreSys"));
        store.set_recent_folder(&["/kept".into()], Some("  ".into())).unwrap();
        assert_eq!(store.load_recent()[0].folder, None);
    }

    #[test]
    fn recent_dedupes_and_caps_at_20() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        for i in 0..25 {
            store.push_recent(RecentProject { path: format!("/p{i}"), name: format!("p{i}"), opened_at: i , folder: None }).unwrap();
        }
        store.push_recent(RecentProject { path: "/p10".into(), name: "p10".into(), opened_at: 99 , folder: None }).unwrap();
        let r = store.load_recent();
        assert_eq!(r.len(), 20);
        assert_eq!(r[0].path, "/p10");
        assert_eq!(r.iter().filter(|p| p.path == "/p10").count(), 1);
    }

    #[test]
    fn approvals_are_per_project_and_per_kind() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let (a, b) = (Path::new("C:/a"), Path::new("C:/b"));
        assert!(!store.is_approved(a, RUN_APPROVED, "h"));
        store.approve(a, RUN_APPROVED, "h").unwrap();
        store.approve(a, RUN_APPROVED, "h").unwrap();
        assert!(store.is_approved(a, RUN_APPROVED, "h"));
        assert!(!store.is_approved(b, RUN_APPROVED, "h"), "another project");
        assert!(!store.is_approved(a, DEBUG_APPROVED, "h"), "another kind");
        assert!(!store.is_approved(a, RUN_APPROVED, ""), "no fingerprint, never allowed");
        assert_eq!(store.load_project::<Vec<String>>(a, RUN_APPROVED).unwrap(), ["h"]);
    }

    #[test]
    fn layout_key_is_stable_for_same_root() {
        let store = Store::new(PathBuf::from("/data"));
        assert_eq!(store.layout_file(Path::new("C:/proj")), store.layout_file(Path::new("C:/proj")));
        assert_ne!(store.layout_file(Path::new("C:/proj")), store.layout_file(Path::new("C:/other")));
    }
}
