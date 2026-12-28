//! One file watcher per open project: a recursive `notify` watcher for a local folder, the
//! host's polling for a remote one; bursts are grouped (100 ms), then given to each window of the project, which reads
//! again what shows them. The watcher stops with the project's last window.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use absinthe_core::document::{DiskChange, DocId, DocSnapshot};
use absinthe_core::host::split_virtual;
use absinthe_core::ids::WorkspaceId;
use absinthe_core::watch::{is_git_signal, is_noise, Debouncer, Instant};
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use notify::{RecursiveMode, Watcher as _};

use super::{Project, Shell};

/// What keeps a project watched: this machine's watcher, or a remote project's polling task.
enum Source {
    Local(notify::RecommendedWatcher),
    Remote(tokio::task::JoinHandle<()>),
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Self::Remote(task) = self {
            task.abort();
        }
    }
}

struct Watch {
    /// `None`: the folder could not be watched (said in the log), its windows get nothing.
    source: Option<Source>,
    windows: HashMap<u64, UnboundedSender<Vec<PathBuf>>>,
}

/// The open projects' watchers.
#[derive(Default)]
pub(super) struct Watches {
    all: Mutex<HashMap<WorkspaceId, Watch>>,
    next: std::sync::atomic::AtomicU64,
}

/// A window's hold on its project: dropped with the window, the last one closes the project (its watcher, its debugging
/// sessions, plugins and language servers stop, its terminals' history goes).
pub struct Watching {
    shell: Arc<Shell>,
    workspace: WorkspaceId,
    root: PathBuf,
    id: u64,
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut all = self.shell.watches.all.lock().unwrap();
        let Some(w) = all.get_mut(&self.workspace) else { return };
        w.windows.remove(&self.id);
        if w.windows.is_empty() {
            all.remove(&self.workspace);
            drop(all);
            self.shell.dap.stop_project(self.workspace);
            // A server keeps running while a document of its is open: without this, a closed project stays in memory.
            self.shell.close_documents(self.workspace);
            // Idle agent sessions too: only those in a turn are asked about.
            if let Some(agents) = self.shell.agents.get() {
                let (manager, root) = (agents.manager(), self.root.clone());
                drop(self.shell.spawn(async move { manager.stop_project(&root, absinthe_i18n::tr!("rs.app.agents.project_closed")).await }));
            }
            self.shell.terminals.forget_history(self.workspace);
            self.shell.plugins_project_closed(&self.root);
            let (shell, root) = (self.shell.clone(), self.root.clone());
            // A moment later: the window's documents are closed by then, and a project opened again keeps its servers.
            drop(self.shell.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                shell.lsp.stop_under(&root);
            }));
            tracing::debug!("project {:?} closed", self.workspace);
        }
    }
}

/// Files whose change can change the profile (and `.absinthe/run.toml`, whose configurations the windows list): the
/// list of what `absinthe_project` reads.
pub fn is_manifest(p: &Path) -> bool {
    const NAMES: [&str; 23] = [
        "Cargo.toml", "rust-toolchain", "rust-toolchain.toml", "package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml", "package-lock.json",
        "npm-shrinkwrap.json", "yarn.lock", "bun.lock", "bun.lockb", "tauri.conf.json", "tauri.conf.json5", "Tauri.toml", "pyproject.toml",
        "uv.lock", "requirements.txt", ".python-version", "compose.yaml", "compose.yml", ".env.example", "run.toml", "launch.toml",
    ];
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    NAMES.contains(&name) || name.starts_with("docker-compose.") || name == ".env"
}

/// Files whose change can change the listed dependencies.
pub fn is_dep_file(p: &Path) -> bool {
    is_manifest(p) || p.file_name().is_some_and(|n| n == "Cargo.lock")
}

impl Project {
    /// The project's changes, a burst at a time, while the returned hold lives (the watcher starts with the first).
    pub fn watch(&self) -> (Watching, UnboundedReceiver<Vec<PathBuf>>) {
        let (tx, rx) = unbounded();
        let id = self.shell.watches.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut all = self.shell.watches.all.lock().unwrap();
        let fresh = !all.contains_key(&self.workspace);
        let w = all.entry(self.workspace).or_insert_with(|| Watch { source: None, windows: HashMap::new() });
        w.windows.insert(id, tx);
        if fresh {
            w.source = self.start_watching();
        }
        drop(all);
        if fresh && split_virtual(&self.root).is_none() {
            self.watch_git_dir();
        }
        (Watching { shell: self.shell.clone(), workspace: self.workspace, root: self.root.clone(), id }, rx)
    }

    fn start_watching(&self) -> Option<Source> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
        let _inside = self.shell.rt.enter();
        let source = match split_virtual(&self.root) {
            // A remote project: its host is listed every few seconds (only while it is connected).
            Some((alias, posix)) => {
                let conn = absinthe_remote::host::connection(&alias)?;
                Source::Remote(absinthe_remote::watch::spawn(conn, alias, posix, move |paths| {
                    for p in paths {
                        let _ = tx.send(p);
                    }
                }))
            }
            None => {
                let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                    if let Ok(ev) = res {
                        for p in ev.paths.into_iter().filter(|p| !is_noise(p)) {
                            let _ = tx.send(p);
                        }
                    }
                });
                let mut watcher = match watcher {
                    Ok(w) => w,
                    Err(e) => {
                        tracing::warn!("watcher unavailable for {}: {e}", self.root.display());
                        return None;
                    }
                };
                if let Err(e) = watcher.watch(&self.root, RecursiveMode::Recursive) {
                    tracing::warn!("cannot watch {}: {e}", self.root.display());
                    return None;
                }
                Source::Local(watcher)
            }
        };
        self.pump(rx);
        Some(source)
    }

    /// The repository's git dir when the project's watcher does not see it (the project is a folder of the repository,
    /// or a linked worktree): watched too, its status changes only.
    fn watch_git_dir(&self) {
        let (repo, shell, ws, root) = (self.git_repo(), self.shell.clone(), self.workspace, self.root.clone());
        drop(self.shell.spawn(async move {
            let Some(repo) = repo.await else { return };
            if repo.git_dir.starts_with(&root) && repo.common_dir.starts_with(&root) {
                return;
            }
            // The common dir holds the refs, and a linked worktree's git dir (`worktrees/<name>`).
            if let Some(Watch { source: Some(Source::Local(w)), .. }) = shell.watches.all.lock().unwrap().get_mut(&ws)
                && let Err(e) = w.watch(&repo.common_dir, RecursiveMode::Recursive) {
                    tracing::warn!("cannot watch {}: {e}", repo.common_dir.display());
                }
        }));
    }

    /// Groups the paths into bursts and hands each to the project's windows. Ends when the source (and so the sender) goes.
    fn pump(&self, mut rx: tokio::sync::mpsc::UnboundedReceiver<PathBuf>) {
        let (shell, ws, root) = (self.shell.clone(), self.workspace, self.root.clone());
        self.shell.rt.spawn(async move {
            let mut d = Debouncer::new(Duration::from_millis(100));
            // One timer for the whole loop: a sleep re-created each pass never fires under a steady stream of events.
            let mut tick = tokio::time::interval(Duration::from_millis(25));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    p = rx.recv() => match p {
                        Some(p) => d.push(p, Instant::now()),
                        None => break,
                    },
                    _ = tick.tick() => {
                        if let Some(batch) = d.take_ready(Instant::now()) {
                            let files: Vec<PathBuf> = batch.iter().filter(|p| !is_git_signal(p)).cloned().collect();
                            if !files.is_empty() {
                                let (shell, root) = (shell.clone(), root.clone());
                                tokio::spawn(async move { shell.changed_outside(ws, &root, &files).await });
                            }
                            let mut all = shell.watches.all.lock().unwrap();
                            if let Some(w) = all.get_mut(&ws) {
                                w.windows.retain(|_, tx| tx.unbounded_send(batch.clone()).is_ok());
                            }
                        }
                    }
                }
            }
        });
    }

    /// The open documents of `paths` take their file again: a clean one is
    /// reloaded, a modified one is marked in conflict; a deleted file keeps its document (it can be saved again).
    pub fn disk_changes(&self, paths: Vec<PathBuf>) -> impl std::future::Future<Output = ()> + use<> {
        let this = self.clone();
        let running = self.shell.spawn(async move {
            let open: Vec<(DocId, PathBuf)> = {
                let app = this.shell.app.lock().unwrap();
                let Some(w) = app.workspace(this.workspace) else { return };
                paths.iter().filter_map(|p| w.docs.id_for(p).map(|id| (id, p.clone()))).collect()
            };
            for (doc, path) in open {
                let Ok(bytes) = this.shell.fs.read(&path).await else { continue };
                let mut app = this.shell.app.lock().unwrap();
                let Some(d) = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)) else { continue };
                let since = d.version();
                let before = this.breakpoints_before(&d.path, d.rope());
                if d.on_disk(&bytes) == DiskChange::Reloaded {
                    this.followed(doc, d, since, before);
                }
            }
        });
        async move {
            running.await;
        }
    }

    /// The document as the core holds it now (text, modified, in conflict with its file).
    pub fn doc_snapshot(&self, doc: DocId) -> Option<DocSnapshot> {
        self.shell.app.lock().unwrap().workspace(self.workspace)?.docs.get(doc).map(|d| d.snapshot())
    }

    /// « Garder ma version » / « Recharger depuis le disque » (`resolve_conflict`): the edits kept (the next save
    /// overwrites the file), or the file's text taken.
    pub fn resolve_conflict(&self, doc: DocId, keep_mine: bool) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        use absinthe_i18n::tr;
        let this = self.clone();
        let running = self.shell.spawn(async move {
            let closed = || tr!("rs.app.documents.document_closed").to_string();
            let path = this.shell.app.lock().unwrap().workspace(this.workspace).and_then(|w| w.docs.get(doc)).map(|d| d.path.clone()).ok_or_else(closed)?;
            let disk = this.shell.fs.read(&path).await.map_err(|e| format!("{} : {e}", path.display()))?;
            let mut app = this.shell.app.lock().unwrap();
            let d = app.workspace_mut(this.workspace).and_then(|w| w.docs.get_mut(doc)).ok_or_else(closed)?;
            let since = d.version();
            let before = this.breakpoints_before(&d.path, d.rope());
            d.resolve_conflict(keep_mine, &disk).map_err(|_| tr!("rs.app.documents.is_no_longer_a_utf", a0 = path.display()))?;
            // « Garder ma version » leaves the text as it is: no `didChange` (servers want a newer version each time).
            if d.version() != since {
                this.followed(doc, d, since, before);
            }
            Ok(())
        });
        async move { running.await.unwrap_or_else(|| Err("cancelled".into())) }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::{is_dep_file, is_manifest};
    use crate::shell::Shell;

    /// The next burst, within 5 s.
    fn next(rx: &mut futures::channel::mpsc::UnboundedReceiver<Vec<PathBuf>>) -> Vec<PathBuf> {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Ok(batch) = rx.try_recv() {
                return batch;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("no change seen");
    }

    fn wait<T>(fut: impl std::future::Future<Output = T>) -> T {
        futures::executor::block_on(fut)
    }

    #[test]
    fn a_change_outside_reloads_a_clean_document_and_marks_a_modified_one_in_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let file = root.join("a.txt");
        std::fs::write(&file, "one\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let shell = Shell::new(data.path().to_path_buf());
        let project = shell.open_project(root.clone());
        let doc = wait(project.open_doc(file.clone())).unwrap().unwrap().id;
        let (watching, mut rx) = project.watch();

        std::fs::write(&file, "two\n").unwrap();
        let batch = next(&mut rx);
        assert!(batch.contains(&file), "{batch:?}");
        wait(project.disk_changes(batch));
        let snap = project.doc_snapshot(doc).unwrap();
        assert_eq!((snap.text.as_str(), snap.dirty, snap.conflict), ("two\n", false, false), "clean: reloaded");

        project.set_text(doc, "mine\n");
        std::fs::write(&file, "three\n").unwrap();
        wait(project.disk_changes(next(&mut rx)));
        let snap = project.doc_snapshot(doc).unwrap();
        assert_eq!((snap.text.as_str(), snap.conflict), ("mine\n", true), "modified: kept, in conflict");
        wait(project.resolve_conflict(doc, false)).unwrap();
        let snap = project.doc_snapshot(doc).unwrap();
        assert_eq!((snap.text.as_str(), snap.dirty, snap.conflict), ("three\n", false, false), "reloaded from disk");

        project.set_text(doc, "mine again\n");
        std::fs::write(&file, "four\n").unwrap();
        wait(project.disk_changes(next(&mut rx)));
        wait(project.resolve_conflict(doc, true)).unwrap();
        let snap = project.doc_snapshot(doc).unwrap();
        assert_eq!((snap.text.as_str(), snap.dirty, snap.conflict), ("mine again\n", true, false), "kept: the next save overwrites");

        // The last window gone, the project is no longer watched.
        drop(watching);
        assert!(shell.watches.all.lock().unwrap().is_empty());
    }

    #[test]
    fn manifests_and_lockfiles_are_told_apart() {
        assert!(is_manifest(std::path::Path::new("/p/Cargo.toml")) && is_manifest(std::path::Path::new("/p/.absinthe/run.toml")));
        assert!(!is_manifest(std::path::Path::new("/p/Cargo.lock")) && is_dep_file(std::path::Path::new("/p/Cargo.lock")));
        assert!(!is_dep_file(std::path::Path::new("/p/src/main.rs")));
    }
}
