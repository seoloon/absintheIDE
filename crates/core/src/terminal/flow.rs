//! Flow control between the PTY reader and the window's terminal view (ADR 0005): the reader pauses
//! when too many bytes are sent but not yet acknowledged as rendered, and resumes below a low mark.

pub const HIGH_WATERMARK: u64 = 512 * 1024;
pub const LOW_WATERMARK: u64 = 128 * 1024;

pub struct Flow {
    unacked: u64,
    high: u64,
    low: u64,
    paused: bool,
}

impl Default for Flow {
    fn default() -> Self {
        Self::new(HIGH_WATERMARK, LOW_WATERMARK)
    }
}

impl Flow {
    pub fn new(high: u64, low: u64) -> Self {
        Self { unacked: 0, high, low, paused: false }
    }

    /// `n` bytes went to the view. True = the reader must pause now.
    pub fn on_sent(&mut self, n: u64) -> bool {
        self.unacked += n;
        if self.unacked >= self.high {
            self.paused = true;
        }
        self.paused
    }

    /// The view rendered `n` bytes. True = the reader was paused and may resume.
    pub fn on_ack(&mut self, n: u64) -> bool {
        self.unacked = self.unacked.saturating_sub(n);
        if self.paused && self.unacked <= self.low {
            self.paused = false;
            return true;
        }
        false
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// A new view attached: nothing is in flight to it.
    pub fn reset(&mut self) {
        self.unacked = 0;
        self.paused = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_at_high_watermark() {
        let mut f = Flow::new(100, 20);
        assert!(!f.on_sent(60));
        assert!(f.on_sent(40));
        assert!(f.paused());
    }

    #[test]
    fn resumes_below_low_watermark() {
        let mut f = Flow::new(100, 20);
        f.on_sent(120);
        assert!(!f.on_ack(50), "70 unacked, still above the low mark");
        assert!(f.on_ack(60), "10 unacked: resume");
        assert!(!f.paused());
    }

    #[test]
    fn reset_clears_unacked() {
        let mut f = Flow::new(100, 20);
        f.on_sent(150);
        f.reset();
        assert!(!f.paused());
        assert!(!f.on_sent(50));
    }

    #[test]
    fn over_ack_does_not_underflow() {
        let mut f = Flow::new(100, 20);
        f.on_sent(10);
        f.on_ack(500);
        assert!(!f.on_sent(99));
    }
}
