mod support;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use absinthe_docker::DockerState;
use absinthe_docker::logs::Follower;
use absinthe_docker::watch::Watcher;
use absinthe_docker::Engine;
use support::{Fake, ten_lines};

const SHORT: Duration = Duration::from_millis(20);

async fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    for _ in 0..400 {
        if let Some(v) = f() {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condition not reached in 4 s");
}

#[tokio::test]
async fn event_burst_reloads_once() {
    let fake = Fake::start().await;
    let w = Watcher::start(fake.endpoint(), None, SHORT, SHORT);
    fake.events_listening(1).await;
    until(|| matches!(w.view().state, DockerState::Running { .. }).then_some(())).await;
    assert_eq!(fake.list_calls.load(SeqCst), 1);
    for _ in 0..20 {
        fake.event();
    }
    until(|| (fake.list_calls.load(SeqCst) >= 2).then_some(())).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(fake.list_calls.load(SeqCst), 2, "twenty events, one reload");
}

#[tokio::test]
async fn watcher_goes_stopped_then_running_again() {
    let fake = Fake::start().await;
    let w = Watcher::start(fake.endpoint(), None, SHORT, SHORT);
    let mut rx = w.subscribe();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let s = seen.clone();
    tokio::spawn(async move {
        while rx.changed().await.is_ok() {
            s.lock().unwrap().push(matches!(rx.borrow().state, DockerState::Running { .. }));
        }
    });
    fake.events_listening(1).await;
    until(|| seen.lock().unwrap().contains(&true).then_some(())).await;
    fake.cut_events();
    fake.events_listening(2).await;
    until(|| (seen.lock().unwrap().as_slice() == [true, false, true]).then_some(())).await;
}

#[tokio::test]
async fn log_stream_reconnects() {
    let fake = Fake::start().await;
    *fake.logs.lock().unwrap() = ten_lines();
    *fake.log_cut_after.lock().unwrap() = Some(5);
    let engine = Arc::new(Engine::connect(&fake.endpoint()).unwrap());
    let f = Follower::start(engine, "a1".into(), SHORT);
    let lines = until(|| Some(f.read_from(0).0).filter(|l| l.len() >= 10)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let texts: Vec<_> = f.read_from(0).0.into_iter().map(|l| l.text).collect();
    assert_eq!(texts, (0..10).map(|i| format!("line {i}")).collect::<Vec<_>>(), "no line lost, none twice");
    assert_eq!(lines[0].ts, "2026-12-06T10:00:00.100000000Z");
    assert_eq!(fake.log_calls.load(SeqCst), 2);
}
