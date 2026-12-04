//! When the status is read again (conception §2.3): requests (a file saved, the git dir changed, a write done) are
//! grouped until 300 ms pass without one, and never two statuses run at once for a repository: a request made while
//! one runs gives exactly one more, after it.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use crate::errors::GitError;
use crate::repo::Repo;
use crate::status::Status;

/// Quiet time that ends a burst (a `git checkout` of 500 files is one refresh).
pub const QUIET: Duration = Duration::from_millis(300);
/// A steady stream of changes (a build writing files) still refreshes this often.
pub const MAX_WAIT: Duration = Duration::from_secs(2);

/// Reads the status of a repository on request, in a task of its own that ends with the `Refresher`.
pub struct Refresher {
    // Capacity 1: requests while one is pending are the same request.
    tx: mpsc::Sender<()>,
}

impl Refresher {
    /// `publish` gets each status read (or why it could not be).
    pub fn spawn(repo: Repo, publish: impl Fn(Result<Status, GitError>) + Send + Sync + 'static) -> Refresher {
        let (tx, rx) = mpsc::channel(1);
        tokio::spawn(run(repo, rx, Arc::new(publish)));
        Refresher { tx }
    }

    pub fn request(&self) {
        let _ = self.tx.try_send(());
    }
}

async fn run(repo: Repo, mut rx: mpsc::Receiver<()>, publish: Arc<dyn Fn(Result<Status, GitError>) + Send + Sync>) {
    while rx.recv().await.is_some() {
        let start = tokio::time::Instant::now();
        loop {
            match tokio::time::timeout(QUIET, rx.recv()).await {
                Ok(Some(())) if start.elapsed() < MAX_WAIT => continue,
                // The `Refresher` is gone: so is the project.
                Ok(None) => return,
                _ => break,
            }
        }
        // Requests made from here on wait in the channel: one more status once this one is published.
        publish(repo.status().await);
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::runner::{BoxFuture, GitOutput, GitRunner};

    /// Counts `git status` calls, each taking 100 ms; how many ran at once at most.
    #[derive(Default)]
    struct Counter {
        calls: AtomicUsize,
        running: AtomicUsize,
        most: AtomicUsize,
    }

    struct FakeGit(Arc<Counter>);

    impl GitRunner for FakeGit {
        fn run(&self, _: &Path, _: &[OsString], _: Option<Vec<u8>>, _: bool, _: CancellationToken) -> BoxFuture<'static, io::Result<GitOutput>> {
            let c = self.0.clone();
            Box::pin(async move {
                c.calls.fetch_add(1, Ordering::SeqCst);
                let now = c.running.fetch_add(1, Ordering::SeqCst) + 1;
                c.most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(100)).await;
                c.running.fetch_sub(1, Ordering::SeqCst);
                Ok(GitOutput { status: 0, stdout: b"# branch.oid abc\0# branch.head main\0".to_vec(), stderr: String::new() })
            })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn burst_runs_one_status_then_one_more() {
        let counter = Arc::new(Counter::default());
        let dir = PathBuf::from("/nowhere");
        let repo = Repo { root: dir.clone(), git_dir: dir.join(".git"), common_dir: dir.join(".git"), runner: Arc::new(FakeGit(counter.clone())) };
        let published = Arc::new(Mutex::new(Vec::new()));
        let sink = published.clone();
        let refresher = Refresher::spawn(repo, move |s| sink.lock().unwrap().push(s.map(|s| s.branch)));
        let sleep = |ms| tokio::time::sleep(Duration::from_millis(ms));

        // A burst (a checkout): 20 requests 10 ms apart, then quiet.
        for _ in 0..20 {
            refresher.request();
            sleep(10).await;
        }
        sleep(QUIET.as_millis() as u64 + 10).await;
        // The status (100 ms) now runs: requests made meanwhile are merged into one more.
        sleep(20).await;
        assert_eq!(counter.calls.load(Ordering::SeqCst), 1, "one status for the burst");
        for _ in 0..5 {
            refresher.request();
            sleep(10).await;
        }
        sleep(2_000).await;
        assert_eq!(counter.calls.load(Ordering::SeqCst), 2, "exactly one more after the status in flight");
        assert_eq!(counter.most.load(Ordering::SeqCst), 1, "never two statuses at once");
        assert_eq!(*published.lock().unwrap(), vec![Ok(Some("main".to_string())), Ok(Some("main".to_string()))]);

        // A status asked elsewhere (a loss to name) while the refresh reads one waits for it: still one at a time.
        let repo = Repo { root: dir.clone(), git_dir: dir.join(".git"), common_dir: dir.join(".git"), runner: Arc::new(FakeGit(counter.clone())) };
        refresher.request();
        sleep(QUIET.as_millis() as u64 + 10).await;
        let _ = repo.status().await;
        sleep(500).await;
        assert_eq!(counter.calls.load(Ordering::SeqCst), 4);
        assert_eq!(counter.most.load(Ordering::SeqCst), 1, "a second status waited for the refresh's");

        // Nothing requested: nothing runs.
        sleep(10_000).await;
        assert_eq!(counter.calls.load(Ordering::SeqCst), 4);
    }
}
