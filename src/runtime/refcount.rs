//! `refcount(x)`: how many references BYOND holds to a value, not counting the one
//! `refcount()` itself pushed.
//!
//! The VM does not reference-count, so the count is rebuilt by walking what dd.exe
//! would still hold: globals, the running frame (locals, args, src, usr, `.`, the
//! cache register, the operand stack and the last augmented-assignment operand), the
//! frames suspended in calls further up the chain (through `ActiveFrame`), sleeping
//! tasks, and every list and object reachable from those or from the map. Lists and
//! datums nothing reaches any more are garbage in dd.exe, so their contents don't
//! count, even though this VM never frees their slots.
//!
//! Rules measured against dd.exe (tests/probes_diff/refcount):
//! - a list item counts once per occurrence; an associated key counts twice (vector
//!   and tree) and its value once; an `/alist` entry counts its key and value once;
//! - an object var counts, `loc` included (an item inside `box` is a reference to
//!   `box`); being in a `loc`'s contents counts one more for the item itself;
//! - an area has one built-in reference; turfs, the world, numbers, text and type
//!   paths are always 0.
//!
//! Not modelled: operand stacks of outer frames, and frames whose caller entered them
//! from Rust rather than through `call_frame`/`invoke`.
//!
//! A full walk is linear in the heap. Small worlds walk on every call. A large world
//! (/tg/station: ~1M objects, ~4.5M lists) costs about 100 ms per walk, while dd.exe's
//! own count is O(1); TG's SSgarbage calls `refcount()` every tick, so walking per
//! tick spent each tick's whole budget and starved `CHECK_TICK` work (MC init took
//! minutes). A large world therefore reuses one heap count until it is 20 times as
//! old as the walk took (at least 50 ms), keeping walks near 5% of wall time; the
//! running frame and the roots are always counted fresh. A stale heap count only
//! shifts when TG's GC decides an object is collected, which it rechecks anyway.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use super::state::*;

/// Maintained DM reference counts. These count every stored object/list value:
/// object fields, list vectors and assoc keys/values, contents membership,
/// globals and frame slots. `refcount()` reads this table; it never walks the
/// heap.
#[derive(Default)]
pub(crate) struct RefCounts {
    objects: Vec<u32>,
    lists: Vec<u32>,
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
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.zero.push((0x29, value.data));
                    }
                }
            }
            0x28 if value.data != u32::MAX => {
                if let Some(count) = self.lists.get_mut(value.data as usize) {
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
        }
    });
}

pub(crate) fn track_add(value: Val) {
    track_replace(None, Some(value));
}

pub(crate) fn track_remove(value: Val) {
    track_replace(Some(value), None);
}

/// A root slot is about to lose `value`. The table does not own root counts, so
/// queue the value for a zero-state check instead of decrementing it.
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
            counts.zero.push((value.tag, value.data));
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
        // A turf's loc is its map area, not a stored DM reference. The map owns
        // one area reference instead.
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
    }
}


thread_local! {
    /// Caller frames of the calls in progress, innermost last.
    static ACTIVE: RefCell<Vec<*const Frame>> = const { RefCell::new(Vec::new()) };
    /// `(built at, walk cost, heap identity, object count, counts)` for the
    /// large-world path. Counts are indexed by object id, then by
    /// `object_count + list id`; this avoids rebuilding a hashed map of every
    /// heap reference on each snapshot.
    static SNAPSHOT: RefCell<Option<(Instant, Duration, usize, usize, usize, Vec<u32>)>> = const { RefCell::new(None) };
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

/// Heaps at or above this many objects plus lists use the reused snapshot.
const SNAPSHOT_THRESHOLD: usize = 200_000;

/// A snapshot is reused until it is this many times as old as its walk took.
const SNAPSHOT_REUSE_FACTOR: u32 = 20;

/// ...and at least this old, so a fast walk is still not repeated every call.
const SNAPSHOT_MIN_AGE: Duration = Duration::from_millis(50);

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
    fn heap_size(&self) -> usize {
        self.objects.borrow().len() + self.dmlists.borrow().len()
    }

    /// Values held outside the heap: globals, frames up the chain and sleeping tasks.
    fn for_each_root_value(&self, mut visit: impl FnMut(Val)) {
        for &value in self.globals.borrow().iter() {
            visit(value);
        }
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
        walk
    }

    /// A root slot (global, frame or sleeping stack) still owns this value.
    fn root_holds(&self, f: &Frame, stack: &[Val], aug: Val, target: Val) -> bool {
        let mut held = false;
        self.for_each_root_value(|value| {
            if !held && value.tag == target.tag && value.data == target.data {
                held = true;
            }
        });
        if held {
            return true;
        }
        for_each_direct_value(f, stack, aug, |value| {
            if value.tag == target.tag && value.data == target.data {
                held = true;
            }
        });
        held
    }

    /// Reclaim a zero-count container the way DD's value release does: its
    /// outgoing references are removed, so dependent containers can become zero
    /// too. Work stays in the queue until the map/contents borrows are free.
    fn settle_refcounts(&self, f: &Frame, stack: &[Val], aug: Val) {
        let mut budget = 0usize;
        loop {
            let next = self.world.ref_counts.borrow_mut().pop_zero();
            let Some((tag, id)) = next else { break };
            budget += 1;
            if budget > 1_000_000 {
                break;
            }
            let count = {
                let counts = self.world.ref_counts.borrow();
                if tag == 0x29 { counts.object(id) } else { counts.list(id) }
            };
            if count != 0 {
                continue;
            }
            let target = if tag == 0x29 {
                Val::object(id)
            } else {
                Val { tag: 0x28, data: id }
            };
            if self.root_holds(f, stack, aug, target) {
                continue;
            }
            if tag == 0x28 {
                if id == u32::MAX || self.lists().is_dead(id) {
                    continue;
                }
                self.lists().kill(id);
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
                self.forget_object(id);
                if let Some(slot) = self.objects.borrow_mut().get_mut(id as usize) {
                    slot.class_id = DELETED_CLASS;
                    slot.fields.clear();
                    slot.fields = Default::default();
                }
            }
        }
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
        self.settle_refcounts(f, stack, aug);
        let wanted = key(target);
        let mut local = 0u32;
        for_each_direct_value(f, stack, aug, |value| {
            if key(value) == wanted {
                local += 1;
            }
        });

        let mut outer = 0u32;
        self.for_each_root_value(|value| {
            if key(value) == wanted {
                outer += 1;
            }
        });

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
        local + outer + heap
    }
}
