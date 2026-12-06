//! Following a container's log: a ring buffer in the core (10 000 lines), and a reconnection that resumes from the last
//! line received without a hole or a duplicate.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;

use crate::engine::Engine;
use crate::model::{DockerError, LogLine};

const CAPACITY: usize = 10_000;

#[derive(Default)]
pub struct LogBuffer {
    lines: VecDeque<LogLine>,
    /// Sequence number of `lines[0]`.
    first: u64,
}

impl LogBuffer {
    fn push(&mut self, line: LogLine) {
        if self.lines.len() == CAPACITY {
            self.lines.pop_front();
            self.first += 1;
        }
        self.lines.push_back(line);
    }

    /// The lines from sequence `seq` on (those already dropped are skipped) and the sequence to ask next.
    pub fn read_from(&self, seq: u64) -> (Vec<LogLine>, u64) {
        let skip = seq.saturating_sub(self.first) as usize;
        (self.lines.iter().skip(skip).cloned().collect(), self.first + self.lines.len() as u64)
    }
}

pub struct Follower {
    buffer: Arc<Mutex<LogBuffer>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Follower {
    /// `retry`: first wait before reconnecting (doubles up to 30 s, back to `retry` once lines flow again).
    pub fn start(engine: Arc<Engine>, id: String, retry: Duration) -> Follower {
        let buffer = Arc::new(Mutex::new(LogBuffer::default()));
        let task = tokio::spawn(follow(engine, id, buffer.clone(), retry));
        Follower { buffer, task }
    }

    pub fn read_from(&self, seq: u64) -> (Vec<LogLine>, u64) {
        self.buffer.lock().unwrap().read_from(seq)
    }

    /// A handle that reads the buffer without owning the following (for the task that sends batches).
    pub fn reader(&self) -> LogReader {
        LogReader(self.buffer.clone())
    }
}

pub struct LogReader(Arc<Mutex<LogBuffer>>);

impl LogReader {
    pub fn read_from(&self, seq: u64) -> (Vec<LogLine>, u64) {
        self.0.lock().unwrap().read_from(seq)
    }
}

async fn follow(engine: Arc<Engine>, id: String, buffer: Arc<Mutex<LogBuffer>>, retry: Duration) {
    let mut wait = retry;
    // Timestamp of the last line kept, and the texts kept with exactly that timestamp (the engine's `since` is in
    // whole seconds: a reconnection replays them).
    let mut last = String::new();
    let mut at_last: Vec<String> = Vec::new();
    loop {
        let mut replay = at_last.clone();
        let mut stream = std::pin::pin!(engine.logs(&id, epoch_seconds(&last), true));
        while let Some(item) = stream.next().await {
            let line = match item {
                Ok(l) => l,
                // Gone (removed container): nothing to reconnect to.
                Err(DockerError::Engine { .. }) => return,
                Err(_) => break,
            };
            if line.ts < last {
                continue;
            }
            if line.ts == last {
                if let Some(i) = replay.iter().position(|t| *t == line.text) {
                    replay.remove(i);
                    continue;
                }
                at_last.push(line.text.clone());
            } else {
                last = line.ts.clone();
                at_last = vec![line.text.clone()];
            }
            wait = retry;
            buffer.lock().unwrap().push(line);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}

/// `2026-12-06T10:15:30.123456789Z` → whole seconds since the epoch (0 when empty or unreadable).
// shortcut: `Z` timestamps only, as the engine writes them; a zone offset would need a date library.
fn epoch_seconds(ts: &str) -> i32 {
    let n = |r: std::ops::Range<usize>| ts.get(r).and_then(|s| s.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d), Some(h), Some(mi), Some(s)) = (n(0..4), n(5..7), n(8..10), n(11..13), n(14..16), n(17..19)) else { return 0 };
    // Days since 1970-01-01 (Howard Hinnant's civil-date algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (days * 86_400 + h * 3600 + mi * 60 + s) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_seconds_known_dates() {
        assert_eq!(epoch_seconds("1970-01-01T00:00:00.000000000Z"), 0);
        assert_eq!(epoch_seconds("2026-12-06T10:15:30.5Z"), 1_796_552_130);
        assert_eq!(epoch_seconds(""), 0);
    }

    #[test]
    fn buffer_is_a_ring() {
        let mut b = LogBuffer::default();
        for i in 0..CAPACITY + 5 {
            b.push(LogLine { ts: i.to_string(), stream: crate::model::LogStream::Out, text: String::new() });
        }
        let (lines, next) = b.read_from(0);
        assert_eq!((lines.len(), lines[0].ts.as_str(), next), (CAPACITY, "5", CAPACITY as u64 + 5));
        assert!(b.read_from(next).0.is_empty());
    }
}
