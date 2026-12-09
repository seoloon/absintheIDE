//! What the interface shares: the core's state and the async runtime its file access needs.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use absinthe_core::app::App;
use absinthe_core::changeset::diff;
use absinthe_core::document::{DocId, DocSnapshot, Update};
use absinthe_core::fs::{DirEntry, Fs, LocalFs};
use absinthe_core::ids::WorkspaceId;
use gpui_kit::Global;

pub struct Shell {
    rt: tokio::runtime::Runtime,
    pub fs: Arc<dyn Fs>,
    app: Mutex<App>,
    pub workspace: WorkspaceId,
    pub root: PathBuf,
}

impl Global for Shell {}

/// A failure to show, already worded for the user.
pub type Failure = String;

impl Shell {
    pub fn new(root: PathBuf) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        let mut app = App::new();
        let workspace = app.open_workspace(root.clone());
        Self { rt, fs: Arc::new(LocalFs), app: Mutex::new(app), workspace, root }
    }

    /// Runs `fut` on the core's runtime (its file access is tokio's); awaiting the result works from any executor.
    pub fn spawn<T: Send + 'static, F: std::future::Future<Output = T> + Send + 'static>(&self, fut: F) -> impl std::future::Future<Output = Option<T>> + use<T, F> {
        let handle = self.rt.spawn(fut);
        async move { handle.await.ok() }
    }

    pub fn read_dir(&self, dir: &Path) -> impl std::future::Future<Output = Option<std::io::Result<Vec<DirEntry>>>> + use<> {
        let (fs, dir) = (self.fs.clone(), dir.to_path_buf());
        self.spawn(async move { fs.read_dir(&dir).await })
    }

    /// Opens (or finds) the project's document for `path`; its text as the core holds it.
    pub fn open_doc(self: &Arc<Self>, path: PathBuf) -> impl std::future::Future<Output = Option<Result<DocSnapshot, Failure>>> + use<> {
        let this = self.clone();
        self.spawn(async move {
            let bytes = this.fs.read(&path).await.map_err(|e| e.to_string())?;
            let mut app = this.app.lock().unwrap();
            let docs = &mut app.workspace_mut(this.workspace).ok_or("no project")?.docs;
            let shown = path.display().to_string();
            let id = docs.open(path, &bytes).map_err(|_| format!("{} {shown}", absinthe_i18n::tr!("diffPanel.binary_file")))?;
            Ok(docs.get(id).expect("just opened").snapshot())
        })
    }

    /// The editor's text becomes the core document's, as one change; whether the document differs from disk.
    /// shortcut: a full-text diff per change (O(n)); the editor's own incremental edits replace it when typing latency asks.
    pub fn set_text(&self, doc: DocId, text: &str) -> bool {
        let mut app = self.app.lock().unwrap();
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
    pub fn save(self: &Arc<Self>, doc: DocId) -> impl std::future::Future<Output = Option<Result<bool, Failure>>> + use<> {
        let this = self.clone();
        self.spawn(async move {
            let path = this.app.lock().unwrap().workspace(this.workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or("no document")?;
            let disk = this.fs.read(&path).await.ok();
            let snapshot = {
                let mut app = this.app.lock().unwrap();
                let d = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)).ok_or("no document")?;
                match d.prepare_save(disk.as_deref()) {
                    Ok(s) => s,
                    Err(_) => return Ok(false),
                }
            };
            this.fs.write_atomic(&path, &snapshot.bytes).await.map_err(|e| e.to_string())?;
            let mut app = this.app.lock().unwrap();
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
        let shell = Arc::new(Shell::new(dir.path().to_path_buf()));

        let doc = wait(shell.open_doc(file.clone())).unwrap().unwrap();
        assert_eq!(doc.text, "one\ntwo\n");
        assert!(!shell.set_text(doc.id, "one\ntwo\n"), "same text: clean");
        assert!(shell.set_text(doc.id, "one\n2\n"), "edited: dirty");
        assert_eq!(wait(shell.save(doc.id)).unwrap().unwrap(), true);
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFone\r\n2\r\n");
        assert!(!shell.set_text(doc.id, "one\n2\n"), "saved: clean");

        shell.set_text(doc.id, "one\n3\n");
        std::fs::write(&file, "changed elsewhere\n").unwrap();
        assert_eq!(wait(shell.save(doc.id)).unwrap().unwrap(), false, "refused: the file changed meanwhile");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed elsewhere\n");
    }
}
