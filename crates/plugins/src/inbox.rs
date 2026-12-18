//! What reaches a plugin between its calls: events, its programs' output, its connections' data, its timers. Kept until the application
//! delivers it (`Plugin::deliver`); what arrives meanwhile is merged, so a busy plugin is never flooded.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

/// Output of one program (or data of one connection) waiting to be delivered, at most: beyond, it is no longer read.
pub(crate) const WAITING: usize = 1 << 20;
/// What a piece of output costs besides its bytes: tiny pieces of two streams cannot be joined.
const PIECE: usize = 64;

pub(crate) enum Item {
    Event { kind: String, path: String },
    Output { id: u32, stderr: bool, data: Vec<u8> },
    Exit { id: u32, code: Option<i32> },
    Data { id: u32, data: Vec<u8> },
    Closed(u32),
    Timer(u32),
}

/// Whose bytes wait: programs and connections are numbered apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Program(u32),
    Socket(u32),
}

#[derive(Default)]
struct Waiting {
    items: VecDeque<Item>,
    /// Bytes waiting, by program or connection.
    bytes: HashMap<Source, usize>,
    /// The plugin stopped: nothing is kept, no reader waits.
    closed: bool,
}

/// A plugin's box: cloned by its timers and programs' readers.
#[derive(Clone)]
pub struct Inbox {
    waiting: Arc<(Mutex<Waiting>, Condvar)>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Inbox {
    pub(crate) fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Inbox { waiting: Arc::default(), wake: Arc::new(wake) }
    }

    /// An editor event; the same one already waiting is not added again.
    pub fn event(&self, kind: &str, path: &str) {
        self.put(|w| {
            let same = w.items.iter().any(|i| matches!(i, Item::Event { kind: k, path: p } if k == kind && p == path));
            (!same).then(|| Item::Event { kind: kind.into(), path: path.into() })
        });
    }

    /// Joined to the program's output just before it, when that is still waiting.
    pub(crate) fn output(&self, id: u32, stderr: bool, data: Vec<u8>) {
        self.put(|w| {
            *w.bytes.entry(Source::Program(id)).or_default() += data.len() + PIECE;
            match w.items.back_mut() {
                Some(Item::Output { id: last, stderr: s, data: before }) if *last == id && *s == stderr => {
                    before.extend_from_slice(&data);
                    None
                }
                _ => Some(Item::Output { id, stderr, data }),
            }
        });
    }

    /// `join`: a stream (TCP), joined to the connection's data just before it when that still waits; a datagram (UDP)
    /// is kept whole.
    pub(crate) fn socket_data(&self, id: u32, data: Vec<u8>, join: bool) {
        self.put(|w| {
            *w.bytes.entry(Source::Socket(id)).or_default() += data.len() + PIECE;
            match w.items.back_mut() {
                Some(Item::Data { id: last, data: before }) if join && *last == id => {
                    before.extend_from_slice(&data);
                    None
                }
                _ => Some(Item::Data { id, data }),
            }
        });
    }

    pub(crate) fn socket_closed(&self, id: u32) {
        self.put(|_| Some(Item::Closed(id)));
    }

    pub(crate) fn exit(&self, id: u32, code: Option<i32>) {
        self.put(|_| Some(Item::Exit { id, code }));
    }

    /// A tick already waiting is not added again.
    pub(crate) fn timer(&self, id: u32) {
        self.put(|w| (!w.items.iter().any(|i| matches!(i, Item::Timer(t) if *t == id))).then_some(Item::Timer(id)));
    }

    fn put(&self, item: impl FnOnce(&mut Waiting) -> Option<Item>) {
        {
            let mut w = self.waiting.0.lock().unwrap();
            if w.closed {
                return;
            }
            if let Some(item) = item(&mut w) {
                w.items.push_back(item);
            }
        }
        (self.wake)();
    }

    /// Everything waiting, in order; the readers waiting for room go on.
    pub(crate) fn take(&self) -> Vec<Item> {
        let mut w = self.waiting.0.lock().unwrap();
        w.bytes.clear();
        let items = w.items.drain(..).collect();
        self.waiting.1.notify_all();
        items
    }

    /// Waits while `WAITING` bytes of `source` are not delivered yet.
    pub(crate) fn wait_room(&self, source: Source) {
        let w = self.waiting.0.lock().unwrap();
        let _w = self.waiting.1.wait_while(w, |w| !w.closed && w.bytes.get(&source).is_some_and(|b| *b >= WAITING)).unwrap();
    }

    /// The plugin stopped: what waits is dropped and its programs' readers go on (to their end).
    pub(crate) fn close(&self) {
        let mut w = self.waiting.0.lock().unwrap();
        (w.closed, w.items, w.bytes) = (true, VecDeque::new(), HashMap::new());
        self.waiting.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn output_of_one_program_is_joined_in_order() {
        let inbox = Inbox::new(|| {});
        inbox.output(1, false, b"a".to_vec());
        inbox.output(1, false, b"b".to_vec());
        inbox.output(1, true, b"c".to_vec());
        inbox.exit(1, Some(0));
        let items = inbox.take();
        assert!(matches!(&items[..], [Item::Output { data, .. }, Item::Output { stderr: true, .. }, Item::Exit { .. }] if data == b"ab"));
    }

    #[test]
    fn a_noisy_program_waits_for_a_slow_plugin() {
        let inbox = Inbox::new(|| {});
        inbox.output(1, false, vec![0; WAITING]);
        let (done, waited) = std::sync::mpsc::channel();
        let reader = inbox.clone();
        std::thread::spawn(move || {
            reader.wait_room(Source::Program(1));
            let _ = done.send(());
        });
        assert!(waited.recv_timeout(Duration::from_millis(100)).is_err(), "no room while 1 MiB waits");
        inbox.take();
        assert!(waited.recv_timeout(Duration::from_secs(2)).is_ok());
    }

    /// A reader waiting for room when the plugin stops must not wait forever.
    #[test]
    fn a_closed_box_frees_its_readers() {
        let inbox = Inbox::new(|| {});
        inbox.output(1, false, vec![0; WAITING]);
        let (done, waited) = std::sync::mpsc::channel();
        let reader = inbox.clone();
        std::thread::spawn(move || {
            reader.wait_room(Source::Program(1));
            let _ = done.send(());
        });
        inbox.close();
        assert!(waited.recv_timeout(Duration::from_secs(2)).is_ok());
        inbox.output(1, false, vec![1]);
        assert!(inbox.take().is_empty(), "nothing is kept once closed");
    }

    #[test]
    fn udp_datagrams_are_not_joined() {
        let inbox = Inbox::new(|| {});
        inbox.socket_data(1, b"a".to_vec(), false);
        inbox.socket_data(1, b"b".to_vec(), false);
        assert_eq!(inbox.take().len(), 2);
        inbox.socket_data(2, b"a".to_vec(), true);
        inbox.socket_data(2, b"b".to_vec(), true);
        assert!(matches!(&inbox.take()[..], [Item::Data { data, .. }] if data == b"ab"));
    }

    #[test]
    fn a_socket_and_a_program_with_the_same_id_wait_apart() {
        let inbox = Inbox::new(|| {});
        inbox.output(1, false, vec![0; WAITING]);
        let (done, waited) = std::sync::mpsc::channel();
        let reader = inbox.clone();
        std::thread::spawn(move || {
            reader.wait_room(Source::Socket(1));
            let _ = done.send(());
        });
        assert!(waited.recv_timeout(Duration::from_secs(2)).is_ok(), "program 1's output is not connection 1's");
    }

    /// Tiny pieces of two streams cannot be joined: each costs more than its bytes.
    #[test]
    fn tiny_interleaved_pieces_count_their_cost() {
        let inbox = Inbox::new(|| {});
        for i in 0..WAITING / 32 {
            inbox.output(1, i % 2 == 0, vec![0]);
        }
        let (done, waited) = std::sync::mpsc::channel();
        let reader = inbox.clone();
        std::thread::spawn(move || {
            reader.wait_room(Source::Program(1));
            let _ = done.send(());
        });
        assert!(waited.recv_timeout(Duration::from_millis(100)).is_err(), "32 Ki pieces are worth more than 1 MiB");
        inbox.take();
        assert!(waited.recv_timeout(Duration::from_secs(2)).is_ok());
    }
}
