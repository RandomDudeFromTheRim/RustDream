//! Low-overhead input-latency histograms.
//!
//! Enabled with `RUSTYOND_LATENCY=1`. Samples are microseconds, capped per
//! stage; reports print p50/p95/p99/max every few seconds and at shutdown.
//! This is a diagnostic tool, not part of normal operation: when disabled the
//! only cost is one environment lookup cached in a `OnceLock`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const MAX_SAMPLES_PER_STAGE: usize = 500_000;
const REPORT_EVERY: Duration = Duration::from_secs(5);

thread_local! {
    static ENABLED: bool = std::env::var_os("RUSTYOND_LATENCY").is_some();
    static STAGES: RefCell<HashMap<&'static str, Vec<u32>>> = RefCell::new(HashMap::new());
    static LAST_REPORT: RefCell<Instant> = RefCell::new(Instant::now());
}

pub(crate) fn enabled() -> bool {
    ENABLED.with(|enabled| *enabled)
}

pub(crate) fn record(stage: &'static str, duration: Duration) {
    if !enabled() {
        return;
    }
    let micros = duration.as_micros().min(u128::from(u32::MAX)) as u32;
    STAGES.with(|stages| {
        let mut stages = stages.borrow_mut();
        let samples = stages.entry(stage).or_default();
        if samples.len() < MAX_SAMPLES_PER_STAGE {
            samples.push(micros);
        }
    });
}

/// Print cumulative distributions if a report interval has elapsed.
pub(crate) fn maybe_report() {
    if !enabled() {
        return;
    }
    let due = LAST_REPORT.with(|last| {
        let mut last = last.borrow_mut();
        if last.elapsed() >= REPORT_EVERY {
            *last = Instant::now();
            true
        } else {
            false
        }
    });
    if due {
        report();
    }
}

pub(crate) fn report() {
    if !enabled() {
        return;
    }
    STAGES.with(|stages| {
        let stages = stages.borrow();
        let mut names: Vec<&&'static str> = stages.keys().collect();
        names.sort_unstable();
        for name in names {
            let samples = &stages[*name];
            if samples.is_empty() {
                continue;
            }
            let mut sorted = samples.clone();
            sorted.sort_unstable();
            let at = |q: usize| sorted[(sorted.len() - 1) * q / 100];
            eprintln!(
                "[latency] stage={name} n={} p50={}us p95={}us p99={}us max={}us",
                sorted.len(),
                at(50),
                at(95),
                at(99),
                sorted[sorted.len() - 1]
            );
        }
    });
}
