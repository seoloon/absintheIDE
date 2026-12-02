//! Bounded byte history of a terminal, replayed when its panel re-attaches in another window.

use std::collections::VecDeque;

// shortcut: the cut may land inside a UTF-8 or ANSI sequence on replay; cut on a line boundary in Phase 1.
pub struct Scrollback {
    buf: VecDeque<u8>,
    cap: usize,
}

impl Scrollback {
    pub fn new(cap: usize) -> Self {
        Self { buf: VecDeque::with_capacity(cap), cap }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let bytes = &bytes[bytes.len().saturating_sub(self.cap)..];
        let overflow = (self.buf.len() + bytes.len()).saturating_sub(self.cap);
        self.buf.drain(..overflow);
        self.buf.extend(bytes);
    }

    pub fn snapshot(&self) -> Vec<u8> {
        self.buf.iter().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_everything_under_capacity() {
        let mut s = Scrollback::new(8);
        s.push(b"abc");
        s.push(b"de");
        assert_eq!(s.snapshot(), b"abcde");
    }

    #[test]
    fn caps_at_capacity() {
        let mut s = Scrollback::new(4);
        s.push(b"abcdef");
        s.push(b"gh");
        assert_eq!(s.snapshot(), b"efgh");
    }

    #[test]
    fn single_push_larger_than_capacity() {
        let mut s = Scrollback::new(3);
        s.push(b"123456789");
        assert_eq!(s.snapshot(), b"789");
    }
}
