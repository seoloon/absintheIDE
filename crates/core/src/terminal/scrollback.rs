//! Bounded byte history of a terminal, replayed when its panel attaches to a window.

use std::collections::VecDeque;

pub struct Scrollback {
    buf: VecDeque<u8>,
    cap: usize,
    /// Bytes have been dropped: the oldest kept line is probably cut.
    overflowed: bool,
}

impl Scrollback {
    pub fn new(cap: usize) -> Self {
        Self { buf: VecDeque::with_capacity(cap.min(1 << 20)), cap, overflowed: false }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let skip = bytes.len().saturating_sub(self.cap);
        let bytes = &bytes[skip..];
        let overflow = (self.buf.len() + bytes.len()).saturating_sub(self.cap);
        self.overflowed |= skip > 0 || overflow > 0;
        self.buf.drain(..overflow);
        self.buf.extend(bytes);
    }

    /// The history to replay. After an overflow it starts on a line boundary, so a replay never
    /// begins in the middle of a line, a UTF-8 character or (usually) an escape sequence.
    pub fn snapshot(&self) -> Vec<u8> {
        let all: Vec<u8> = self.buf.iter().copied().collect();
        if !self.overflowed {
            return all;
        }
        match all.iter().position(|&b| b == b'\n') {
            Some(i) => all[i + 1..].to_vec(),
            None => all,
        }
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
        assert_eq!(s.snapshot().len(), 4);
    }

    #[test]
    fn single_push_larger_than_capacity() {
        let mut s = Scrollback::new(3);
        s.push(b"123456789");
        assert!(s.snapshot().len() <= 3);
    }

    #[test]
    fn cuts_on_line_boundary_after_overflow() {
        let mut s = Scrollback::new(10);
        s.push(b"line1\nline2\nab");
        // Kept bytes: "\nline2\nab" region; replay starts on a fresh line, never mid-line.
        assert_eq!(s.snapshot(), b"line2\nab");
    }

    #[test]
    fn no_cut_before_any_overflow() {
        let mut s = Scrollback::new(100);
        s.push(b"partial line");
        assert_eq!(s.snapshot(), b"partial line");
    }
}
