//! A query's result as it streams: the driver fills a small channel (so it waits when nobody reads: the server waits
//! too), the handle keeps only the rows asked for, and can stop the query at any moment.
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::mpsc;

/// A cell larger than this is cut (`Cell::Truncated`).
pub const MAX_CELL: usize = 1 << 20;
/// What one result keeps in memory at most.
pub const MAX_RESULT_BYTES: usize = 64 << 20;
/// Rows per batch, or what 16 ms collect.
pub const BATCH_ROWS: usize = 500;
pub const BATCH_TIME: Duration = Duration::from_millis(16);

/// Values come as the server formats them (text protocol), so any type shows as in `psql` / `mysql`.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Cell {
    Null,
    Text { text: String },
    /// Longer than `MAX_CELL`: the start, and the full length in bytes.
    Truncated { head: String, len: usize },
}

impl Cell {
    pub fn text(s: impl Into<String>) -> Cell {
        let s: String = s.into();
        if s.len() <= MAX_CELL {
            return Cell::Text { text: s };
        }
        let mut cut = MAX_CELL;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        Cell::Truncated { head: s[..cut].to_string(), len: s.len() }
    }

    fn size(&self) -> usize {
        match self {
            Cell::Null => 1,
            Cell::Text { text } => text.len(),
            Cell::Truncated { head, .. } => head.len(),
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    pub ty: String,
}

pub type Row = Vec<Cell>;

/// What a driver sends, in order: `Columns` (if the statement returns rows), `Rows` batches, then `Done` or `Failed`.
#[derive(Debug)]
pub enum Event {
    Columns(Vec<Column>),
    Rows(Vec<Row>),
    Done { affected: Option<u64> },
    Failed { message: String, position: Option<usize> },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum QueryState {
    Running,
    /// More rows are waiting at the server: nothing is read until `more` or `all`.
    Paused { rows: usize },
    Done { rows: usize, affected: Option<u64>, duration_ms: u64 },
    Cancelled,
    Failed { message: String, position: Option<usize> },
}

pub struct QueryHandle {
    rx: mpsc::Receiver<Event>,
    cancel: Box<dyn Fn() + Send + Sync>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub state: QueryState,
    /// A batch not yet fully taken (the one that crossed what was asked).
    pending: std::collections::VecDeque<Row>,
    finished: Option<(Option<u64>, Duration)>,
    bytes: usize,
    started: Instant,
}

impl QueryHandle {
    /// `cancel` stops the query at the server (and wakes the driver if it waits for room in the channel).
    pub fn new(rx: mpsc::Receiver<Event>, cancel: Box<dyn Fn() + Send + Sync>) -> Self {
        Self { rx, cancel, columns: Vec::new(), rows: Vec::new(), state: QueryState::Running, pending: Default::default(), finished: None, bytes: 0, started: Instant::now() }
    }

    /// Reads until `n` more rows are held, the result ends, or the memory cap is reached.
    pub async fn more(&mut self, n: usize) {
        if !matches!(self.state, QueryState::Running | QueryState::Paused { .. }) {
            return;
        }
        let target = self.rows.len() + n;
        loop {
            while self.rows.len() < target && self.bytes < MAX_RESULT_BYTES {
                let Some(row) = self.pending.pop_front() else { break };
                self.bytes += row.iter().map(Cell::size).sum::<usize>();
                self.rows.push(row);
            }
            if self.rows.len() >= target || self.bytes >= MAX_RESULT_BYTES {
                return self.pause();
            }
            if let Some((affected, took)) = self.finished {
                self.state = QueryState::Done { rows: self.rows.len(), affected, duration_ms: took.as_millis() as u64 };
                return;
            }
            match self.rx.recv().await {
                Some(Event::Columns(c)) => self.columns = c,
                Some(Event::Rows(r)) => self.pending.extend(r),
                Some(Event::Done { affected }) => self.finished = Some((affected, self.started.elapsed())),
                Some(Event::Failed { message, position }) => return self.state = QueryState::Failed { message, position },
                // The driver ended without saying so: it was stopped.
                None => return self.state = QueryState::Cancelled,
            }
        }
    }

    fn pause(&mut self) {
        // Everything was read when nothing is left in the batch and the driver said it was done.
        self.state = match self.finished {
            Some((affected, took)) if self.pending.is_empty() => QueryState::Done { rows: self.rows.len(), affected, duration_ms: took.as_millis() as u64 },
            _ => QueryState::Paused { rows: self.rows.len() },
        };
    }

    /// Everything, up to `cap` rows.
    pub async fn all(&mut self, cap: usize) {
        self.more(cap.saturating_sub(self.rows.len())).await;
    }

    /// Stops the query; what was read stays, marked cancelled. A finished result stays as it is.
    pub fn cancel(&mut self) {
        if matches!(self.state, QueryState::Running | QueryState::Paused { .. }) {
            (self.cancel)();
            self.rx.close();
            self.state = QueryState::Cancelled;
        }
    }
}

impl Drop for QueryHandle {
    fn drop(&mut self) {
        if matches!(self.state, QueryState::Running | QueryState::Paused { .. }) {
            (self.cancel)();
        }
    }
}

/// A stop signal shared by a handle and the task that feeds it: raised once, seen by a task that waits for room.
#[derive(Default)]
pub struct Stop {
    raised: std::sync::atomic::AtomicBool,
    finished: std::sync::atomic::AtomicBool,
    notify: tokio::sync::Notify,
}

impl Stop {
    pub fn raise(&self) {
        self.raised.store(true, std::sync::atomic::Ordering::Relaxed);
        self.notify.notify_waiters();
    }

    /// The task that feeds the handle is over: there is nothing left to stop at the server (a late cancel request
    /// would hit whatever runs next on the connection).
    pub fn finish(&self) {
        self.finished.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn is_raised(&self) -> bool {
        self.raised.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn raised(&self) {
        loop {
            let waiting = self.notify.notified();
            if self.is_raised() {
                return;
            }
            waiting.await;
        }
    }

    /// Sends `ev` unless stopped first (or the reader is gone): whether it went.
    pub async fn send(&self, tx: &mpsc::Sender<Event>, ev: Event) -> bool {
        tokio::select! {
            r = tx.send(ev) => r.is_ok(),
            () = self.raised() => false,
        }
    }
}
