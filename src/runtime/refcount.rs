//! `refcount(x)`: how many references BYOND holds to a value, not counting the one
//! `refcount()` itself pushed.
//!
//! The VM maintains a counter per object and list, updated whenever a stored
//! object/list value is created, overwritten or destroyed. Object fields, list
//! vectors and assoc trees, contents membership, globals and frame slots update
//! the counter directly. Values held only in the current operand stack or
//! augmented-assignment register are added at the query, as dd.exe's own stack
//! holds them. Zero-count containers are reclaimed at the next safe point, which
//! is what makes an unreachable list stop contributing its items (probe T17).
//!
//! Rules measured against dd.exe (tests/probes_diff/refcount):
//! - a list item counts once per occurrence; an associated key counts twice (vector
//!   and tree) and its value once; an `/alist` entry counts its key and value once;
//! - an object var counts, `loc` included (an item inside `box` is a reference to
//!   `box`); being in a `loc`'s contents counts one more for the item itself;
//! - an area has one built-in reference; turfs, the world, numbers, text and type
//!   paths are always 0.
//!
//! The old reachability scanner remains behind `RUSTYOND_REFCOUNT_AUDIT` as a
//! debug oracle; it is not used for normal queries.

use std::cell::RefCell;

use super::state::*;

static GUARD_WALKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static GUARD_SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static GUARD_NANOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static AUDIT_CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TRACK_FAILS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static UNDERFLOWS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static COLLAPSE_LOG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_QUERIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_POPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_STALE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_CANDIDATES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_DEFERRED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_BUDGET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_KILLED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn track_debug() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("RUSTYOND_REFCOUNT_GUARD_LOG").is_some()
            || std::env::var_os("RUSTYOND_REFCOUNT_AUDIT").is_some()
    })
}

fn collapse_debug() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_COLLAPSE").is_some())
}

fn settle_stats() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_SETTLE_STATS").is_some())
}

/// How many reclamations to print. The default stays small; a boot diagnosis
/// can raise it with `RUSTYOND_REFCOUNT_COLLAPSE_LOG_LIMIT`.
fn collapse_log() -> bool {
    static LIMIT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let limit = *LIMIT.get_or_init(|| {
        std::env::var("RUSTYOND_REFCOUNT_COLLAPSE_LOG_LIMIT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(50)
    });
    collapse_debug() && COLLAPSE_LOG.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < limit
}
static WATCH_OBJECT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
static WATCH_LOGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn watch_object() -> Option<u32> {
    let id = *WATCH_OBJECT.get_or_init(|| {
        std::env::var("RUSTYOND_REFCOUNT_WATCH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(u32::MAX)
    });
    (id != u32::MAX).then_some(id)
}

fn watch_log(id: u32, action: &str, count: u32) {
    if watch_object() == Some(id) && WATCH_LOGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 200 {
        eprintln!("[refcount-watch] {action} id={id} count={count}");
    }
}

/// Maintained DM reference counts. These count every stored object/list value:
/// object fields, list vectors and assoc keys/values, contents membership,
/// globals and frame slots. `refcount()` reads this table; it never walks the
/// heap.
#[derive(Default)]
pub(crate) struct RefCounts {
    objects: Vec<u32>,
    lists: Vec<u32>,
    /// Lists owned by native stores (interned appearances, vis indexes, wire
    /// snapshots) rather than a DM slot. They have no zero-transition to observe,
    /// so they are never collapsed.
    pinned: std::collections::HashSet<u32>,
    /// Containers whose count reached zero. They are reclaimed at a safe point,
    /// after the current expression/stack can no longer revive them.
    zero: Vec<(u8, u32)>,
}

impl RefCounts {
    fn grow_objects(&mut self, id: u32) {
        if self.objects.len() <= id as usize {
            self.objects.resize(id as usize + 1, 0);
        }
    }

    fn grow_lists(&mut self, id: u32) {
        if self.lists.len() <= id as usize {
            self.lists.resize(id as usize + 1, 0);
        }
    }

    pub(crate) fn add(&mut self, value: Val) {
        match value.tag {
            0x29 => {
                self.grow_objects(value.data);
                self.objects[value.data as usize] =
                    self.objects[value.data as usize].saturating_add(1);
                watch_log(value.data, "add", self.objects[value.data as usize]);
            }
            0x28 if value.data != u32::MAX => {
                self.grow_lists(value.data);
                self.lists[value.data as usize] = self.lists[value.data as usize].saturating_add(1);
            }
            _ => {}
        }
    }

    pub(crate) fn remove(&mut self, value: Val) {
        match value.tag {
            0x29 => {
                if let Some(count) = self.objects.get_mut(value.data as usize) {
                    if *count == 0 && track_debug() && UNDERFLOWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
                        eprintln!("[refcount-underflow] object id={} (already zero)", value.data);
                    }
                    *count = count.saturating_sub(1);
                    watch_log(value.data, "remove", *count);
                    if *count == 0 {
                        self.zero.push((0x29, value.data));
                    }
                }
            }
            0x28 if value.data != u32::MAX => {
                if let Some(count) = self.lists.get_mut(value.data as usize) {
                    if *count == 0 && track_debug() && UNDERFLOWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
                        eprintln!("[refcount-underflow] list id={} (already zero)", value.data);
                    }
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.zero.push((0x28, value.data));
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn object(&self, id: u32) -> u32 {
        self.objects.get(id as usize).copied().unwrap_or(0)
    }

    pub(crate) fn list(&self, id: u32) -> u32 {
        self.lists.get(id as usize).copied().unwrap_or(0)
    }

    fn pop_zero(&mut self) -> Option<(u8, u32)> {
        self.zero.pop()
    }

    pub(crate) fn pin_list(&mut self, id: u32) {
        self.pinned.insert(id);
    }

    pub(crate) fn is_pinned(&self, id: u32) -> bool {
        self.pinned.contains(&id)
    }

    fn pinned_lists(&self) -> Vec<u32> {
        self.pinned.iter().copied().collect()
    }
}

thread_local! {
    /// The VM currently executing on this thread. Every world is single-threaded.
    static ACTIVE_COUNTS: RefCell<Option<*const RefCell<RefCounts>>> = const { RefCell::new(None) };
}

pub(crate) fn activate(counts: &RefCell<RefCounts>) {
    ACTIVE_COUNTS.with(|active| *active.borrow_mut() = Some(counts as *const _));
}

pub(crate) fn track_replace(old: Option<Val>, new: Option<Val>) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the world outlives every VM operation and only the VM thread
        // mutates the counter table.
        let counts = unsafe { &*counts };
        if let Ok(mut counts) = counts.try_borrow_mut() {
            if let Some(old) = old {
                counts.remove(old);
            }
            if let Some(new) = new {
                counts.add(new);
            }
        } else if track_debug() && TRACK_FAILS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
            eprintln!("[refcount-track] dropped update: counter table already borrowed");
        }
    });
}

pub(crate) fn track_add(value: Val) {
    track_replace(None, Some(value));
}

pub(crate) fn track_remove(value: Val) {
    track_replace(Some(value), None);
}

/// Native stores own this list without a DM slot; never collapse it.
pub(crate) fn pin_list(id: u32) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the world outlives every VM operation and only the VM thread
        // mutates the counter table.
        let counts = unsafe { &*counts };
        if let Ok(mut counts) = counts.try_borrow_mut() {
            counts.pin_list(id);
        }
    });
}

/// A root slot is about to lose `value`. The table does not own root counts, so
/// queue the value for a zero-state check instead of decrementing it. Tracked
/// owners already queue their own zero transition; skip values they still hold.
pub(crate) fn candidate(value: Val) {
    if !matches!(value.tag, 0x29 | 0x28) || (value.tag == 0x28 && value.data == u32::MAX) {
        return;
    }
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the world outlives every VM operation and only the VM thread
        // mutates the counter table.
        let counts = unsafe { &*counts };
        if let Ok(mut counts) = counts.try_borrow_mut() {
            let count = match value.tag {
                0x29 => counts.object(value.data),
                0x28 => counts.list(value.data),
                _ => 1,
            };
            if count == 0 {
                counts.zero.push((value.tag, value.data));
            }
        }
    });
}

impl Vm<'_> {
    /// Establish maintained counts once the world and boot heap exist.
    pub(crate) fn rebuild_ref_counts(&self) {
        activate(&self.world.ref_counts);
        for (id, slot) in self.objects.borrow_mut().iter_mut().enumerate() {
            slot.fields.set_owner(id as u32);
        }
        for &value in self.globals.borrow().iter() {
            track_add(value);
        }
        // DMB defaults (and `var/static` writes resolved through them) are live
        // references. Reads fall back to them instead of copying into each
        // instance, so they must be counted once here.
        self.for_each_class_default_value(track_add);
        self.appearances.borrow().for_each_value(track_add);
        // Turf loc is the map's area link, not a DM reference. Areas instead
        // own one fixed map reference each.
        for (id, slot) in self.objects.borrow().iter().enumerate() {
            let kind = self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0);
            if kind == 0x0A
                && let Some(loc) = slot.fields.get(&self.loc_id_spatial)
            {
                track_remove(*loc);
            }
            if kind == 0x0B && slot.class_id != DELETED_CLASS {
                self.world.ref_counts.borrow_mut().add(Val::object(id as u32));
            }
        }
        self.lists().track_all();
        self.contents.borrow().track_all();
        // Lists that predate tracker activation never got a creation zero-check.
        // Queue them once; referenced lists will be skipped by their count.
        let list_count = self.dmlists.borrow().len();
        let mut counts = self.world.ref_counts.borrow_mut();
        for id in 0..list_count as u32 {
            counts.zero.push((0x28, id));
        }
    }
}


thread_local! {
    /// Caller frames of the calls in progress, innermost last.
    static ACTIVE: RefCell<Vec<*const Frame>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn with_frames<T>(visit: impl FnOnce(&[&Frame]) -> T) -> T {
    ACTIVE.with(|active| {
        let active = active.borrow();
        // SAFETY: each pointer is registered by an ActiveFrame guard whose
        // shared frame borrow outlives this call. No reference is retained here.
        let frames: Vec<&Frame> = active.iter().map(|&frame| unsafe { &*frame }).collect();
        visit(&frames)
    })
}

/// Registers a caller frame for the duration of a call made from it. The frame is
/// borrowed shared for the guard's whole lifetime, so reading it from a nested
/// `refcount()` is sound.
pub(crate) struct ActiveFrame<'a> {
    _frame: std::marker::PhantomData<&'a Frame>,
}

impl<'a> ActiveFrame<'a> {
    pub(crate) fn enter(frame: &'a Frame) -> Self {
        ACTIVE.with(|a| a.borrow_mut().push(frame as *const Frame));
        ActiveFrame { _frame: std::marker::PhantomData }
    }
}

impl Drop for ActiveFrame<'_> {
    fn drop(&mut self) {
        ACTIVE.with(|a| {
            a.borrow_mut().pop();
        });
    }
}

fn key(v: Val) -> u64 {
    (u64::from(v.tag) << 32) | u64::from(v.data)
}

/// Values a frame holds directly.
fn for_each_frame_value(f: &Frame, mut visit: impl FnMut(Val)) {
    for &value in &f.locals {
        visit(value);
    }
    for &value in &f.args {
        visit(value);
    }
    for value in [f.src, f.usr, f.dot, f.cache.get()] {
        visit(value);
    }
}

/// Native frame slots that are not part of `refcount()`'s answer but still keep
/// a container alive: `args` as a realized list, the cached list key, and
/// snapshot values held by `for()` iterators.
fn for_each_frame_native_value(f: &Frame, mut visit: impl FnMut(Val)) {
    if let Some(id) = f.args_list.get() {
        visit(Val { tag: 0x28, data: id });
    }
    visit(f.cache_key.get());
    for iter in f.iters.iter().chain(f.saved_iters.iter()) {
        for &value in &iter.items {
            visit(value);
        }
    }
}

/// Queue every root a finished frame held. A resumed copy in `pending` is still
/// in the native root set, so releasing the original is safe.
pub(crate) fn release_frame_roots(f: &Frame) {
    for_each_frame_value(f, candidate);
    for_each_frame_native_value(f, candidate);
}

/// A suspended continuation also owns the value its call site will deliver.
pub(crate) fn release_cont_roots(cont: &Cont) {
    release_frame_roots(&cont.f);
    if let ResumeAction::PushConst(value) = cont.action {
        candidate(value);
    }
}

/// Values the current call holds outside the heap.
fn for_each_direct_value(f: &Frame, stack: &[Val], aug: Val, mut visit: impl FnMut(Val)) {
    for_each_frame_value(f, &mut visit);
    for &value in stack {
        visit(value);
    }
    visit(aug);
}

/// Something that reaches heap containers from outside the heap.
struct Walk<'v, 'a> {
    vm: &'v Vm<'a>,
    seen_objects: Vec<bool>,
    seen_lists: Vec<bool>,
    work: Vec<Val>,
}

impl Walk<'_, '_> {
    fn reachable(&self, tag: u8, id: u32) -> bool {
        match tag {
            0x29 => self.seen_objects.get(id as usize).copied().unwrap_or(false),
            0x28 => self.seen_lists.get(id as usize).copied().unwrap_or(false),
            _ => false,
        }
    }

    /// The first reachable edge holding `target`, for diagnosing a missed
    /// count. This runs only when the guard actually saves a container.
    fn reference_path(&self, target: Val) -> Option<String> {
        let vm = self.vm;
        let objects = vm.objects.borrow();
        for (id, seen) in self.seen_objects.iter().enumerate() {
            if !seen {
                continue;
            }
            let Some(slot) = objects.get(id) else { continue };
            if slot.class_id == DELETED_CLASS {
                continue;
            }
            for (field, value) in slot.fields.entries() {
                if value.tag == target.tag && value.data == target.data {
                    let name = vm.string_of(field);
                    let class = vm.class_paths.get(slot.class_id as usize).map_or("?", String::as_str);
                    return Some(format!("object {class} id={id} field={name}"));
                }
            }
        }
        drop(objects);
        let lists = vm.dmlists.borrow();
        let assoc = vm.assoc.borrow();
        for (id, seen) in self.seen_lists.iter().enumerate() {
            if !seen {
                continue;
            }
            if let Some(items) = lists.get(id) {
                for (index, value) in items.iter().enumerate() {
                    if value.tag == target.tag && value.data == target.data {
                        return Some(format!("list id={id} item[{index}]"));
                    }
                }
            }
            if let Some(tree) = assoc.get(id) {
                for (key, value) in tree.iter() {
                    if key.tag == target.tag && key.data == target.data {
                        return Some(format!("list id={id} assoc key"));
                    }
                    if value.tag == target.tag && value.data == target.data {
                        return Some(format!("list id={id} assoc value"));
                    }
                }
            }
        }
        drop(lists);
        drop(assoc);
        if target.tag == 0x29 {
            let contents = vm.contents.borrow();
            for (&holder, members) in contents.members_iter() {
                if members.contains(&target.data) {
                    return Some(format!("contents of object id={holder}"));
                }
            }
        }
        for (slot, &value) in vm.globals.borrow().iter().enumerate() {
            if value.tag == target.tag && value.data == target.data {
                let name = vm.global_vars.entries.iter()
                    .find(|entry| entry.1 == slot)
                    .and_then(|entry| vm.strings.get(entry.0 as usize))
                    .map_or("?", String::as_str);
                return Some(format!("global slot={slot} name={name}"));
            }
        }
        Some("root or map seed (not a heap container edge)".into())
    }

    fn reach(&mut self, v: Val) {
        match v.tag {
            0x29 => {
                if let Some(seen) = self.seen_objects.get_mut(v.data as usize) && !*seen {
                    *seen = true;
                    self.work.push(v);
                }
            }
            0x28 => {
                if let Some(seen) = self.seen_lists.get_mut(v.data as usize) && !*seen {
                    *seen = true;
                    self.work.push(v);
                }
            }
            _ => {}
        }
    }

    /// Walks everything reachable and calls `count` once per reference held by a
    /// reachable container. Counting and queuing happen in the same pass; an
    /// intermediate per-node value vector made every snapshot allocate and copy
    /// every field/list entry a second time.
    fn run(&mut self, mut count: impl FnMut(Val)) {
        let vm = self.vm;
        let objects = vm.objects.borrow();
        let lists = vm.dmlists.borrow();
        let assoc = vm.assoc.borrow();
        let contents = vm.contents.borrow();
        let tags = &vm.class_tags_rc;
        let loc_id = vm.loc_id_spatial;
        while let Some(v) = self.work.pop() {
            if v.tag == 0x29 {
                let Some(slot) = objects.get(v.data as usize) else { continue };
                if slot.class_id == DELETED_CLASS {
                    continue;
                }
                let kind = tags.get(slot.class_id as usize).copied().unwrap_or(0);
                for (id, value) in slot.fields.entries() {
                    // A turf's `loc` is its area, which keeps one fixed count.
                    if id == loc_id && kind == 0x0A {
                        continue;
                    }
                    count(value);
                    self.reach(value);
                }
                if matches!(kind, 0x08 | 0x09)
                    && slot.fields.get(&loc_id).is_some_and(|loc| loc.tag == 0x29)
                {
                    // The item's entry in its loc's contents.
                    count(v);
                }
                if kind == 0x0B {
                    count(v);
                }
                for &member in contents.get(v.data) {
                    self.reach(Val { tag: 0x29, data: member });
                }
            } else {
                let id = v.data as usize;
                // Being in a vis_locs is not a reference (DM reference, vis_locs).
                if let Some(items) = lists.get(id).filter(|_| !contents.vis.is_locs_view(v.data)) {
                    for &value in items {
                        count(value);
                        self.reach(value);
                    }
                }
                if let Some(tree) = assoc.get(id) {
                    for (k, value) in tree.iter() {
                        count(k);
                        count(value);
                        self.reach(k);
                        self.reach(value);
                    }
                }
            }
        }
    }
}

impl<'a> Vm<'a> {
    /// Values held by DMB class defaults. These are shared by every instance
    /// that has not shadowed the field, so a fresh object can still reach them
    /// long after the object that first used them went away.
    fn for_each_class_default_value(&self, mut visit: impl FnMut(Val)) {
        for row in self.class_defaults.iter() {
            for &(_, value) in row {
                visit(value);
            }
        }
    }

    /// Values held outside the table: world vars, client config sets, active
    /// frames and sleeping tasks.
    fn for_each_root_value(&self, mut visit: impl FnMut(Val)) {
        for &value in self.world.fields.values() {
            visit(value);
        }
        for &value in self.world.dynamic_fields.borrow().values() {
            visit(value);
        }
        for set in self.config_sets.borrow().values() {
            for &value in set.values() {
                visit(value);
            }
        }
        for outbound in self.outbound.borrow().iter() {
            if let Outbound::InputPrompt { choices, .. } = outbound {
                for (_, _, _, value) in choices {
                    visit(*value);
                }
            }
        }
        self.stat.borrow().for_each_value(&mut visit);
        ACTIVE.with(|a| {
            let mut frames: Vec<*const Frame> = a.borrow().clone();
            frames.sort();
            frames.dedup();
            for frame in frames {
                // SAFETY: every pointer belongs to a live `ActiveFrame` guard, which
                // holds a shared borrow of the frame until it is popped.
                for_each_frame_value(unsafe { &*frame }, &mut visit);
            }
        });
        for task in self.pending.borrow().iter() {
            for cont in &task.frames {
                for_each_frame_value(&cont.f, &mut visit);
                for &value in &cont.stack {
                    visit(value);
                }
            }
        }
    }

    /// Root values for the reachability oracle. Globals are counted by the
    /// maintained table on the normal path; the walker must seed them too or it
    /// cannot see global-only owners.
    fn for_each_audit_root_value(&self, mut visit: impl FnMut(Val)) {
        for &value in self.globals.borrow().iter() {
            visit(value);
        }
        self.for_each_root_value(&mut visit);
    }

    fn walk(&self) -> Walk<'_, 'a> {
        let mut walk = Walk {
            vm: self,
            seen_objects: vec![false; self.objects.borrow().len()],
            seen_lists: vec![false; self.dmlists.borrow().len()],
            work: Vec::new(),
        };
        // The map keeps its turfs and areas, and through their contents everything
        // placed on it; connected clients keep their mobs.
        let objects = self.objects.borrow();
        for (id, slot) in objects.iter().enumerate() {
            let kind = self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0);
            if slot.class_id != DELETED_CLASS && matches!(kind, 0x0A | 0x0B) {
                walk.reach(Val { tag: 0x29, data: id as u32 });
            }
        }
        drop(objects);
        for &client in self.vm_clients.borrow().iter() {
            walk.reach(Val { tag: 0x29, data: client });
        }
        for &value in self.globals.borrow().iter() {
            walk.reach(value);
        }
        self.for_each_class_default_value(|value| walk.reach(value));
        // Interned appearances and vis indexes own lists outside any DM slot.
        for id in self.world.ref_counts.borrow().pinned_lists() {
            walk.reach(Val { tag: 0x28, data: id });
        }
        self.appearances.borrow().for_each_value(|value| walk.reach(value));
        walk
    }

    /// Debug oracle: the old reachability walk. Only used when
    /// `RUSTYOND_REFCOUNT_AUDIT` is set.
    fn refcount_walk(&self, f: &Frame, stack: &[Val], aug: Val, target: Val) -> u32 {
        let mut walk = self.walk();
        let wanted = key(target);
        let mut count = 0u32;
        let mut seed = |value: Val| {
            if key(value) == wanted {
                count += 1;
            }
            walk.reach(value);
        };
        for_each_direct_value(f, stack, aug, &mut seed);
        self.for_each_audit_root_value(&mut seed);
        walk.run(|value| {
            if key(value) == wanted {
                count += 1;
            }
        });
        count
    }

    /// Where a root-held value lives. Diagnostic only.
    fn root_source(&self, target: Val) -> Option<String> {
        if target.tag == 0x28 && self.world.ref_counts.borrow().is_pinned(target.data) {
            return Some("pinned native appearance/vis list".into());
        }
        let mut appearance = false;
        self.appearances.borrow().for_each_value(|value| {
            if value.tag == target.tag && value.data == target.data {
                appearance = true;
            }
        });
        if appearance {
            return Some("interned appearance store".into());
        }
        for (slot, &value) in self.globals.borrow().iter().enumerate() {
            if value.tag == target.tag && value.data == target.data {
                let name = self.global_vars.entries.iter()
                    .find(|entry| entry.1 == slot)
                    .and_then(|entry| self.strings.get(entry.0 as usize))
                    .map_or("?", String::as_str);
                return Some(format!("global name={name}"));
            }
        }
        for (&id, &value) in self.world.fields.iter() {
            if value.tag == target.tag && value.data == target.data {
                return Some(format!("world.{}", self.string_of(id)));
            }
        }
        for (&id, &value) in self.world.dynamic_fields.borrow().iter() {
            if value.tag == target.tag && value.data == target.data {
                return Some(format!("world.dynamic.{}", self.string_of(id)));
            }
        }
        for (name, set) in self.config_sets.borrow().iter() {
            for (id, &value) in set.iter() {
                if value.tag == target.tag && value.data == target.data {
                    return Some(format!("config {name}.{id}"));
                }
            }
        }
        for (class, row) in self.class_defaults.iter().enumerate() {
            for (field, value) in row {
                if value.tag == target.tag && value.data == target.data {
                    let path = self.class_paths.get(class).map_or("?", String::as_str);
                    return Some(format!("class default {path}.{}", self.string_of(*field)));
                }
            }
        }
        for (idx, outbound) in self.outbound.borrow().iter().enumerate() {
            if let Outbound::InputPrompt { choices, .. } = outbound {
                for (_, _, _, value) in choices {
                    if value.tag == target.tag && value.data == target.data {
                        return Some(format!("outbound input #{idx}"));
                    }
                }
            }
        }
        if self.stat.borrow().contains_value(target) {
            return Some("stat panel".into());
        }
        let mut found = None;
        with_frames(|frames| {
            for frame in frames {
                for_each_frame_value(frame, |value| {
                    if found.is_none() && value.tag == target.tag && value.data == target.data {
                        let proc = self.proc_paths.get(frame.proc_index).map_or("?", String::as_str);
                        found = Some(format!("frame {proc}"));
                    }
                });
            }
        });
        if found.is_some() {
            return found;
        }
        for task in self.pending.borrow().iter() {
            for cont in &task.frames {
                for &value in cont.stack.iter().chain(std::iter::once(&cont.f.src))
                    .chain(cont.f.args.iter()).chain(cont.f.locals.iter())
                {
                    if value.tag == target.tag && value.data == target.data {
                        let proc = self.proc_paths.get(cont.proc).map_or("?", String::as_str);
                        return Some(format!("sleeping task {proc}"));
                    }
                }
                let c = cont.f.cache.get();
                if c.tag == target.tag && c.data == target.data {
                    return Some("sleeping task cache".into());
                }
            }
        }
        None
    }

    /// Print every stored reference to `target`, with the holder's own table
    /// count. Diagnostic only (`RUSTYOND_REFCOUNT_HOLDERS=<id>`).
    fn debug_holders(&self, target: Val) {
        let objects = self.objects.borrow();
        let lists = self.dmlists.borrow();
        let assoc = self.assoc.borrow();
        let counts = self.world.ref_counts.borrow();
        for (id, slot) in objects.iter().enumerate() {
            if slot.class_id == DELETED_CLASS {
                continue;
            }
            for (field, value) in slot.fields.entries() {
                if value.tag == target.tag && value.data == target.data {
                    let class = self.class_paths.get(slot.class_id as usize).map_or("?", String::as_str);
                    let root = self.root_source(Val::object(id as u32)).unwrap_or_else(|| "-".into());
                    eprintln!(
                        "[refcount-holder] object id={id} class={class} count={} field={} root={root}",
                        counts.object(id as u32),
                        self.string_of(field)
                    );
                }
            }
        }
        for (id, items) in lists.iter().enumerate() {
            for (index, value) in items.iter().enumerate() {
                if value.tag == target.tag && value.data == target.data {
                    eprintln!(
                        "[refcount-holder] list id={id} count={} item[{index}] len={} root={}",
                        counts.list(id as u32),
                        items.len(),
                        self.root_source(Val { tag: 0x28, data: id as u32 }).unwrap_or_else(|| "-".into())
                    );
                }
            }
            if let Some(tree) = assoc.get(id) {
                for (key, value) in tree.iter() {
                    if key.tag == target.tag && key.data == target.data {
                        eprintln!("[refcount-holder] list id={id} count={} assoc-key", counts.list(id as u32));
                    }
                    if value.tag == target.tag && value.data == target.data {
                        eprintln!("[refcount-holder] list id={id} count={} assoc-value", counts.list(id as u32));
                    }
                }
            }
        }
    }

    /// Native owners that `refcount()` deliberately does not report, but that
    /// must still stop collapse. Every store is borrowed defensively: a caller in
    /// the middle of updating one of them may have re-entered `refcount()`.
    fn for_each_native_root_value(&self, f: &Frame, mut visit: impl FnMut(Val)) {
        for_each_frame_native_value(f, &mut visit);
        with_frames(|frames| {
            for frame in frames {
                for_each_frame_native_value(frame, &mut visit);
            }
        });
        if let Ok(pending) = self.pending.try_borrow() {
            for task in pending.iter() {
                for cont in &task.frames {
                    for_each_frame_native_value(&cont.f, &mut visit);
                    if let ResumeAction::PushConst(value) = cont.action {
                        visit(value);
                    }
                }
                if let Some(prompt) = &task.prompt {
                    for &value in &prompt.choices {
                        visit(value);
                    }
                }
            }
        }
        if let Some(value) = self.pending_throw.get() {
            visit(value);
        }
        if let Some(value) = self.move_obstacle.get() {
            visit(value);
        }
        self.regex_store.try_for_each_value(&mut visit);
        if let Ok(appearances) = self.appearances.try_borrow() {
            appearances.for_each_value(&mut visit);
        }
        if let Ok(images) = self.client_images.try_borrow() {
            images.for_each_value(&mut visit);
        }
        super::animate::for_each_value(&mut visit);
        super::byondapi::for_each_native_value(&mut visit);
    }

    /// Scan every value held outside the heap once. This serves both sides of
    /// a `refcount()` query: the target's stack/root occurrences, and the root
    /// check for any zero-count candidates. `candidates` is small, so keeping
    /// only its keys avoids building a HashSet of every root on the world.
    fn scan_query_roots(
        &self,
        f: &Frame,
        stack: &[Val],
        aug: Val,
        target: Val,
        candidates: Option<&std::collections::HashSet<u64>>,
    ) -> (u32, u32, std::collections::HashSet<u64>) {
        let wanted = key(target);
        let mut direct = 0;
        let mut outer = 0;
        let mut root_hits = std::collections::HashSet::new();
        let hit = |value: Val, root_hits: &mut std::collections::HashSet<u64>| {
            let k = key(value);
            if candidates.is_some_and(|set| set.contains(&k)) {
                root_hits.insert(k);
            }
        };
        for_each_direct_value(f, stack, aug, |value| {
            if key(value) == wanted {
                direct += 1;
            }
            hit(value, &mut root_hits);
        });
        self.for_each_root_value(|value| {
            if key(value) == wanted {
                outer += 1;
            }
            hit(value, &mut root_hits);
        });
        self.for_each_native_root_value(f, |value| hit(value, &mut root_hits));
        (direct, outer, root_hits)
    }

    /// Reclaim a zero-count container the way DD's value release does: its
    /// outgoing references are removed, so dependent containers can become zero
    /// too. Work stays in the queue until the map/contents borrows are free.
    /// The stack and root occurrences of `target` are returned through `direct`
    /// and `outer` so the caller does not have to scan them a second time.
    fn settle_refcounts(
        &self,
        f: &Frame,
        stack: &[Val],
        aug: Val,
        target: Val,
        direct: &mut u32,
        outer: &mut u32,
    ) {
        let stats = settle_stats();
        let query = if stats {
            SETTLE_QUERIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
        } else {
            0
        };
        let report = |stage: &str| {
            if query != 0 && query % 10 == 0 {
                let load = |counter: &std::sync::atomic::AtomicU64| {
                    counter.load(std::sync::atomic::Ordering::Relaxed)
                };
                eprintln!(
                    "[refcount-settle] stage={stage} queries={} popped={} stale={} deferred={} candidates={} killed={} budget={}",
                    query,
                    load(&SETTLE_POPPED),
                    load(&SETTLE_STALE),
                    load(&SETTLE_DEFERRED),
                    load(&SETTLE_CANDIDATES),
                    load(&SETTLE_KILLED),
                    load(&SETTLE_BUDGET),
                );
            }
        };
        // Auto-reclamation is still under native-root audit. On a large world a
        // missed owner must not delete live state; keep counts maintained but do
        // not collapse until the audit covers every owner. Small test worlds
        // keep exercising the full path.
        if std::env::var_os("RUSTYOND_REFCOUNT_COLLAPSE")
            .is_none_or(|value| value == "0")
            && self.objects.borrow().len() + self.dmlists.borrow().len() >= 200_000
        {
            // Counts stay maintained, but nothing is reclaimed. Still drain the
            // queue so long-lived worlds do not accumulate stale candidates.
            loop {
                let next = self.world.ref_counts.borrow_mut().pop_zero();
                if next.is_none() {
                    break;
                }
                if stats {
                    SETTLE_POPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
            let (d, o, _) = self.scan_query_roots(f, stack, aug, target, None);
            *direct = d;
            *outer = o;
            report("gated");
            return;
        }
        // Collect zero-count, reclaimable entries first. Root membership is
        // checked later against one set, so a large candidate batch does not
        // rescan every frame and native owner for each entry.
        let mut candidates = Vec::new();
        let mut budget = 0usize;
        loop {
            let next = self.world.ref_counts.borrow_mut().pop_zero();
            let Some((tag, id)) = next else { break };
            budget += 1;
            if stats {
                SETTLE_POPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if budget > 1_000_000 {
                // Do not lose the entry we just popped; another query can retry it.
                if stats {
                    SETTLE_BUDGET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                self.world.ref_counts.borrow_mut().zero.push((tag, id));
                break;
            }
            let count = {
                let counts = self.world.ref_counts.borrow();
                if tag == 0x29 { counts.object(id) } else { counts.list(id) }
            };
            if count != 0 {
                if stats {
                    SETTLE_STALE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                continue;
            }
            if tag == 0x28 {
                if id == u32::MAX || self.lists().is_dead(id) || self.world.ref_counts.borrow().is_pinned(id) {
                    continue;
                }
            } else {
                let Some((class, kind, deleted)) = self.objects.borrow().get(id as usize).map(|slot| {
                    (
                        slot.class_id,
                        self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0),
                        slot.class_id == DELETED_CLASS,
                    )
                }) else {
                    continue;
                };
                if deleted || kind == 0x0A || kind == 0x0B || self.class_is_client(class) {
                    continue;
                }
            }
            if stats {
                SETTLE_CANDIDATES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            candidates.push((tag, id));
        }
        if candidates.is_empty() {
            let (d, o, _) = self.scan_query_roots(f, stack, aug, target, None);
            *direct = d;
            *outer = o;
            report("deferred");
            return;
        }
        let candidate_keys: std::collections::HashSet<u64> = candidates
            .iter()
            .map(|&(tag, id)| {
                let value = if tag == 0x29 {
                    Val::object(id)
                } else {
                    Val { tag: 0x28, data: id }
                };
                key(value)
            })
            .collect();
        let (d, o, root_hits) =
            self.scan_query_roots(f, stack, aug, target, Some(&candidate_keys));
        *direct = d;
        *outer = o;

        // The reachability guard is a diagnostic safety net, not part of the
        // normal path. A counter bug is diagnosed with
        // RUSTYOND_REFCOUNT_GUARD=1; production queries must not traverse the
        // heap. RUSTYOND_REFCOUNT_AUDIT independently compares the table with
        // the walker (and catches over-counts as well as under-counts).
        let guard_enabled = std::env::var_os("RUSTYOND_REFCOUNT_GUARD").is_some()
            || std::env::var_os("RUSTYOND_REFCOUNT_GUARD_LOG").is_some()
            || std::env::var_os("RUSTYOND_REFCOUNT_GUARD_STATS").is_some();
        let guard = if guard_enabled {
            let started = std::time::Instant::now();
            let mut walk = self.walk();
            for_each_direct_value(f, stack, aug, |value| walk.reach(value));
            self.for_each_root_value(|value| walk.reach(value));
            self.for_each_native_root_value(f, |value| walk.reach(value));
            walk.run(|_| {});
            let elapsed = started.elapsed();
            GUARD_WALKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            GUARD_NANOS.fetch_add(elapsed.as_nanos().min(u128::from(u64::MAX)) as u64, std::sync::atomic::Ordering::Relaxed);
            crate::latency::record("refcount guard walk", elapsed);
            if std::env::var_os("RUSTYOND_REFCOUNT_GUARD_STATS").is_some() {
                let walks = GUARD_WALKS.load(std::sync::atomic::Ordering::Relaxed);
                let saves = GUARD_SAVES.load(std::sync::atomic::Ordering::Relaxed);
                let nanos = GUARD_NANOS.load(std::sync::atomic::Ordering::Relaxed);
                if walks % 20 == 0 {
                    eprintln!(
                        "[refcount-guard] walks={walks} saves={saves} cpu_us={} last_us={}",
                        nanos / 1000,
                        elapsed.as_micros()
                    );
                }
            }
            Some(walk)
        } else {
            None
        };

        for (tag, id) in candidates {
            let target = if tag == 0x29 {
                Val::object(id)
            } else {
                Val { tag: 0x28, data: id }
            };
            if root_hits.contains(&key(target)) {
                // A root still owns this value. Leave it alone; when that root
                // releases it, release_frame_roots queues it again. Requeueing
                // here would rescan every root-held value on each query.
                if stats {
                    SETTLE_DEFERRED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                continue;
            }
            if guard.as_ref().is_some_and(|walk| walk.reachable(tag, id)) {
                GUARD_SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if std::env::var_os("RUSTYOND_REFCOUNT_GUARD_LOG").is_some() {
                    let target = if tag == 0x29 { Val::object(id) } else { Val { tag: 0x28, data: id } };
                    let edge = guard.as_ref().and_then(|walk| walk.reference_path(target))
                        .unwrap_or_else(|| "unknown".into());
                    if tag == 0x29 {
                        let (class, created, fields) = self.objects.borrow().get(id as usize)
                            .map_or(("?", 0, 0), |slot| (
                                self.class_paths.get(slot.class_id as usize).map_or("?", String::as_str),
                                slot.created,
                                slot.fields.len(),
                            ));
                        eprintln!(
                            "[refcount-guard] saved object id={id} class={class} created={created} fields={fields} edge={edge}"
                        );
                    } else {
                        let count = self.world.ref_counts.borrow().list(id);
                        eprintln!(
                            "[refcount-guard] saved list id={id} count={count} items={} edge={edge}",
                            self.dmlists.borrow().get(id as usize).map_or(0, Vec::len)
                        );
                    }
                }
                continue;
            }
            if tag == 0x28 {
                if id == u32::MAX || self.lists().is_dead(id) || self.world.ref_counts.borrow().is_pinned(id) {
                    continue;
                }
                if collapse_log() {
                    let lists = self.dmlists.borrow();
                    let preview = lists.get(id as usize).map_or_else(Vec::new, |items| {
                        items.iter().take(6).map(|v| format!("{:02x}:{}", v.tag, v.data)).collect()
                    });
                    eprintln!(
                        "[refcount-collapse] list id={id} items={} preview={preview:?}",
                        lists.get(id as usize).map_or(0, Vec::len)
                    );
                }
                self.lists().kill(id);
                if stats {
                    SETTLE_KILLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            } else {
                let Some((class, kind, deleted)) = self.objects.borrow().get(id as usize).map(|slot| {
                    (
                        slot.class_id,
                        self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0),
                        slot.class_id == DELETED_CLASS,
                    )
                }) else {
                    continue;
                };
                if deleted || kind == 0x0A || kind == 0x0B || self.class_is_client(class) {
                    continue;
                }
                if collapse_log() {
                    let objects = self.objects.borrow();
                    let slot = objects.get(id as usize);
                    eprintln!(
                        "[refcount-collapse] object id={id} class={} created={} fields={}",
                        self.class_paths.get(class as usize).map_or("?", String::as_str),
                        slot.map_or(0, |slot| slot.created),
                        slot.map_or(0, |slot| slot.fields.len())
                    );
                }
                self.forget_object(id);
                if stats {
                    SETTLE_KILLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(slot) = self.objects.borrow_mut().get_mut(id as usize) {
                    slot.class_id = DELETED_CLASS;
                    slot.fields.clear();
                    slot.fields = Default::default();
                }
            }
        }
        report("done");
    }

    /// `refcount(target)` evaluated in frame `f` with operand stack `stack` (the
    /// argument already popped) and `aug` the frame's last augmented operand.
    pub(crate) fn refcount(&self, f: &Frame, stack: &[Val], aug: Val, target: Val) -> u32 {
        let counted = match target.tag {
            0x28 => target.data != u32::MAX,
            0x29 => {
                let kind = self.objects.borrow().get(target.data as usize).map(|slot| {
                    if slot.class_id == DELETED_CLASS {
                        0
                    } else {
                        self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0x20)
                    }
                });
                kind.is_some_and(|kind| kind != 0 && kind != 0x0A)
            }
            _ => false,
        };
        if !counted {
            return 0;
        }
        let mut local = 0u32;
        let mut outer = 0u32;
        self.settle_refcounts(f, stack, aug, target, &mut local, &mut outer);

        let heap = {
            let counts = self.world.ref_counts.borrow();
            match target.tag {
                0x29 => counts.object(target.data),
                0x28 => counts.list(target.data),
                _ => 0,
            }
        };
        if std::env::var_os("RUSTYOND_REFCOUNT_DEBUG").is_some() {
            eprintln!(
                "[refcount] tag=0x{:02x} id={} local={local} outer={outer} heap={heap}",
                target.tag, target.data
            );
        }
        let total = local + outer + heap;
        if std::env::var_os("RUSTYOND_REFCOUNT_AUDIT").is_some() {
            let every = std::env::var("RUSTYOND_REFCOUNT_AUDIT_EVERY")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&v| v != 0)
                .unwrap_or(1);
            let call = AUDIT_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if call % every == 0 {
                let walked = self.refcount_walk(f, stack, aug, target);
                if walked != total {
                    let (kind, detail) = if target.tag == 0x29 {
                        let class = self.objects.borrow().get(target.data as usize)
                            .and_then(|slot| self.class_paths.get(slot.class_id as usize))
                            .map_or("?", String::as_str);
                        ("object", class.to_string())
                    } else {
                        ("list", self.dmlists.borrow().get(target.data as usize).map_or(0, Vec::len).to_string())
                    };
                    eprintln!(
                        "[refcount-audit] tag=0x{:02x} id={} {kind}={detail} table={} walk={} delta={}",
                        target.tag, target.data, total, walked, i64::from(total) - i64::from(walked)
                    );
                    if target.tag == 0x29
                        && std::env::var("RUSTYOND_REFCOUNT_HOLDERS").ok()
                            .and_then(|v| v.parse::<u32>().ok()) == Some(target.data)
                    {
                        self.debug_holders(target);
                    }
                }
            }
        }
        total
    }
}
