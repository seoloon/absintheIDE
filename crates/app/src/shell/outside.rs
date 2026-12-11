//! « Modifié hors de la copie de session pendant le tour » (conception §4.7, `agents::outside` of Tauri): a command can
//! write anywhere (no sandbox on Windows), so a change of a project file during a turn that neither the core nor a user
//! terminal made is said in the session.
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_core::fs::{DirEntry, Fs};
use absinthe_core::ids::WorkspaceId;
use absinthe_core::trust::canonical;
use absinthe_i18n::tr;

use super::Shell;

/// A write of the core is reported by the watcher within this long (its 100 ms bursts, a slow disk).
const OWN_WRITE: Duration = Duration::from_secs(2);

/// The paths the core wrote (saves, accepted proposals, renames, the explorer), and when.
#[derive(Default)]
pub struct Written(Mutex<HashMap<PathBuf, Instant>>);

impl Written {
    pub(super) fn record(&self, p: &Path) {
        self.0.lock().unwrap().insert(p.to_path_buf(), Instant::now());
    }
}

/// The core's `Fs`: records what it changes.
pub struct RecordingFs<F> {
    pub inner: F,
    pub written: Arc<Written>,
}

#[async_trait::async_trait]
impl<F: Fs> Fs for RecordingFs<F> {
    async fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        self.inner.read(p).await
    }
    async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        self.written.record(p);
        self.inner.write_atomic(p, data).await
    }
    async fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntry>> {
        self.inner.read_dir(p).await
    }
    async fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.written.record(from);
        self.written.record(to);
        self.inner.rename(from, to).await
    }
    async fn remove_to_trash(&self, p: &Path) -> io::Result<()> {
        self.written.record(p);
        self.inner.remove_to_trash(p).await
    }
    async fn create_dir(&self, p: &Path) -> io::Result<()> {
        self.written.record(p);
        self.inner.create_dir(p).await
    }
    async fn create_file(&self, p: &Path) -> io::Result<()> {
        self.written.record(p);
        self.inner.create_file(p).await
    }
}

/// The changed paths of the project at `root` the core did not write lately, `/`-separated, sorted, once each.
fn outside_changes(root: &Path, paths: &[PathBuf], written: &Written, now: Instant) -> Vec<String> {
    let mut w = written.0.lock().unwrap();
    w.retain(|_, at| now.saturating_duration_since(*at) < OWN_WRITE);
    // The temporary file of the core's own saves (`fs::temp_path`: `.<name>.absinthe-<pid>-<nonce>-<n>.tmp`).
    let own_tmp = format!(".absinthe-{}-", std::process::id());
    let is_own_tmp = |p: &Path| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.') && n.ends_with(".tmp") && n.contains(&own_tmp));
    let out: BTreeSet<String> = paths.iter().filter(|p| !w.contains_key(*p) && !is_own_tmp(p)).filter_map(|p| p.strip_prefix(root).ok()).map(|r| r.to_string_lossy().replace('\\', "/")).filter(|r| !r.is_empty()).collect();
    out.into_iter().collect()
}

impl Shell {
    /// A burst of changes of project `ws` at `root` (noise and `.git` left out): said in each of its sessions in a turn,
    /// unless the core wrote them or a terminal of the project runs a command. Once per project, whatever its windows.
    pub(super) async fn changed_outside(&self, ws: WorkspaceId, root: &Path, paths: &[PathBuf]) {
        // Never starts the agents: without them no session is in a turn.
        let Some(agents) = self.agents.get() else { return };
        let busy: Vec<_> = agents.manager().list().into_iter().filter(|i| i.state.in_turn()).collect();
        if busy.is_empty() {
            return;
        }
        let project = canonical(root);
        let sessions: Vec<_> = busy.into_iter().filter(|i| i.project == project).collect();
        let changed = outside_changes(root, paths, &self.written, Instant::now());
        if sessions.is_empty() || changed.is_empty() {
            return;
        }
        // shortcut: a change made while a terminal of the project runs a command cannot be told from the agent's, so
        // none is said then; tell them apart by the writing process if it proves too quiet.
        let terminals = self.terminals.clone();
        let running = tokio::task::spawn_blocking(move || terminals.running_children(&terminals.of(ws))).await.unwrap_or_default();
        if !running.is_empty() {
            return;
        }
        let text = tr!("rs.app.outside.changed_outside_the_session_copy", a0 = changed.join(", "));
        for s in sessions {
            let _ = agents.manager().note(&s.id, text.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::{outside_changes, Written};
    use crate::shell::Shell;

    #[test]
    fn only_changes_the_core_did_not_write_are_reported() {
        let root = PathBuf::from("/p");
        let written = Written::default();
        let now = Instant::now();
        written.0.lock().unwrap().insert(root.join("saved.rs"), now - Duration::from_millis(300));
        written.0.lock().unwrap().insert(root.join("long-ago.rs"), now - Duration::from_secs(10));
        let paths = [root.join("saved.rs"), root.join("long-ago.rs"), root.join("src").join("b.rs"), root.join("src").join("b.rs"), PathBuf::from("/elsewhere/x")];
        assert_eq!(outside_changes(&root, &paths, &written, now), ["long-ago.rs", "src/b.rs"]);
        // A save goes through a temporary file next to its target: the core's, never reported; another process's is.
        let tmp = |pid: u32| root.join("src").join(format!(".b.rs.absinthe-{pid}-1796498614837000000-3.tmp"));
        assert_eq!(outside_changes(&root, &[tmp(std::process::id()), tmp(std::process::id() + 1)], &written, now), [format!("src/.b.rs.absinthe-{}-1796498614837000000-3.tmp", std::process::id() + 1)]);
        assert!(!written.0.lock().unwrap().contains_key(&root.join("long-ago.rs")), "old writes are forgotten");
    }

    /// The shell's own `fs` records: what the explorer, a save or the Git panel writes is never taken for an agent's.
    #[test]
    fn the_shell_s_writes_are_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let data = tempfile::tempdir().unwrap();
        let shell = Shell::new(data.path().to_path_buf());
        let project = shell.open_project(root.clone());
        let wait = |f| futures::executor::block_on(f);
        wait(project.create(&root.join("a.txt"), false)).unwrap().unwrap();
        // Any bytes are kept: a `.gitignore` that is not UTF-8 is never taken for an empty one.
        std::fs::write(root.join(".gitignore"), b"target\r\n# \xff").unwrap();
        futures::executor::block_on(project.git_ignore(root.clone(), "a[1].txt".into())).unwrap();
        assert_eq!(std::fs::read(root.join(".gitignore")).unwrap(), b"target\r\n# \xff\r\n/a\\[1\\].txt\r\n");
        let changed = [root.join("a.txt"), root.join(".gitignore"), root.join("theirs.txt")];
        assert_eq!(outside_changes(&root, &changed, &Arc::clone(&shell.written), Instant::now()), ["theirs.txt"]);
    }
}
