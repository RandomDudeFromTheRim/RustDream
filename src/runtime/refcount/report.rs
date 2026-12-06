//! Opt-in, non-deleting samples of the candidate queue. No report history is retained.

use super::*;
use std::collections::HashSet;

pub(super) struct Config {
    every: u64,
    limit: u64,
    sample: usize,
    walk_slots: usize,
    walk_edges: usize,
}

pub(super) fn config() -> Option<&'static Config> {
    static CONFIG: std::sync::OnceLock<Option<Config>> = std::sync::OnceLock::new();
    CONFIG.get_or_init(|| {
        if !std::env::var("RUSTYOND_REFCOUNT_DRY_RUN").is_ok_and(|value| value == "1") { return None; }
        let number = |name, default| std::env::var(name).ok()
            .and_then(|value| value.parse::<usize>().ok()).unwrap_or(default).max(1);
        Some(Config {
            every: number("RUSTYOND_REFCOUNT_DRY_RUN_EVERY", 1024) as u64,
            limit: number("RUSTYOND_REFCOUNT_DRY_RUN_LIMIT", 32) as u64,
            sample: number("RUSTYOND_REFCOUNT_DRY_RUN_SAMPLE", 64).min(4096),
            walk_slots: number("RUSTYOND_REFCOUNT_DRY_RUN_WALK_SLOTS", 1_000_000),
            walk_edges: number("RUSTYOND_REFCOUNT_DRY_RUN_WALK_EDGES", 250_000),
        })
    }).as_ref()
}

#[derive(Default)]
struct Sampling {
    epoch: Option<u64>,
    calls: u64,
    reports: u64,
}

impl Sampling {
    fn next(&mut self, epoch: u64, config: &Config) -> Option<(u64, u64)> {
        if self.epoch != Some(epoch) { *self = Self { epoch: Some(epoch), ..Self::default() }; }
        self.calls = self.calls.saturating_add(1);
        if self.reports >= config.limit || (self.calls - 1) % config.every != 0 { return None; }
        self.reports += 1;
        Some((self.calls, self.reports))
    }
}

impl Vm<'_> {
    pub(super) fn report_zero_candidates(
        &self, f: &Frame, stack: &[Val], aug: Val, frame_roots: bool, extra_roots: &[Val], config: &Config,
    ) {
        thread_local! { static SAMPLING: RefCell<Sampling> = RefCell::new(Sampling::default()); }
        let sample = SAMPLING.with(|state| state.borrow_mut().next(self.world.filter_epoch.get(), config));
        let Some((call, report)) = sample else { return };
        let started = std::time::Instant::now();
        let (queued, deferred, candidates) = {
            let counts = self.world.ref_counts.borrow();
            let mut seen = HashSet::new();
            let candidates: Vec<_> = counts.zero.iter().rev().take(config.sample)
                .map(|&(tag, id, origin)| (counts.owner_value(Val { tag, data: id }), origin))
                .filter(|&(value, _)| seen.insert(key(value))).collect();
            (counts.zero.len(), counts.deferred.len(), candidates)
        };
        let keys = CandidateKeys::from_iter(candidates.iter().map(|&(value, _)| key(value)));
        let (_, _, hits, roots_complete) = self.scan_query_roots(
            f, stack, aug, Val::null(), Some(&keys), frame_roots, extra_roots, false,
        );
        // A separate heap walk follows edges from world/map/global/native seeds,
        // rather than using maintained counts to decide reachability.
        let slots = self.objects.borrow().len().saturating_add(self.dmlists.borrow().len());
        let (walk, walk_complete, walk_reason) = if slots > config.walk_slots {
            (None, false, "slot-limit")
        } else if let Some(mut walk) = self.walk() {
            if frame_roots {
                for_each_direct_value(f, stack, aug, |value| walk.reach(value));
            } else {
                for &value in extra_roots { walk.reach(value); }
                with_frames(|frames| {
                    for frame in frames {
                        if !std::ptr::eq(*frame, f) {
                            for_each_frame_value(frame, |value| walk.reach(value));
                        }
                    }
                });
            }
            let mut complete = self.for_each_root_value(|value| walk.reach(value));
            complete &= self.for_each_native_root_value(f, frame_roots, |value| walk.reach(value));
            complete &= super::super::animate::for_each_value(|value| walk.reach(value));
            let reason = if complete { "edge-limit" } else { "roots-borrowed" };
            complete &= walk.run_bounded(config.walk_edges, |_| {});
            (Some(walk), complete, if complete { "complete" } else { reason })
        } else {
            (None, false, "seeds-borrowed")
        };
        let counts = self.world.ref_counts.borrow();
        let rows: Vec<_> = candidates.into_iter().map(|(value, origin)| {
            let count = if value.tag == 0x29 { counts.object(value.data) } else { counts.list(value.data) };
            let eligibility = if count != 0 {
                "counted"
            } else if frame_is_active(origin) && origin != f as *const Frame as usize {
                "active-caller"
            } else if value.tag == 0x28 {
                if value.data == u32::MAX || self.lists().is_dead(value.data) { "dead" }
                else if counts.is_pinned(value.data) { "pinned" } else { "candidate" }
            } else {
                let objects = self.objects.borrow();
                match objects.get(value.data as usize) {
                    None => "dead",
                    Some(slot) if slot.class_id == DELETED_CLASS => "dead",
                    Some(slot) if matches!(self.class_tags_rc.get(slot.class_id as usize), Some(0x0a | 0x0b))
                        || self.class_is_client(slot.class_id) => "map-or-client",
                    Some(_) if counts.is_collapsing(value.data) => "collapsing",
                    Some(_) if counts.datum_delete_started.contains(&value.data) => "del-retained",
                    _ => "candidate",
                }
            };
            serde_json::json!({
                "tag": value.tag, "id": value.data, "count": count, "eligibility": eligibility,
                "root_hit": roots_complete.then(|| hits.contains(&keys, key(value))),
                "walk_reachable": walk_complete.then(|| walk.as_ref().is_some_and(|walk| walk.reachable(value.tag, value.data))),
            })
        }).collect();
        eprintln!("[refcount-dry-run] {}", serde_json::json!({
            "call": call, "report": report, "tick": self.world.time.get(), "automatic_deletion": false,
            "queued": queued, "deferred": deferred, "sampled": rows.len(), "sample_limit": config.sample,
            "roots_readable": roots_complete, "walk_complete": walk_complete, "walk_reason": walk_reason,
            "heap_slots": slots, "elapsed_us": started.elapsed().as_micros(), "rows": rows,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_is_bounded_and_resets_only_for_a_new_world() {
        let config = Config { every: 3, limit: 2, sample: 4, walk_slots: 10, walk_edges: 10 };
        let mut state = Sampling::default();
        assert_eq!(state.next(7, &config), Some((1, 1)));
        assert_eq!(state.next(7, &config), None);
        assert_eq!(state.next(7, &config), None);
        assert_eq!(state.next(7, &config), Some((4, 2)));
        for _ in 0..10_000 { assert_eq!(state.next(7, &config), None); }
        assert_eq!(state.reports, 2);
        assert_eq!(state.next(8, &config), Some((1, 1)));
    }
}
