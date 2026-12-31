//! ggtop measures what it costs and slows itself down before it costs too much.

use crate::sys;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Half a percent of one core, for everything together.
pub const BUDGET: f64 = 0.005;

/// Two looks closer together than this say nothing.
pub const SHORTEST: Duration = Duration::from_millis(200);

/// Something to do again and again. The dearer it is, the less often.
pub struct Job {
    least: Duration,
    share: f64,
    cost: f64,
    last: Option<Instant>,
}

impl Job {
    /// `share` is the part of the budget it may use.
    pub fn new(least: f64, share: f64) -> Job {
        Job { least: Duration::from_secs_f64(least), share: BUDGET * share, cost: 0.0, last: None }
    }

    pub fn every(&self) -> Duration {
        self.least.max(Duration::from_secs_f64((self.cost / self.share).min(120.0)))
    }

    pub fn due(&self) -> bool {
        // A little early is better than one whole beat late.
        self.last.is_none_or(|l| l.elapsed() + Duration::from_millis(100) >= self.every())
    }

    pub fn run<T>(&mut self, f: impl FnOnce() -> T) -> T {
        self.last = Some(Instant::now());
        let before = sys::own_time();
        let r = f();
        let cost = (sys::own_time() - before) as f64 / 1e9;
        self.cost = if self.cost == 0.0 { cost } else { self.cost * 0.7 + cost * 0.3 };
        r
    }

    pub fn soon(&mut self) {
        self.last = None;
    }
}

/// What ggtop itself used over the last minute.
pub struct Own {
    past: VecDeque<(Instant, u64)>,
    pub share: f64,
    /// Watched for long enough to say so.
    pub known: bool,
    pub memory: u64,
    looks: u32,
}

impl Own {
    pub fn new() -> Own {
        Own { past: VecDeque::new(), share: 0.0, known: false, memory: 0, looks: 0 }
    }

    pub fn look(&mut self) {
        let now = (Instant::now(), sys::own_time());
        self.past.push_back(now);
        while self.past.len() > 2 && now.0 - self.past[0].0 > Duration::from_secs(60) {
            self.past.pop_front();
        }
        let was = self.past[0];
        let gap = (now.0 - was.0).as_secs_f64();
        self.known = gap > 8.0;
        if self.known {
            self.share = (now.1 - was.1) as f64 / 1e9 / gap;
        }
        if self.looks.is_multiple_of(8) {
            // Its own, wherever the other numbers come from.
            let t = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
            self.memory = t.split(' ').nth(1).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) * sys::page();
        }
        self.looks = self.looks.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dear_work_is_done_less_often() {
        let mut j = Job::new(2.0, 0.5);
        assert!(j.due());
        assert_eq!(j.every().as_secs(), 2);
        j.cost = 0.020;
        assert_eq!(j.every().as_secs(), 8);
        j.cost = 99.0;
        assert_eq!(j.every().as_secs(), 120);
        j.run(|| ());
        assert!(!j.due());
        j.soon();
        assert!(j.due());
    }
}
