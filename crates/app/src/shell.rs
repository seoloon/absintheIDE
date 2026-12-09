//! What the interface shares: the core's state and the async runtime its file access needs.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use absinthe_core::app::App;
use absinthe_core::changeset::diff;
use absinthe_core::document::{DocId, DocSnapshot, Update};
use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::fs::{DirEntry, Fs, LocalFs};
use absinthe_core::ids::WindowId;
use absinthe_core::terminal::Terminals;
use absinthe_core::ids::WorkspaceId;
use absinthe_core::persist::{RecentProject, Store};
use absinthe_core::trust::Trust;

/// The core's events (a terminal's shell marks…) have no listener yet: panels read what they need from the core directly.
struct IgnoreEvents;

impl EventSink for IgnoreEvents {
    fn to_window(&self, _: &WindowId, _: CoreEvent) {}
    fn to_all(&self, _: CoreEvent) {}
}

/// The app's shared state: the core's runtime, files, saved state and open projects.
pub struct Shell {
    rt: tokio::runtime::Runtime,
    pub fs: Arc<dyn Fs>,
    pub store: Store,
    pub terminals: Arc<Terminals>,
    app: Mutex<App>,
    trust: Mutex<Trust>,
}

/// One open folder: what a project window works on.
#[derive(Clone)]
pub struct Project {
    shell: Arc<Shell>,
    pub workspace: WorkspaceId,
    pub root: PathBuf,
    pub name: String,
}

/// A failure to show, already worded for the user.
pub type Failure = String;

impl Shell {
    pub fn new(data_dir: PathBuf) -> Arc<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        // The shells' integration scripts live beside the settings (as in the Tauri app).
        let terminals = Arc::new(Terminals::new(Arc::new(IgnoreEvents), data_dir.join("shell")));
        let store = Store::new(data_dir);
        let shell = Arc::new(Self { rt, fs: Arc::new(LocalFs), trust: Mutex::new(Trust::load(&store)), store, terminals, app: Mutex::new(App::new()) });
        // The saved folders are resolved on disk off the UI: until then each covers nothing (a restricted project, never the reverse).
        let resolving = shell.clone();
        shell.rt.spawn_blocking(move || Trust::resolve_pending(&resolving.trust));
        shell
    }

    /// Opens `root` as a project (the same folder twice is the same project) and files it among the recent ones.
    pub fn open_project(self: &Arc<Self>, root: PathBuf) -> Project {
        let workspace = self.app.lock().unwrap().open_workspace(root.clone());
        let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
        let opened_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // A failure to remember the project must not stop it from opening.
        let _ = self.store.push_recent(RecentProject { path: root.display().to_string(), name: name.clone(), opened_at, folder: None });
        Project { shell: self.clone(), workspace, root, name }
    }

    /// Runs `fut` on the core's runtime (its file access is tokio's); awaiting the result works from any executor.
    pub fn spawn<T: Send + 'static, F: std::future::Future<Output = T> + Send + 'static>(&self, fut: F) -> impl std::future::Future<Output = Option<T>> + use<T, F> {
        let handle = self.rt.spawn(fut);
        async move { handle.await.ok() }
    }
}

impl Project {
    /// Whether the project may run its own code (language servers, tasks…): `false` is restricted mode.
    pub fn is_trusted(&self) -> bool {
        // Reads the disk for this folder only; the answer is asked once per window.
        self.shell.trust.lock().unwrap().is_trusted(&self.root)
    }

    /// Trusts the project, or every project in its parent folder; whether the choice was written (it holds for this run either way).
    pub fn trust(&self, parent: bool) -> bool {
        let target = if parent { self.root.parent().unwrap_or(&self.root) } else { &self.root };
        let mut trust = self.shell.trust.lock().unwrap();
        trust.grant(target);
        trust.save(&self.shell.store).is_ok()
    }

    /// The folder "trust the parent" would cover, when there is one.
    pub fn parent(&self) -> Option<String> {
        self.root.parent().filter(|p| p.file_name().is_some()).map(|p| p.display().to_string())
    }

    pub fn shell(&self) -> &Arc<Shell> {
        &self.shell
    }

    pub fn read_dir(&self, dir: &Path) -> impl std::future::Future<Output = Option<std::io::Result<Vec<DirEntry>>>> + use<> {
        let (fs, dir) = (self.shell.fs.clone(), dir.to_path_buf());
        self.shell.spawn(async move { fs.read_dir(&dir).await })
    }

    /// Opens (or finds) the project's document for `path`; its text as the core holds it.
    pub fn open_doc(&self, path: PathBuf) -> impl std::future::Future<Output = Option<Result<DocSnapshot, Failure>>> + use<> {
        let this = self.clone();
        self.shell.spawn(async move {
            let bytes = this.shell.fs.read(&path).await.map_err(|e| e.to_string())?;
            let mut app = this.shell.app.lock().unwrap();
            let docs = &mut app.workspace_mut(this.workspace).ok_or("no project")?.docs;
            let shown = path.display().to_string();
            let id = docs.open(path, &bytes).map_err(|_| format!("{} {shown}", absinthe_i18n::tr!("diffPanel.binary_file")))?;
            Ok(docs.get(id).expect("just opened").snapshot())
        })
    }

    /// The editor's text becomes the core document's, as one change; whether the document differs from disk.
    /// shortcut: a full-text diff per change (O(n)); the editor's own incremental edits replace it when typing latency asks.
    pub fn set_text(&self, doc: DocId, text: &str) -> bool {
        let mut app = self.shell.app.lock().unwrap();
        let Some(d) = app.workspace_mut(self.workspace).and_then(|w| w.docs.get_mut(doc)) else { return false };
        let old = d.rope().to_string();
        if old != text {
            let changes = diff(&old, text);
            let base = d.version();
            let _ = d.push(base, vec![Update { client_id: "gpui".into(), changes }]);
        }
        d.is_dirty()
    }

    /// Writes the document to its file, unless the file changed on disk meanwhile. `Ok(false)`: refused (conflict).
    pub fn save(&self, doc: DocId) -> impl std::future::Future<Output = Option<Result<bool, Failure>>> + use<> {
        let this = self.clone();
        self.shell.spawn(async move {
            let path = this.shell.app.lock().unwrap().workspace(this.workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or("no document")?;
            let disk = this.shell.fs.read(&path).await.ok();
            let snapshot = {
                let mut app = this.shell.app.lock().unwrap();
                let d = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)).ok_or("no document")?;
                match d.prepare_save(disk.as_deref()) {
                    Ok(s) => s,
                    Err(_) => return Ok(false),
                }
            };
            this.shell.fs.write_atomic(&path, &snapshot.bytes).await.map_err(|e| e.to_string())?;
            let mut app = this.shell.app.lock().unwrap();
            if let Some(d) = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)) {
                d.mark_saved(&snapshot);
            }
            Ok(true)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T>(fut: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(fut)
    }

    #[test]
    fn an_edit_is_saved_keeping_bom_and_line_endings_and_a_changed_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"\xEF\xBB\xBFone\r\ntwo\r\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let shell = Shell::new(data.path().to_path_buf());
        let project = shell.open_project(dir.path().to_path_buf());
        assert_eq!(shell.store.load_recent().len(), 1, "the project is filed among the recent ones");

        let doc = wait(project.open_doc(file.clone())).unwrap().unwrap();
        assert_eq!(doc.text, "one\ntwo\n");
        assert!(!project.set_text(doc.id, "one\ntwo\n"), "same text: clean");
        assert!(project.set_text(doc.id, "one\n2\n"), "edited: dirty");
        assert!(wait(project.save(doc.id)).unwrap().unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFone\r\n2\r\n");
        assert!(!project.set_text(doc.id, "one\n2\n"), "saved: clean");

        project.set_text(doc.id, "one\n3\n");
        std::fs::write(&file, "changed elsewhere\n").unwrap();
        assert!(!wait(project.save(doc.id)).unwrap().unwrap(), "refused: the file changed meanwhile");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed elsewhere\n");
    }
}
