//! « Mémoire des serveurs de langage »: a budget for every server and what it starts, held by steps — idle servers stop,
//! `cargo check` slows down, then the user is asked. Nothing that has a document open is stopped without a click.
use std::collections::VecDeque;

use absinthe_lsp::ServerKey;

const MB: u64 = 1024 * 1024;
/// Readings averaged: one spike does not act.
const READINGS: usize = 3;

/// Past the budget with `cargo check` already slowed: what the status bar offers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Notice {
    pub used_mb: u64,
    pub budget_mb: u64,
    pub biggest: ServerKey,
}

/// What a reading asks for. `brake` is the new state of `cargo check`'s brake, only when it changes.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Step {
    pub stop_idle: bool,
    pub brake: Option<bool>,
}

#[derive(Default)]
pub(crate) struct Governor {
    totals: VecDeque<u64>,
    brake: bool,
    notice: Option<Notice>,
}

impl Governor {
    /// One reading: each server's memory (its whole process tree) in bytes, against `budget_mb` MiB (0: none).
    pub fn step(&mut self, budget_mb: u32, readings: &[(ServerKey, u64)]) -> Step {
        let mut step = Step::default();
        if budget_mb == 0 {
            self.totals.clear();
            self.notice = None;
            if self.brake {
                self.brake = false;
                step.brake = Some(false);
            }
            return step;
        }
        if self.totals.len() == READINGS {
            self.totals.pop_front();
        }
        self.totals.push_back(readings.iter().map(|r| r.1).sum());
        if self.totals.len() < READINGS {
            self.notice = None;
            return step;
        }
        let (used, budget) = (self.used(), u64::from(budget_mb) * MB);
        let tidy = budget / 100 * 85;
        step.stop_idle = used >= tidy;
        let was_braked = self.brake;
        if used >= budget && !self.brake {
            self.brake = true;
            step.brake = Some(true);
        } else if used < tidy && self.brake {
            self.brake = false;
            step.brake = Some(false);
        }
        let biggest = readings.iter().max_by_key(|r| r.1).map(|r| r.0.clone());
        self.notice = biggest.filter(|_| used >= budget && was_braked).map(|biggest| Notice { used_mb: used / MB, budget_mb: u64::from(budget_mb), biggest });
        step
    }

    pub fn notice(&self) -> Option<Notice> {
        self.notice.clone()
    }

    pub fn brake(&self) -> bool {
        self.brake
    }

    /// The averaged reading, in MiB.
    pub fn used_mb(&self) -> u64 {
        self.used() / MB
    }

    fn used(&self) -> u64 {
        self.totals.iter().sum::<u64>() / self.totals.len().max(1) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, mb: u64) -> (ServerKey, u64) {
        (ServerKey { server: id.into(), root: "C:/p".into() }, mb * 1024 * 1024)
    }

    #[test]
    fn under_85_percent_does_nothing() {
        let mut g = Governor::default();
        for _ in 0..3 {
            assert_eq!(g.step(4096, &[r("rust-analyzer", 3000)]), Step::default());
        }
        assert_eq!(g.notice(), None);
    }

    #[test]
    fn over_85_percent_stops_idle_servers() {
        let mut g = Governor::default();
        for _ in 0..3 {
            g.step(4096, &[r("rust-analyzer", 3600)]);
        }
        assert!(g.step(4096, &[r("rust-analyzer", 3600)]).stop_idle);
        assert!(!g.brake());
    }

    #[test]
    fn one_spike_does_not_brake() {
        let mut g = Governor::default();
        g.step(4096, &[r("rust-analyzer", 1000)]);
        g.step(4096, &[r("rust-analyzer", 1000)]);
        assert_eq!(g.step(4096, &[r("rust-analyzer", 6000)]).brake, None);
    }

    #[test]
    fn over_budget_brakes_then_asks_with_the_biggest() {
        let mut g = Governor::default();
        let over = [r("rust-analyzer", 4000), r("vtsls", 500)];
        g.step(4096, &over);
        g.step(4096, &over);
        assert_eq!(g.step(4096, &over).brake, Some(true));
        assert_eq!(g.notice(), None);
        g.step(4096, &over);
        assert_eq!(g.notice().map(|n| (n.biggest.server, n.used_mb, n.budget_mb)), Some(("rust-analyzer".into(), 4500, 4096)));
    }

    #[test]
    fn between_85_and_100_keeps_the_brake() {
        let mut g = Governor::default();
        for _ in 0..3 {
            g.step(4096, &[r("rust-analyzer", 5000)]);
        }
        for _ in 0..3 {
            assert_eq!(g.step(4096, &[r("rust-analyzer", 3800)]).brake, None);
        }
        assert!(g.brake() && g.notice().is_none());
        for _ in 0..3 {
            g.step(4096, &[r("rust-analyzer", 1000)]);
        }
        assert!(!g.brake());
    }

    #[test]
    fn no_budget_releases_the_brake() {
        let mut g = Governor::default();
        for _ in 0..3 {
            g.step(4096, &[r("rust-analyzer", 5000)]);
        }
        assert_eq!(g.step(0, &[r("rust-analyzer", 5000)]), Step { stop_idle: false, brake: Some(false) });
        assert_eq!(g.notice(), None);
    }

    #[test]
    fn no_server_no_action() {
        let mut g = Governor::default();
        for _ in 0..3 {
            assert_eq!(g.step(4096, &[]), Step::default());
        }
    }
}
