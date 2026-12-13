//! Low-overhead wall timing for synchronous tick work. Socket wait and work
//! dispatched between ticks are intentionally not attributed to the tick.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Advance,
    Sleepers,
    Commands,
    World,
    MemoryLog,
    Map,
    Outbound,
    Bookkeeping,
}

const STAGES: [&str; 8] = [
    "advance", "sleepers", "commands", "world", "memory_log", "map",
    "outbound", "bookkeeping",
];

pub(crate) fn threshold() -> Option<Duration> {
    parse_threshold(&std::env::var("RUSTYOND_SLOW_TICK_MS").ok()?)
}

fn parse_threshold(raw: &str) -> Option<Duration> {
    if raw == "all" {
        return Some(Duration::ZERO);
    }
    raw.parse::<u64>().ok().filter(|&ms| ms > 0).map(Duration::from_millis)
}

pub(crate) struct Tick {
    threshold: Duration,
    start: Instant,
    last: Instant,
    spans: [Duration; STAGES.len()],
}

impl Tick {
    pub(crate) fn start(threshold: Option<Duration>) -> Option<Self> {
        threshold.map(|threshold| Self::new(threshold, Instant::now()))
    }

    fn new(threshold: Duration, start: Instant) -> Self {
        Self { threshold, start, last: start, spans: [Duration::ZERO; STAGES.len()] }
    }

    pub(crate) fn mark(timing: &mut Option<Self>, stage: Stage) {
        if let Some(timing) = timing {
            timing.mark_at(stage, Instant::now());
        }
    }

    pub(crate) fn exclude_wait(&mut self, wait: Duration) {
        self.start += wait;
        self.last += wait;
    }

    fn mark_at(&mut self, stage: Stage, now: Instant) {
        self.spans[stage as usize] += now.saturating_duration_since(self.last);
        self.last = now;
    }

    pub(crate) fn finish(self, mode: &str, tick: u64) {
        if let Some(row) = self.report(mode, tick) {
            eprintln!("[slow-tick] {row}");
        }
    }

    fn report(&self, mode: &str, tick: u64) -> Option<serde_json::Value> {
        let total = self.last.saturating_duration_since(self.start);
        if total < self.threshold {
            return None;
        }
        let us = |d: Duration| d.as_micros().min(u64::MAX as u128) as u64;
        let stages: BTreeMap<_, _> = STAGES.into_iter().zip(self.spans)
            .filter(|&(_, span)| !span.is_zero())
            .map(|(name, span)| (name, us(span)))
            .collect();
        Some(serde_json::json!({ "mode": mode, "tick": tick, "active_us": us(total), "stages_us": stages }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_opt_in_and_positive() {
        for input in ["", "0", "-1", "nan", "18446744073709551616"] {
            assert_eq!(parse_threshold(input), None);
        }
        assert_eq!(parse_threshold("25"), Some(Duration::from_millis(25)));
        assert_eq!(parse_threshold("all"), Some(Duration::ZERO));
    }

    #[test]
    fn report_measures_stages_and_filters_short_ticks() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut tick = Tick::new(ms(10), start);
        tick.mark_at(Stage::Sleepers, start + ms(3));
        tick.mark_at(Stage::World, start + ms(7));
        assert!(tick.report("headless", 4).is_none());
        tick.mark_at(Stage::Advance, start + ms(10));
        assert_eq!(tick.report("headless", 4).unwrap(), serde_json::json!({
            "mode": "headless", "tick": 4, "active_us": 10000,
            "stages_us": {"sleepers": 3000, "world": 4000, "advance": 3000},
        }));
    }
}
