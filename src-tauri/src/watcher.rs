//! One recursive file watcher per open project; bursts are grouped (100 ms) before being handled.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use absinthe_core::ids::WorkspaceId;
use absinthe_core::watch::{is_git_signal, is_noise, Debouncer, Instant};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub struct Watchers(Mutex<HashMap<WorkspaceId, RecommendedWatcher>>);

pub fn watch(app: &AppHandle, ws: WorkspaceId, root: PathBuf) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            for p in ev.paths.into_iter().filter(|p| !is_noise(p)) {
                let _ = tx.send(p);
            }
        }
    });
    let mut watcher = match watcher {
        Ok(w) => w,
        Err(e) => return eprintln!("watcher unavailable for {}: {e}", root.display()),
    };
    if let Err(e) = watcher.watch(&root, RecursiveMode::Recursive) {
        return eprintln!("cannot watch {}: {e}", root.display());
    }
    app.state::<Watchers>().0.lock().unwrap().insert(ws, watcher);

    let app = app.clone();
    // Ends when the watcher (and so the sender) is dropped by `unwatch`.
    tauri::async_runtime::spawn(async move {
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
                    if let Some(mut batch) = d.take_ready(Instant::now()) {
                        // Any change may change the Git status; the git dir's own (`is_git_signal`) only that.
                        crate::git::request(&app.state::<crate::state::Core>(), ws);
                        if batch.iter().any(|p| is_git_signal(p) && p.file_name().is_none_or(|f| f != "index")) {
                            crate::git::refresh_names(&app, ws);
                        }
                        batch.retain(|p| !is_git_signal(p));
                        let (handle, changed) = (app.clone(), batch.clone());
                        tauri::async_runtime::spawn(async move { crate::agents::outside::project_changed(&handle, ws, &changed).await });
                        app.state::<crate::state::Core>().palette.on_changes(ws, &batch);
                        if batch.iter().any(|p| crate::project::is_manifest(p)) {
                            crate::project::refresh(&app, ws);
                        }
                        crate::deps::on_changes(&app, ws, &batch);
                        if !batch.is_empty() {
                            crate::documents::on_disk_changes(&app, ws, batch).await;
                        }
                    }
                }
            }
        }
    });
}

pub fn unwatch(app: &AppHandle, ws: WorkspaceId) {
    app.state::<Watchers>().0.lock().unwrap().remove(&ws);
}
