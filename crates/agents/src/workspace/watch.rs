//! Watching a session copy: bursts grouped over 300 ms (the core's `Debouncer`, conception §4.3) into the changed
//! paths, `/`-separated from the root. Build output and VCS folders are left out (`is_noise`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use absinthe_core::watch::{Debouncer, Instant, is_noise};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::slash;

/// Watching stops when it is dropped.
pub struct CopyWatch {
    _watcher: RecommendedWatcher,
}

/// Starts watching `root` (call from a tokio runtime). Each batch of changed paths goes to the receiver.
pub fn watch(root: &Path) -> notify::Result<(CopyWatch, UnboundedReceiver<Vec<String>>)> {
    let (tx, mut rx) = unbounded_channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        for p in res.map(|ev| ev.paths).unwrap_or_default() {
            let _ = tx.send(p);
        }
    })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    let (out, batches) = unbounded_channel();
    let root = root.to_path_buf();
    // macOS reports resolved paths (`/private/var/…` for `/var/…`): either form of the root is stripped.
    let real = root.canonicalize().unwrap_or_else(|_| root.clone());
    // Ends when the watcher (so its sender) is dropped, or the receiver.
    tokio::spawn(async move {
        let mut d = Debouncer::new(Duration::from_millis(300));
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
                    let Some(batch) = d.take_ready(Instant::now()) else { continue };
                    let files: Vec<String> = batch.iter().filter_map(|p| p.strip_prefix(&root).or_else(|_| p.strip_prefix(&real)).ok()).filter(|p| !p.as_os_str().is_empty() && !is_noise(p)).map(slash).collect();
                    if !files.is_empty() && out.send(files).is_err() {
                        break;
                    }
                }
            }
        }
    });
    Ok((CopyWatch { _watcher: watcher }, batches))
}
