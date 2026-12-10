//! Two-phase dynamic string reclamation and value-liveness scan.
//!
//! At a quiescent tick boundary (no active interpreter frames, no active
//! BYONDAPI callback, no active savefile serialization), visits every holder
//! of a `Val` or raw string ID and marks every dynamic string ID reachable.
//!
//! Cycle 1 condemns unheld dynamic strings by installing a [`Condemned`] watch
//! set on [`super::strings::StringPool`]. Any read by ID (`rescued`) or fresh
//! intern hit (`revived`) clears its bit immediately. Cycle 2 queues only rows
//! that were unheld in BOTH cycles, stayed untouched in `Condemned`, and are
//! not pinned; deferred sweep slices (`value_sweep_step`) then release those
//! rows and compact sparse pages within a per-tick microsecond budget.
//!
//! Environment switches:
//! - `RUSTYOND_STRING_RECLAIM=on|off` (default `off`: the mark scan walks the whole heap and does not yet root every Rust-side holder)
//! - `RUSTYOND_VALUE_GC=off|observe|guard` (default `off`; `guard` reports
//!   `[value-gc]` diagnostics and never reissues freed IDs)
//! - `RUSTYOND_VALUE_GC_INTERVAL=<ticks>` (default `200`, or `1` with
//!   `RUSTYOND_TEST_VALUE_GC=tick`)
//! - `RUSTYOND_VALUE_GC_MARK_SLICE_US=<us>` (default `1000`; `0` prepares heap summaries inline)
//! - `RUSTYOND_VALUE_GC_SWEEP_SLICE_US=<us>` (default `1000`; `0` sweeps inline)
//! - `RUSTYOND_STRING_PAGE_BYTES=<bytes>` (default `0`, or `>= 4096`)

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use serde_json::{Value, json};

use super::appearance::APPEARANCE;
use super::state::{Fields, Val, Vm};

const COMPACT_BUDGET: usize = 4 << 20;
const ALLOC_TRIGGER_STRINGS: u64 = 8192;
const ALLOC_TRIGGER_MIN_TICKS: u64 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Observe,
    Guard,
}

pub(crate) fn mode() -> Mode {
    static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("RUSTYOND_VALUE_GC").as_deref() {
        Ok("observe") => Mode::Observe,
        Ok("guard") => Mode::Guard,
        Ok("off") | Err(_) => Mode::Off,
        Ok(other) => panic!("invalid RUSTYOND_VALUE_GC={other} (off, observe, guard)"),
    })
}

pub(crate) fn string_reclaim() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| match std::env::var("RUSTYOND_STRING_RECLAIM").as_deref() {
        Ok("on") => true,
        Ok("off") | Err(_) => false,
        Ok(other) => panic!("invalid RUSTYOND_STRING_RECLAIM={other} (off, on)"),
    })
}

pub(crate) fn string_page_bytes() -> usize {
    static BYTES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *BYTES.get_or_init(|| match std::env::var("RUSTYOND_STRING_PAGE_BYTES") {
        Err(_) => 0,
        Ok(text) => match text.parse::<usize>() {
            Ok(0) => 0,
            Ok(n) if n >= 4096 => n,
            _ => panic!("invalid RUSTYOND_STRING_PAGE_BYTES={text} (0, or at least 4096)"),
        },
    })
}

fn sweep_slice_us() -> u64 {
    static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("RUSTYOND_VALUE_GC_SWEEP_SLICE_US").ok().map_or(1000, |v| {
            v.parse().unwrap_or_else(|_| panic!("invalid RUSTYOND_VALUE_GC_SWEEP_SLICE_US={v}"))
        })
    })
}

fn mark_slice_us() -> u64 {
    static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("RUSTYOND_VALUE_GC_MARK_SLICE_US").ok().map_or(1000, |v| {
        v.parse().unwrap_or_else(|_| panic!("invalid RUSTYOND_VALUE_GC_MARK_SLICE_US={v}"))
    }))
}

fn every_tick() -> bool {
    static TICK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TICK.get_or_init(|| std::env::var("RUSTYOND_TEST_VALUE_GC").is_ok_and(|v| v == "tick"))
}

fn interval_ticks() -> u64 {
    static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("RUSTYOND_VALUE_GC_INTERVAL")
            .ok()
            .map_or(200, |v| v.parse::<u64>().expect("invalid RUSTYOND_VALUE_GC_INTERVAL").max(1))
    })
}

// ---- bit sets -------------------------------------------------------------

#[derive(Default, Clone)]
pub(crate) struct Bits(Vec<u64>);

impl Bits {
    pub(crate) fn with_len(n: usize) -> Self {
        Bits(vec![0; n.div_ceil(64)])
    }

    #[inline]
    pub(crate) fn set(&mut self, i: usize) -> bool {
        let Some(w) = self.0.get_mut(i / 64) else {
            return false;
        };
        let bit = 1u64 << (i % 64);
        let new = *w & bit == 0;
        *w |= bit;
        new
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
    }

    #[inline]
    pub(crate) fn clear(&mut self, i: usize) {
        if let Some(w) = self.0.get_mut(i / 64) {
            *w &= !(1 << (i % 64));
        }
    }
}

// ---- guard: reads/revivals of condemned dynamic string rows ---------------

pub(crate) struct Condemned {
    bits: Vec<AtomicU64>,
    rescued: AtomicU64,
    revived: AtomicU64,
}

impl Condemned {
    fn new(bits: &Bits) -> Self {
        Self {
            bits: bits.0.iter().map(|&w| AtomicU64::new(w)).collect(),
            rescued: AtomicU64::new(0),
            revived: AtomicU64::new(0),
        }
    }

    #[inline]
    fn take(&self, index: usize) -> bool {
        let Some(word) = self.bits.get(index / 64) else {
            return false;
        };
        let bit = 1u64 << (index % 64);
        word.load(Relaxed) & bit != 0 && word.fetch_and(!bit, Relaxed) & bit != 0
    }

    #[inline]
    pub(crate) fn still(&self, index: usize) -> bool {
        self.bits.get(index / 64).is_some_and(|w| w.load(Relaxed) & (1 << (index % 64)) != 0)
    }

    #[inline]
    pub(crate) fn read(&self, index: usize) {
        if self.take(index) {
            self.rescued.fetch_add(1, Relaxed);
        }
    }

    #[inline]
    pub(crate) fn revive(&self, index: usize) {
        if self.take(index) {
            self.revived.fetch_add(1, Relaxed);
        }
    }

    fn report(&self) -> Value {
        json!({
            "rescued": self.rescued.load(Relaxed),
            "revived": self.revived.load(Relaxed),
        })
    }
}

// ---- incremental appearance cache -----------------------------------------

#[derive(Default)]
struct AppearanceCache {
    upto: usize,
    strings: Vec<u64>,
}

impl AppearanceCache {
    fn set(words: &mut Vec<u64>, i: usize) {
        if words.len() <= i / 64 {
            words.resize(i / 64 + 1, 0);
        }
        words[i / 64] |= 1 << (i % 64);
    }

    fn extend(&mut self, statics: u32, entries: &[Fields]) {
        if entries.len() < self.upto {
            *self = Self::default();
        }
        for fields in &entries[self.upto..] {
            for (field, v) in fields.entries() {
                if let Some(i) = field.checked_sub(statics) {
                    Self::set(&mut self.strings, i as usize);
                }
                if matches!(v.tag, 0x06 | 0x0d | 0x27)
                    && let Some(i) = v.data.checked_sub(statics)
                {
                    Self::set(&mut self.strings, i as usize);
                }
            }
        }
        self.upto = entries.len();
    }

    fn mark(&self, m: &mut Marks) {
        for (w, c) in m.strings[1].0.iter_mut().zip(&self.strings) {
            *w |= c;
        }
    }
}

#[derive(Default)]
struct DeferredSweep {
    rows: Vec<u32>,
    compact: bool,
    slices: u64,
    released: u64,
    released_bytes: u64,
    kept: u64,
    evacuated_pages: u64,
    evacuated_bytes: u64,
    dropped: u64,
}

#[derive(Default)]
pub(crate) struct ScanState {
    cycles: u64,
    last_tick: Option<u64>,
    last_allocs: u64,
    last_warm_tick: Option<u64>,
    warm_cursor: usize,
    warm_calls: u64,
    warm_us: u64,
    max_warm_us: u64,
    previous_strings: Bits,
    pub(crate) last: Option<Value>,
    guard_totals: [u64; 2],
    class_default_strings: Option<Vec<u32>>,
    appearance_cache: AppearanceCache,
    sweep: DeferredSweep,
    #[cfg(test)]
    slice_us: Option<u64>,
}

pub(crate) struct Marks {
    statics: u32,
    pub(crate) strings: [Bits; 2], // [live, permanent_table]
    pub(crate) appearances: Bits,
}

impl Marks {
    #[inline]
    fn string(&mut self, id: u32, table: usize) {
        if let Some(i) = id.checked_sub(self.statics) {
            self.strings[table].set(i as usize);
        }
    }

    #[inline]
    fn value(&mut self, v: Val, table: usize) {
        match v.tag {
            0x06 | 0x0d | 0x27 => self.string(v.data, table),
            APPEARANCE => {
                self.appearances.set(v.data as usize);
            }
            _ => {}
        }
    }
}

impl Vm<'_> {
    fn value_scan_quiet(&self) -> bool {
        self.call_stack.try_borrow().is_ok_and(|c| c.is_empty())
            && super::refcount::is_quiet()
            && super::byondapi::is_idle()
            && self.savefiles.try_borrow().is_ok_and(|s| s.is_idle())
    }

    fn heap_pages_ready(&self) -> bool {
        self.objects.try_borrow().is_ok_and(|s| s.value_pages_ready())
            && self.dmlists.try_borrow().is_ok_and(|s| s.value_pages_ready())
            && self.assoc.try_borrow().is_ok_and(|s| s.value_pages_ready())
    }

    fn prepare_heap_pages(&self, deadline: Option<std::time::Instant>) -> Result<bool, &'static str> {
        let start = std::time::Instant::now();
        let first = {
            let mut state = self.value_scan.borrow_mut();
            let first = state.warm_cursor;
            state.warm_cursor = (first + 1) % 3;
            first
        };
        let statics = self.strings.len() as u32;
        for offset in 0..3 {
            match (first + offset) % 3 {
                0 => { self.objects.try_borrow().map_err(|_| "objects")?.prepare_value_pages(statics, deadline); }
                1 => { self.dmlists.try_borrow().map_err(|_| "dmlists")?.prepare_value_pages(statics, deadline); }
                _ => { self.assoc.try_borrow().map_err(|_| "assoc")?.prepare_value_pages(statics, deadline); }
            }
            if deadline.is_some_and(|end| std::time::Instant::now() >= end) { break; }
        }
        let elapsed = start.elapsed().as_micros().min(u64::MAX as u128) as u64;
        let mut state = self.value_scan.borrow_mut();
        state.warm_calls += 1;
        state.warm_us = state.warm_us.saturating_add(elapsed);
        state.max_warm_us = state.max_warm_us.max(elapsed);
        Ok(self.heap_pages_ready())
    }

    pub(crate) fn value_scan_if_due(&self) {
        if mode() == Mode::Off && !string_reclaim() {
            return;
        }
        let now = self.now.get();
        let allocs = self.dyn_strings.borrow().allocations;
        let due = {
            let state = self.value_scan.borrow();
            if every_tick() {
                state.last_tick != Some(now)
            } else {
                let elapsed = now.saturating_sub(state.last_tick.unwrap_or(0));
                elapsed >= interval_ticks()
                    || (elapsed >= ALLOC_TRIGGER_MIN_TICKS
                        && allocs.saturating_sub(state.last_allocs) >= ALLOC_TRIGGER_STRINGS)
            }
        };
        if !due || !self.value_scan_quiet() {
            return;
        }
        if !self.heap_pages_ready() {
            {
                let mut state = self.value_scan.borrow_mut();
                if state.last_warm_tick == Some(now) { return; }
                state.last_warm_tick = Some(now);
            }
            let us = mark_slice_us();
            let deadline = if us == 0 { None } else {
                Some(std::time::Instant::now().checked_add(std::time::Duration::from_micros(us))
                    .expect("RUSTYOND_VALUE_GC_MARK_SLICE_US is too large"))
            };
            if !self.prepare_heap_pages(deadline).unwrap_or(false) {
                if mode() != Mode::Off {
                    let state = self.value_scan.borrow();
                    if state.warm_calls == 1 || state.warm_calls % 100 == 0 {
                        eprintln!("[value-gc-prepare] tick={now} calls={} total_us={} max_us={}",
                            state.warm_calls, state.warm_us, state.max_warm_us);
                    }
                }
                return;
            }
        }
        if let Ok(report) = self.scan_values() {
            if mode() != Mode::Off {
                eprintln!("[value-gc] {report}");
            }
            let mut state = self.value_scan.borrow_mut();
            state.last_tick = Some(now);
            state.last_allocs = self.dyn_strings.borrow().allocations;
            state.last = Some(report);
        }
    }

    /// Run one bounded slice of deferred string reclamation and page compaction
    /// at a quiescent tick boundary.
    pub(crate) fn value_sweep_step(&self) {
        let budget = {
            let s = self.value_scan.borrow();
            #[cfg(test)]
            let b = s.slice_us.unwrap_or_else(sweep_slice_us);
            #[cfg(not(test))]
            let b = sweep_slice_us();
            if b == 0 || (s.sweep.rows.is_empty() && !s.sweep.compact) || s.last_tick == Some(self.now.get()) {
                return;
            }
            b
        };
        if !self.value_scan_quiet() {
            return;
        }
        let start = std::time::Instant::now();
        let budget = std::time::Duration::from_micros(budget);
        let mut state = self.value_scan.borrow_mut();
        let sweep = &mut state.sweep;
        let mut pool = self.dyn_strings.borrow_mut();
        let dmb = self.strings;
        let mut changed = false;
        let mut n = 0u32;
        while let Some(&index) = sweep.rows.last() {
            n += 1;
            if n % 64 == 0 && start.elapsed() >= budget {
                break;
            }
            sweep.rows.pop();
            let index = index as usize;
            let condemned = pool.guard.as_ref().is_some_and(|g| g.still(index));
            if !condemned {
                sweep.kept += 1;
                continue;
            }
            if let Some(bytes) = pool.release(dmb, index) {
                if let Some(g) = pool.guard.as_ref() {
                    g.take(index);
                }
                sweep.released += 1;
                sweep.released_bytes += bytes as u64;
                changed = true;
            }
        }
        if sweep.rows.is_empty() && sweep.compact && start.elapsed() < budget {
            loop {
                let (pages, copied) = pool.compact(256 << 10);
                sweep.evacuated_pages += pages as u64;
                sweep.evacuated_bytes += copied as u64;
                changed |= pages > 0;
                if pages == 0 {
                    sweep.compact = false;
                    break;
                }
                if start.elapsed() >= budget {
                    break;
                }
            }
        }
        drop(pool);
        if changed {
            self.string_cache.replace(None);
        }
        sweep.slices += 1;
    }

    pub(crate) fn scan_values(&self) -> Result<Value, &'static str> {
        let start = std::time::Instant::now();
        let m = self.mark_values()?;
        let mark_ms = start.elapsed().as_secs_f64() * 1e3;
        Ok(self.scan_report(&m, mark_ms))
    }

    pub(crate) fn mark_values(&self) -> Result<Marks, &'static str> {
        // Explicit scans finish preparation inline; scheduled scans warm before entering here.
        if !self.heap_pages_ready() && !self.prepare_heap_pages(None)? {
            return Err("heap pages incomplete");
        }
        let statics = self.strings.len() as u32;
        let strings_len = self.dyn_strings.borrow().len();
        let appearance_len = self.appearances.borrow().entries.len();
        let mut m = Marks {
            statics,
            strings: [Bits::with_len(strings_len), Bits::with_len(strings_len)],
            appearances: Bits::with_len(appearance_len),
        };

        // 1. Transient, native, pending and world roots (fails cleanly if any store is borrowed).
        if !self.for_each_quiescent_root_value(|v| m.value(v, 0)) {
            return Err("root store borrowed");
        }
        m.value(self.world.log.get(), 0);
        for &id in self.world.fields.keys() {
            m.string(id, 0);
        }
        for &id in self.world.dynamic_fields.try_borrow().map_err(|_| "dynamic_fields")?.keys() {
            m.string(id, 0);
        }
        for &(v, _) in &self.instance_prototypes {
            m.value(v, 0);
        }
        for task in self.pending.try_borrow().map_err(|_| "pending")?.iter() {
            for cont in &task.frames {
                m.string(cont.f.dbg_file, 0);
            }
        }

        // 2. Globals and cached class/DMB default strings (immutable after load).
        for &v in self.globals.try_borrow().map_err(|_| "globals")?.iter() {
            m.value(v, 0);
        }
        {
            let mut state = self.value_scan.borrow_mut();
            let defaults = state.class_default_strings.get_or_insert_with(|| {
                let mut seen = HashSet::new();
                for row in self.class_defaults.iter().chain(self.dmb_defaults.iter()) {
                    for &(field, v) in row {
                        if field >= statics {
                            seen.insert(field);
                        }
                        if matches!(v.tag, 0x06 | 0x0d | 0x27) && v.data >= statics {
                            seen.insert(v.data);
                        }
                    }
                }
                seen.into_iter().collect()
            });
            for &id in defaults.iter() {
                m.string(id, 1);
            }
        }

        // 3-4. Exact summaries invalidated at object/list/association mutation boundaries.
        self.objects.try_borrow().map_err(|_| "objects")?.visit_value_pages(|v| m.value(v, 0));
        self.dmlists.try_borrow().map_err(|_| "dmlists")?.visit_value_pages(|v| m.value(v, 0));
        self.assoc.try_borrow().map_err(|_| "assoc")?.visit_value_pages(|v| m.value(v, 0));

        // 5. Animations (step field names, values, and raw tag string IDs).
        if !super::animate::for_each_entry(|v| m.value(v, 0)) {
            return Err("animations borrowed");
        }

        // 6. Client image snapshots (field names, values, and cached var IDs).
        self.client_images
            .try_borrow()
            .map_err(|_| "client_images")?
            .for_each_entry(|v| m.value(v, 0));

        // 7. Interned appearances (incremental table cache).
        {
            let store = self.appearances.try_borrow().map_err(|_| "appearances")?;
            let mut state = self.value_scan.borrow_mut();
            state.appearance_cache.extend(statics, &store.entries);
            state.appearance_cache.mark(&mut m);
        }

        // 8. Wire field ID cache and VM cached structural field IDs.
        for ids in self.wire_field_ids.try_borrow().map_err(|_| "wire_field_ids")?.values() {
            for &id in ids {
                m.string(id, 1);
            }
        }
        for id in [
            self.icon_field,
            self.name_id,
            self.len_id,
            self.client_field,
            self.type_field,
            self.transform_id,
            self.parent_type_id,
            self.contents_id,
            self.x_id,
            self.y_id,
            self.z_id,
            self.size_id,
            self.loc_id_spatial,
            self.vars_id,
            self.density_id,
            self.opacity_id,
            self.appearance_var.get(),
        ] {
            if id != u32::MAX {
                m.string(id, 1);
            }
        }
        if let Some(ov) = self.overlay_vars.get() {
            for id in ov {
                m.string(id, 1);
            }
        }
        if let Some(mf) = self.matrix_field_ids.get() {
            for &id in mf {
                m.string(id, 1);
            }
        }

        Ok(m)
    }

    fn scan_report(&self, m: &Marks, mark_ms: f64) -> Value {
        let pool = self.dyn_strings.borrow();
        let checked = pool.len().min(m.strings[0].0.len() * 64);
        let mut state = self.value_scan.borrow_mut();
        state.cycles += 1;
        let mut class_counts = [[0u64; 2]; 3]; // [live, table_only, unheld] x [count, bytes]
        let mut unheld = Bits::with_len(checked);
        let mut would_release = [0u64; 2];
        for i in 0..checked {
            if pool.is_free(i) {
                continue;
            }
            let class = if m.strings[0].get(i) {
                0
            } else if m.strings[1].get(i) {
                1
            } else {
                2
            };
            let (_, bytes) = pool.row_size(i);
            class_counts[class][0] += 1;
            class_counts[class][1] += bytes as u64;
            if class == 2 {
                unheld.set(i);
                if state.previous_strings.get(i) {
                    would_release[0] += 1;
                    would_release[1] += bytes as u64;
                }
            }
        }
        drop(pool);

        let reclaiming = self.dyn_strings.borrow().reclaiming();
        let mut reclaim = Value::Null;
        let guard = if mode() == Mode::Guard || reclaiming {
            let sweep_start = std::time::Instant::now();
            let mut pool = self.dyn_strings.borrow_mut();
            let previous = pool.guard.take();
            let report = previous.as_deref().map(Condemned::report);
            if let Some(r) = &report {
                state.guard_totals[0] += r["rescued"].as_u64().unwrap_or(0);
                state.guard_totals[1] += r["revived"].as_u64().unwrap_or(0);
            }
            #[cfg(test)]
            let slice_budget = state.slice_us.unwrap_or_else(sweep_slice_us);
            #[cfg(not(test))]
            let slice_budget = sweep_slice_us();
            if reclaiming && slice_budget > 0 {
                let sweep = &mut state.sweep;
                sweep.dropped += sweep.rows.len() as u64;
                sweep.rows.clear();
                if let Some(previous) = &previous {
                    for i in 0..checked {
                        if unheld.get(i) && previous.still(i) && !pool.is_pinned(i) {
                            sweep.rows.push(i as u32);
                        }
                    }
                }
                sweep.rows.reverse();
                sweep.compact = true;
                reclaim = json!({
                    "queued": sweep.rows.len(),
                    "sweep_ms": sweep_start.elapsed().as_secs_f64() * 1e3,
                    "totals": pool.reclaim_stats(),
                });
            } else if reclaiming {
                let dmb = self.strings;
                let (mut released, mut bytes) = (0u64, 0u64);
                if let Some(previous) = &previous {
                    for i in 0..checked {
                        if unheld.get(i)
                            && previous.still(i)
                            && let Some(b) = pool.release(dmb, i)
                        {
                            unheld.clear(i);
                            released += 1;
                            bytes += b as u64;
                        }
                    }
                }
                let (pages, copied) = pool.compact(COMPACT_BUDGET);
                self.string_cache.replace(None);
                reclaim = json!({
                    "released": released,
                    "released_bytes": bytes,
                    "evacuated_pages": pages,
                    "evacuated_bytes": copied,
                    "sweep_ms": sweep_start.elapsed().as_secs_f64() * 1e3,
                    "totals": pool.reclaim_stats(),
                });
            }
            pool.guard = Some(Box::new(Condemned::new(&unheld)));
            Some(json!({
                "since_last_cycle": report,
                "rescued_total": state.guard_totals[0],
                "revived_total": state.guard_totals[1],
            }))
        } else {
            None
        };
        state.previous_strings = unheld;
        json!({
            "cycle": state.cycles,
            "mode": format!("{:?}", mode()).to_lowercase(),
            "tick": self.now.get(),
            "mark_ms": mark_ms,
            "heap_pages": {
                "objects": self.objects.borrow().value_page_report(),
                "lists": self.dmlists.borrow().value_page_report(),
                "associations": self.assoc.borrow().value_page_report(),
                "prepare_calls": state.warm_calls,
                "prepare_us": state.warm_us,
                "max_prepare_us": state.max_warm_us,
            },
            "strings": {
                "dynamic": checked,
                "live": class_counts[0],
                "table_only": class_counts[1],
                "unheld": class_counts[2],
                "would_release": would_release,
            },
            "guard": guard,
            "reclaim": reclaim,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::with_test_vm;

    fn dyn_text(vm: &Vm<'_>, s: &str) -> (Val, usize) {
        let id = vm.alloc_string(s.to_owned());
        (Val { tag: 0x06, data: id }, (id - vm.strings.len() as u32) as usize)
    }

    fn assert_heap_summary(vm: &Vm<'_>) {
        use std::collections::BTreeSet;
        let statics = vm.strings.len() as u32;
        let normalize = |v: Val| match v.tag {
            0x06 | 0x0d | 0x27 if v.data >= statics => Some((0x06, v.data)),
            APPEARANCE => Some((APPEARANCE, v.data)),
            _ => None,
        };
        let mut expected = BTreeSet::new();
        let mut add = |v| { if let Some(key) = normalize(v) { expected.insert(key); } };
        for (_, slot) in vm.objects.borrow().entries() {
            for (field, v) in slot.fields.entries() { add(Val { tag: 0x06, data: field }); add(v); }
        }
        for row in vm.dmlists.borrow().iter_allocated() { for &v in row { add(v); } }
        for (_, tree) in vm.assoc.borrow().iter() { for (k, v) in tree.iter() { add(k); add(v); } }
        assert!(vm.prepare_heap_pages(None).unwrap());
        let mut actual = BTreeSet::new();
        let mut add = |v: Val| { actual.insert((v.tag, v.data)); };
        vm.objects.borrow().visit_value_pages(&mut add);
        vm.dmlists.borrow().visit_value_pages(&mut add);
        vm.assoc.borrow().visit_value_pages(&mut add);
        assert_eq!(actual, expected);
    }

    #[test]
    fn heap_summaries_match_full_walk_after_mutation_and_retirement() {
        with_test_vm(|vm| {
            let (a, _) = dyn_text(vm, "pages: first");
            let (b, _) = dyn_text(vm, "pages: second");
            let field = vm.alloc_name("pages_field");
            let mut ids = Vec::new();
            for i in 0..600 {
                let obj = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                    class_id: 0, fields: vec![(field, a)].into(), created: i,
                });
                let list = vm.lists().create(vec![a, Val { tag: APPEARANCE, data: i }], i % 2 == 0);
                vm.lists().set_assoc(list, a, b);
                ids.push((obj, list));
            }
            assert_heap_summary(vm);
            for (i, &(obj, list)) in ids.iter().enumerate() {
                if i % 3 == 0 {
                    vm.objects.borrow_mut().remove_row(obj);
                    vm.lists().kill(list);
                } else {
                    vm.objects.borrow_mut().get_mut(obj as usize).unwrap().fields.insert(field, b);
                    vm.dmlists.borrow_mut().get_mut(list as usize).unwrap().push(b);
                    let key = vm.assoc.borrow().get(list as usize).unwrap().snapshot_with_keys()[0].0;
                    vm.assoc.borrow_mut().replace_value(list as usize, key, a).unwrap();
                }
            }
            assert!(!vm.heap_pages_ready());
            assert_heap_summary(vm);
            for &(obj, list) in &ids {
                vm.objects.borrow_mut().remove_row(obj);
                vm.lists().kill(list);
            }
            assert_heap_summary(vm);
        });
    }

    #[test]
    fn borrowed_or_incomplete_heap_cannot_commit_a_scan() {
        with_test_vm(|vm| {
            let _borrow = vm.dmlists.borrow_mut();
            assert!(vm.scan_values().is_err());
            assert_eq!(vm.value_scan.borrow().cycles, 0);
        });
    }

    #[test]
    fn cached_marks_track_new_values_and_release_removed_values() {
        with_test_vm(|vm| {
            vm.value_scan.borrow_mut().slice_us = Some(0);
            let (old, old_row) = dyn_text(vm, "pages: old");
            let (new, new_row) = dyn_text(vm, "pages: new");
            let (field_old, field_old_row) = dyn_text(vm, "pages: field old");
            let (field_new, field_new_row) = dyn_text(vm, "pages: field new");
            let field = vm.alloc_name("pages_mutating_field");
            let obj = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                class_id: 0, fields: vec![(field, field_old)].into(), created: 0,
            });
            let list = vm.lists().create(vec![old], false);
            vm.lists().set_assoc(list, Val::num(4.0), old);
            vm.scan_values().unwrap();
            vm.objects.borrow_mut().get_mut(obj as usize).unwrap().fields.insert(field, field_new);
            vm.dmlists.borrow_mut().get_mut(list as usize).unwrap()[0] = new;
            let key = vm.assoc.borrow().get(list as usize).unwrap().snapshot_with_keys()[0].0;
            vm.assoc.borrow_mut().replace_value(list as usize, key, new).unwrap();
            for _ in 0..2 { vm.scan_values().unwrap(); }
            assert!(vm.dyn_strings.borrow().is_free(old_row));
            assert!(vm.dyn_strings.borrow().is_free(field_old_row));
            assert!(!vm.dyn_strings.borrow().is_free(new_row));
            assert!(!vm.dyn_strings.borrow().is_free(field_new_row));
        });
    }

    #[test]
    fn two_phase_reclaim_frees_unheld_strings_and_protects_all_holders() {
        with_test_vm(|vm| {
            vm.value_scan.borrow_mut().slice_us = Some(0);
            let (in_global, g) = dyn_text(vm, "reclaim: global");
            let (in_list, l) = dyn_text(vm, "reclaim: list");
            let (in_key, k) = dyn_text(vm, "reclaim: assoc key");
            let (in_field, o) = dyn_text(vm, "reclaim: object field");
            let (in_app, a) = dyn_text(vm, "reclaim: appearance");
            let (revived_val, rv) = dyn_text(vm, "reclaim: revived");
            let (rescued_val, rs) = dyn_text(vm, "reclaim: rescued");
            let (dead_val, d) = dyn_text(vm, "reclaim: nobody");
            let pinned_id = vm.alloc_name("reclaim_pinned_name");
            let p = (pinned_id - vm.strings.len() as u32) as usize;

            vm.globals.borrow_mut().push(in_global);
            let list = vm.lists().create(vec![in_list], false);
            vm.lists().set_assoc(list, in_key, Val::num(1.0));
            let obj = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                class_id: 0,
                fields: vec![(pinned_id, in_field)].into(),
                created: 1,
            });
            let _ = obj;
            vm.appearances.borrow_mut().entries.push(vec![(pinned_id, in_app)].into());

            // Cycle 1 condemns unheld strings without freeing them.
            let r1 = vm.scan_values().expect("cycle 1");
            assert_eq!(r1["strings"]["would_release"][0], 0);
            assert!(!vm.dyn_strings.borrow().is_free(d));

            // Touch rescued via read, and touch revived via intern hit.
            assert_eq!(vm.string_of(rescued_val.data), "reclaim: rescued");
            assert_eq!(vm.alloc_string("reclaim: revived".to_owned()), revived_val.data);

            // Cycle 2 frees only `dead_val`; revived, rescued, pinned, and all holders survive.
            let r2 = vm.scan_values().expect("cycle 2");
            assert_eq!(r2["guard"]["since_last_cycle"]["rescued"], 1);
            assert_eq!(r2["guard"]["since_last_cycle"]["revived"], 1);
            assert!(vm.dyn_strings.borrow().is_free(d), "unheld twice must be freed");
            assert_eq!(vm.ref_target(0x06, dead_val.data), Val::null(), "freed string ref must be null");
            for idx in [g, l, k, o, a, rv, rs, p] {
                assert!(!vm.dyn_strings.borrow().is_free(idx), "row {idx} must survive");
            }
            // Next allocation reuses the freed slot ID.
            let reused = vm.alloc_string("reclaim: reused".to_owned());
            assert_eq!(reused, dead_val.data);
            assert_eq!(vm.string_of(reused), "reclaim: reused");
        });
    }
}
