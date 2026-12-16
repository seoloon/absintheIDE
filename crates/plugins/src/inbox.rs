//! What reaches a plugin between its calls: events, its programs' output, its timers. Kept until the application
//! delivers it (`Plugin::deliver`); what arrives meanwhile is merged, so a busy plugin is never flooded.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

/// Output of one program waiting to be delivered, at most: beyond, its pipe is no longer read.
pub(crate) const WAITING: usize = 1 << 20;

pub(crate) enum Item {
    Event { kind: String, path: String },
    Output { id: u32, stderr: bool, data: Vec<u8> },
    Exit { id: u32, code: Option<i32> },
    Timer(u32),
}

#[derive(Default)]
struct Waiting {
    items: VecDeque<Item>,
    /// Output bytes waiting, by program.
    bytes: HashMap<u32, usize>,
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
            *w.bytes.entry(id).or_default() += data.len();
            match w.items.back_mut() {
                Some(Item::Output { id: last, stderr: s, data: before }) if *last == id && *s == stderr => {
                    before.extend_from_slice(&data);
                    None
                }
                _ => Some(Item::Output { id, stderr, data }),
            }
        });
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

    /// Waits while `WAITING` bytes of program `id` are not delivered yet.
    pub(crate) fn wait_room(&self, id: u32) {
        let w = self.waiting.0.lock().unwrap();
        let _w = self.waiting.1.wait_while(w, |w| w.bytes.get(&id).is_some_and(|b| *b >= WAITING)).unwrap();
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
            reader.wait_room(1);
            let _ = done.send(());
        });
        assert!(waited.recv_timeout(Duration::from_millis(100)).is_err(), "no room while 1 MiB waits");
        inbox.take();
        assert!(waited.recv_timeout(Duration::from_secs(2)).is_ok());
    }
}
