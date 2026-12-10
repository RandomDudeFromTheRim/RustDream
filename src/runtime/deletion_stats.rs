//! Opt-in timings contain counters only; they retain no VM values or traces.
use std::{cell::RefCell, sync::OnceLock, time::Instant};

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RUSTYOND_DELETE_STATS").is_some())
}

struct Stats {
    last: Instant,
    calls: u64,
    frames: u64,
    max_frame_ns: u64,
    nanos: [u64; 4],
}
thread_local! {
    static STATS: RefCell<Stats> = RefCell::new(Stats { last: Instant::now(), calls: 0, frames: 0, max_frame_ns: 0, nanos: [0; 4] });
}

pub(super) struct Timer {
    clock: Option<Instant>,
    stage: usize,
    parts: [u64; 4],
}

impl Timer {
    pub(super) fn new(stage: usize) -> Self {
        Self {
            clock: enabled().then(Instant::now),
            stage,
            parts: [0; 4],
        }
    }
    pub(super) fn next(&mut self) {
        if let Some(clock) = self.clock.as_mut() {
            let now = Instant::now();
            self.parts[self.stage] += now.duration_since(*clock).as_nanos() as u64;
            *clock = now;
        }
        self.stage += 1;
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let Some(clock) = self.clock else { return };
        self.parts[self.stage] += clock.elapsed().as_nanos() as u64;
        STATS.with(|stats| {
            let mut stats = stats.borrow_mut();
            stats.calls += u64::from(self.stage != 3);
            if self.stage == 3 {
                stats.frames += 1;
                stats.max_frame_ns = stats.max_frame_ns.max(self.parts[3]);
            }
            for (total, part) in stats.nanos.iter_mut().zip(self.parts) {
                *total += part;
            }
            if stats.last.elapsed().as_secs() >= 1 {
                eprintln!(
                    "[delete-stats] calls={} frames={} stored_us={} pending_us={} proc_us={} frame_us={} max_frame_us={}",
                    stats.calls, stats.frames, stats.nanos[0] / 1000, stats.nanos[1] / 1000,
                    stats.nanos[2] / 1000, stats.nanos[3] / 1000, stats.max_frame_ns / 1000
                );
                stats.calls = 0;
                stats.frames = 0;
                stats.max_frame_ns = 0;
                stats.nanos = [0; 4];
                stats.last = Instant::now();
            }
        });
    }
}
