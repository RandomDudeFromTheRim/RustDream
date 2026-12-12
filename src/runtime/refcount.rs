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
//! - a list item counts once per occurrence; an ordinary association's key is
//!   borrowed from that vector, and its value counts once. Alist keys are separate;
//! - an object var counts, `loc` included (an item inside `box` is a reference to
//!   `box`); being in a `loc`'s contents counts one more for the item itself;
//! - an area has one built-in reference; turfs, the world, numbers, text and type
//!   paths are always 0.
//!
//! The old reachability scanner remains behind `RUSTYOND_REFCOUNT_AUDIT` as a
//! debug oracle; it is not used for normal queries.

use std::cell::{Cell, RefCell};

use super::state::*;

mod report;

/// Native interpreter temporaries. These belong to one invocation, not to the
/// persistent frame copied by sleep/spawn.
pub(crate) struct ScratchValues([Cell<Val>; 2]);

impl ScratchValues {
    pub(crate) fn new() -> Self { Self([Cell::new(Val::null()), Cell::new(Val::null())]) }
    pub(crate) fn get(&self, slot: usize) -> Val { self.0[slot].get() }
    pub(crate) fn replace(&self, slot: usize, value: Val) -> Val { self.0[slot].replace(value) }
    pub(crate) fn take(&self, slot: usize) -> Val { self.replace(slot, Val::null()) }
}

#[derive(Clone, Copy)]
struct ScratchSpan {
    values: *const ScratchValues,
    counts: *const RefCell<RefCounts>,
}

thread_local! {
    static SCRATCH_VALUES: RefCell<Vec<ScratchSpan>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct ScratchRoots<'a> {
    values: &'a ScratchValues,
    counts: &'a RefCell<RefCounts>,
}

impl<'a> ScratchRoots<'a> {
    pub(crate) fn enter(values: &'a ScratchValues, counts: &'a RefCell<RefCounts>) -> Self {
        SCRATCH_VALUES.with(|active| active.borrow_mut().push(ScratchSpan { values, counts }));
        Self { values, counts }
    }
}

impl Drop for ScratchRoots<'_> {
    fn drop(&mut self) {
        SCRATCH_VALUES.with(|active| {
            let span = active.borrow_mut().pop().expect("missing interpreter scratch roots");
            assert!(std::ptr::eq(span.values, self.values));
            assert!(std::ptr::eq(span.counts, self.counts));
        });
        let mut counts = self.counts.borrow_mut();
        // The zero queue is LIFO; frame-exit candidates are added afterward.
        for slot in [1, 0] {
            let value = counts.owner_value(self.values.take(slot));
            let count = match value.tag {
                0x29 => counts.object(value.data),
                0x28 if value.data != u32::MAX => counts.list(value.data),
                _ => continue,
            };
            if count == 0 { counts.queue(value.tag, value.data, current_frame()); }
        }
    }
}

fn for_each_scratch_value(counts: &RefCell<RefCounts>, mut visit: impl FnMut(Val)) -> bool {
    SCRATCH_VALUES.with(|active| {
        let Ok(spans) = active.try_borrow() else { return false };
        for span in spans.iter() {
            if !std::ptr::eq(span.counts, counts) { continue; }
            // SAFETY: ScratchRoots borrows the stack-allocated cells for the
            // entire registration; mutation is only through Cell on this thread.
            let values = unsafe { &*span.values };
            visit(values.get(0));
            visit(values.get(1));
        }
        true
    })
}

#[derive(Clone, Copy)]
struct RootSpan {
    values: *const Val,
    len: usize,
    counts: *const RefCell<RefCounts>,
}

thread_local! {
    static BORROWED_VALUES: RefCell<Vec<RootSpan>> = const { RefCell::new(Vec::new()) };
}

/// Counted native argument storage whose Rust slice stays immutable across DM calls.
pub(crate) struct BorrowedValueRoots<'a> {
    values: &'a [Val],
    counts: &'a RefCell<RefCounts>,
    release: bool,
}

impl<'a> BorrowedValueRoots<'a> {
    pub(crate) fn enter(values: &'a [Val], counts: &'a RefCell<RefCounts>) -> Self {
        BORROWED_VALUES.with(|active| active.borrow_mut().push(RootSpan {
            values: values.as_ptr(), len: values.len(), counts,
        }));
        Self { values, counts, release: true }
    }

    /// Publish an existing operand stack without ending its ownership on drop.
    pub(crate) fn stack(values: &'a [Val], counts: &'a RefCell<RefCounts>) -> Self {
        let mut roots = Self::enter(values, counts);
        roots.release = false;
        roots
    }
}

impl Drop for BorrowedValueRoots<'_> {
    fn drop(&mut self) {
        BORROWED_VALUES.with(|active| {
            let span = active.borrow_mut().pop().expect("missing native argument roots");
            assert_eq!(span.values, self.values.as_ptr());
            assert_eq!(span.len, self.values.len());
            assert!(std::ptr::eq(span.counts, self.counts));
        });
        if !self.release { return; }
        let mut counts = self.counts.borrow_mut();
        for &value in self.values {
            let owner = counts.owner_value(value);
            let count = match owner.tag {
                0x29 => counts.object(owner.data),
                0x28 if owner.data != u32::MAX => counts.list(owner.data),
                _ => continue,
            };
            if count == 0 { counts.queue(owner.tag, owner.data, current_frame()); }
        }
    }
}

fn for_each_borrowed_value(counts: &RefCell<RefCounts>, mut visit: impl FnMut(Val)) -> bool {
    BORROWED_VALUES.with(|active| {
        let Ok(spans) = active.try_borrow() else { return false };
        for span in spans.iter() {
            if !std::ptr::eq(span.counts, counts) { continue; }
            // SAFETY: the guard's shared slice borrow outlives its registration.
            // Values cannot move or be mutated until its LIFO guard is dropped.
            for &value in unsafe { std::slice::from_raw_parts(span.values, span.len) } { visit(value); }
        }
        true
    })
}

fn visit_root_store<T>(store: &RefCell<T>, visit: impl FnOnce(&T)) -> bool {
    let Ok(values) = store.try_borrow() else { return false };
    visit(&values);
    true
}

/// Strong engine ownership across a Rust scope that may re-enter DM.
#[derive(Default)]
pub(crate) struct NativeRootScopes {
    next: Cell<u64>,
    values: RefCell<std::collections::BTreeMap<u64, Vec<Val>>>,
}

pub(crate) struct NativeRootScope<'a> {
    registry: &'a NativeRootScopes,
    counts: &'a RefCell<RefCounts>,
    id: u64,
}

impl NativeRootScopes {
    pub(crate) fn hold<'a>(&'a self, counts: &'a RefCell<RefCounts>, values: Vec<Val>) -> NativeRootScope<'a> {
        let id = self.next.get();
        self.next.set(id.checked_add(1).expect("native root scope IDs exhausted"));
        self.values.borrow_mut().insert(id, values);
        NativeRootScope { registry: self, counts, id }
    }

    fn for_each_value(&self, mut visit: impl FnMut(Val)) -> bool {
        let Ok(scopes) = self.values.try_borrow() else { return false };
        for values in scopes.values() { for &value in values { visit(value); } }
        true
    }
}

impl Drop for NativeRootScope<'_> {
    fn drop(&mut self) {
        if let Some(values) = self.registry.values.borrow_mut().remove(&self.id) {
            let mut counts = self.counts.borrow_mut();
            for value in values {
                let count = match value.tag {
                    0x29 => counts.object(value.data),
                    0x28 if value.data != u32::MAX => counts.list(value.data),
                    _ => continue,
                };
                if count == 0 { counts.queue(value.tag, value.data, current_frame()); }
            }
        }
    }
}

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
static SETTLE_DRAIN_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUERY_DIRECT_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUERY_ROOTS_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUERY_NATIVE_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_KILL_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLE_TOTAL_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NAT_FRAMES_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NAT_PENDING_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NAT_REGEX_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NAT_IMG_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NAT_BYOND_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NAT_OTHER_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CAND_LARGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LARGE_SAMPLES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DEFER_SAMPLES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn defer_sample_min_query() -> Option<u64> {
    static MIN_Q: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *MIN_Q.get_or_init(|| {
        std::env::var("RUSTYOND_REFCOUNT_DEFER_SAMPLE").ok().map(|v| v.parse::<u64>().unwrap_or(800_000))
    })
}

fn track_debug() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("RUSTYOND_REFCOUNT_GUARD_LOG").is_some()
            || std::env::var_os("RUSTYOND_REFCOUNT_AUDIT").is_some()
    })
}

pub(crate) fn collapse_disabled() -> bool {
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DISABLED.get_or_init(|| {
        std::env::var_os("RUSTYOND_REFCOUNT_COLLAPSE").is_some_and(|value| value == "0")
    })
}

fn guard_stats_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_GUARD_STATS").is_some())
}

fn guard_log_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_GUARD_LOG").is_some())
}

fn guard_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("RUSTYOND_REFCOUNT_GUARD").is_some()
            || guard_log_enabled()
            || guard_stats_enabled()
    })
}

fn refcount_debug_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_DEBUG").is_some())
}

fn refcount_audit_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_AUDIT").is_some())
}

#[inline]
fn frame_slot_holds_exact(f: &Frame, value: Val) -> bool {
    f.locals.contains(&value)
        || (f.args_list.get().is_none() && f.args.contains(&value))
        || f.src == value
        || f.usr == value
        || f.dot == value
        || f.cache.get() == value
        || f.cache_key.get() == value
        || (value.tag == 0x28 && f.args_list.get() == Some(value.data))
}

#[inline]
fn frame_holds_exact_ref(f: &Frame, stack: &[Val], aug: Val, value: Val) -> bool {
    frame_slot_holds_exact(f, value) || aug == value || stack.contains(&value)
}

#[inline]
fn active_slice_holds_exact(active: &[*const Frame], skip: *const Frame, value: Val) -> bool {
    // Walk innermost-first: the immediate caller is almost always the holder.
    for &ptr in active.iter().rev() {
        if std::ptr::eq(ptr, skip) {
            continue;
        }
        // SAFETY: ActiveFrame guards keep every registered frame borrow live.
        if frame_slot_holds_exact(unsafe { &*ptr }, value) {
            return true;
        }
    }
    false
}

fn collapse_debug() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("RUSTYOND_REFCOUNT_COLLAPSE")
            .is_ok_and(|value| value != "0")
    })
}

/// Diagnostic override for proc-exit batching. Native cleanup precedes the
/// caller's next instruction: values above 1 delay observable Del side effects,
/// and 0 disables this boundary. Normal execution settles every released frame.
fn exit_settle_threshold() -> usize {
    static THRESHOLD: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *THRESHOLD.get_or_init(|| {
        std::env::var("RUSTYOND_REFCOUNT_EXIT_THRESHOLD")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1)
    })
}

fn settle_stats() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUSTYOND_REFCOUNT_SETTLE_STATS").is_some())
}

fn settle_stats_every() -> u64 {
    static EVERY: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *EVERY.get_or_init(|| std::env::var("RUSTYOND_REFCOUNT_SETTLE_EVERY").ok()
        .and_then(|value| value.parse().ok()).filter(|&value| value > 0).unwrap_or(1000))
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
mod counters;
#[derive(Default)]
pub(crate) struct RefCounts {
    pub(super) holders: super::reference_index::Holders,
    objects: counters::Counters,
    lists: counters::Counters,
    /// Typed appearance edges do not participate in datum/list collapse.
    appearance_values: std::collections::HashMap<u32, u32>,
    /// Lists owned by native stores (interned appearances, vis indexes, wire
    /// snapshots) rather than a DM slot. They have no zero-transition to observe,
    /// so they are never collapsed.
    pinned: std::collections::HashSet<u32>,
    /// Containers whose count reached zero, tagged with the frame that dropped
    /// them. They are reclaimed at a safe point, after the current expression
    /// and stack can no longer revive them.
    zero: Vec<(u8, u32, usize)>,
    /// Zero-count values owned by a frame that is still on the call stack. They
    /// stay parked until that frame exits, instead of being re-popped and
    /// rescanned by every nested `refcount()` query.
    deferred: Vec<(u8, u32, usize)>,
    /// Detached list payloads retain their existing counts until each release.
    list_releases: Vec<Val>,
    release_scopes: usize,
    /// Native alist destruction and exceptional indexed writes can leave
    /// retained Values. Coalesce them; explicit deletion invalidates the refs.
    retained_native_values: std::collections::HashMap<(u8, u32), u32>,
    /// Monotonic count of zero transitions, so a frame can tell whether it
    /// produced work worth settling at its exit.
    candidate_seq: u64,
    /// Objects whose `Del()` is already running. A re-entrant query must not
    /// reclaim the same object a second time before its `Del()` has returned.
    collapsing: std::collections::HashSet<u32>,
    /// Native datums keep a deletion bias after automatic Del dispatch. An
    /// override that omits its parent keeps its fields and is not auto-run again.
    datum_delete_started: std::collections::HashSet<u32>,
    /// Mobs with a truthy `key`/`ckey`. BYOND roots these in its login table, so
    /// they must be visible to `refcount()` without scanning every object.
    keyed_mobs: std::collections::HashSet<u32>,
    /// Synthetic backing lists represent owner-specific native view values.
    view_owners: std::collections::HashMap<u32, u32>,
    /// Reverse of view_owners, also weak. Candidate checks use this to avoid
    /// normalizing every list in a large iterator snapshot on every query.
    owned_views: std::collections::HashMap<u32, Vec<u32>>,
    owner_views: std::collections::HashMap<u32, u32>,
    /// Weak native field caches. Only this exact owner/field link is uncounted;
    /// the same view in a user field or list is an owning reference.
    builtin_views: std::collections::HashMap<u32, Vec<(u32, u32)>>,
}

impl RefCounts {
    pub(crate) fn forget_datum_deletion(&mut self, id: u32) {
        self.datum_delete_started.remove(&id);
        self.forget_native_retain(Val::object(id));
    }

    fn forget_native_retain(&mut self, value: Val) {
        if let Some(count) = self.retained_native_values.remove(&(value.tag, value.data)) {
            for _ in 0..count { self.remove(value); }
        }
    }

    fn for_each_detached_value(&self, mut visit: impl FnMut(Val)) {
        for &value in &self.list_releases { visit(value); }
        for (&(tag, data), &count) in &self.retained_native_values {
            for _ in 0..count { visit(Val { tag, data }); }
        }
    }

    pub(crate) fn owner_value(&self, value: Val) -> Val {
        if value.tag == 0x28 && let Some(&owner) = self.view_owners.get(&value.data) {
            return Val::object(owner);
        }
        value
    }

    fn pending_root_count<S: std::hash::BuildHasher>(
        &self,
        roots: &std::collections::HashMap<u64, u32, S>,
        k: u64,
    ) -> u32 {
        let mut n = roots.get(&k).copied().unwrap_or(0);
        // Views can detach without a pending queue mutation. The queue indexes
        // raw values; use the live reverse ownership map for object queries.
        if (k >> 32) as u8 == 0x29 && let Some(views) = self.owned_views.get(&(k as u32)) {
            for &view in views {
                n += roots.get(&key(Val { tag: 0x28, data: view })).copied().unwrap_or(0);
            }
        }
        n
    }

    fn has_raw_root_set<S: std::hash::BuildHasher>(
        &self,
        roots: &std::collections::HashSet<u64, S>,
        k: u64,
    ) -> bool {
        if roots.contains(&k) {
            return true;
        }
        if (k >> 32) as u8 == 0x29 && let Some(views) = self.owned_views.get(&(k as u32)) {
            return views.iter().any(|&view| roots.contains(&key(Val { tag: 0x28, data: view })));
        }
        false
    }

    fn has_byondapi_root(
        &self,
        held: &std::collections::HashMap<(u8, u32), u32>,
        k: u64,
    ) -> bool {
        let tag = (k >> 32) as u8;
        let id = k as u32;
        if held.contains_key(&(tag, id)) {
            return true;
        }
        if tag == 0x29 && let Some(views) = self.owned_views.get(&id) {
            return views.iter().any(|&view| held.contains_key(&(0x28, view)));
        }
        false
    }

    pub(crate) fn view_for_owner(&self, owner: u32) -> Option<u32> {
        self.owner_views.get(&owner).copied()
    }

    pub(crate) fn register_view(&mut self, list: u32, owner: u32) {
        assert!(self.owner_views.insert(owner, list).is_none());
        self.register_owned_view(list, owner);
    }

    pub(crate) fn register_owned_view(&mut self, list: u32, owner: u32) {
        assert!(self.view_owners.insert(list, owner).is_none());
        self.owned_views.entry(owner).or_default().push(list);
        self.pin_list(list);
    }

    pub(crate) fn builtin_view(&self, owner: u32, field: u32) -> Option<u32> {
        self.builtin_views.get(&owner)?.iter().find(|&&(id, _)| id == field).map(|&(_, list)| list)
    }

    pub(crate) fn register_builtin_view(&mut self, list: u32, owner: u32, field: u32) {
        assert!(self.builtin_view(owner, field).is_none());
        self.register_owned_view(list, owner);
        self.builtin_views.entry(owner).or_default().push((field, list));
    }

    pub(crate) fn is_builtin_view_field(&self, owner: u32, field: u32, value: Val) -> bool {
        value.tag == 0x28 && self.builtin_view(owner, field) == Some(value.data)
    }

    pub(crate) fn take_builtin_views(&mut self, owner: u32) -> Vec<(u32, u32)> {
        self.builtin_views.remove(&owner).unwrap_or_default()
    }
    pub(crate) fn add(&mut self, value: Val) {
        let owner = self.owner_value(value);
        if owner != value { self.add(owner); }
        match value.tag {
            0x29 => { let count = self.objects.increment(value.data); watch_log(value.data, "add", count); }
            0x28 if value.data != u32::MAX => { self.lists.increment(value.data); }
            super::appearance::APPEARANCE => {
                *self.appearance_values.entry(value.data).or_default() += 1;
            }
            _ => {}
        }
    }

    pub(crate) fn remove(&mut self, value: Val) {
        let owner = self.owner_value(value);
        if owner != value { self.remove(owner); }
        let (count, present) = match value.tag {
            0x29 => (self.objects.decrement(value.data), (value.data as usize) < self.objects.len()),
            0x28 if value.data != u32::MAX => (self.lists.decrement(value.data), (value.data as usize) < self.lists.len()),
            super::appearance::APPEARANCE => {
                if let std::collections::hash_map::Entry::Occupied(mut count) =
                    self.appearance_values.entry(value.data)
                {
                    if *count.get() == 1 { count.remove(); } else { *count.get_mut() -= 1; }
                }
                return;
            }
            _ => return,
        };
        if !present { return; }
        if count.is_none() && track_debug() && UNDERFLOWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
            eprintln!("[refcount-underflow] {} id={} (already zero)", if value.tag == 0x29 { "object" } else { "list" }, value.data);
        }
        let count = count.unwrap_or(0);
        if value.tag == 0x29 { watch_log(value.data, "remove", count); }
        if count == 0 {
            self.holders.forget(value);
            self.queue(value.tag, value.data, current_frame());
        }
    }

    pub(crate) fn object(&self, id: u32) -> u32 { self.objects.get(id) }
    pub(crate) fn list(&self, id: u32) -> u32 { self.lists.get(id) }

    #[inline]
    pub(crate) fn is_held_or_pinned(&self, value: Val) -> bool {
        let owner = self.owner_value(value);
        match owner.tag {
            0x29 => self.objects.get(owner.data) != 0,
            0x28 => owner.data == u32::MAX || self.lists.get(owner.data) != 0 || self.is_pinned(owner.data),
            _ => true,
        }
    }

    fn queue(&mut self, tag: u8, id: u32, origin: usize) {
        let value = self.owner_value(Val { tag, data: id });
        if value.tag == 0x28 && (value.data == u32::MAX || self.is_pinned(value.data)) {
            return;
        }
        let entry = (value.tag, value.data, origin);
        if self.zero.last() == Some(&entry) {
            return;
        }
        self.zero.push(entry);
        self.candidate_seq += 1;
    }

    pub(crate) fn candidate_seq(&self) -> u64 {
        self.candidate_seq
    }

    fn pop_zero(&mut self) -> Option<(u8, u32, usize)> {
        self.zero.pop().map(|(tag, id, origin)| {
            let value = self.owner_value(Val { tag, data: id });
            (value.tag, value.data, origin)
        })
    }

    #[inline]
    pub(crate) fn has_zero(&self) -> bool {
        !self.zero.is_empty() || !self.list_releases.is_empty()
    }

    fn zero_len(&self) -> usize {
        self.zero.len()
    }

    fn discard_list_releases(&mut self) {
        while let Some(value) = self.list_releases.pop() { self.remove(value); }
    }

    fn discard_zero(&mut self) -> usize {
        let count = self.zero.len();
        self.zero.clear();
        count
    }

    pub(crate) fn memory_stats(&self) -> serde_json::Value {
        serde_json::json!({
            "object_slots": self.objects.len(), "list_slots": self.lists.len(),
            "counter_bytes": self.objects.storage_bytes() + self.lists.storage_bytes(),
            "queued": self.zero.len(), "deferred": self.deferred.len(),
            "queue_bytes": (self.zero.capacity() + self.deferred.capacity()) * size_of::<(u8, u32, usize)>(),
            "pinned_lists": self.pinned.len(), "keyed_mobs": self.keyed_mobs.len(),
            "datum_delete_started": self.datum_delete_started.len(),
            "view_alias_entries": self.view_owners.len(), "view_alias_capacity": self.view_owners.capacity(),
            "owned_view_owners": self.owned_views.len(), "owned_view_capacity": self.owned_views.capacity(),
            "view_cache_entries": self.owner_views.len(), "view_cache_capacity": self.owner_views.capacity(),
            "builtin_view_owners": self.builtin_views.len(),
            "proc_exit_threshold": exit_settle_threshold(),
            "pending_list_releases": self.list_releases.len(),
            "retained_native_values": self.retained_native_values.len(),
        })
    }

    /// Move values parked for `frame` back into the active queue as that frame
    /// ends. Its own operand stack is gone, so the exit scan can check them
    /// against the caller's roots exactly once.
    pub(crate) fn promote_deferred(&mut self, frame: usize) -> bool {
        let mut promoted = false;
        let mut index = 0;
        while index < self.deferred.len() {
            if self.deferred[index].2 == frame {
                let (tag, id, origin) = self.deferred.swap_remove(index);
                self.queue(tag, id, origin);
                promoted = true;
            } else {
                index += 1;
            }
        }
        promoted
    }

    fn begin_collapse(&mut self, id: u32) -> bool {
        self.collapsing.insert(id)
    }

    fn end_collapse(&mut self, id: u32) {
        self.collapsing.remove(&id);
    }

    fn is_collapsing(&self, id: u32) -> bool {
        self.collapsing.contains(&id)
    }

    pub(crate) fn pin_list(&mut self, id: u32) {
        self.pinned.insert(id);
    }

    fn forget_dead_list(&mut self, id: u32) {
        self.holders.forget(Val { tag: 0x28, data: id });
        self.forget_native_retain(Val { tag: 0x28, data: id });
        self.pinned.remove(&id);
        if let Some(owner) = self.view_owners.remove(&id) {
            if let Some(views) = self.owned_views.get_mut(&owner) {
                views.retain(|&list| list != id);
                if views.is_empty() { self.owned_views.remove(&owner); }
            }
            if self.owner_views.get(&owner) == Some(&id) {
                self.owner_views.remove(&owner);
            }
        }
        if self.pinned.capacity() > 1024 && self.pinned.len() < self.pinned.capacity() / 4 {
            self.pinned.shrink_to_fit();
        }
    }

    pub(crate) fn is_pinned(&self, id: u32) -> bool {
        self.pinned.contains(&id)
    }

    fn set_keyed_mob(&mut self, id: u32, keyed: bool) {
        if keyed {
            self.keyed_mobs.insert(id);
        } else {
            self.keyed_mobs.remove(&id);
        }
    }

    fn keyed_mobs(&self) -> impl Iterator<Item = u32> + '_ {
        self.keyed_mobs.iter().copied()
    }

    fn pinned_lists(&self) -> impl Iterator<Item = u32> + '_ {
        self.pinned.iter().copied().filter(|id| !self.view_owners.contains_key(id))
    }
}

thread_local! {
    /// The VM currently executing on this thread. Every world is single-threaded.
    static ACTIVE_COUNTS: RefCell<Option<*const RefCell<RefCounts>>> = const { RefCell::new(None) };
    /// The frame whose code produced a zero transition. A proc exit may only
    /// reclaim candidates owned by its own frame; values still on a caller's
    /// operand stack are deferred until that caller returns.
    static CURRENT_FRAME: Cell<usize> = const { Cell::new(0) };
}

fn current_frame() -> usize {
    CURRENT_FRAME.with(|frame| frame.get())
}

pub(crate) fn is_quiet() -> bool {
    CURRENT_FRAME.with(|frame| frame.get() == 0)
        && ACTIVE.with(|active| active.try_borrow().is_ok_and(|v| v.is_empty()))
}

/// Whether `frame` is still on the call stack as a caller. Candidates owned by
/// such a frame stay queued: its operand stack is invisible to a nested safe
/// point and may still hold the value.
fn frame_is_active(frame: usize) -> bool {
    ACTIVE.with(|active| {
        active
            .borrow()
            .iter()
            .any(|&ptr| ptr as usize == frame)
    })
}

pub(crate) struct CurrentFrame {
    previous: usize,
}

impl CurrentFrame {
    pub(crate) fn enter(f: &Frame) -> Self {
        let previous = CURRENT_FRAME.with(|frame| frame.replace(f as *const Frame as usize));
        CurrentFrame { previous }
    }
}

impl Drop for CurrentFrame {
    fn drop(&mut self) {
        CURRENT_FRAME.with(|frame| frame.set(self.previous));
    }
}

pub(crate) fn activate(counts: &RefCell<RefCounts>) {
    ACTIVE_COUNTS.with(|active| *active.borrow_mut() = Some(counts as *const _));
}

/// Clear `ACTIVE_COUNTS` if it still points to `counts` (called when `WorldState` drops,
/// e.g. across in-process `world.Reboot()` or unit-test teardown).
pub(crate) fn deactivate_if(counts: &RefCell<RefCounts>) {
    let target = counts as *const _;
    ACTIVE_COUNTS.with(|active| {
        let mut slot = active.borrow_mut();
        if *slot == Some(target) {
            *slot = None;
        }
    });
}

#[inline]
fn is_tracked_val(v: Option<Val>) -> bool {
    matches!(v, Some(Val { tag: 0x28 | 0x29 | super::appearance::APPEARANCE, .. }))
}

#[inline]
pub(crate) fn track_replace(old: Option<Val>, new: Option<Val>) {
    if old == new || (!is_tracked_val(old) && !is_tracked_val(new)) {
        return;
    }
    track_replace_at(None, old, new);
}

#[inline]
pub(crate) fn track_field_replace(owner: u32, field: u32, old: Option<Val>, new: Option<Val>) {
    if old == new || (!is_tracked_val(old) && !is_tracked_val(new)) {
        return;
    }
    track_replace_at(Some((owner, field)), old, new);
}

fn track_replace_at(field: Option<(u32, u32)>, old: Option<Val>, new: Option<Val>) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the world outlives every VM operation and only the VM thread
        // mutates the counter table.
        let counts = unsafe { &*counts };
        if let Ok(mut counts) = counts.try_borrow_mut() {
            if let Some(old) = old
                && !field.is_some_and(|(owner, field)| counts.is_builtin_view_field(owner, field, old))
            {
                counts.remove(old);
            }
            if let Some(new) = new
                && !field.is_some_and(|(owner, field)| counts.is_builtin_view_field(owner, field, new))
            {
                counts.add(new);
                if let Some((owner, _)) = field {
                    counts.holders.remember(new, super::reference_index::Holder::Object(owner));
                }
            }
        } else if track_debug() && TRACK_FAILS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
            eprintln!("[refcount-track] dropped update: counter table already borrowed");
        }
    });
}

pub(crate) fn track_add(value: Val) {
    track_replace(None, Some(value));
}

pub(crate) fn track_list_add(id: u32, value: Val) {
    if !is_tracked_val(Some(value)) { return; }
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the active world owns the table and all VM writes run on its thread.
        let mut counts = unsafe { &*counts }.borrow_mut();
        counts.add(value);
        counts.holders.remember(value, super::reference_index::Holder::List(id));
    });
}

pub(crate) fn remember_list_value(id: u32, value: Val) {
    if !matches!(value.tag, 0x28 | 0x29) { return; }
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: this is metadata only; it neither owns values nor reenters DM.
        unsafe { &*counts }.borrow_mut().holders.remember(value, super::reference_index::Holder::List(id));
    });
}

pub(crate) fn track_remove(value: Val) {
    track_replace(Some(value), None);
}

pub(crate) fn queue_list_releases(values: Vec<Val>) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the active world owns this table for the entire VM operation.
        unsafe { &*counts }.borrow_mut().list_releases.extend(values.into_iter()
            .filter(|value| matches!(value.tag, 0x28 | 0x29 | super::appearance::APPEARANCE)));
    });
}

pub(crate) fn retain_failed_index_value(value: Val) {
    // The setter has popped C before throwing; native unwind never releases C.
    track_add(value);
    record_native_retain(value);
}

pub(crate) fn record_native_retain(value: Val) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the active world owns this table for the entire VM operation.
        let mut counts = unsafe { &*counts }.borrow_mut();
        let value = counts.owner_value(value);
        if matches!(value.tag, 0x28 | 0x29 | super::appearance::APPEARANCE) && value != WORLD_CONTENTS {
            *counts.retained_native_values.entry((value.tag, value.data)).or_default() += 1;
        }
    });
}

/// Nested Del callbacks must not release an outer destructor's remaining siblings.
struct ListReleaseScope<'a> {
    counts: &'a RefCell<RefCounts>,
    floor: usize,
}

impl<'a> ListReleaseScope<'a> {
    fn enter(counts: &'a RefCell<RefCounts>) -> Self {
        let mut state = counts.borrow_mut();
        let floor = if state.release_scopes == 0 { 0 } else { state.list_releases.len() };
        state.release_scopes += 1;
        Self { counts, floor }
    }

    fn release_next(&self) -> bool {
        let mut state = self.counts.borrow_mut();
        let zero_before = state.zero.len();
        while state.list_releases.len() > self.floor {
            let value = state.list_releases.pop().unwrap();
            state.remove(value);
            if state.zero.len() > zero_before {
                return true;
            }
        }
        false
    }
}

impl Drop for ListReleaseScope<'_> {
    fn drop(&mut self) { self.counts.borrow_mut().release_scopes -= 1; }
}

/// A mob's key/ckey is a root held by BYOND's login table. Keep the small set
/// current at the write site instead of scanning every object during a query.
pub(crate) fn set_keyed_mob(id: u32, keyed: bool) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the world outlives every VM operation and only the VM thread
        // mutates the counter table.
        let counts = unsafe { &*counts };
        if let Ok(mut counts) = counts.try_borrow_mut() {
            counts.set_keyed_mob(id, keyed);
        }
    });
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

pub(crate) fn forget_dead_list(id: u32) {
    ACTIVE_COUNTS.with(|active| {
        let Some(counts) = *active.borrow() else { return };
        // SAFETY: the active world owns the table and list destruction runs on
        // its VM thread, after counter borrows for outgoing values have ended.
        unsafe { &*counts }.borrow_mut().forget_dead_list(id);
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
                counts.queue(value.tag, value.data, current_frame());
            }
        }
    });
}

impl Vm<'_> {
    fn refcount_key(&self, value: Val) -> u64 {
        key(self.world.ref_counts.borrow().owner_value(value))
    }

    /// Establish maintained counts once the world and boot heap exist.
    pub(crate) fn rebuild_ref_counts(&self) {
        activate(&self.world.ref_counts);
        for (id, slot) in self.objects.borrow().entries() {
            for (field, value) in slot.fields.entries() {
                track_field_replace(id as u32, field, None, Some(value));
            }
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
        for (id, slot) in self.objects.borrow().entries() {
            let kind = self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0);
            if kind == 0x0A
                && let Some(loc) = slot.fields.get(&self.loc_id_spatial)
            {
                track_remove(*loc);
            }
            if kind == 0x0B {
                self.world.ref_counts.borrow_mut().add(Val::object(id as u32));
            }
            if kind == 0x08 {
                let keyed = self.key_ids.iter().chain(self.ckey_ids.iter()).any(|field| {
                    slot.fields.get(field).is_some_and(|value| value.truthy())
                });
                if keyed {
                    self.world.ref_counts.borrow_mut().set_keyed_mob(id as u32, true);
                }
            }
        }
        self.lists().track_all();
        self.contents.borrow().track_all();
        // Lists that predate tracker activation never got a creation zero-check.
        // Queue them once; referenced lists will be skipped by their count.
        let list_count = self.dmlists.borrow().len();
        let mut counts = self.world.ref_counts.borrow_mut();
        for id in 0..list_count as u32 {
            counts.queue(0x28, id, 0);
        }
        drop(counts);
        self.seed_boot_text_refs();
    }
}


thread_local! {
    /// Caller frames of the calls in progress, innermost last.
    static ACTIVE: RefCell<Vec<*const Frame>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn with_frames<T>(visit: impl FnOnce(&[&Frame]) -> T) -> T {
    ACTIVE.with(|active| {
        let active = active.borrow();
        let len = active.len();
        if len == 0 {
            return visit(&[]);
        }
        if len == 1 {
            // SAFETY: registered by an ActiveFrame guard outliving this call.
            let frame = unsafe { &*active[0] };
            return visit(&[frame]);
        }
        if len <= 32 {
            let mut ptrs = [std::ptr::null::<Frame>(); 32];
            ptrs[..len].copy_from_slice(&active);
            ptrs[..len].sort_unstable();
            let mut uniq = 0usize;
            let mut refs = [const { std::mem::MaybeUninit::<&Frame>::uninit() }; 32];
            for i in 0..len {
                if i == 0 || ptrs[i] != ptrs[i - 1] {
                    // SAFETY: each pointer is registered by an ActiveFrame guard.
                    refs[uniq].write(unsafe { &*ptrs[i] });
                    uniq += 1;
                }
            }
            // SAFETY: refs[..uniq] are all initialized with live &Frame references.
            let slice = unsafe { std::slice::from_raw_parts(refs.as_ptr().cast::<&Frame>(), uniq) };
            return visit(slice);
        }
        // SAFETY: each pointer is registered by an ActiveFrame guard whose
        // shared frame borrow outlives this call. No reference is retained here.
        let mut frames: Vec<&Frame> = active.iter().map(|&frame| unsafe { &*frame }).collect();
        // A resumed chain registers its current frame and the frames it is
        // returning into; a caller may also register itself around a nested
        // call. Visit each live frame once so `refcount()` does not double-count.
        frames.sort_by_key(|frame| *frame as *const Frame as usize);
        frames.dedup_by_key(|frame| *frame as *const Frame as usize);
        visit(&frames)
    })
}

/// Logical call order, independent of the address-sorted GC root enumeration.
pub(crate) fn with_call_frames<T>(visit: impl FnOnce(&[&Frame]) -> T) -> T {
    ACTIVE.with(|active| {
        let active = active.borrow();
        let mut seen = std::collections::HashSet::new();
        let frames: Vec<&Frame> = active.iter().copied()
            .filter(|frame| seen.insert(*frame))
            // SAFETY: ActiveFrame guards keep these shared frame borrows live.
            .map(|frame| unsafe { &*frame })
            .collect();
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

pub(super) fn key(v: Val) -> u64 {
    (u64::from(v.tag) << 32) | u64::from(v.data)
}

/// Values a frame owns directly, including its native chained-expression cache.
fn for_each_frame_value(f: &Frame, mut visit: impl FnMut(Val)) {
    for &value in &f.locals {
        visit(value);
    }
    // Once `args` has been realized as a list, the list owns the argument
    // values and `Frame::argument()` reads them from it. `f.args` is only the
    // snapshot the list was built from; counting both double-counts T5.
    if f.args_list.get().is_none() {
        for &value in &f.args {
            visit(value);
        }
    }
    for value in [f.src, f.usr, f.dot] {
        visit(value);
    }
    visit(f.cache.get());
    visit(f.cache_key.get());
}

pub(super) fn for_each_pending_frame_value(cont: &Cont, mut visit: impl FnMut(Val)) {
    for_each_frame_value(&cont.f, &mut visit);
    for &value in &cont.stack { visit(value); }
}

/// Native frame slots that are not part of `refcount()`'s answer but still keep
/// a container alive: `args` as a realized list and
/// snapshot values held by `for()` iterators.
fn for_each_frame_native_value(f: &Frame, mut visit: impl FnMut(Val)) {
    if let Some(id) = f.args_list.get() {
        visit(Val { tag: 0x28, data: id });
    }
    for iter in f.iters.iter().chain(f.saved_iters.iter()) {
        for &value in iter.items.iter() {
            visit(value);
        }
    }
}

/// A derived index, not an additional owner. Snapshot items never change;
/// cursor movement and continuation copies can share this allocation.
pub(crate) struct IteratorRoots {
    objects: super::lists::FastHashSet<u32>,
    lists: Vec<u32>,
    min_obj: u32,
    max_obj: u32,
    min_list: u32,
    max_list: u32,
}

impl IteratorRoots {
    pub(crate) fn contains_object(&self, id: u32) -> bool {
        id >= self.min_obj && id <= self.max_obj && self.objects.contains(&id)
    }

    pub(crate) fn new(items: &[Val]) -> Self {
        let mut objects = super::lists::FastHashSet::default();
        let mut lists = Vec::new();
        let mut min_obj = u32::MAX;
        let mut max_obj = 0u32;
        for value in items {
            match value.tag {
                0x29 => {
                    if objects.insert(value.data) {
                        min_obj = min_obj.min(value.data);
                        max_obj = max_obj.max(value.data);
                    }
                }
                0x28 => lists.push(value.data),
                _ => {}
            }
        }
        lists.sort_unstable();
        lists.dedup();
        let (min_list, max_list) = match (lists.first(), lists.last()) {
            (Some(&lo), Some(&hi)) => (lo, hi),
            _ => (u32::MAX, 0),
        };
        Self { objects, lists, min_obj, max_obj, min_list, max_list }
    }

    #[inline]
    fn holds(&self, value: Val, counts: &RefCounts) -> bool {
        match value.tag {
            0x29 => {
                (value.data >= self.min_obj
                    && value.data <= self.max_obj
                    && self.objects.contains(&value.data))
                    || (!self.lists.is_empty()
                        && counts.owned_views.get(&value.data).is_some_and(|views| {
                            views.iter().any(|list| {
                                *list >= self.min_list
                                    && *list <= self.max_list
                                    && self.lists.binary_search(list).is_ok()
                            })
                        }))
            }
            0x28 => {
                value.data >= self.min_list
                    && value.data <= self.max_list
                    && self.lists.binary_search(&value.data).is_ok()
            }
            _ => false,
        }
    }
}

/// Small-batch candidate/hit sets avoiding HashSet allocation for the
/// overwhelming 1..=8 candidate case during in-frame and proc-exit settles.
enum CandidateKeys {
    Small { keys: [u64; 8], len: usize },
    Large(super::lists::FastHashSet<u64>),
}

impl CandidateKeys {
    fn from_iter(iter: impl Iterator<Item = u64>) -> Self {
        let mut keys = [0u64; 8];
        let mut len = 0usize;
        let mut large: Option<super::lists::FastHashSet<u64>> = None;
        for k in iter {
            if let Some(set) = large.as_mut() {
                set.insert(k);
            } else if keys[..len].contains(&k) {
                continue;
            } else if len < 8 {
                keys[len] = k;
                len += 1;
            } else {
                let mut set = super::lists::FastHashSet::with_capacity_and_hasher(16, super::lists::FastBuildHasher);
                set.extend(keys);
                set.insert(k);
                large = Some(set);
            }
        }
        match large {
            Some(set) => Self::Large(set),
            None => Self::Small { keys, len },
        }
    }

    #[inline]
    fn len(&self) -> usize {
        match self {
            Self::Small { len, .. } => *len,
            Self::Large(set) => set.len(),
        }
    }

    #[inline]
    fn small_index(&self, k: u64) -> Option<usize> {
        match self {
            Self::Small { keys, len } => keys[..*len].iter().position(|&x| x == k),
            Self::Large(_) => None,
        }
    }

    fn for_each(&self, mut f: impl FnMut(u64)) {
        match self {
            Self::Small { keys, len } => {
                for &k in &keys[..*len] {
                    f(k);
                }
            }
            Self::Large(set) => {
                for &k in set {
                    f(k);
                }
            }
        }
    }
}

enum RootHits {
    Small(u8),
    Large(super::lists::FastHashSet<u64>),
}

impl RootHits {
    fn for_candidates(candidates: Option<&CandidateKeys>) -> Self {
        match candidates {
            Some(CandidateKeys::Large(_)) => Self::Large(super::lists::FastHashSet::default()),
            _ => Self::Small(0),
        }
    }

    #[inline]
    fn insert(&mut self, candidates: &CandidateKeys, k: u64) -> bool {
        match (self, candidates) {
            (Self::Small(mask), CandidateKeys::Small { .. }) => {
                if let Some(i) = candidates.small_index(k) {
                    let bit = 1u8 << i;
                    let fresh = (*mask & bit) == 0;
                    *mask |= bit;
                    return fresh;
                }
                false
            }
            (Self::Large(set), CandidateKeys::Large(cand)) => cand.contains(&k) && set.insert(k),
            _ => false,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        match self {
            Self::Small(mask) => mask.count_ones() as usize,
            Self::Large(set) => set.len(),
        }
    }

    #[inline]
    fn contains(&self, candidates: &CandidateKeys, k: u64) -> bool {
        match (self, candidates) {
            (Self::Small(mask), CandidateKeys::Small { .. }) => {
                candidates.small_index(k).is_some_and(|i| (*mask & (1u8 << i)) != 0)
            }
            (Self::Large(set), _) => set.contains(&k),
            _ => false,
        }
    }
}

fn for_each_frame_native_candidate(
    f: &Frame,
    candidates: &CandidateKeys,
    mut visit: impl FnMut(Val),
) {
    if let Some(id) = f.args_list.get() { visit(Val { tag: 0x28, data: id }); }
    for iter in f.iters.iter().chain(f.saved_iters.iter()) {
        if iter.items.len() <= candidates.len() {
            for &value in iter.items.iter() { visit(value); }
            continue;
        }
        let index = iter.root_index.get_or_init(|| IteratorRoots::new(&iter.items));
        let counts = f.world.ref_counts.borrow();
        candidates.for_each(|candidate| {
            let value = Val { tag: (candidate >> 32) as u8, data: candidate as u32 };
            // Resolve list -> owner bindings at query time: explicit deletion
            // can invalidate a view while an iterator still holds its old ID.
            if index.holds(value, &counts) { visit(value); }
        });
    }
}

/// Native frame slots released when a frame ends. Skips any iterator snapshot
/// still shared (`Rc::strong_count > 1`) with another live frame or continuation
/// (e.g. a task that just yielded back into `pending`), since that sibling still
/// roots every item in the snapshot.
fn for_each_released_frame_native_value(f: &Frame, mut visit: impl FnMut(Val)) {
    if let Some(id) = f.args_list.get() {
        visit(Val { tag: 0x28, data: id });
    }
    for iter in f.iters.iter().chain(f.saved_iters.iter()) {
        if std::rc::Rc::strong_count(&iter.items) > 1 {
            continue;
        }
        for &value in iter.items.iter() {
            visit(value);
        }
    }
}

/// Queue every root a finished frame held. A resumed copy in `pending` is still
/// in the native root set, so releasing the original is safe.
pub(crate) fn release_frame_roots(f: &Frame) {
    for_each_frame_value(f, candidate);
    for_each_released_frame_native_value(f, candidate);
}

/// A suspended continuation owns operands as well as the value its call site will deliver.
pub(crate) fn release_cont_roots(cont: &Cont) {
    release_frame_roots(&cont.f);
    for &value in &cont.stack {
        candidate(value);
    }
    if let ResumeAction::PushConst(value) = cont.action {
        candidate(value);
    }
}

/// Values the current call holds outside the heap.
fn for_each_direct_value(
    f: &Frame,
    stack: &[Val],
    aug: Val,
    mut visit: impl FnMut(Val),
) {
    for_each_frame_value(f, &mut visit);
    for &value in stack {
        visit(value);
    }
    visit(aug);
}

/// Something that reaches heap containers from outside the heap.
struct Walk<'v, 'a> {
    vm: &'v Vm<'a>,
    object_limit: usize,
    list_limit: usize,
    seen_objects: super::id_pages::IdBits,
    seen_lists: super::id_pages::IdBits,
    work: Vec<Val>,
}

impl Walk<'_, '_> {
    fn reachable(&self, tag: u8, id: u32) -> bool {
        match tag {
            0x29 => self.seen_objects.contains(id),
            0x28 => self.seen_lists.contains(id),
            _ => false,
        }
    }

    /// The first reachable edge holding `target`, for diagnosing a missed
    /// count. This runs only when the guard actually saves a container.
    fn reference_path(&self, target: Val) -> Option<String> {
        let vm = self.vm;
        let objects = vm.objects.borrow();
        for (id, slot) in objects.entries() {
            if !self.seen_objects.contains(id as u32) {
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
        for id in 0..self.list_limit {
            if !self.seen_lists.contains(id as u32) {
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
        let v = self.vm.world.ref_counts.borrow().owner_value(v);
        self.reach_raw(v);
    }

    fn reach_raw(&mut self, v: Val) {
        match v.tag {
            0x29 => {
                if (v.data as usize) < self.object_limit && !self.seen_objects.contains(v.data) {
                    self.seen_objects.insert(v.data);
                    self.work.push(v);
                }
            }
            0x28 => {
                if (v.data as usize) < self.list_limit && !self.seen_lists.contains(v.data) {
                    self.seen_lists.insert(v.data);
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
    fn run(&mut self, count: impl FnMut(Val)) -> bool {
        self.run_bounded(usize::MAX, count)
    }

    fn run_bounded(&mut self, mut budget: usize, mut count: impl FnMut(Val)) -> bool {
        macro_rules! charge {
            () => {
                if budget == 0 { return false; }
                budget -= 1;
            };
        }
        let vm = self.vm;
        let Ok(objects) = vm.objects.try_borrow() else { return false };
        let Ok(lists) = vm.dmlists.try_borrow() else { return false };
        let Ok(assoc) = vm.assoc.try_borrow() else { return false };
        let Ok(alists) = vm.alist_ids.try_borrow() else { return false };
        let Ok(contents) = vm.contents.try_borrow() else { return false };
        let tags = &vm.class_tags_rc;
        let loc_id = vm.loc_id_spatial;
        while let Some(v) = self.work.pop() {
            charge!();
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
                    charge!();
                    if vm.world.ref_counts.borrow().is_builtin_view_field(v.data, id, value) {
                        // Reach the native backing's children without inventing
                        // an owner -> own-view reference in the count audit.
                        self.reach_raw(value);
                        continue;
                    }
                    count(value);
                    self.reach(value);
                }
                if let Some(views) = vm.world.ref_counts.borrow().builtin_views.get(&v.data) {
                    // Inverse vis operations can create a native relation
                    // before its owner's DM field has ever been read.
                    for &(_, list) in views {
                        charge!();
                        self.reach_raw(Val { tag: 0x28, data: list });
                    }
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
                    charge!();
                    self.reach(Val { tag: 0x29, data: member });
                }
            } else {
                let id = v.data as usize;
                // Being in a vis_locs is not a reference (DM reference, vis_locs).
                if let Some(items) = lists.get(id).filter(|_| !contents.vis.is_locs_view(v.data)) {
                    for &value in items {
                        charge!();
                        count(value);
                        self.reach(value);
                    }
                }
                if let Some(tree) = assoc.get(id) {
                    for (k, value) in tree.iter() {
                        charge!();
                        if alists.contains(&v.data) { count(k); self.reach(k); }
                        count(value);
                        self.reach(value);
                    }
                }
            }
        }
        true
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
    fn for_each_root_value(&self, visit: impl FnMut(Val)) -> bool {
        self.for_each_root_value_filtered(true, true, visit)
    }

    /// A settle query only cares about its target and the current candidate
    /// batch. Checking those ids directly keeps the keyed-mob scan off the hot
    /// proc-exit path; scanning every object there made large boots much slower.
    fn for_each_root_value_filtered(
        &self,
        include_active: bool,
        include_pending: bool,
        mut visit: impl FnMut(Val),
    ) -> bool {
        let mut complete = for_each_borrowed_value(&self.world.ref_counts, &mut visit);
        complete &= for_each_scratch_value(&self.world.ref_counts, &mut visit);
        for &value in self.world.fields.values() {
            if matches!(value.tag, 0x28 | 0x29) {
                visit(value);
            }
        }
        complete &= visit_root_store(&self.world.dynamic_fields, |fields| {
            for &value in fields.values() { visit(value); }
        });
        complete &= visit_root_store(&self.config_sets, |sets| {
            for set in sets.values() {
                for &value in set.values() { visit(value); }
            }
        });
        if self.world.outbound_input_prompts.get() != 0 {
            complete &= visit_root_store(&self.outbound, |outbound| {
                for action in outbound {
                    if let Outbound::InputPrompt { choices, .. } = action {
                        for (_, _, _, value) in choices { visit(*value); }
                    }
                }
            });
        }
        complete &= visit_root_store(&self.stat, |stat| stat.for_each_value(&mut visit));
        // A mob with a key/ckey is rooted by BYOND's login table even when no DM
        // variable points at it. The set is maintained at the key/ckey write site,
        // so a query never has to scan every object in a large world.
        let has_keyed_mobs = self.world.ref_counts.borrow().keyed_mobs().next().is_some();
        if has_keyed_mobs {
            complete &= visit_root_store(&self.objects, |objects| {
                let counts = self.world.ref_counts.borrow();
                for id in counts.keyed_mobs() {
                    let Some(slot) = objects.get(id as usize) else { continue };
                    if slot.class_id == DELETED_CLASS
                        || self.class_tags_rc.get(slot.class_id as usize) != Some(&0x08)
                    {
                        continue;
                    }
                    let keyed = self.key_ids.iter().chain(self.ckey_ids.iter()).any(|field| {
                        slot.fields.get(field).is_some_and(|value| value.truthy())
                    });
                    if keyed {
                        visit(Val::object(id));
                    }
                }
            });
        }
        if include_active {
            with_frames(|frames| {
                for frame in frames {
                    for_each_frame_value(frame, &mut visit);
                }
            });
        }
        if include_pending {
            complete &= visit_root_store(&self.pending, |pending| {
                for task in pending.iter() {
                    for cont in &task.frames { for_each_pending_frame_value(cont, &mut visit); }
                }
            });
        }
        complete
    }

    /// Root values for the reachability oracle. Globals are counted by the
    /// maintained table on the normal path; the walker must seed them too or it
    /// cannot see global-only owners.
    fn for_each_audit_root_value(&self, mut visit: impl FnMut(Val)) -> bool {
        let walkers_complete = visit_root_store(&self.world.walkers, |walkers| walkers.for_each_value(&mut visit));
        let complete = visit_root_store(&self.globals, |globals| {
            for &value in globals { visit(value); }
        });
        let complete = visit_root_store(&self.world.ref_counts, |counts| {
            counts.for_each_detached_value(&mut visit);
        }) && complete;
        self.for_each_root_value(&mut visit) && complete && walkers_complete
    }

    /// Every root value outside objects/lists/appearances at a quiescent tick boundary.
    pub(crate) fn for_each_quiescent_root_value(&self, mut visit: impl FnMut(Val)) -> bool {
        let mut complete = self.for_each_audit_root_value(&mut visit);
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
        } else {
            complete = false;
        }
        if let Some(value) = self.pending_throw.get() { visit(value); }
        if let Some(value) = self.move_obstacle.get() { visit(value); }
        complete &= self.regex_store.try_for_each_value(&mut visit);
        if let Ok(savefiles) = self.savefiles.try_borrow() {
            savefiles.for_each_operation_value(&mut visit);
        } else {
            complete = false;
        }
        complete &= super::byondapi::for_each_native_value(&mut visit);
        complete &= self.world.native_root_scopes.for_each_value(&mut visit);
        complete &= self.lifecycle.for_each_hook_value(&mut visit);
        complete
    }

    pub(super) fn sweep_export_files(&self) {
        let Some(mut walk) = self.walk() else { return };
        let mut files = std::collections::HashSet::new();
        let mut seed = |v| {
            if super::world_export::is_export_file(v) { files.insert(v.data); }
            walk.reach(v);
        };
        if !self.for_each_audit_root_value(&mut seed) { return; }
        self.for_each_class_default_value(&mut seed);
        let Ok(appearances) = self.appearances.try_borrow() else { return };
        appearances.for_each_value(&mut seed);
        drop(appearances);
        if !walk.run(|v| {
            if super::world_export::is_export_file(v) { files.insert(v.data); }
        }) { return; }
        self.world_exports.borrow_mut().retain_files(&files);
    }

    fn walk(&self) -> Option<Walk<'_, 'a>> {
        let objects = self.objects.try_borrow().ok()?;
        let lists = self.dmlists.try_borrow().ok()?;
        let clients = self.vm_clients.try_borrow().ok()?;
        let globals = self.globals.try_borrow().ok()?;
        let appearances = self.appearances.try_borrow().ok()?;
        let mut walk = Walk {
            vm: self,
            object_limit: objects.len(),
            list_limit: lists.len(),
            seen_objects: super::id_pages::IdBits::for_heap(),
            seen_lists: super::id_pages::IdBits::for_heap(),
            work: Vec::new(),
        };
        // The map keeps its turfs and areas, and through their contents everything
        // placed on it; connected clients keep their mobs.
        for (id, slot) in objects.entries() {
            let kind = self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0);
            if matches!(kind, 0x0A | 0x0B) {
                walk.reach(Val { tag: 0x29, data: id as u32 });
            }
        }
        for (id, slot) in objects.entries() {
            if self.class_tags_rc.get(slot.class_id as usize) != Some(&0x08) {
                continue;
            }
            let keyed = self.key_ids.iter().chain(self.ckey_ids.iter()).any(|field| {
                slot.fields.get(field).is_some_and(|value| value.truthy())
            });
            if keyed {
                walk.reach(Val { tag: 0x29, data: id as u32 });
            }
        }
        drop(objects);
        for &client in clients.iter() {
            walk.reach(Val { tag: 0x29, data: client });
        }
        for &value in globals.iter() {
            walk.reach(value);
        }
        self.for_each_class_default_value(|value| walk.reach(value));
        // Interned appearances and vis indexes own lists outside any DM slot.
        for id in self.world.ref_counts.borrow().pinned_lists() {
            walk.reach(Val { tag: 0x28, data: id });
        }
        appearances.for_each_value(|value| walk.reach(value));
        self.world.walkers.try_borrow().ok()?.for_each_value(|value| walk.reach(value));
        self.world.ref_counts.borrow().for_each_detached_value(|value| walk.reach(value));
        Some(walk)
    }

    /// Debug oracle: the old reachability walk. Only used when
    /// `RUSTYOND_REFCOUNT_AUDIT` is set.
    fn refcount_walk(&self, f: &Frame, stack: &[Val], aug: Val, target: Val) -> Option<u32> {
        let mut walk = self.walk()?;
        let wanted = self.refcount_key(target);
        let mut count = 0u32;
        let mut seed = |value: Val| {
            if self.refcount_key(value) == wanted {
                count += 1;
            }
            walk.reach(value);
        };
        for_each_direct_value(f, stack, aug, &mut seed);
        let mut complete = self.for_each_audit_root_value(&mut seed);
        complete &= self.for_each_native_root_value(f, true, |value| walk.reach(value));
        complete &= walk.run(|value| {
            if self.refcount_key(value) == wanted {
                count += 1;
            }
        });
        complete.then_some(count)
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
        for (id, slot) in objects.entries() {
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
        for (id, items) in lists.iter_entries() {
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
        }
        for (id, tree) in assoc.iter() {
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

    /// Includes temporary values outside the maintained heap counts. A busy
    /// store cannot prove absence and preserves the previous lookup behavior.
    pub(super) fn has_appearance_value(&self, f: &Frame, stack: &[Val], target: Val) -> bool {
        let Ok(counts) = self.world.ref_counts.try_borrow() else { return true };
        if counts.appearance_values.contains_key(&target.data) { return true; }
        drop(counts);
        let mut found = false;
        let mut test = |value| { found |= value == target; };
        for_each_direct_value(f, stack, Val::null(), &mut test);
        let ordinary_complete = self.for_each_root_value(&mut test);
        // Caller operand prefixes and parked operand stacks are not in locals.
        let native_complete = self.for_each_native_root_value(f, true, &mut test);
        found || !ordinary_complete || !native_complete
    }

    /// Native owners that `refcount()` deliberately does not report, but that
    /// must still stop collapse. Every store is borrowed defensively: a caller in
    /// the middle of updating one of them may have re-entered `refcount()`.
    fn for_each_native_root_value(&self, f: &Frame, include_frame: bool, mut visit: impl FnMut(Val)) -> bool {
        self.for_each_native_root_value_filtered(f, include_frame, None, &mut visit)
    }

    fn for_each_native_root_value_filtered(
        &self,
        f: &Frame,
        include_frame: bool,
        candidates: Option<&CandidateKeys>,
        mut visit: impl FnMut(Val),
    ) -> bool {
        // Fast short-circuiting candidate-only native root scan used by `scan_query_roots`.
        let _ = (f, include_frame, candidates);
        let frame_values = |frame: &Frame, visit: &mut dyn FnMut(Val)| {
            if let Some(candidates) = candidates {
                for_each_frame_native_candidate(frame, candidates, visit);
            } else {
                for_each_frame_native_value(frame, visit);
            }
        };
        let mut complete = true;
        if include_frame {
            frame_values(f, &mut visit);
        }
        with_frames(|frames| {
            for frame in frames {
                frame_values(frame, &mut visit);
            }
        });
        if let Ok(pending) = self.pending.try_borrow() {
            for task in pending.iter() {
                for cont in &task.frames {
                    frame_values(&cont.f, &mut visit);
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
        } else { complete = false; }
        if let Some(value) = self.pending_throw.get() {
            visit(value);
        }
        if let Some(value) = self.move_obstacle.get() {
            visit(value);
        }
        complete &= self.regex_store.try_for_each_value(&mut visit);
        if let Ok(images) = self.client_images.try_borrow() {
            images.for_each_value(&mut visit);
        } else { complete = false; }
        if let Ok(savefiles) = self.savefiles.try_borrow() {
            savefiles.for_each_operation_value(&mut visit);
        } else { complete = false; }
        complete &= super::byondapi::for_each_native_value(&mut visit);
        complete &= self.world.native_root_scopes.for_each_value(&mut visit);
        complete &= self.lifecycle.for_each_hook_value(&mut visit);
        complete
    }

    fn scan_native_candidates(
        &self,
        f: &Frame,
        include_frame: bool,
        counts: &RefCounts,
        cands: &CandidateKeys,
        root_hits: &mut RootHits,
    ) -> bool {
        let total = cands.len();
        let stats = settle_stats();
        let mut complete = true;
        let t0 = stats.then(std::time::Instant::now);
        let check_frame = |frame: &Frame, root_hits: &mut RootHits| {
            if let Some(id) = frame.args_list.get() {
                let k = key(counts.owner_value(Val { tag: 0x28, data: id }));
                root_hits.insert(cands, k);
                if root_hits.len() >= total {
                    return;
                }
            }
            for iter in frame.iters.iter().chain(frame.saved_iters.iter()) {
                if iter.items.len() <= cands.len() {
                    for &value in iter.items.iter() {
                        if matches!(value.tag, 0x28 | 0x29) {
                            root_hits.insert(cands, key(counts.owner_value(value)));
                        }
                    }
                } else {
                    let index = iter.root_index.get_or_init(|| IteratorRoots::new(&iter.items));
                    cands.for_each(|candidate| {
                        if root_hits.contains(cands, candidate) {
                            return;
                        }
                        let value = Val { tag: (candidate >> 32) as u8, data: candidate as u32 };
                        if index.holds(value, counts) {
                            root_hits.insert(cands, candidate);
                        }
                    });
                }
                if root_hits.len() >= total {
                    return;
                }
            }
        };
        if include_frame {
            check_frame(f, root_hits);
        }
        if root_hits.len() < total {
            with_frames(|frames| {
                for frame in frames {
                    if !include_frame && std::ptr::eq(*frame, f) {
                        continue;
                    }
                    check_frame(frame, root_hits);
                    if root_hits.len() >= total {
                        break;
                    }
                }
            });
        }
        let t1 = stats.then(std::time::Instant::now);
        if let (Some(a), Some(b)) = (t0, t1) {
            NAT_FRAMES_NS.fetch_add(b.duration_since(a).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if root_hits.len() >= total {
            return true;
        }
        if let Ok(pending) = self.pending.try_borrow() {
            if pending.len() > 0 {
                let native = pending.native_roots();
                if !native.direct.is_empty() {
                    cands.for_each(|k| {
                        if !root_hits.contains(cands, k) && counts.has_raw_root_set(&native.direct, k) {
                            root_hits.insert(cands, k);
                        }
                    });
                }
                if root_hits.len() < total && !native.iterators.is_empty() {
                    for (items, cell) in &native.iterators {
                        let index = cell.get_or_init(|| IteratorRoots::new(items));
                        cands.for_each(|candidate| {
                            if root_hits.contains(cands, candidate) {
                                return;
                            }
                            let value = Val { tag: (candidate >> 32) as u8, data: candidate as u32 };
                            if index.holds(value, counts) {
                                root_hits.insert(cands, candidate);
                            }
                        });
                        if root_hits.len() >= total {
                            break;
                        }
                    }
                }
            }
        } else {
            complete = false;
        }
        let t2 = stats.then(std::time::Instant::now);
        if let (Some(a), Some(b)) = (t1, t2) {
            NAT_PENDING_NS.fetch_add(b.duration_since(a).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if root_hits.len() >= total {
            return true;
        }
        if let Some(value) = self.pending_throw.get()
            && matches!(value.tag, 0x28 | 0x29)
        {
            root_hits.insert(cands, key(counts.owner_value(value)));
        }
        if let Some(value) = self.move_obstacle.get()
            && matches!(value.tag, 0x28 | 0x29)
        {
            root_hits.insert(cands, key(counts.owner_value(value)));
        }
        complete &= self.regex_store.try_for_each_value(|value| {
            if matches!(value.tag, 0x28 | 0x29) {
                root_hits.insert(cands, key(counts.owner_value(value)));
            }
        });
        let t3 = stats.then(std::time::Instant::now);
        if let (Some(a), Some(b)) = (t2, t3) {
            NAT_REGEX_NS.fetch_add(b.duration_since(a).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if root_hits.len() >= total {
            return true;
        }
        if let Ok(images) = self.client_images.try_borrow() {
            let roots = images.event_roots();
            if !roots.is_empty() {
                cands.for_each(|k| {
                    if !root_hits.contains(cands, k) && counts.pending_root_count(roots, k) != 0 {
                        root_hits.insert(cands, k);
                    }
                });
            }
        } else {
            complete = false;
        }
        let t4 = stats.then(std::time::Instant::now);
        if let (Some(a), Some(b)) = (t3, t4) {
            NAT_IMG_NS.fetch_add(b.duration_since(a).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if root_hits.len() >= total {
            return true;
        }
        complete &= super::byondapi::for_each_native_value_matching(|entry| match entry {
            super::byondapi::NativeHeld::Value(value) => {
                if matches!(value.tag, 0x28 | 0x29) {
                    root_hits.insert(cands, key(counts.owner_value(value)));
                }
            }
            super::byondapi::NativeHeld::Map(held) => {
                cands.for_each(|k| {
                    if !root_hits.contains(cands, k) && counts.has_byondapi_root(held, k) {
                        root_hits.insert(cands, k);
                    }
                });
            }
        });
        let t5 = stats.then(std::time::Instant::now);
        if let (Some(a), Some(b)) = (t4, t5) {
            NAT_BYOND_NS.fetch_add(b.duration_since(a).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if root_hits.len() >= total {
            return true;
        }
        if let Ok(savefiles) = self.savefiles.try_borrow() {
            if !savefiles.is_idle() {
                savefiles.for_each_operation_value(|value| {
                    if matches!(value.tag, 0x28 | 0x29) {
                        root_hits.insert(cands, key(counts.owner_value(value)));
                    }
                });
            }
        } else {
            complete = false;
        }
        complete &= self.world.native_root_scopes.for_each_value(|value| {
            if matches!(value.tag, 0x28 | 0x29) {
                root_hits.insert(cands, key(counts.owner_value(value)));
            }
        });
        complete &= self.lifecycle.for_each_hook_value(|value| {
            if matches!(value.tag, 0x28 | 0x29) {
                root_hits.insert(cands, key(counts.owner_value(value)));
            }
        });
        if let Some(a) = t5 {
            NAT_OTHER_NS.fetch_add(a.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        complete || root_hits.len() >= total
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
        candidates: Option<&CandidateKeys>,
        frame_roots: bool,
        extra_roots: &[Val],
        count_target: bool,
    ) -> (u32, u32, RootHits, bool) {
        let counts = self.world.ref_counts.borrow();
        let wanted = key(counts.owner_value(target));
        let stats = settle_stats();
        let mut direct = 0;
        let mut outer = 0;
        let mut root_hits = RootHits::for_candidates(candidates);
        let total_candidates = candidates.map_or(0, CandidateKeys::len);
        let mut complete = true;
        let all_hit = |hits: &RootHits| !count_target && total_candidates != 0 && hits.len() >= total_candidates;
        let direct_start = stats.then(std::time::Instant::now);
        if frame_roots {
            for_each_direct_value(f, stack, aug, |value| {
                if !matches!(value.tag, 0x28 | 0x29) { return; }
                let k = key(counts.owner_value(value));
                if count_target && k == wanted { direct += 1; }
                if let Some(cands) = candidates {
                    root_hits.insert(cands, k);
                }
            });
        } else {
            // A finished frame's locals/args are being released, so they must
            // not defer their own candidates. Values handed back to the caller
            // and every still-live caller frame do own references.
            for &value in extra_roots {
                if !matches!(value.tag, 0x28 | 0x29) { continue; }
                let k = key(counts.owner_value(value));
                if count_target && k == wanted { direct += 1; }
                if let Some(cands) = candidates {
                    root_hits.insert(cands, k);
                }
            }
            if !all_hit(&root_hits) {
                with_frames(|frames| {
                    for frame in frames {
                        if std::ptr::eq(*frame, f) {
                            continue;
                        }
                        for_each_frame_value(frame, |value| {
                            if !matches!(value.tag, 0x28 | 0x29) { return; }
                            let k = key(counts.owner_value(value));
                            if count_target && k == wanted { direct += 1; }
                            if let Some(cands) = candidates {
                                root_hits.insert(cands, k);
                            }
                        });
                        if all_hit(&root_hits) {
                            break;
                        }
                    }
                });
            }
        }
        // In-frame settles often check a value passed down from a caller's local/arg;
        // checking caller frames before the world/native stores short-circuits them
        // without walking pending tasks, client images or iterator sets.
        if frame_roots && !count_target && !all_hit(&root_hits)
            && let Some(cands) = candidates
        {
            with_frames(|frames| {
                for frame in frames {
                    if std::ptr::eq(*frame, f) {
                        continue;
                    }
                    for_each_frame_value(frame, |value| {
                        if matches!(value.tag, 0x28 | 0x29) {
                            root_hits.insert(cands, key(counts.owner_value(value)));
                        }
                    });
                    if all_hit(&root_hits) {
                        break;
                    }
                }
            });
        }
        if let Some(start) = direct_start {
            QUERY_DIRECT_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if all_hit(&root_hits) {
            return (direct, outer, root_hits, true);
        }
        let roots_start = stats.then(std::time::Instant::now);
        // When `!count_target`, caller frames in `ACTIVE` were already scanned above.
        complete &= self.for_each_root_value_filtered(count_target, false, |value| {
            if !matches!(value.tag, 0x28 | 0x29) { return; }
            let k = key(counts.owner_value(value));
            if count_target && k == wanted { outer += 1; }
            if let Some(cands) = candidates {
                root_hits.insert(cands, k);
            }
        });
        if !all_hit(&root_hits) {
            complete &= visit_root_store(&self.pending, |pending| {
                if pending.len() == 0 { return; }
                let roots = pending.ordinary_roots();
                let multiplicity = |k| counts.pending_root_count(&roots, k);
                if count_target { outer += multiplicity(wanted); }
                if let Some(cands) = candidates {
                    cands.for_each(|k| {
                        if !root_hits.contains(cands, k) && multiplicity(k) != 0 {
                            root_hits.insert(cands, k);
                        }
                    });
                }
            });
        }
        if let Some(start) = roots_start {
            QUERY_ROOTS_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if all_hit(&root_hits) {
            return (direct, outer, root_hits, true);
        }
        // Native owners are excluded from `refcount()`'s answer. They only matter
        // when deciding whether a zero-count candidate can be collapsed, so a
        // plain query with no candidates must not walk client images, byondapi
        // held values or suspended frames.
        if let Some(cands) = candidates {
            let native_start = stats.then(std::time::Instant::now);
            complete &= self.scan_native_candidates(f, frame_roots, &counts, cands, &mut root_hits);
            if let Some(start) = native_start {
                QUERY_NATIVE_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
        }
        (direct, outer, root_hits, complete)
    }

    fn defer_incomplete_scan(&self, candidates: Vec<(u8, u32, usize)>, report: impl FnOnce(&str)) {
        let mut counts = self.world.ref_counts.borrow_mut();
        for (tag, id, origin) in candidates { counts.queue(tag, id, origin); }
        report("roots-borrowed");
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
        frame_roots: bool,
        extra_roots: &[Val],
        count_target: bool,
    ) {
        let stats = settle_stats();
        let total_start = stats.then(std::time::Instant::now);
        let query = if stats {
            SETTLE_QUERIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
        } else {
            0
        };
        let report = |stage: &str| {
            if let Some(start) = total_start {
                SETTLE_TOTAL_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
            if query != 0 && query % settle_stats_every() == 0 {
                let load = |counter: &std::sync::atomic::AtomicU64| {
                    counter.load(std::sync::atomic::Ordering::Relaxed)
                };
                let def_vec = self.world.ref_counts.borrow().deferred.len();
                let regex_n = self.regex_store.state_count();
                let (byond_p, byond_t) = super::byondapi::held_counts();
                let img_ev = self.client_images.try_borrow().map_or(0, |i| i.events_len());
                eprintln!(
                    "[refcount-settle] stage={stage} queries={} popped={} stale={} deferred={} candidates={} killed={} large={} def_vec={} ms total={} drain={} direct={} roots={} native={} (fr={} pe={} rx={} im={} ba={} ot={}) kill={} sz(rx={} bp={} bt={} im={})",
                    query,
                    load(&SETTLE_POPPED),
                    load(&SETTLE_STALE),
                    load(&SETTLE_DEFERRED),
                    load(&SETTLE_CANDIDATES),
                    load(&SETTLE_KILLED),
                    load(&CAND_LARGE),
                    def_vec,
                    load(&SETTLE_TOTAL_NS) / 1_000_000,
                    load(&SETTLE_DRAIN_NS) / 1_000_000,
                    load(&QUERY_DIRECT_NS) / 1_000_000,
                    load(&QUERY_ROOTS_NS) / 1_000_000,
                    load(&QUERY_NATIVE_NS) / 1_000_000,
                    load(&NAT_FRAMES_NS) / 1_000_000,
                    load(&NAT_PENDING_NS) / 1_000_000,
                    load(&NAT_REGEX_NS) / 1_000_000,
                    load(&NAT_IMG_NS) / 1_000_000,
                    load(&NAT_BYOND_NS) / 1_000_000,
                    load(&NAT_OTHER_NS) / 1_000_000,
                    load(&SETTLE_KILL_NS) / 1_000_000,
                    regex_n, byond_p, byond_t, img_ev,
                );
            }
        };
        if let Some(config) = report::config() {
            self.report_zero_candidates(f, stack, aug, frame_roots, extra_roots, config);
            {
                let mut counts = self.world.ref_counts.borrow_mut();
                counts.discard_list_releases();
                counts.discard_zero();
            }
            if count_target {
                let (d, o, ..) = self.scan_query_roots(f, stack, aug, target, None, frame_roots, extra_roots, true);
                *direct = d;
                *outer = o;
            } else {
                *direct = 0;
                *outer = 0;
            }
            report("dry-run");
            return;
        }
        // Keep the large-world diagnostic opt-out for comparisons and root
        // audits. Normal execution releases zero-count payloads at every size.
        if collapse_disabled()
            && self.objects.borrow().len() + self.dmlists.borrow().len() >= 200_000
        {
            // Counts stay maintained, but nothing is reclaimed. Still drain the
            // queue so long-lived worlds do not accumulate stale candidates.
            let drain_start = stats.then(std::time::Instant::now);
            let discarded = {
                let mut counts = self.world.ref_counts.borrow_mut();
                counts.discard_list_releases();
                counts.discard_zero()
            };
            if stats {
                SETTLE_POPPED.fetch_add(discarded as u64, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(start) = drain_start {
                SETTLE_DRAIN_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
            if count_target {
                let (d, o, ..) = self.scan_query_roots(f, stack, aug, target, None, frame_roots, extra_roots, true);
                *direct = d;
                *outer = o;
            } else {
                *direct = 0;
                *outer = 0;
            }
            report("gated");
            return;
        }
        let releases = ListReleaseScope::enter(&self.world.ref_counts);
        let mut budget = 0usize;
        loop {
        // Collect zero-count, reclaimable entries first. Root membership is
        // checked later against one set, so a large candidate batch does not
        // rescan every frame and native owner for each entry.
        let mut candidates: Vec<(u8, u32, usize)> = Vec::new();
        let mut seen_large: Option<super::lists::FastHashSet<u64>> = None;
        let drain_start = stats.then(std::time::Instant::now);
        let frame_ptr = f as *const Frame;
        let frame_addr = frame_ptr as usize;
        {
            let mut counts = self.world.ref_counts.borrow_mut();
            let objects = self.objects.borrow();
            let dead_lists = self.world.dead_lists.borrow();
            ACTIVE.with(|active_cell| {
            let active = active_cell.borrow();
            loop {
                let Some((tag, id, origin)) = counts.pop_zero() else { break };
                budget += 1;
                if stats {
                    SETTLE_POPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                if budget > 1_000_000 {
                    // Do not lose the entry we just popped; another query can retry it.
                    if stats {
                        SETTLE_BUDGET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    counts.queue(tag, id, origin);
                    break;
                }
                let count = if tag == 0x29 { counts.object(id) } else { counts.list(id) };
                if count != 0 {
                    if stats {
                        SETTLE_STALE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    continue;
                }
                // The frame being settled is either passing its operand stack to
                // `scan_query_roots` (`refcount()`/`del`) or has just released its
                // roots (proc exit). It is in the active set only because its caller
                // holds a guard; treating it as an invisible suspended frame made
                // every candidate it produced get parked and re-popped thousands of
                // times during a TG boot.
                if origin != frame_addr && active.iter().any(|&ptr| ptr as usize == origin) {
                    // A caller's operand stack is not visible here and may own the
                    // value, so park the check until that frame exits.
                    if stats {
                        SETTLE_DEFERRED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    counts.deferred.push((tag, id, origin));
                    continue;
                }
                if tag == 0x28 {
                    if id == u32::MAX || dead_lists.contains(id) || counts.is_pinned(id) {
                        continue;
                    }
                } else {
                    let Some((class, kind, deleted)) = objects.get(id as usize).map(|slot| {
                        (
                            slot.class_id,
                            self.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0),
                            slot.class_id == DELETED_CLASS,
                        )
                    }) else {
                        continue;
                    };
                    if deleted
                        || counts.is_collapsing(id)
                        || counts.datum_delete_started.contains(&id)
                        || kind == 0x0A
                        || kind == 0x0B
                        || self.class_is_client(class)
                    {
                        continue;
                    }
                }
                // When we are only settling (not answering `refcount()`), any candidate
                // still held directly in the live frame/stack, caller extra_roots, or an
                // active caller frame (including `args_list`) is guaranteed to be in
                // `root_hits` and left alone; skip it here to avoid scanning outer stores.
                if !count_target {
                    let val = Val { tag, data: id };
                    let held = if frame_roots {
                        frame_holds_exact_ref(f, stack, aug, val)
                            || active_slice_holds_exact(&active, frame_ptr, val)
                    } else {
                        extra_roots.contains(&val)
                            || active_slice_holds_exact(&active, frame_ptr, val)
                    };
                    if held {
                        if tag == 0x28 && frame_roots && stack.contains(&val) {
                            counts.deferred.push((tag, id, frame_addr));
                        }
                        if stats {
                            SETTLE_DEFERRED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        continue;
                    }
                }
                // Deduplicate repeated (tag, id) entries within the same batch.
                let k = (u64::from(tag) << 32) | u64::from(id);
                if let Some(set) = seen_large.as_mut() {
                    if !set.insert(k) {
                        continue;
                    }
                } else if candidates.iter().any(|&(t, i, _)| t == tag && i == id) {
                    continue;
                } else if candidates.len() >= 8 {
                    let mut set = super::lists::FastHashSet::with_capacity_and_hasher(16, super::lists::FastBuildHasher);
                    for &(t, i, _) in &candidates {
                        set.insert((u64::from(t) << 32) | u64::from(i));
                    }
                    set.insert(k);
                    seen_large = Some(set);
                }
                if stats {
                    SETTLE_CANDIDATES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                candidates.push((tag, id, origin));
            }
            });
        }
        if let Some(start) = drain_start {
            SETTLE_DRAIN_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if candidates.is_empty() {
            if count_target {
                let (d, o, ..) = self.scan_query_roots(f, stack, aug, target, None, frame_roots, extra_roots, true);
                *direct = d;
                *outer = o;
            } else {
                *direct = 0;
                *outer = 0;
            }
            if budget <= 1_000_000 && releases.release_next() { continue; }
            report("deferred");
            return;
        }
        let candidate_keys = {
            let counts = self.world.ref_counts.borrow();
            CandidateKeys::from_iter(candidates.iter().map(|&(tag, id, _)| {
                let value = if tag == 0x29 {
                    Val::object(id)
                } else {
                    Val { tag: 0x28, data: id }
                };
                key(counts.owner_value(value))
            }))
        };
        if stats && matches!(candidate_keys, CandidateKeys::Large(_)) {
            CAND_LARGE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let (d, o, root_hits, roots_complete) =
            self.scan_query_roots(
                f,
                stack,
                aug,
                target,
                Some(&candidate_keys),
                frame_roots,
                extra_roots,
                count_target,
            );
        *direct = d;
        *outer = o;

        if !roots_complete {
            // A borrowed native store is unknown, not empty. Retry at a later
            // safe point rather than reclaiming against a partial root set.
            return self.defer_incomplete_scan(candidates, report);
        }

        // The reachability guard is a diagnostic safety net, not part of the
        // normal path. A counter bug is diagnosed with
        // RUSTYOND_REFCOUNT_GUARD=1; production queries must not traverse the
        // heap. RUSTYOND_REFCOUNT_AUDIT independently compares the table with
        // the walker (and catches over-counts as well as under-counts).
        let guard = if guard_enabled() {
            let started = std::time::Instant::now();
            let Some(mut walk) = self.walk() else {
                return self.defer_incomplete_scan(candidates, report);
            };
            if frame_roots {
                for_each_direct_value(f, stack, aug, |value| walk.reach(value));
            } else {
                for &value in extra_roots {
                    walk.reach(value);
                }
                with_frames(|frames| {
                    for frame in frames {
                        if std::ptr::eq(*frame, f) {
                            continue;
                        }
                        for_each_frame_value(frame, |value| walk.reach(value));
                    }
                });
            }
            let mut complete = self.for_each_root_value(|value| walk.reach(value));
            complete &= self.for_each_native_root_value(f, frame_roots, |value| walk.reach(value));
            // The audit walker seeds all maintained roots, including the native
            // snapshots the candidate path now knows through counters.
            complete &= visit_root_store(&self.appearances, |appearances| {
                appearances.for_each_value(&mut |value| walk.reach(value));
            });
            complete &= super::animate::for_each_value(&mut |value| walk.reach(value));
            complete &= walk.run(|_| {});
            if !complete { return self.defer_incomplete_scan(candidates, report); }
            let elapsed = started.elapsed();
            GUARD_WALKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            GUARD_NANOS.fetch_add(elapsed.as_nanos().min(u128::from(u64::MAX)) as u64, std::sync::atomic::Ordering::Relaxed);
            crate::latency::record("refcount guard walk", elapsed);
            if guard_stats_enabled() {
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

        let batch_len = candidates.len();
        if stats && batch_len > 100 && LARGE_SAMPLES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
            let (tag, id, _) = candidates[0];
            let target0 = if tag == 0x29 { Val::object(id) } else { Val { tag: 0x28, data: id } };
            let proc_name = self.proc_paths.get(self.cur_proc.get()).map_or("?", String::as_str);
            let desc = if tag == 0x29 {
                self.objects.borrow().get(id as usize)
                    .and_then(|s| self.class_paths.get(s.class_id as usize))
                    .cloned().unwrap_or_else(|| "?".into())
            } else {
                format!("list(len={})", self.dmlists.borrow().get(id as usize).map_or(0, Vec::len))
            };
            let root_src = self.root_source(target0).unwrap_or_else(|| "native-only".into());
            eprintln!(
                "[refcount-large] q={query} batch={batch_len} hits={} frame_roots={frame_roots} first=0x{tag:02x}:{id} desc={desc} root={root_src} proc={proc_name}",
                root_hits.len(),
            );
        }
        if root_hits.len() >= candidate_keys.len() && defer_sample_min_query().is_none() {
            if stats {
                SETTLE_DEFERRED.fetch_add(batch_len as u64, std::sync::atomic::Ordering::Relaxed);
            }
        } else {
        let kill_start = stats.then(std::time::Instant::now);
        for (tag, id, origin) in candidates {
            {
                let counts = self.world.ref_counts.borrow();
                if (if tag == 0x29 { counts.object(id) } else { counts.list(id) }) != 0 { continue; }
            }
            let target = if tag == 0x29 {
                Val::object(id)
            } else {
                Val { tag: 0x28, data: id }
            };
            if root_hits.contains(&candidate_keys, self.refcount_key(target)) {
                // A root still owns this value. Leave it alone; when that root
                // releases it, release_frame_roots queues it again. Requeueing
                // here would rescan every root-held value on each query.
                if stats {
                    SETTLE_DEFERRED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                if tag == 0x28 && frame_roots && stack.contains(&target) {
                    self.world.ref_counts.borrow_mut().deferred.push((tag, id, frame_addr));
                }
                if let Some(min_q) = defer_sample_min_query() && query >= min_q {
                    let n = DEFER_SAMPLES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n < 30 {
                        let proc_name = self.proc_paths.get(self.cur_proc.get()).map_or("?", String::as_str);
                        let desc = if tag == 0x29 {
                            self.objects.borrow().get(id as usize)
                                .and_then(|s| self.class_paths.get(s.class_id as usize))
                                .cloned().unwrap_or_else(|| "?".into())
                        } else {
                            format!("list(len={})", self.dmlists.borrow().get(id as usize).map_or(0, Vec::len))
                        };
                        let root_src = self.root_source(target).unwrap_or_else(|| "native-only".into());
                        eprintln!(
                            "[refcount-defer-sample] q={query} batch={batch_len} frame_roots={frame_roots} same_origin={} tag=0x{tag:02x} id={id} desc={desc} root={root_src} proc={proc_name}",
                            origin == f as *const Frame as usize,
                        );
                    }
                }
                continue;
            }
            if guard.as_ref().is_some_and(|walk| walk.reachable(tag, id)) {
                GUARD_SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if guard_log_enabled() {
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
                if deleted
                    || self.world.ref_counts.borrow().is_collapsing(id)
                    || self.world.ref_counts.borrow().datum_delete_started.contains(&id)
                    || kind == 0x0A
                    || kind == 0x0B
                    || self.class_is_client(class)
                {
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
                if !self.world.ref_counts.borrow_mut().begin_collapse(id) {
                    continue;
                }
                if kind == 0x20 {
                    self.world.ref_counts.borrow_mut().datum_delete_started.insert(id);
                }
                // DD runs `Del()` when the last reference is released, before
                // the object's fields are dropped. `forget_object()` only clears
                // side tables, so the proc has to be invoked explicitly here.
                if let Some(proc) = self.class_method(class as usize, "Del") {
                    let suspended = self.suspended.replace(false);
                    let result = self.call_frame(proc, Vec::new(), 0, Val::object(id), f);
                    self.suspended.set(suspended);
                    let _ = result;
                }
                self.world.ref_counts.borrow_mut().end_collapse(id);
                if kind == 0x20 {
                    // The default/parent Del performs deallocation. A user
                    // override can deliberately retain its fields by omitting it.
                    if self.class_method(class as usize, "Del").is_none() {
                        self.deallocate_datum(f, Val::object(id));
                    }
                    if stats && self.objects.borrow().is_deleted(id) {
                        SETTLE_KILLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    continue;
                }
                if self.objects.borrow().get(id as usize).is_none() {
                    continue;
                }
                self.forget_object(id);
                if stats {
                    SETTLE_KILLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                self.objects.borrow_mut().remove_row(id);
            }
        }
        if let Some(start) = kill_start {
            SETTLE_KILL_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        }
        if budget > 1_000_000 { report("budget"); return; }
        if count_target || self.world.ref_counts.borrow().has_zero() { continue; }
        report("done");
        return;
        }
    }

    pub(crate) fn prepare_datum_del(&self, f: &Frame, target: Val) -> bool {
        let (direct, outer, _, complete) = self.scan_query_roots(
            f, &[], Val::null(), target, None, true, &[], true,
        );
        if !complete { return true; }
        let mut counts = self.world.ref_counts.borrow_mut();
        let referenced = direct != 0 || outer != 0 || counts.object(target.data) != 0;
        if !referenced {
            // Del releases its operand before dispatch. A sole-reference call
            // takes the same biased, once-only path as automatic release.
            return counts.datum_delete_started.insert(target.data);
        }
        true
    }

    /// `refcount(target)` evaluated in frame `f` with operand stack `stack` (the
    /// argument already popped) and `aug` the frame's last augmented operand.
    pub(crate) fn refcount(&self, f: &Frame, stack: &[Val], aug: Val, target: Val) -> u32 {
        let target = self.world.ref_counts.borrow().owner_value(target);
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
        self.settle_refcounts(f, stack, aug, target, &mut local, &mut outer, true, &[], true);

        let heap = {
            let counts = self.world.ref_counts.borrow();
            match target.tag {
                0x29 => counts.object(target.data),
                0x28 => counts.list(target.data),
                _ => 0,
            }
        };
        if refcount_debug_enabled() {
            eprintln!(
                "[refcount] tag=0x{:02x} id={} local={local} outer={outer} heap={heap}",
                target.tag, target.data
            );
        }
        let total = local + outer + heap;
        let bias = if target.tag == 0x29
            && self.world.ref_counts.borrow().datum_delete_started.contains(&target.data)
        {
            0x7000_0000
        } else { 0 };
        let total = total.saturating_add(bias);
        if refcount_audit_enabled() {
            let every = std::env::var("RUSTYOND_REFCOUNT_AUDIT_EVERY")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&v| v != 0)
                .unwrap_or(1);
            let call = AUDIT_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if call % every == 0 {
                let walked = self.refcount_walk(f, stack, aug, target).map(|count| count.saturating_add(bias));
                if let Some(walked) = walked.filter(|&walked| walked != total) {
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

    /// Drain zero-count candidates at an explicit `del` safe point. The current
    /// frame is still live, so its locals and operand stack stay roots.
    pub(crate) fn settle_zero_queue_in_frame(&self, f: &Frame, stack: &[Val], aug: Val) {
        if !self.world.ref_counts.borrow().has_zero() {
            return;
        }
        let mut direct = 0;
        let mut outer = 0;
        self.settle_refcounts(
            f,
            stack,
            aug,
            Val::null(),
            &mut direct,
            &mut outer,
            true,
            &[],
            false,
        );
    }

    /// Single-borrow exit release for `call_as_program`: skips values protected by
    /// the caller (`returned`, `f.src`, live `ACTIVE` caller frames), held/pinned
    /// containers, and non-collapsible objects (turfs, areas, clients, deleted
    /// objects), promotes any deferred items owned by `f`, and reports whether
    /// `settle_zero_queue_on_exit` needs to run.
    pub(crate) fn release_frame_roots_on_exit(
        &self,
        f: &Frame,
        returned: Val,
        zero_seq_at_entry: u64,
    ) -> bool {
        let mut counts = self.world.ref_counts.borrow_mut();
        let ret_owner = if matches!(returned.tag, 0x28 | 0x29) {
            counts.owner_value(returned)
        } else {
            Val::null()
        };
        let src_owner = if matches!(f.src.tag, 0x28 | 0x29) {
            counts.owner_value(f.src)
        } else {
            Val::null()
        };
        let frame_ptr = f as *const Frame;
        let origin = current_frame();
        let objects = self.objects.borrow();
        ACTIVE.with(|active_cell| {
            let active = active_cell.borrow();
            if ret_owner.tag == 0x28 && !counts.is_held_or_pinned(ret_owner)
                && let Some(&caller) = active.iter().rev().find(|&&ptr| ptr != frame_ptr)
            {
                // A returned temporary may be consumed straight from the operand stack.
                // Its caller can release it even when no local ever stored it.
                counts.deferred.push((ret_owner.tag, ret_owner.data, caller as usize));
            }
            let mut visit = |value: Val| {
                if !matches!(value.tag, 0x28 | 0x29) {
                    return;
                }
                let owner = counts.owner_value(value);
                if owner == ret_owner
                    || owner == src_owner
                    || counts.is_held_or_pinned(owner)
                    || active_slice_holds_exact(&active, frame_ptr, owner)
                {
                    return;
                }
                if owner.tag == 0x29 {
                    let non_collapsible = objects.get(owner.data as usize).is_none_or(|slot| {
                        slot.class_id == DELETED_CLASS
                            || matches!(self.class_tags_rc.get(slot.class_id as usize), Some(0x0A | 0x0B))
                            || self.class_is_client(slot.class_id)
                    });
                    if non_collapsible {
                        return;
                    }
                }
                counts.queue(owner.tag, owner.data, origin);
            };
            for_each_frame_value(f, &mut visit);
            for_each_released_frame_native_value(f, &mut visit);
        });
        counts.promote_deferred(frame_ptr as usize);
        counts.candidate_seq() > zero_seq_at_entry && counts.has_zero()
    }

    /// Single-borrow release of an exhausted/aborted `for()` iterator snapshot,
    /// avoiding per-item TLS borrows and skipping held/pinned/non-collapsible/live-frame values.
    pub(crate) fn release_iter_roots(&self, f: &Frame, stack: &[Val], items: &std::rc::Rc<Vec<Val>>) {
        if items.is_empty() || std::rc::Rc::strong_count(items) > 1 {
            return;
        }
        let items = items.as_slice();
        let mut counts = self.world.ref_counts.borrow_mut();
        let objects = self.objects.borrow();
        let frame_ptr = f as *const Frame;
        let origin = current_frame();
        ACTIVE.with(|active_cell| {
            let active = active_cell.borrow();
            for &value in items {
                if !matches!(value.tag, 0x28 | 0x29) {
                    continue;
                }
                let owner = counts.owner_value(value);
                if counts.is_held_or_pinned(owner)
                    || frame_holds_exact_ref(f, stack, Val::null(), owner)
                    || active_slice_holds_exact(&active, frame_ptr, owner)
                {
                    continue;
                }
                if owner.tag == 0x29 {
                    let non_collapsible = objects.get(owner.data as usize).is_none_or(|slot| {
                        slot.class_id == DELETED_CLASS
                            || matches!(self.class_tags_rc.get(slot.class_id as usize), Some(0x0A | 0x0B))
                            || self.class_is_client(slot.class_id)
                    });
                    if non_collapsible {
                        continue;
                    }
                }
                counts.queue(owner.tag, owner.data, origin);
            }
        });
    }

    /// Drain zero-count candidates as a proc returns. The ending frame's slots
    /// are no longer roots; only the value handed back to the caller is.
    pub(crate) fn settle_zero_queue_on_exit(&self, f: &Frame, returned: Val) {
        self.world.ref_counts.borrow_mut().promote_deferred(f as *const Frame as usize);
        // A batching override is diagnostic: cleanup must normally happen
        // before the caller continues, including above the large-world gate.
        let threshold = exit_settle_threshold();
        if threshold == 0
            || (self.objects.borrow().len() + self.dmlists.borrow().len() >= 200_000
                && self.world.ref_counts.borrow().zero_len() < threshold)
        {
            return;
        }
        if !self.world.ref_counts.borrow().has_zero() {
            return;
        }
        let mut direct = 0;
        let mut outer = 0;
        self.settle_refcounts(
            f,
            &[],
            Val::null(),
            Val::null(),
            &mut direct,
            &mut outer,
            false,
            &[returned, f.src],
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_slots_are_live_invocation_roots_and_transfers_do_not_release() {
        let counts = RefCell::new(RefCounts::default());
        let outer = ScratchValues::new();
        let outer_roots = ScratchRoots::enter(&outer, &counts);
        outer.replace(0, Val::object(7));
        {
            let inner = ScratchValues::new();
            let _inner_roots = ScratchRoots::enter(&inner, &counts);
            inner.replace(1, Val::object(9));
            let mut values = Vec::new();
            assert!(for_each_scratch_value(&counts, |value| { if value.tag != 0 { values.push(value); } }));
            assert_eq!(values, vec![Val::object(7), Val::object(9)]);
            assert_eq!(inner.take(1), Val::object(9));
        }
        assert_eq!(counts.borrow().zero_len(), 0);
        drop(outer_roots);
        assert_eq!(counts.borrow_mut().pop_zero(), Some((0x29, 7, current_frame())));
        assert_eq!(outer.get(0), Val::null());
        assert!(SCRATCH_VALUES.with(|active| active.borrow().is_empty()));
    }

    #[test]
    fn scratch_registration_is_world_scoped_and_unreadable_scans_fail_closed() {
        let first = RefCell::new(RefCounts::default());
        let second = RefCell::new(RefCounts::default());
        let values = ScratchValues::new();
        let _roots = ScratchRoots::enter(&values, &first);
        values.replace(0, Val::object(7));
        assert!(for_each_scratch_value(&second, |_| panic!("another world's roots")));
        SCRATCH_VALUES.with(|active| {
            let _updating = active.borrow_mut();
            assert!(!for_each_scratch_value(&first, |_| panic!("incomplete roots")));
        });
    }

    #[test]
    fn borrowed_native_arguments_survive_nested_calls_and_queue_on_release() {
        let counts = RefCell::new(RefCounts::default());
        let outer = [Val::object(7), Val { tag: 0x28, data: 9 }];
        let inner = [Val::object(8)];
        let first = BorrowedValueRoots::enter(&outer, &counts);
        {
            let second = BorrowedValueRoots::enter(&inner, &counts);
            let mut values = Vec::new();
            assert!(for_each_borrowed_value(&counts, |value| values.push(value)));
            assert_eq!(values, vec![outer[0], outer[1], inner[0]]);
            let blocked = BORROWED_VALUES.with(|active| {
                let _updating = active.borrow_mut();
                for_each_borrowed_value(&counts, |_| panic!("borrowed root set must defer"))
            });
            assert!(!blocked);
            drop(second);
        }
        let mut values = Vec::new();
        assert!(for_each_borrowed_value(&counts, |value| values.push(value)));
        assert_eq!(values, outer);
        // These are direct roots, not counted heap edges.
        assert_eq!(counts.borrow().object(7), 0);
        drop(first);
        assert!(BORROWED_VALUES.with(|active| active.borrow().is_empty()));
        assert_eq!(counts.borrow().zero_len(), 3);
    }

    #[test]
    fn borrowed_arguments_are_scoped_to_their_world() {
        let first = RefCell::new(RefCounts::default());
        let second = RefCell::new(RefCounts::default());
        let a = [Val::object(7)];
        let b = [Val::object(9)];
        let _outer = BorrowedValueRoots::enter(&a, &first);
        let _inner = BorrowedValueRoots::enter(&b, &second);
        let mut values = Vec::new();
        assert!(for_each_borrowed_value(&first, |value| values.push(value)));
        assert_eq!(values, a);
        values.clear();
        assert!(for_each_borrowed_value(&second, |value| values.push(value)));
        assert_eq!(values, b);
    }

    #[test]
    fn publishing_a_live_stack_does_not_queue_its_values_as_released() {
        let counts = RefCell::new(RefCounts::default());
        let values = [Val::object(7)];
        let roots = BorrowedValueRoots::stack(&values, &counts);
        let mut visited = Vec::new();
        assert!(for_each_borrowed_value(&counts, |value| visited.push(value)));
        assert_eq!(visited, values);
        drop(roots);
        assert!(!counts.borrow().has_zero());
    }

    #[test]
    fn incomplete_root_store_does_not_hide_other_roots_or_report_success() {
        let first = RefCell::new(vec![Val::object(7)]);
        let second = RefCell::new(vec![Val::object(8)]);
        let third = RefCell::new(vec![Val::object(9)]);
        let blocked = second.borrow_mut();
        let mut values = Vec::new();
        let mut complete = true;
        for store in [&first, &second, &third] {
            complete &= visit_root_store(store, |roots| values.extend_from_slice(roots));
        }
        assert!(!complete);
        assert_eq!(values, vec![Val::object(7), Val::object(9)]);
        drop(blocked);
        values.clear();
        assert!(visit_root_store(&second, |roots| values.extend_from_slice(roots)));
        assert_eq!(values, vec![Val::object(8)]);
    }

    #[test]
    fn view_edges_count_the_owner_without_rooting_the_weak_cache() {
        let mut counts = RefCounts::default();
        let view = Val { tag: 0x28, data: 41 };
        counts.register_view(41, 7);
        assert_eq!(counts.view_for_owner(7), Some(41));
        assert_eq!(counts.owner_value(view), Val::object(7));
        assert_eq!(counts.pinned_lists().count(), 0);
        assert!(counts.is_pinned(41));
        counts.add(view);
        counts.add(Val::object(7));
        assert_eq!(counts.object(7), 2);
        assert_eq!(counts.list(41), 1);
        counts.remove(view);
        assert_eq!(counts.object(7), 1);
        assert_eq!(counts.list(41), 0);
        assert_eq!(counts.pop_zero(), Some((0x29, 7, current_frame())));
        counts.forget_dead_list(41);
        assert_eq!(counts.view_for_owner(7), None);
        assert_eq!(counts.owner_value(view), view);
        assert!(!counts.is_pinned(41));
    }

    #[test]
    fn pending_root_index_uses_live_view_ownership_and_multiplicity() {
        let mut counts = RefCounts::default();
        let owner = key(Val::object(7));
        let view = key(Val { tag: 0x28, data: 41 });
        let other_view = key(Val { tag: 0x28, data: 42 });
        let roots = std::collections::HashMap::from([(owner, 2), (view, 3), (other_view, 4)]);
        counts.register_view(41, 7);
        counts.register_owned_view(42, 7);
        assert_eq!(counts.pending_root_count(&roots, owner), 9);
        counts.forget_dead_list(41);
        assert_eq!(counts.pending_root_count(&roots, owner), 6);
        assert_eq!(counts.pending_root_count(&roots, view), 3);
        counts.forget_dead_list(42);
        assert_eq!(counts.pending_root_count(&roots, owner), 2);
    }

    #[test]
    fn distinct_view_families_release_without_removing_each_others_cache() {
        let mut counts = RefCounts::default();
        counts.register_view(41, 7);
        counts.register_owned_view(42, 7);
        counts.add(Val { tag: 0x28, data: 41 });
        counts.add(Val { tag: 0x28, data: 42 });
        assert_eq!(counts.object(7), 2);
        counts.remove(Val { tag: 0x28, data: 42 });
        counts.forget_dead_list(42);
        assert_eq!(counts.view_for_owner(7), Some(41));
        assert_eq!(counts.owner_value(Val { tag: 0x28, data: 41 }), Val::object(7));
        assert_eq!(counts.object(7), 1);
        counts.remove(Val { tag: 0x28, data: 41 });
        counts.forget_dead_list(41);
        assert_eq!(counts.object(7), 0);
        assert!(counts.owner_views.is_empty());
        assert!(counts.view_owners.is_empty());
        assert!(counts.owned_views.is_empty());
        assert!(counts.pinned.is_empty());
    }

    #[test]
    fn builtin_view_cache_is_weak_but_user_field_aliases_own_the_owner() {
        let counts = RefCell::new(RefCounts::default());
        let previous = ACTIVE_COUNTS.with(|active| active.replace(Some(&counts as *const _)));
        let view = Val { tag: 0x28, data: 41 };
        counts.borrow_mut().register_builtin_view(41, 7, 100);
        let mut fields = crate::runtime::state::Fields::default();
        fields.set_owner(7);
        fields.insert(100, view);
        assert_eq!(counts.borrow().object(7), 0);
        assert_eq!(counts.borrow().list(41), 0);
        // An ordinary field holding its own view is a real DM self-cycle.
        fields.insert(101, view);
        assert_eq!(counts.borrow().object(7), 1);
        assert_eq!(counts.borrow().list(41), 1);
        // The same builtin field name on another object is also an owning edge.
        let mut other = crate::runtime::state::Fields::default();
        other.set_owner(8);
        other.insert(100, view);
        assert_eq!(counts.borrow().object(7), 2);
        other.clear();
        fields.clear();
        assert_eq!(counts.borrow().object(7), 0);
        assert_eq!(counts.borrow().list(41), 0);
        assert_eq!(counts.borrow_mut().take_builtin_views(7), vec![(100, 41)]);
        counts.borrow_mut().forget_dead_list(41);
        assert!(counts.borrow().builtin_views.is_empty());
        assert!(counts.borrow().view_owners.is_empty());
        assert!(counts.borrow().owned_views.is_empty());
        assert!(counts.borrow().pinned.is_empty());
        ACTIVE_COUNTS.with(|active| { active.replace(previous); });
    }

    #[test]
    fn deactivate_if_clears_matching_active_counts_without_clobbering_other_worlds() {
        let previous = ACTIVE_COUNTS.with(|active| active.replace(None));
        let first = RefCell::new(RefCounts::default());
        let second = RefCell::new(RefCounts::default());
        activate(&first);
        deactivate_if(&second);
        assert_eq!(ACTIVE_COUNTS.with(|active| *active.borrow()), Some(&first as *const _));
        deactivate_if(&first);
        assert_eq!(ACTIVE_COUNTS.with(|active| *active.borrow()), None);
        // Tracking after deactivation is a safe no-op.
        track_add(Val::object(1));
        candidate(Val::object(1));
        ACTIVE_COUNTS.with(|active| { active.replace(previous); });
    }

    #[test]
    fn iterator_index_matches_full_visitation_across_view_binding_changes() {
        let mut counts = RefCounts::default();
        let values = [Val::object(7), Val::object(7), Val { tag: 0x28, data: 41 },
            Val { tag: 0x28, data: 42 }, Val::num(8.0), Val { tag: 0x06, data: 7 }];
        let index = IteratorRoots::new(&values);
        let check = |counts: &RefCounts| {
            for value in [Val::object(7), Val::object(8), Val::object(9),
                Val { tag: 0x28, data: 41 }, Val { tag: 0x28, data: 42 }, Val { tag: 0x28, data: 43 }]
            {
                let target = counts.owner_value(value);
                let full = values.iter().any(|&value| counts.owner_value(value) == target);
                assert_eq!(index.holds(target, counts), full, "target={target:?}");
            }
        };
        check(&counts);
        counts.register_owned_view(41, 8);
        check(&counts);
        counts.register_owned_view(42, 9);
        check(&counts);
        counts.forget_dead_list(41);
        check(&counts);
        counts.forget_dead_list(42);
        check(&counts);
    }

    #[test]
    fn copied_iterator_keeps_its_cursor_but_shares_immutable_storage_and_index() {
        let counts = RefCounts::default();
        let first = IterState::new((0..65_025).map(Val::object).collect(), 5);
        first.root_index.get_or_init(|| IteratorRoots::new(&first.items));
        let mut resumed = first.clone();
        resumed.index = 100;
        assert_eq!(first.index, 0);
        assert_eq!(resumed.items.len(), 65_025);
        assert!(std::rc::Rc::ptr_eq(&first.items, &resumed.items));
        assert!(std::rc::Rc::ptr_eq(&first.root_index, &resumed.root_index));
        drop(first);
        assert!(resumed.root_index.get().unwrap().holds(Val::object(7), &counts));
    }

    #[test]
    fn scoped_native_roots_survive_nested_callbacks_and_release_on_exit() {
        let scopes = NativeRootScopes::default();
        let counts = RefCell::new(RefCounts::default());
        let value = Val::object(7);
        let outer = scopes.hold(&counts, vec![value, Val { tag: 0x28, data: 9 }]);
        let inner = scopes.hold(&counts, vec![value]);
        assert_eq!(counts.borrow().object(7), 0);
        let mut held = Vec::new();
        assert!(scopes.for_each_value(|value| held.push(value)));
        assert_eq!(held.len(), 3);
        {
            let _editing = scopes.values.borrow_mut();
            assert!(!scopes.for_each_value(|_| panic!("borrowed store must not be read")));
        }
        drop(outer);
        held.clear();
        assert!(scopes.for_each_value(|value| held.push(value)));
        assert_eq!(held, vec![value]);
        drop(inner);
        assert!(scopes.values.borrow().is_empty());
        assert!(counts.borrow().has_zero());
        assert_eq!(counts.borrow().object(7), 0);
    }

    #[test]
    fn destroyed_pinned_lists_release_metadata_without_reusing_ids() {
        let counts = RefCell::new(RefCounts::default());
        struct Restore(Option<*const RefCell<RefCounts>>);
        impl Drop for Restore {
            fn drop(&mut self) { ACTIVE_COUNTS.with(|active| *active.borrow_mut() = self.0); }
        }
        let _restore = Restore(ACTIVE_COUNTS.with(|active| active.replace(Some(&counts))));
        let items = RefCell::new(super::super::ListRows::default());
        let assoc = RefCell::new(AssocRows::default());
        let alists = RefCell::new(std::collections::HashSet::new());
        let dead = RefCell::new(super::super::IdBits::for_heap());
        let assoc_only = RefCell::new(super::super::IdBits::for_heap());
        let lent_ids = super::super::textref::LentIds::default();
        let objects = RefCell::new(super::super::ObjectArena::default());
        let grid = RefCell::new(MapGrid {
            dimensions: (0, 0, 0),
            turfs: Vec::new(),
            positions: Default::default(),
        });
        let lists = super::super::lists::Lists {
            items: &items, assoc: &assoc, alists: &alists, dead: &dead,
            assoc_only: &assoc_only, lent_ids: &lent_ids, objects: &objects, grid: &grid, class_tags: &[],
        };
        let survivor = lists.create_pinned(vec![Val::num(42.0)], false);
        for batch in 0..3 {
            let start = items.borrow().len() as u32;
            for _ in 0..10_000 { lists.create_pinned(vec![Val::num(1.0); 16], false); }
            assert_eq!(counts.borrow().pinned.len(), 10_001);
            for id in start..start + 10_000 { lists.kill(id); }
            assert_eq!(counts.borrow().pinned.len(), 1);
            assert!(counts.borrow().is_pinned(survivor));
            assert!(counts.borrow().pinned.capacity() <= 1024);
            assert_eq!(items.borrow().len(), 1 + (batch + 1) * 10_000);
            assert_eq!(items.borrow().live_rows(), 1);
            assert!((1..items.borrow().len()).all(|id| items.borrow().get(id).unwrap().is_empty()));
        }
        assert_eq!(lists.items(survivor)[0].as_f32(), 42.0);
    }

    #[test]
    fn explicit_deletion_invalidates_only_matching_native_retains() {
        let mut counts = RefCounts::default();
        counts.add(Val::object(7));
        counts.add(Val::object(7));
        counts.add(Val { tag: 0x28, data: 8 });
        counts.retained_native_values.insert((0x29, 7), 2);
        counts.retained_native_values.insert((0x28, 8), 1);
        counts.forget_datum_deletion(7);
        assert_eq!(counts.object(7), 0);
        assert_eq!(counts.list(8), 1);
        assert_eq!(counts.retained_native_values.len(), 1);
        counts.forget_dead_list(8);
        assert_eq!(counts.list(8), 0);
        assert!(counts.retained_native_values.is_empty());
    }

    #[test]
    fn nested_list_release_keeps_outer_siblings_owned() {
        let counts = RefCell::new(RefCounts::default());
        {
            let mut state = counts.borrow_mut();
            state.add(Val::object(7));
            state.add(Val::object(8));
            state.list_releases.extend([Val::object(7), Val::object(8)]);
        }
        let outer = ListReleaseScope::enter(&counts);
        assert!(outer.release_next());
        assert_eq!(counts.borrow().object(8), 0);
        {
            let inner = ListReleaseScope::enter(&counts);
            assert!(!inner.release_next());
            assert_eq!(counts.borrow().object(7), 1);
            let mut seen = Vec::new();
            counts.borrow().for_each_detached_value(|value| seen.push(value));
            assert_eq!(seen, vec![Val::object(7)]);
        }
        assert!(outer.release_next());
        assert_eq!(counts.borrow().object(7), 0);
        assert!(!outer.release_next());
        drop(outer);
        assert_eq!(counts.borrow().release_scopes, 0);
    }

    #[test]
    fn discarded_candidates_leave_counts_and_frame_deferrals_intact() {
        let mut counts = RefCounts::default();
        counts.add(Val::object(7));
        for id in 0..10_000 { counts.queue(0x28, id, 0); }
        counts.deferred.push((0x28, 10_001, 42));
        let sequence = counts.candidate_seq;
        assert_eq!(counts.discard_zero(), 10_000);
        assert!(!counts.has_zero());
        assert_eq!(counts.object(7), 1);
        assert_eq!(counts.deferred, vec![(0x28, 10_001, 42)]);
        assert_eq!(counts.candidate_seq, sequence);
        assert_eq!(counts.discard_zero(), 0);
    }

    #[test]
    #[ignore = "release root iteration microbenchmark; run explicitly with --ignored --nocapture"]
    fn benchmark_root_iteration() {
        use std::{hint::black_box, time::Instant};
        let mut counts = RefCounts::default();
        for id in 0..128 {
            counts.set_keyed_mob(id, true);
            counts.pin_list(id);
        }
        let mut times = [Vec::new(), Vec::new()];
        for run in 0..3 {
            for borrowed in if run % 2 == 0 { [false, true] } else { [true, false] } {
                let start = Instant::now();
                let mut sum = 0u64;
                for _ in 0..100_000 {
                    if borrowed {
                        for id in counts.keyed_mobs() { sum += u64::from(black_box(id)); }
                        for id in counts.pinned_lists() { sum += u64::from(black_box(id)); }
                    } else {
                        let mobs: Vec<_> = counts.keyed_mobs().collect();
                        let lists: Vec<_> = counts.pinned_lists().collect();
                        for id in mobs { sum += u64::from(black_box(id)); }
                        for id in lists { sum += u64::from(black_box(id)); }
                    }
                }
                assert_eq!(sum, 128 * 127 * 100_000);
                times[usize::from(borrowed)].push(start.elapsed().as_secs_f64());
            }
        }
        println!("root_iteration copied_seconds={:?} borrowed_seconds={:?}", times[0], times[1]);
    }
}
