//! A tiny Docker engine over TCP: just the routes the crate reads, with controllable events and log streams.
#![allow(dead_code)]
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

/// 2026-12-06T10:00:00Z.
pub const BASE: i32 = 1_796_551_200;

pub struct Fake {
    pub addr: SocketAddr,
    pub list_calls: AtomicUsize,
    pub event_conns: AtomicUsize,
    pub log_calls: AtomicUsize,
    /// `true`: send an event to every events connection; `false`: close them.
    events: broadcast::Sender<bool>,
    pub containers: Mutex<String>,
    /// (whole seconds since the epoch, RFC 3339 timestamp, text), served from `since`.
    pub logs: Mutex<Vec<(i32, String, String)>>,
    /// The first logs connection ends after this many lines.
    pub log_cut_after: Mutex<Option<usize>>,
}

impl Fake {
    pub async fn start() -> Arc<Fake> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fake = Arc::new(Fake {
            addr: listener.local_addr().unwrap(),
            list_calls: 0.into(),
            event_conns: 0.into(),
            log_calls: 0.into(),
            events: broadcast::channel(256).0,
            containers: Mutex::new("[]".into()),
            logs: Mutex::default(),
            log_cut_after: Mutex::default(),
        });
        let f = fake.clone();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                tokio::spawn(f.clone().serve(sock));
            }
        });
        fake
    }

    pub fn endpoint(&self) -> String {
        format!("tcp://{}", self.addr)
    }

    pub fn event(&self) {
        let _ = self.events.send(true);
    }

    /// Closes every events connection (the engine restarting).
    pub fn cut_events(&self) {
        let _ = self.events.send(false);
    }

    /// Waits until `n` events connections have been made.
    pub async fn events_listening(&self, n: usize) {
        while self.event_conns.load(SeqCst) < n {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    async fn serve(self: Arc<Self>, mut sock: TcpStream) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            match sock.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        let target = text.split_whitespace().nth(1).unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        // `/v1.51/…` → `/…`
        let path = match path.strip_prefix("/v") {
            Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => &rest[rest.find('/').unwrap_or(rest.len())..],
            _ => path,
        };
        let json = |body: String| format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let reply = match path {
            "/_ping" => Some("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK".to_string()),
            "/version" => Some(json(r#"{"Version":"29.0.0","ApiVersion":"1.51"}"#.into())),
            "/containers/json" => {
                self.list_calls.fetch_add(1, SeqCst);
                Some(json(self.containers.lock().unwrap().clone()))
            }
            "/images/json" | "/networks" => Some(json("[]".into())),
            "/volumes" => Some(json(r#"{"Volumes":[],"Warnings":null}"#.into())),
            p if p.ends_with("/json") && p.starts_with("/containers/") => Some(json(r#"{"Id":"x","Config":{"Tty":false}}"#.into())),
            _ => None,
        };
        let stream_head = "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.docker.raw-stream\r\nConnection: close\r\n\r\n";
        if let Some(r) = reply {
            let _ = sock.write_all(r.as_bytes()).await;
        } else if path == "/events" {
            let mut rx = self.events.subscribe();
            self.event_conns.fetch_add(1, SeqCst);
            let _ = sock.write_all(stream_head.as_bytes()).await;
            while let Ok(true) = rx.recv().await {
                let ev = "{\"Type\":\"container\",\"Action\":\"start\",\"Actor\":{\"ID\":\"a1\"}}\n";
                if sock.write_all(ev.as_bytes()).await.is_err() {
                    break;
                }
            }
        } else if path.ends_with("/logs") {
            self.log_calls.fetch_add(1, SeqCst);
            let since: i32 = query.split('&').find_map(|kv| kv.strip_prefix("since=")).and_then(|v| v.parse().ok()).unwrap_or(0);
            let lines: Vec<_> = self.logs.lock().unwrap().iter().filter(|l| l.0 >= since).cloned().collect();
            let cut = self.log_cut_after.lock().unwrap().take().unwrap_or(usize::MAX);
            let _ = sock.write_all(stream_head.as_bytes()).await;
            for (n, (_, ts, line)) in lines.iter().enumerate() {
                if n >= cut {
                    return; // cut: the socket closes
                }
                let payload = format!("{ts} {line}\n");
                let mut frame = vec![1, 0, 0, 0];
                frame.extend((payload.len() as u32).to_be_bytes());
                frame.extend(payload.as_bytes());
                if sock.write_all(&frame).await.is_err() {
                    return;
                }
            }
            // `follow`: the container is still running, the stream stays open.
            std::future::pending::<()>().await;
        } else {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        }
    }
}

/// Ten lines, two per second from `BASE`, at `.1` and `.6`.
pub fn ten_lines() -> Vec<(i32, String, String)> {
    (0..10).map(|i| (BASE + i / 2, format!("2026-12-06T10:00:0{}.{}00000000Z", i / 2, if i % 2 == 0 { 1 } else { 6 }), format!("line {i}"))).collect()
}
