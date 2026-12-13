//! `/list` and `/alist` storage, following BYOND's model.
//!
//! A `/list` is a vector of items plus an ordered tree of associated values. Every key is
//! also an item in the vector (`L[k] = v` appends `k` when it isn't there), the tree holds
//! only values, and a key that appears several times in the vector shares one value.
//! Removing or overwriting any copy of a key drops its value. Iteration, `len`, `Find`,
//! `Join` and `json_encode` all follow the vector.
//!
//! An `/alist` is the tree alone: no vector, iterated in key order.
//!
//! Tree order (checked against dd.exe in `tests/probes_diff/listmodel`): by BYOND type tag
//! first (null < turf/obj/mob/area refs < text < type paths < lists < datum refs <
//! numbers), then by id within a tag (strings by string-table id, refs by ref id), and
//! numbers by value.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};

use super::{id_pages::IdBits, list_rows::ListRows, state::*, textref::LentIds};

/// Tiny 2-instruction multiplicative hasher for integer/key maps (zero SipHash
/// overhead on `/list` associations and refcount root indexes).
#[derive(Default, Clone, Copy)]
pub(crate) struct FastKeyHasher(u64);

impl Hasher for FastKeyHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.0 = (self.0 ^ u64::from(i)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn finish(&self) -> u64 {
        let h = self.0;
        h ^ (h >> 32)
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct FastBuildHasher;

impl BuildHasher for FastBuildHasher {
    type Hasher = FastKeyHasher;
    #[inline]
    fn build_hasher(&self) -> FastKeyHasher {
        FastKeyHasher(0)
    }
}

pub(crate) type FastHashMap<K, V> = HashMap<K, V, FastBuildHasher>;
pub(crate) type FastHashSet<K> = HashSet<K, FastBuildHasher>;
type FastAssocMap = FastHashMap<AKey, (Val, Val)>;

/// A value's position in BYOND's tree order. Two keys are the same key exactly when
/// their `AKey`s are equal (numbers by value with `-0 == 0`, every null alike).
#[derive(Copy, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct AKey {
    rank: u8,
    ord: u64,
}

#[cfg(test)]
impl AKey {
    pub(super) fn numeric_for_test(value: u32) -> Self {
        Self { rank: 0x2A, ord: number_ord(value as f32) }
    }
}

/// Most ordinary association maps hold one or two entries (signal tables,
/// component fields, icon smoothing caches). Inline storage avoids allocating
/// a table for the most common single-key maps.
#[derive(Clone, Debug)]
struct PairData {
    first: (AKey, (Val, Val)),
    second: (AKey, (Val, Val)),
}

#[derive(Clone, Default, Debug)]
enum AssocStorage {
    #[default]
    Empty,
    Single { key: AKey, pair: (Val, Val) },
    // Two entries are common enough to special-case, but keeping the pair
    // inline made the enum as large as the third-entry map for every list in
    // the world. Box only the uncommon pair case.
    Pair(Box<PairData>),
    /// O(1) hashed table for ordinary `/list` associations (non-alist).
    LargeMap(Box<FastAssocMap>),
    /// Ordered tree for `/alist`, whose node order survives key rewrites.
    Tree(Box<super::alist_tree::AlistTree>),
}

/// A list's associated values: `AKey -> (key, value)`.
#[derive(Clone, Default, Debug)]
pub(crate) struct Assoc {
    storage: AssocStorage,
}

impl Assoc {
    #[inline]
    pub(crate) fn get(&self, key: AKey) -> Option<Val> {
        match &self.storage {
            AssocStorage::Empty => None,
            AssocStorage::Single { key: k, pair } => (*k == key).then_some(pair.1),
            AssocStorage::Pair(pair) => {
                if pair.first.0 == key {
                    Some(pair.first.1.1)
                } else if pair.second.0 == key {
                    Some(pair.second.1.1)
                } else {
                    None
                }
            }
            AssocStorage::LargeMap(map) => map.get(&key).map(|&(_, value)| value),
            AssocStorage::Tree(tree) => tree.get(key),
        }
    }

    pub(crate) fn contains(&self, key: AKey) -> bool {
        self.get(key).is_some()
    }

    #[cfg(test)]
    pub(crate) fn set(&mut self, akey: AKey, key: Val, value: Val) {
        self.set_replace(akey, key, value, true);
    }

    /// Insert or replace `akey -> (key, value)` in a single lookup, returning
    /// `(previous_value, new_len)`. Ordered associations use a search tree.
    /// Ordinary lists use a hash table once they outgrow the small variants.
    #[inline]
    pub(crate) fn set_replace(&mut self, akey: AKey, key: Val, value: Val, ordered: bool) -> (Option<Val>, usize) {
        match &mut self.storage {
            AssocStorage::Empty => {
                self.storage = AssocStorage::Single { key: akey, pair: (key, value) };
                (None, 1)
            }
            AssocStorage::Single { key: k, pair } => {
                if *k == akey {
                    let old = pair.1;
                    if ordered {
                        pair.1 = value;
                    } else {
                        *pair = (key, value);
                    }
                    (Some(old), 1)
                } else if ordered {
                    let mut tree = super::alist_tree::AlistTree::with_first(*k, *pair);
                    tree.set(akey, (key, value));
                    self.storage = AssocStorage::Tree(Box::new(tree));
                    (None, 2)
                } else if akey < *k {
                    self.storage = AssocStorage::Pair(Box::new(PairData {
                        first: (akey, (key, value)),
                        second: (*k, *pair),
                    }));
                    (None, 2)
                } else {
                    self.storage = AssocStorage::Pair(Box::new(PairData {
                        first: (*k, *pair),
                        second: (akey, (key, value)),
                    }));
                    (None, 2)
                }
            }
            AssocStorage::Pair(pair) => {
                if pair.first.0 == akey {
                    let old = pair.first.1.1;
                    pair.first.1 = (key, value);
                    (Some(old), 2)
                } else if pair.second.0 == akey {
                    let old = pair.second.1.1;
                    pair.second.1 = (key, value);
                    (Some(old), 2)
                } else {
                    let mut map = FastAssocMap::with_capacity_and_hasher(8, FastBuildHasher);
                    map.insert(pair.first.0, pair.first.1);
                    map.insert(pair.second.0, pair.second.1);
                    map.insert(akey, (key, value));
                    self.storage = AssocStorage::LargeMap(Box::new(map));
                    (None, 3)
                }
            }
            AssocStorage::LargeMap(map) => {
                let old = map.insert(akey, (key, value)).map(|(_, v)| v);
                (old, map.len())
            }
            AssocStorage::Tree(tree) => {
                let old = tree.set(akey, (key, value));
                (old, tree.len())
            }
        }
    }

    pub(crate) fn remove(&mut self, key: AKey) -> Option<Val> {
        let mut shrink = None;
        let removed = match &mut self.storage {
            AssocStorage::Empty => return None,
            AssocStorage::Single { key: k, pair } => {
                if *k != key {
                    return None;
                }
                let removed = pair.1;
                self.storage = AssocStorage::Empty;
                return Some(removed);
            }
            AssocStorage::Pair(pair) => {
                let removed = if pair.first.0 == key {
                    pair.first.1.1
                } else if pair.second.0 == key {
                    pair.second.1.1
                } else {
                    return None;
                };
                let remaining = if pair.first.0 == key { pair.second } else { pair.first };
                self.storage = AssocStorage::Single { key: remaining.0, pair: remaining.1 };
                return Some(removed);
            }
            AssocStorage::LargeMap(map) => {
                let removed = map.remove(&key).map(|(_, value)| value)?;
                if map.is_empty() {
                    shrink = Some(AssocStorage::Empty);
                } else if map.len() == 1
                    && let Some((&k, &v)) = map.iter().next()
                {
                    shrink = Some(AssocStorage::Single { key: k, pair: v });
                } else if map.len() == 2 {
                    let mut it = map.iter();
                    if let (Some((&k1, &v1)), Some((&k2, &v2))) = (it.next(), it.next()) {
                        let (first, second) = if k1 <= k2 { ((k1, v1), (k2, v2)) } else { ((k2, v2), (k1, v1)) };
                        shrink = Some(AssocStorage::Pair(Box::new(PairData { first, second })));
                    }
                }
                removed
            }
            AssocStorage::Tree(tree) => {
                let removed = tree.remove(key)?;
                if tree.len() == 0 {
                    shrink = Some(AssocStorage::Empty);
                } else if tree.len() == 1
                    && let Some((order, key, value)) = tree.iter().next()
                {
                    shrink = Some(AssocStorage::Single { key: order, pair: (key, value) });
                }
                removed
            }
        };
        if let Some(storage) = shrink {
            self.storage = storage;
        }
        Some(removed)
    }

    pub(crate) fn len(&self) -> usize {
        match &self.storage {
            AssocStorage::Empty => 0,
            AssocStorage::Single { .. } => 1,
            AssocStorage::Pair(_) => 2,
            AssocStorage::LargeMap(map) => map.len(),
            AssocStorage::Tree(tree) => tree.len(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn is_unordered(&self) -> bool {
        matches!(self.storage, AssocStorage::LargeMap(_))
    }

    pub(crate) fn snapshot_with_keys(&self) -> Vec<(AKey, Val, Val)> {
        match &self.storage {
            AssocStorage::Empty => Vec::new(),
            AssocStorage::Single { key, pair } => vec![(*key, pair.0, pair.1)],
            AssocStorage::Pair(pair) => vec![
                (pair.first.0, pair.first.1.0, pair.first.1.1),
                (pair.second.0, pair.second.1.0, pair.second.1.1),
            ],
            AssocStorage::LargeMap(map) => map.iter().map(|(&key, &(k, v))| (key, k, v)).collect(),
            AssocStorage::Tree(tree) => tree.iter().collect(),
        }
    }

    pub(crate) fn replace_value(&mut self, key: AKey, value: Val) -> Option<Val> {
        let slot = match &mut self.storage {
            AssocStorage::Single { key: stored, pair } if *stored == key => &mut pair.1,
            AssocStorage::Pair(pair) if pair.first.0 == key => &mut pair.first.1.1,
            AssocStorage::Pair(pair) if pair.second.0 == key => &mut pair.second.1.1,
            AssocStorage::LargeMap(map) => &mut map.get_mut(&key)?.1,
            AssocStorage::Tree(tree) => return tree.replace_value(key, value),
            _ => return None,
        };
        Some(std::mem::replace(slot, value))
    }

    pub(crate) fn erase_reference(&mut self, dead: Val, ordered: bool, rewrite_key: bool) {
        if let AssocStorage::Tree(tree) = &mut self.storage {
            tree.erase_reference(dead, rewrite_key, super::refcount::track_remove);
            if tree.len() == 1
                && let Some((order, key, value)) = tree.iter().next()
            {
                self.storage = AssocStorage::Single { key: order, pair: (key, value) };
            }
            return;
        }
        if rewrite_key
            && let AssocStorage::Single { key, pair } = &mut self.storage
            && pair.0 == dead
        {
            *key = AKey::default();
            pair.0 = Val::null();
            super::refcount::track_remove(dead);
        }
        // A deleted object's key rank cannot be reconstructed from its freed row.
        for (stored, key, value) in self.snapshot_with_keys() {
            if key == dead {
                if let Some(removed) = self.remove(stored) {
                    if ordered {
                        super::refcount::track_remove(key);
                    }
                    super::refcount::track_remove(removed);
                }
            } else if value == dead {
                self.replace_value(stored, Val::null());
                super::refcount::track_remove(dead);
            }
        }
    }

    /// `(key, value)` pairs (in tree order for `/alist`, arbitrary order for hashed `/list`).
    pub(crate) fn iter(&self) -> AssocIter<'_> {
        match &self.storage {
            AssocStorage::Empty => AssocIter::Empty,
            AssocStorage::Single { pair, .. } => {
                AssocIter::Small { pairs: std::slice::from_ref(pair), at: 0 }
            }
            AssocStorage::Pair(pair) => {
                AssocIter::Pair { pairs: [pair.first.1, pair.second.1], at: 0 }
            }
            AssocStorage::LargeMap(map) => AssocIter::LargeMap(map.values()),
            AssocStorage::Tree(tree) => AssocIter::Tree(tree.iter()),
        }
    }
}

pub(crate) enum AssocIter<'a> {
    Empty,
    Small { pairs: &'a [(Val, Val)], at: usize },
    Pair { pairs: [(Val, Val); 2], at: usize },
    LargeMap(std::collections::hash_map::Values<'a, AKey, (Val, Val)>),
    Tree(super::alist_tree::TreeIter<'a>),
}

impl Iterator for AssocIter<'_> {
    type Item = (Val, Val);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            AssocIter::Empty => None,
            AssocIter::Small { pairs, at } => {
                let pair = pairs.get(*at).copied();
                *at += 1;
                pair
            }
            AssocIter::Pair { pairs, at } => {
                let pair = pairs.get(*at).copied();
                *at += 1;
                pair
            }
            AssocIter::LargeMap(values) => values.next().copied(),
            AssocIter::Tree(values) => values.next().map(|(_, key, value)| (key, value)),
        }
    }
}

/// A number's total order as an unsigned integer (`-0` is `0`).
fn number_ord(x: f32) -> u64 {
    let bits = (if x == 0.0 { 0.0f32 } else { x }).to_bits();
    u64::from(if bits & 0x8000_0000 != 0 { !bits } else { bits | 0x8000_0000 })
}

/// The BYOND reference tag a VM object sorts under: turf 0x01, obj 0x02, mob 0x03,
/// area 0x04, and datum 0x21 for everything else.
fn object_rank(class_tag: Option<u8>) -> u8 {
    match class_tag {
        Some(0x0A) => 0x01,
        Some(0x09) => 0x02,
        Some(0x08) => 0x03,
        Some(0x0B) => 0x04,
        _ => 0x21,
    }
}

/// Borrowed view of the VM's list storage, shared by `Frame` and `Vm`.
pub(crate) struct Lists<'a> {
    pub(crate) items: &'a RefCell<ListRows>,
    pub(crate) assoc: &'a RefCell<AssocRows>,
    pub(crate) alists: &'a RefCell<HashSet<u32>>,
    /// Lists whose owner is gone (a deleted atom's vis lists), one bit per list id:
    /// a held reference to one reads as null, its procs fail as on null, and
    /// `locate()` no longer finds it. A bitset keeps the read-time test to a bit.
    pub(crate) dead: &'a RefCell<IdBits>,
    /// Lists whose vector is exactly their assoc keys (see `WorldState::assoc_only`).
    pub(crate) assoc_only: &'a RefCell<IdBits>,
    pub(crate) lent_ids: &'a LentIds,
    pub(crate) objects: &'a RefCell<super::object_arena::ObjectArena>,
    pub(crate) grid: &'a RefCell<MapGrid>,
    pub(crate) class_tags: &'a [u8],
}

pub(super) fn equality_key(v: Val) -> Option<(u8, u32)> {
    match v.tag {
        0 => Some((0, 0)),
        0x2A if v.as_f32().is_nan() => None,
        0x2A if v.as_f32() == 0.0 => Some((0x2A, 0)),
        tag => Some((tag, v.data)),
    }
}

fn disappeared_keys(old: &[Val], new: &[Val]) -> Vec<Val> {
    if old.len() >= 64 && new.len() >= 64 {
        let present: HashSet<_> = new.iter().copied().filter_map(equality_key).collect();
        old.iter().copied().filter(|value| {
            equality_key(*value).is_none_or(|key| !present.contains(&key))
        }).collect()
    } else {
        old.iter().filter(|value| !new.iter().any(|item| val_eq(item, value))).copied().collect()
    }
}

/// Zero-borrow association key for non-alist `/list`s. Every object has a
/// unique `v.data` across turfs/objs/mobs/areas/datums, so `object_rank` is
/// unnecessary for equality or hashing.
#[inline]
fn fast_list_key(v: Val) -> AKey {
    match v.tag {
        0x00 => AKey { rank: 0, ord: 0 },
        0x2A => AKey { rank: 0x2A, ord: number_ord(v.as_f32()) },
        tag => AKey { rank: tag, ord: u64::from(v.data) },
    }
}

impl Lists<'_> {
    pub(crate) fn erase_object_reference(&self, id: u32, dead: Val, resized_turf: bool) {
        let alist = self.is_alist(id);
        self.assoc.borrow_mut().erase_reference(id as usize, dead, alist, alist && resized_turf);
        let indexes: Vec<_> = self.items.borrow().get(id as usize).into_iter()
            .flat_map(|row| row.iter().enumerate()).filter_map(|(i, v)| (*v == dead).then_some(i)).collect();
        for index in indexes { self.set_at(id, index, Val::null()); }
    }

    pub(crate) fn key(&self, v: Val) -> AKey {
        match v.tag {
            0x00 => AKey { rank: 0, ord: 0 },
            0x2A => AKey { rank: 0x2A, ord: number_ord(v.as_f32()) },
            0x29 => {
                let tag = self.objects.try_borrow().ok().and_then(|objects| {
                    let class = objects.get(v.data as usize)?.class_id;
                    self.class_tags.get(class as usize).copied()
                });
                let rank = object_rank(tag);
                let ord = if rank == 0x01 {
                    // DD compares turf keys in raster order. Packing the
                    // coordinates preserves that order across dimension
                    // changes without rekeying surviving nodes.
                    self.grid.try_borrow().ok().and_then(|grid| {
                        let &(x, y, z) = grid.positions.get(&v.data)?;
                        let x = u64::from(u16::try_from(x).ok()?);
                        let y = u64::from(u16::try_from(y).ok()?);
                        let z = u64::from(u16::try_from(z).ok()?);
                        Some((z << 32) | (y << 16) | x)
                    }).unwrap_or((1 << 63) | u64::from(v.data))
                } else {
                    u64::from(v.data)
                };
                AKey { rank, ord }
            }
            0x28 => AKey { rank: 0x0F, ord: u64::from(v.data) },
            tag => AKey { rank: tag, ord: u64::from(v.data) },
        }
    }

    #[inline]
    fn key_for(&self, is_alist: bool, v: Val) -> AKey {
        if is_alist { self.key(v) } else { fast_list_key(v) }
    }

    #[inline]
    pub(crate) fn is_alist(&self, id: u32) -> bool {
        let alists = self.alists.borrow();
        !alists.is_empty() && alists.contains(&id)
    }

    /// A list that exists and has not been killed.
    pub(crate) fn is_live(&self, id: u32) -> bool {
        (id as usize) < self.items.borrow().len() && !self.is_dead(id)
    }

    pub(crate) fn is_dead(&self, id: u32) -> bool {
        self.dead.borrow().contains(id)
    }

    /// The owner of this list went away: empty it and mark it dead.
    pub(crate) fn kill(&self, id: u32) {
        self.kill_with(id, true)
    }

    /// Kill a derived list whose entries are not DM references (vis_locs).
    pub(crate) fn kill_without_counts(&self, id: u32) {
        self.kill_with(id, false)
    }

    fn kill_with(&self, id: u32, counts: bool) {
        if self.is_dead(id) { return; }
        super::filters::forget_cached_list(id);
        self.assoc_only.borrow_mut().remove(id);
        let alist = self.is_alist(id);
        let mut releases = self.items.borrow_mut().take(id as usize).unwrap_or_default();
        let assoc = self.assoc.borrow_mut().take(id as usize).unwrap_or_default();
        if counts {
            // The release stack is LIFO: native tree values go last-to-first,
            // then vector entries last-to-first. Unreleased siblings still own
            // their references while a child's Del reenters the interpreter.
            if assoc.is_unordered() {
                let mut heap_values: Vec<(AKey, Val)> = Vec::new();
                for (key, value) in assoc.iter() {
                    if matches!(value.tag, 0x28 | 0x29) {
                        heap_values.push((self.key(key), value));
                    }
                }
                if heap_values.len() >= 2 {
                    heap_values.sort_unstable_by_key(|&(k, _)| k);
                }
                for (_, value) in heap_values {
                    releases.push(value);
                }
            } else {
                for (key, value) in assoc.iter() {
                    if alist { super::refcount::record_native_retain(key); }
                    releases.push(value);
                }
            }
        }
        self.dead.borrow_mut().insert(id);
        self.lent_ids.release_reference(if alist { 0x55 } else { 0x0f }, id);
        super::refcount::forget_dead_list(id);
        if counts { super::refcount::queue_list_releases(releases); }
    }

    /// The vector no longer holds exactly the assoc keys; fall back to the
    /// membership scan on the next new assoc key. Also called by the few
    /// callers that still mutate `dmlists` directly.
    pub(crate) fn dirty(&self, id: u32) {
        self.assoc_only.borrow_mut().remove(id);
    }

    /// A new, empty `/list` (or `/alist`) with these items.
    pub(crate) fn create(&self, items: Vec<Val>, alist: bool) -> u32 {
        let assoc_only = !alist && items.is_empty();
        let id = {
            let mut lists = self.items.borrow_mut();
            let id = lists.len() as u32;
            for &item in &items {
                super::refcount::track_list_add(id, item);
            }
            lists.push_counted(items) as u32
        };
        if alist {
            self.alists.borrow_mut().insert(id);
        } else if assoc_only {
            // Empty, and every later join is either an assoc key or marks this
            // list dirty, so the insert path can skip the membership scan.
            self.assoc_only.borrow_mut().insert(id);
        }
        self.lent_ids.new_reference(if alist { 0x55 } else { 0x0f }, id);
        // A freshly created list has zero references until a slot stores it.
        // Queue it so an unreferenced temporary is reclaimed at the next safe
        // point instead of retaining its items forever.
        super::refcount::candidate(Val { tag: 0x28, data: id });
        id
    }

    /// A list owned by an engine store rather than a DM slot.
    #[cfg(test)]
    pub(crate) fn create_pinned(&self, items: Vec<Val>, alist: bool) -> u32 {
        let id = self.create(items, alist);
        super::refcount::pin_list(id);
        id
    }

    /// The items `for (x in L)` visits: the vector, or an alist's keys in tree order.
    pub(crate) fn items(&self, id: u32) -> Vec<Val> {
        if self.is_alist(id) {
            return self.assoc.borrow().get(id as usize)
                .map(|a| a.iter().map(|(key, _)| key).collect())
                .unwrap_or_default();
        }
        self.items.borrow().get(id as usize).cloned().unwrap_or_default()
    }

    pub(crate) fn len(&self, id: u32) -> usize {
        if self.is_alist(id) {
            return self.assoc.borrow().get(id as usize).map_or(0, Assoc::len);
        }
        self.items.borrow().get(id as usize).map_or(0, Vec::len)
    }

    /// `L[key]` for a non-positional key.
    #[inline]
    pub(crate) fn get(&self, id: u32, key: Val) -> Option<Val> {
        let akey = self.key_for(self.is_alist(id), key);
        self.assoc.borrow().get(id as usize)?.get(akey)
    }

    /// `L[key] = value` for a non-positional key. On a `/list` the key joins the vector
    /// when no copy of it is there.
    pub(crate) fn set(&self, id: u32, key: Val, value: Val) {
        let is_alist = self.is_alist(id);
        let akey = self.key_for(is_alist, key);
        let (old_value, new_assoc_len) =
            self.assoc.borrow_mut().set_replace(id as usize, akey, key, value, is_alist);
        let assoc_has_key = old_value.is_some();
        if !is_alist && !assoc_has_key {
            let pure = self.assoc_only.borrow().contains(id);
            let mut lists = self.items.borrow_mut();
            let absent = pure && lists.get(id as usize).is_some_and(|items| items.len() + 1 == new_assoc_len);
            if lists.append_assoc_key(id as usize, key, absent) {
                super::refcount::track_list_add(id, key);
            }
        }
        if !assoc_has_key && is_alist {
            super::refcount::track_add(key);
        }
        super::refcount::track_replace(old_value, Some(value));
    }

    /// `L[key]`: a number indexes a `/list`'s vector (one-based); anything else, and
    /// every key of an alist, looks up the tree. Bounds are the caller's to check.
    pub(crate) fn index_get(&self, id: u32, key: Val) -> Val {
        if key.tag == 0x2A && !self.is_alist(id) {
            let index = key.as_f32() as i64;
            return (index >= 1).then(|| self.items.borrow().get(id as usize)?.get(index as usize - 1).copied())
                .flatten()
                .unwrap_or_else(Val::null);
        }
        self.get(id, key).unwrap_or_else(Val::null)
    }

    /// `L[key] = value`, the write side of `index_get`. A positional write past the end
    /// grows the vector (callers that must raise dd.exe's bounds error check first).
    pub(crate) fn index_set(&self, id: u32, key: Val, value: Val) {
        if key.tag == 0x2A && !self.is_alist(id) {
            let index = key.as_f32() as i64;
            if index < 1 {
                return;
            }
            let i = index as usize - 1;
            if let Some(items) = self.items.borrow_mut().get_mut_counted(id as usize)
                && i >= items.len()
            {
                items.resize(i + 1, Val::null());
            }
            self.set_at(id, i, value);
            return;
        }
        self.set(id, key, value);
    }

    /// Whether `x in L` holds: a vector item, or an alist key.
    pub(crate) fn contains(&self, id: u32, x: Val) -> bool {
        if self.is_alist(id) {
            let akey = self.key(x);
            return self.assoc.borrow().get(id as usize).is_some_and(|a| a.contains(akey));
        }
        self.items.borrow().get(id as usize).is_some_and(|items| items.iter().any(|item| val_eq(item, &x)))
    }

    /// Drop the values of items that just left a `/list`'s vector (any copy leaving
    /// drops the shared value, as in dd.exe).
    pub(crate) fn forget(&self, id: u32, removed: &[Val]) {
        if removed.is_empty() {
            return;
        }
        let is_alist = self.is_alist(id);
        let keys: Vec<AKey> = removed.iter().map(|&v| self.key_for(is_alist, v)).collect();
        let mut assoc = self.assoc.borrow_mut();
        for key in keys {
            if let Some(value) = assoc.remove_key(id as usize, key) {
                super::refcount::track_remove(value);
            }
        }
    }

    /// Remove an alist key with its value.
    pub(crate) fn remove_key(&self, id: u32, key: Val) -> bool {
        self.dirty(id);
        let akey = self.key_for(self.is_alist(id), key);
        let removed = self.assoc.borrow_mut().remove_key(id as usize, akey);
        if let Some(value) = removed {
            super::refcount::track_remove(key);
            super::refcount::track_remove(value);
            true
        } else {
            false
        }
    }

    /// Store an association without adding its key to the vector. Filter lists use
    /// this for `filters["name"]`: the name addresses an entry but is not an item,
    /// so `length()` and `for()` still see only filters.
    pub(crate) fn set_assoc(&self, id: u32, key: Val, value: Val) {
        self.dirty(id);
        let is_alist = self.is_alist(id);
        let akey = self.key_for(is_alist, key);
        let (old_value, _) = self.assoc.borrow_mut().set_replace(id as usize, akey, key, value, is_alist);
        if old_value.is_none() && is_alist {
            super::refcount::track_add(key);
        }
        super::refcount::track_replace(old_value, Some(value));
    }

    /// Drop every text-keyed association from a list's tree. Used when rebuilding
    /// a filter list's name index.
    pub(crate) fn remove_text_keys(&self, id: u32) {
        self.dirty(id);
        let keys: Vec<Val> = self
            .assoc
            .borrow()
            .get(id as usize)
            .map(|a| a.iter().filter(|(k, _)| matches!(k.tag, 0x06 | 0x0d)).map(|(k, _)| k).collect())
            .unwrap_or_default();
        for key in keys {
            self.remove_key(id, key);
        }
    }

    /// Replace a `/list`'s vector wholesale, dropping the values of items that are no
    /// longer present at all.
    pub(crate) fn replace_items(&self, id: u32, items: Vec<Val>) {
        self.dirty(id);
        let gone: Vec<Val> = {
            let lists = self.items.borrow();
            let old = lists.get(id as usize).map(Vec::as_slice).unwrap_or(&[]);
            for &item in old {
                super::refcount::track_remove(item);
            }
            for &item in &items {
                super::refcount::track_list_add(id, item);
            }
            lists.get(id as usize).map(|old| disappeared_keys(old, &items)).unwrap_or_default()
        };
        if let Some(slot) = self.items.borrow_mut().get_mut_counted(id as usize) {
            *slot = items;
        }
        self.forget(id, &gone);
    }

    /// `L[i] = value` with a positional `i` (zero-based, in range).
    pub(crate) fn set_at(&self, id: u32, index: usize, value: Val) {
        self.dirty(id);
        let old = {
            let mut lists = self.items.borrow_mut();
            let Some(items) = lists.get_mut_counted(id as usize) else { return };
            if index >= items.len() {
                return;
            }
            std::mem::replace(&mut items[index], value)
        };
        if !val_eq(&old, &value) {
            super::refcount::track_remove(old);
            super::refcount::track_list_add(id, value);
            self.forget(id, &[old]);
        }
    }

    /// Remove the vector items in `range` (zero-based) and their values.
    pub(crate) fn cut(&self, id: u32, range: std::ops::Range<usize>) {
        self.dirty(id);
        if self.assoc.borrow().get(id as usize).is_none_or(Assoc::is_empty) {
            self.items.borrow_mut().cut_counted(id as usize, range, super::refcount::track_remove);
            return;
        }
        let mut removed = Vec::new();
        self.items.borrow_mut().cut_counted(id as usize, range, |value| {
            super::refcount::track_remove(value);
            removed.push(value);
        });
        self.forget(id, &removed);
    }

    /// Batch the ordinary-list last-occurrence removals without repeated shifts.
    pub(crate) fn subtract_items(&self, id: u32, rhs: &[Val]) {
        self.dirty(id);
        let mut remaining = HashMap::<(u8, u32), usize>::with_capacity(rhs.len());
        for &value in rhs {
            if let Some(key) = equality_key(value) {
                *remaining.entry(key).or_default() += 1;
            }
        }
        let mut removed = Vec::new();
        {
            let mut lists = self.items.borrow_mut();
            let Some(items) = lists.get_mut_counted(id as usize) else { return };
            let mut keep = vec![true; items.len()];
            for (index, &value) in items.iter().enumerate().rev() {
                if let Some(count) = equality_key(value).and_then(|key| remaining.get_mut(&key))
                    && *count != 0
                {
                    *count -= 1;
                    keep[index] = false;
                    removed.push(value);
                }
            }
            let mut index = 0;
            items.retain(|_| {
                let retain = keep[index];
                index += 1;
                retain
            });
        }
        for &value in &removed {
            super::refcount::track_remove(value);
        }
        self.forget(id, &removed);
    }

    /// Empty a `/list` or `/alist`, items and values alike (`L.len = 0`).
    pub(crate) fn clear(&self, id: u32) {
        self.dirty(id);
        if let Some(items) = self.items.borrow_mut().take(id as usize) {
            for &item in &items {
                super::refcount::track_remove(item);
            }
        }
        if let Some(assoc) = self.assoc.borrow_mut().take(id as usize) {
            for (key, value) in assoc.iter() {
                if self.is_alist(id) { super::refcount::track_remove(key); }
                super::refcount::track_remove(value);
            }
        }
    }

    /// `L.len = n` on a `/list`.
    pub(crate) fn resize(&self, id: u32, len: usize) {
        self.dirty(id);
        let current = self.items.borrow().get(id as usize).map_or(0, Vec::len);
        if len < current {
            self.cut(id, len..current);
        } else if let Some(items) = self.items.borrow_mut().get_mut_counted(id as usize) {
            items.resize(len, Val::null());
        }
    }

    /// The value of each item of `src` that has one, as `(key, value)` pairs.
    pub(crate) fn values_of(&self, src: u32) -> Vec<(Val, Val)> {
        self.assoc.borrow().get(src as usize).map(|a| a.iter().collect()).unwrap_or_default()
    }

    /// Append items to a `/list`, giving each the value it had in `values`.
    pub(crate) fn append(&self, id: u32, items: &[Val], values: &[(Val, Val)]) {
        self.dirty(id);
        if let Some(list) = self.items.borrow_mut().get_mut_counted(id as usize) {
            for &item in items {
                super::refcount::track_list_add(id, item);
            }
            list.extend_from_slice(items);
        }
        if values.is_empty() {
            return;
        }
        let is_alist = self.is_alist(id);
        let present = (items.len() >= 16 && values.len() >= 16).then(|| {
            items.iter().copied().filter_map(equality_key).collect::<HashSet<_>>()
        });
        let mut assoc = self.assoc.borrow_mut();
        for &(key, value) in values {
            let matched = match &present {
                Some(set) => equality_key(key).is_some_and(|k| set.contains(&k)),
                None => items.iter().any(|item| val_eq(item, &key)),
            };
            if matched {
                let akey = self.key_for(is_alist, key);
                let (old, _) = assoc.set_replace(id as usize, akey, key, value, is_alist);
                if old.is_none() && is_alist {
                    super::refcount::track_list_add(id, key);
                }
                super::refcount::track_replace(old, Some(value));
            }
        }
    }

    /// Merge into an alist (`AL += x`, `AL |= x`, `AL.Add(x)`): a list source adds its
    /// keys, anything else is one key. A missing key gets the source's value, or null.
    /// An existing key keeps its value, unless `overwrite_plain` is set and the source is
    /// a plain list that gives the key a value (`+=` and `Add`, not `|=`).
    pub(crate) fn alist_merge(&self, id: u32, src: Val, overwrite_plain: bool) {
        let (keys, src_alist) = if src.tag == 0x28 {
            (self.items(src.data), self.is_alist(src.data))
        } else {
            (vec![src], true)
        };
        for key in keys {
            let value = if src.tag == 0x28 { self.get(src.data, key) } else { None };
            if !self.contains(id, key) {
                self.set(id, key, value.unwrap_or_else(Val::null));
            } else if overwrite_plain && !src_alist && let Some(value) = value {
                self.set(id, key, value);
            }
        }
    }

    /// A copy of the items in `range` (zero-based) with their values. Copying a whole
    /// alist keeps it an alist.
    pub(crate) fn copy(&self, id: u32, range: Option<std::ops::Range<usize>>) -> u32 {
        let alist = self.is_alist(id);
        let (items, whole): (Vec<Val>, bool) = {
            let lists = self.items.borrow();
            let all = lists.get(id as usize).map_or(&[][..], Vec::as_slice);
            match &range {
                Some(r) => {
                    let start = r.start.min(all.len());
                    let end = r.end.min(all.len());
                    (all[start..end].to_vec(), start == 0 && end == all.len())
                }
                None => (all.to_vec(), true),
            }
        };
        if alist {
            let nid = self.create(Vec::new(), true);
            let tree = self.assoc.borrow().get(id as usize).cloned().unwrap_or_default();
            for (key, value) in tree.iter() {
                super::refcount::track_add(key);
                super::refcount::track_add(value);
            }
            self.assoc.borrow_mut().insert_absent(nid as usize, tree);
            return nid;
        }
        // Whole-list fast path: clone vector + assoc tree directly in O(N)
        // instead of going through `values_of` + `append`, and preserve
        // `assoc_only` so copies of pure associative maps keep O(log N) inserts.
        let src_pure = whole && self.assoc_only.borrow().contains(id);
        let src_assoc_empty = self.assoc.borrow().get(id as usize).is_none_or(Assoc::is_empty);
        if src_assoc_empty {
            return self.create(items, false);
        }
        if src_pure {
            let nid = self.create(items, false);
            let tree = self.assoc.borrow().get(id as usize).cloned().unwrap_or_default();
            for (_, value) in tree.iter() {
                super::refcount::track_add(value);
            }
            self.assoc.borrow_mut().insert_absent(nid as usize, tree);
            self.assoc_only.borrow_mut().insert(nid);
            return nid;
        }
        let values = self.values_of(id);
        let nid = self.create(Vec::new(), false);
        self.append(nid, &items, &values);
        nid
    }
    /// Register every stored list value in the counter table.
    pub(crate) fn track_all(&self) {
        for (id, items) in self.items.borrow().iter_entries() {
            let id = id as u32;
            for &item in items {
                super::refcount::track_list_add(id, item);
            }
        }
        for (id, assoc) in self.assoc.borrow().iter() {
            for (key, value) in assoc.iter() {
                super::refcount::remember_list_value(id as u32, key);
                super::refcount::remember_list_value(id as u32, value);
                if self.is_alist(id as u32) { super::refcount::track_add(key); }
                super::refcount::track_add(value);
            }
        }
        self.items.borrow_mut().clear_unindexed();
    }
}

impl Frame {
    pub(crate) fn lists(&self) -> Lists<'_> {
        Lists {
            items: &self.dmlists,
            assoc: &self.assoc,
            alists: &self.alist_ids,
            dead: &self.world.dead_lists,
            assoc_only: &self.world.assoc_only,
            lent_ids: &self.world.lent_ids,
            objects: &self.objects,
            grid: &self.world.grid,
            class_tags: &self.class_tags,
        }
    }
}

impl Vm<'_> {
    pub(crate) fn lists(&self) -> Lists<'_> {
        Lists {
            items: &self.dmlists,
            assoc: &self.assoc,
            alists: &self.alist_ids,
            dead: &self.world.dead_lists,
            assoc_only: &self.world.assoc_only,
            lent_ids: &self.world.lent_ids,
            objects: &self.objects,
            grid: &self.world.grid,
            class_tags: &self.class_tags_rc,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_membership_matches_value_equality_for_mixed_keys() {
        let pool = [Val::null(), Val { tag: 0, data: 17 },
            Val::num(0.0), Val::num(-0.0), Val::num(1.0),
            Val::num(f32::NAN), Val::num(f32::from_bits(0x7fc00001)),
            Val { tag: 0x29, data: 1 }, Val { tag: 0x29, data: 2 },
            Val { tag: 0x06, data: 1 }, Val { tag: 0x28, data: 1 }];
        for length in [0, 1, 63, 64, 128] {
            let old: Vec<_> = pool.into_iter().cycle().take(length).collect();
            for offset in 0..pool.len() {
                let new: Vec<_> = pool[offset..].iter().copied().cycle().take(length).collect();
                let expected: Vec<_> = old.iter().filter(|value|
                    !new.iter().any(|item| val_eq(item, value))).copied().collect();
                let actual = disappeared_keys(&old, &new);
                assert_eq!(actual.iter().map(|v| (v.tag, v.data)).collect::<Vec<_>>(),
                    expected.iter().map(|v| (v.tag, v.data)).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn stored_association_keys_survive_value_replacement_in_every_storage_shape() {
        let stored = AKey { rank: object_rank(Some(0x09)), ord: 7 };
        let fallback = AKey { rank: object_rank(None), ord: 7 };
        assert_ne!(stored, fallback);
        for ordered in [false, true] {
            for size in [1, 2, 4] {
                let mut assoc = Assoc::default();
                assoc.set_replace(stored, Val::object(7), Val::object(8), ordered);
                for i in 1..size {
                    assoc.set_replace(AKey::numeric_for_test(i), Val::num(i as f32), Val::num(i as f32), ordered);
                }
                assert_eq!(assoc.replace_value(stored, Val::null()), Some(Val::object(8)));
                assert_eq!(assoc.get(stored), Some(Val::null()));
                assert_eq!(assoc.replace_value(fallback, Val::null()), None);
                assert_eq!(assoc.len(), size as usize);
                assert_eq!(assoc.snapshot_with_keys().iter().filter(|(k, _, _)| *k == stored).count(), 1);
                assert_eq!(assoc.remove(stored), Some(Val::null()));
                assert_eq!(assoc.len(), size as usize - 1);
            }
        }
    }

    #[test]
    fn numbers_order_by_value() {
        let order: Vec<u64> = [-3.5f32, -1.0, -0.0, 0.0, 0.5, 2.0, 10.0].iter().map(|&x| number_ord(x)).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]), "{order:?}");
        assert_eq!(number_ord(-0.0), number_ord(0.0));
    }
}
