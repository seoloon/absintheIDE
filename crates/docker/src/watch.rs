//! The core's picture of the engine: an up-to-date snapshot kept by the engine's own events (no polling), reloaded
//! once per burst, and a reconnection when the engine goes away and comes back.
use std::sync::Arc;
use std::time::Duration;

use futures_util::{FutureExt, StreamExt};
use serde::Serialize;
use tokio::sync::watch;

use crate::detect::DockerState;
use crate::engine::Engine;
use crate::model::DockerSnapshot;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DockerView {
    pub state: DockerState,
    /// The last snapshot loaded (kept while `Stopped`, so the panel does not empty during a restart).
    pub snapshot: Option<DockerSnapshot>,
}

pub struct Watcher {
    rx: watch::Receiver<DockerView>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Watcher {
    /// `burst`: events closer than this reload once (200 ms in the app); `retry`: first reconnection wait (1 s in the
    /// app, doubling up to 30 s).
    pub fn start(endpoint: String, context: Option<String>, burst: Duration, retry: Duration) -> Watcher {
        let (tx, rx) = watch::channel(DockerView { state: DockerState::Stopped { app: None }, snapshot: None });
        Watcher { rx, task: tokio::spawn(run(endpoint, context, burst, retry, tx)) }
    }

    pub fn subscribe(&self) -> watch::Receiver<DockerView> {
        self.rx.clone()
    }

    pub fn view(&self) -> DockerView {
        self.rx.borrow().clone()
    }
}

async fn run(endpoint: String, context: Option<String>, burst: Duration, retry: Duration, tx: watch::Sender<DockerView>) {
    let mut wait = retry;
    loop {
        if session(&endpoint, &context, burst, &tx, &mut wait, retry).await.is_none() {
            tx.send_modify(|v| v.state = DockerState::Stopped { app: None });
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}

/// One connection's life; `None` when it could not start or ended.
async fn session(endpoint: &str, context: &Option<String>, burst: Duration, tx: &watch::Sender<DockerView>, wait: &mut Duration, retry: Duration) -> Option<()> {
    let engine = Arc::new(Engine::connect(endpoint).ok()?);
    // Listening starts before the first snapshot, so nothing that changes in between is missed.
    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();
    let events = tokio::spawn({
        let engine = engine.clone();
        async move {
            let mut s = std::pin::pin!(engine.events());
            while let Some(Ok(())) = s.next().await {
                if ev_tx.send(()).is_err() {
                    break;
                }
            }
        }
    });
    let result = async {
        let version = engine.version().await.ok()?;
        let publish = |snapshot: DockerSnapshot| {
            let state = DockerState::Running { version: version.clone(), context: context.clone(), endpoint: endpoint.to_string() };
            tx.send_replace(DockerView { state, snapshot: Some(snapshot) });
        };
        publish(engine.snapshot().await.ok()?);
        *wait = retry;
        while ev_rx.recv().await.is_some() {
            tokio::time::sleep(burst).await;
            while ev_rx.recv().now_or_never().flatten().is_some() {}
            publish(engine.snapshot().await.ok()?);
        }
        None
    }
    .await;
    events.abort();
    result
}
