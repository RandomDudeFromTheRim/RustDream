//! Packed storage for live `ObjSlot` rows behind stable monotonic object IDs.
//!
//! Public and internal VM object IDs never move or get reused; instead, live
//! rows above the boot prefix are packed into recyclable 256-slot blocks
//! indexed by sparse 128-entry pages (`SparseIds`), with a 128-slot rolling
//! nursery (`recent`) so short-lived objects allocate and die without touching
//! the sparse page index or packed blocks.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::id_pages::SparseIds;
use super::state::{DELETED_CLASS, Fields, ObjSlot, Val};

/// Boot prefix kept directly addressable with zero indirection.
const DIRECT_LIMIT: usize = 1 << 18; // 262,144
/// Rolling nursery size for newly issued IDs above `DIRECT_LIMIT`.
const RECENT_PAGE: usize = 128;
/// Packed rows per storage block.
const BLOCK_ROWS: usize = 256;

/// Run-length encoded creation sequence numbers so retired tombstones keep
/// their original `created` serial without retaining an `ObjSlot`.
#[derive(Default)]
struct CreationOrder {
    /// Sorted `(start_id, first_serial)` runs where `serial(id) = first_serial + (id - start_id)`.
    runs: Vec<(u32, u32)>,
    /// Overwritten serials from in-place turf replacements (`new /turf(old)`).
    replacements: HashMap<u32, u32>,
}

impl CreationOrder {
    fn record_push(&mut self, id: u32, created: u32) {
        if let Some(&(start, first)) = self.runs.last()
            && id.checked_sub(start) == created.checked_sub(first)
        {
            return;
        }
        self.runs.push((id, created));
    }

    fn record_replace(&mut self, id: u32, created: u32) {
        self.replacements.insert(id, created);
    }

    fn serial(&self, id: u32) -> Option<u32> {
        if let Some(&created) = self.replacements.get(&id) {
            return Some(created);
        }
        let idx = self.runs.partition_point(|&(start, _)| start <= id).checked_sub(1)?;
        let (start, first) = self.runs[idx];
        Some(first.wrapping_add(id - start))
    }

    fn bytes(&self) -> usize {
        self.runs.capacity() * size_of::<(u32, u32)>()
            + self.replacements.capacity() * (size_of::<u32>() * 2 + 1)
    }
}

struct AtomCount {
    tags: Rc<Vec<u8>>,
    len: usize,
}

impl AtomCount {
    fn includes(&self, class: u32) -> usize {
        usize::from(matches!(self.tags.get(class as usize), Some(0x08..=0x0b)))
    }
}

/// Stable-handle object table: `get(id)` returns `Some` only for live rows
/// (`class_id != DELETED_CLASS`), while `allocated_class(id)` and
/// `allocated_created_seq(id)` distinguish retired IDs from never-issued IDs.
pub(crate) struct ObjectArena {
    atoms: OnceCell<AtomCount>,
    value_pages: std::cell::RefCell<super::value_pages::ValuePages>,
    direct: Vec<Option<ObjSlot>>,
    recent_base: usize,
    recent: Vec<Option<ObjSlot>>,
    rows: SparseIds,
    blocks: Vec<Vec<ObjSlot>>,
    spare_block: Option<Vec<ObjSlot>>,
    issued: usize,
    live: usize,
    creation: CreationOrder,
}

impl Default for ObjectArena {
    fn default() -> Self {
        Self {
            atoms: OnceCell::new(),
            value_pages: Default::default(),
            direct: Vec::new(),
            recent_base: DIRECT_LIMIT,
            recent: Vec::new(),
            rows: SparseIds::default(),
            blocks: Vec::new(),
            spare_block: None,
            issued: 0,
            live: 0,
            creation: CreationOrder::default(),
        }
    }
}

impl ObjectArena {
    /// The immutable class table becomes available after initial arena construction.
    pub(crate) fn atom_count(&self, tags: &Rc<Vec<u8>>) -> usize {
        let count = self.atoms.get_or_init(|| {
            let mut count = AtomCount { tags: Rc::clone(tags), len: 0 };
            count.len = self.entries().map(|(_, slot)| count.includes(slot.class_id)).sum();
            count
        });
        debug_assert!(Rc::ptr_eq(tags, &count.tags));
        count.len
    }

    pub(crate) fn prepare_value_pages(&self, statics: u32, deadline: Option<std::time::Instant>) -> bool {
        let mut pages = self.value_pages.borrow_mut();
        pages.initialize(statics, || self.entries().map(|(id, _)| id).collect());
        pages.warm(deadline, |id, visit| {
            if let Some(slot) = self.get(id).filter(|s| s.class_id != DELETED_CLASS) {
                for (field, value) in slot.fields.entries() {
                    visit(Val { tag: 0x06, data: field }); visit(value);
                }
            }
        })
    }

    pub(crate) fn value_pages_ready(&self) -> bool { self.value_pages.borrow().ready() }
    pub(crate) fn visit_value_pages(&self, visit: impl FnMut(Val)) { self.value_pages.borrow().visit(visit); }
    pub(crate) fn value_page_report(&self) -> serde_json::Value { self.value_pages.borrow().report() }

    /// Total object IDs issued (historic high-water mark, matching `Vec::len()`).
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.issued
    }

    #[inline]
    #[allow(dead_code)]
    pub(crate) fn is_empty(&self) -> bool {
        self.issued == 0
    }

    #[inline]
    pub(crate) fn live_count(&self) -> usize {
        self.live
    }

    #[inline]
    pub(crate) fn get(&self, id: usize) -> Option<&ObjSlot> {
        if id < DIRECT_LIMIT {
            return self.direct.get(id)?.as_ref();
        }
        if id >= self.recent_base {
            return self.recent.get(id - self.recent_base)?.as_ref();
        }
        let row = self.rows.get(id)? as usize;
        Some(&self.blocks[row / BLOCK_ROWS][row % BLOCK_ROWS])
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, id: usize) -> Option<&mut ObjSlot> {
        if id < self.issued { self.value_pages.get_mut().touch(id); }
        if id < DIRECT_LIMIT {
            return self.direct.get_mut(id)?.as_mut();
        }
        if id >= self.recent_base {
            return self.recent.get_mut(id - self.recent_base)?.as_mut();
        }
        let row = self.rows.get(id)? as usize;
        Some(&mut self.blocks[row / BLOCK_ROWS][row % BLOCK_ROWS])
    }

    /// Class of an allocated ID: `None` if never issued, `Some(DELETED_CLASS)`
    /// if retired, `Some(class_id)` if live.
    #[inline]
    pub(crate) fn allocated_class(&self, id: u32) -> Option<u32> {
        if (id as usize) >= self.issued {
            return None;
        }
        Some(self.get(id as usize).map_or(DELETED_CLASS, |slot| slot.class_id))
    }

    #[inline]
    pub(crate) fn is_deleted(&self, id: u32) -> bool {
        self.allocated_class(id) == Some(DELETED_CLASS)
    }

    /// Original creation serial of any allocated ID (live or retired).
    #[inline]
    pub(crate) fn allocated_created_seq(&self, id: u32) -> Option<u32> {
        if (id as usize) >= self.issued {
            return None;
        }
        if let Some(slot) = self.get(id as usize) {
            return Some(slot.created);
        }
        self.creation.serial(id)
    }

    /// Issue the next monotonic object ID and store `slot` (or reserve a hole
    /// without physical storage when `slot.class_id == DELETED_CLASS`).
    pub(crate) fn push(&mut self, mut slot: ObjSlot) -> u32 {
        let id = self.issued;
        self.value_pages.get_mut().touch(id);
        self.issued += 1;
        self.creation.record_push(id as u32, slot.created);
        let stored = if slot.class_id == DELETED_CLASS {
            None
        } else {
            slot.fields.set_owner(id as u32);
            self.live += 1;
            if let Some(count) = self.atoms.get_mut() {
                count.len += count.includes(slot.class_id);
            }
            Some(slot)
        };
        if id < DIRECT_LIMIT {
            debug_assert_eq!(self.direct.len(), id);
            self.direct.push(stored);
            return id as u32;
        }
        if self.recent.len() == RECENT_PAGE {
            self.flush_recent();
        }
        debug_assert_eq!(self.recent_base + self.recent.len(), id);
        self.recent.push(stored);
        id as u32
    }

    /// Replace an existing live slot in place (used by `new /turf(old_turf)`).
    pub(crate) fn replace(&mut self, id: u32, mut slot: ObjSlot) {
        debug_assert!((id as usize) < self.issued);
        debug_assert_ne!(slot.class_id, DELETED_CLASS);
        self.creation.record_replace(id, slot.created);
        if self.atoms.get().is_some() {
            let old = self.get(id as usize).map_or(DELETED_CLASS, |s| s.class_id);
            let count = self.atoms.get_mut().unwrap();
            count.len = count.len - count.includes(old) + count.includes(slot.class_id);
        }
        slot.fields.set_owner(id);
        if let Some(existing) = self.get_mut(id as usize) {
            existing.fields.clear();
            *existing = slot;
            return;
        }
        self.insert_into_retired(id as usize, slot, true);
    }

    /// Retire an object row: decrements all field refcounts via `fields.clear()`
    /// and reclaims the physical slot/block/page while keeping its ID monotonic.
    pub(crate) fn remove_row(&mut self, id: u32) -> bool {
        if (id as usize) < self.issued { self.value_pages.get_mut().touch(id as usize); }
        let Some(mut removed) = self.take_physical(id as usize) else {
            return false;
        };
        if removed.class_id != DELETED_CLASS {
            self.live -= 1;
            if let Some(count) = self.atoms.get_mut() {
                count.len -= count.includes(removed.class_id);
            }
        }
        removed.fields.clear();
        true
    }

    /// Temporarily swap an object's `Fields` for read-only wire snapshot
    /// building, mounting a temporary `DELETED_CLASS` slot if the ID was
    /// already retired earlier in the tick.
    /// Returns `None` if `id` was never issued, `Some(Some(saved))` for a live
    /// slot, or `Some(None)` when a temporary retired row was mounted.
    pub(crate) fn swap_temp_fields(&mut self, id: u32, mut fields: Fields) -> Option<Option<Fields>> {
        if (id as usize) >= self.issued {
            return None;
        }
        fields.assign_owner(id);
        if let Some(slot) = self.get_mut(id as usize) {
            let saved = std::mem::replace(&mut slot.fields, fields);
            return Some(Some(saved));
        }
        let created = self.creation.serial(id).unwrap_or(0);
        let temp = ObjSlot {
            class_id: DELETED_CLASS,
            fields,
            created,
        };
        self.insert_into_retired(id as usize, temp, false);
        Some(None)
    }

    /// Undo `swap_temp_fields`, dropping any temporary retired slot without
    /// running `Fields::clear()` (since temporary snapshots are untracked).
    pub(crate) fn restore_temp_fields(&mut self, id: u32, saved: Option<Fields>) {
        self.value_pages.get_mut().touch(id as usize);
        match saved {
            Some(fields) => {
                if let Some(slot) = self.get_mut(id as usize) {
                    slot.fields = fields;
                }
            }
            None => {
                let _ = self.take_physical(id as usize);
            }
        }
    }

    /// Iterate all live slots (`class_id != DELETED_CLASS`) in strictly
    /// ascending logical ID order without scanning retired sparse pages.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (usize, &ObjSlot)> + '_ {
        let direct = self.direct.iter().enumerate().filter_map(|(id, slot)| {
            slot.as_ref().filter(|s| s.class_id != DELETED_CLASS).map(|s| (id, s))
        });
        let sparse = self.rows.iter_ordered().filter_map(|(id, row)| {
            let row = row as usize;
            let slot = &self.blocks[row / BLOCK_ROWS][row % BLOCK_ROWS];
            (slot.class_id != DELETED_CLASS).then_some((id, slot))
        });
        let recent_base = self.recent_base;
        let recent = self.recent.iter().enumerate().filter_map(move |(off, slot)| {
            slot.as_ref()
                .filter(|s| s.class_id != DELETED_CLASS)
                .map(|s| (recent_base + off, s))
        });
        direct.chain(sparse).chain(recent)
    }

    fn alloc_packed_row(&mut self, slot: ObjSlot) -> u32 {
        let needs_block = self.blocks.last().is_none_or(|b| b.len() == BLOCK_ROWS);
        if needs_block {
            let mut block = self
                .spare_block
                .take()
                .unwrap_or_else(|| Vec::with_capacity(BLOCK_ROWS));
            block.clear();
            self.blocks.push(block);
        }
        let block_idx = self.blocks.len() - 1;
        let block = &mut self.blocks[block_idx];
        let in_block = block.len();
        block.push(slot);
        (block_idx * BLOCK_ROWS + in_block) as u32
    }

    fn flush_recent(&mut self) {
        let base = self.recent_base;
        let drained: Vec<Option<ObjSlot>> = std::mem::take(&mut self.recent);
        self.recent_base += drained.len();
        for (offset, maybe_slot) in drained.into_iter().enumerate() {
            if let Some(slot) = maybe_slot {
                let row = self.alloc_packed_row(slot);
                self.rows.set(base + offset, row);
            }
        }
    }

    fn insert_into_retired(&mut self, id: usize, slot: ObjSlot, count_live: bool) {
        if count_live {
            self.live += 1;
        }
        if id < DIRECT_LIMIT {
            self.direct[id] = Some(slot);
            return;
        }
        if id >= self.recent_base {
            self.recent[id - self.recent_base] = Some(slot);
            return;
        }
        let row = self.alloc_packed_row(slot);
        self.rows.set(id, row);
    }

    fn take_physical(&mut self, id: usize) -> Option<ObjSlot> {
        if id < DIRECT_LIMIT {
            return self.direct.get_mut(id)?.take();
        }
        if id >= self.recent_base {
            return self.recent.get_mut(id - self.recent_base)?.take();
        }
        let row = self.rows.take(id)? as usize;
        let last_block_idx = self.blocks.len() - 1;
        let last_row = last_block_idx * BLOCK_ROWS + (self.blocks[last_block_idx].len() - 1);
        let tail = self.blocks[last_block_idx].pop().expect("non-empty tail block");
        if self.blocks[last_block_idx].is_empty() {
            let empty = self.blocks.pop().unwrap();
            if self.spare_block.is_none() {
                self.spare_block = Some(empty);
            }
        }
        if row == last_row {
            return Some(tail);
        }
        let moved_owner = tail.fields.owner() as usize;
        let removed = std::mem::replace(&mut self.blocks[row / BLOCK_ROWS][row % BLOCK_ROWS], tail);
        self.rows.set(moved_owner, row as u32);
        Some(removed)
    }

    pub(crate) fn storage_bytes(&self) -> usize {
        let block_slots: usize = self.blocks.iter().map(Vec::capacity).sum::<usize>()
            + self.spare_block.as_ref().map_or(0, Vec::capacity);
        (self.direct.capacity() + self.recent.capacity()) * size_of::<Option<ObjSlot>>()
            + self.blocks.capacity() * size_of::<Vec<ObjSlot>>()
            + block_slots * size_of::<ObjSlot>()
    }

    pub(crate) fn index_bytes(&self) -> usize {
        self.rows.bytes()
    }

    pub(crate) fn history_bytes(&self) -> usize {
        self.creation.bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::state::Val;

    fn make_slot(class_id: u32, created: u32, marker: f32) -> ObjSlot {
        let mut fields = Fields::default();
        fields.insert(1, Val::num(marker));
        ObjSlot {
            class_id,
            fields,
            created,
        }
    }

    #[test]
    fn atom_count_tracks_logical_owners_across_replacement_and_compaction() {
        let mut arena = ObjectArena::default();
        let tags = Rc::new(vec![0x20, 0x08, 0x09, 0x0a, 0x0b, 0x0c]);
        let check = |arena: &ObjectArena| {
            let expected = arena.entries().filter(|(_, s)| matches!(s.class_id, 1..=4)).count();
            assert_eq!(arena.atom_count(&tags), expected);
        };
        let id = arena.push(make_slot(1, 0, 0.0));
        check(&arena);
        arena.replace(id, make_slot(0, 1, 0.0));
        check(&arena);
        assert!(arena.remove_row(id));
        let saved = arena.swap_temp_fields(id, Fields::default()).unwrap();
        check(&arena);
        arena.restore_temp_fields(id, saved);
        arena.replace(id, make_slot(4, 2, 0.0));
        for i in 1..(DIRECT_LIMIT + RECENT_PAGE * 3) {
            let class = if i < DIRECT_LIMIT { DELETED_CLASS } else { (i % 6) as u32 };
            arena.push(make_slot(class, i as u32 + 2, 0.0));
        }
        check(&arena);
        for i in (DIRECT_LIMIT..arena.len()).step_by(2) {
            assert!(arena.remove_row(i as u32));
            assert!(!arena.remove_row(i as u32));
        }
        check(&arena);
    }

    #[test]
    fn high_water_churn_reclaims_blocks_and_pages_while_preserving_ids_and_order() {
        let mut arena = ObjectArena::default();
        let mut survivors = Vec::new();
        // Push past DIRECT_LIMIT and churn 300k transient objects.
        for i in 0..(DIRECT_LIMIT as u32 + 300_000) {
            let id = arena.push(make_slot(10, i + 1, i as f32));
            assert_eq!(id, i);
            if i % 50_000 == 0 {
                survivors.push(id);
            } else {
                assert!(arena.remove_row(id));
            }
        }
        assert_eq!(arena.len(), DIRECT_LIMIT + 300_000);
        assert_eq!(arena.live_count(), survivors.len());
        // Packed blocks should collapse to at most 1 live block + 1 spare.
        assert!(arena.blocks.len() <= 1, "expected <=1 packed block, got {}", arena.blocks.len());
        assert!(arena.index_bytes() < 64 * 1024, "index_bytes grew: {}", arena.index_bytes());

        let listed: Vec<u32> = arena.entries().map(|(id, slot)| {
            assert_eq!(slot.fields.owner(), id as u32);
            assert_eq!(slot.fields.get(&1), Some(&Val::num(id as f32)));
            id as u32
        }).collect();
        assert_eq!(listed, survivors);

        // Retired IDs report DELETED_CLASS and preserve original creation serials.
        let retired = (DIRECT_LIMIT + 12_345) as u32;
        assert_eq!(arena.allocated_class(retired), Some(DELETED_CLASS));
        assert!(arena.is_deleted(retired));
        assert_eq!(arena.allocated_created_seq(retired), Some(retired + 1));
        assert_eq!(arena.allocated_class(arena.len() as u32), None);
    }

    #[test]
    fn replace_and_temp_fields_preserve_serials_and_tombstone_cleanliness() {
        let mut arena = ObjectArena::default();
        let a = arena.push(make_slot(5, 10, 1.0));
        let b = arena.push(make_slot(6, 11, 2.0));
        arena.replace(a, make_slot(7, 99, 3.0));
        assert_eq!(arena.get(a as usize).unwrap().class_id, 7);
        assert_eq!(arena.allocated_created_seq(a), Some(99));
        assert!(arena.remove_row(a));
        assert_eq!(arena.allocated_created_seq(a), Some(99));
        assert_eq!(arena.allocated_class(a), Some(DELETED_CLASS));

        // Temp swap on retired ID mounts temporarily and detaches cleanly.
        let mut snap = Fields::default();
        snap.insert(2, Val::num(77.0));
        let token = arena.swap_temp_fields(a, snap).expect("retired ID mounts temp");
        assert!(token.is_none());
        assert_eq!(arena.get(a as usize).unwrap().fields.get(&2), Some(&Val::num(77.0)));
        // `entries()` skips temporary DELETED_CLASS mounts.
        assert_eq!(arena.entries().map(|(id, _)| id as u32).collect::<Vec<_>>(), vec![b]);
        arena.restore_temp_fields(a, token);
        assert!(arena.get(a as usize).is_none());
        assert_eq!(arena.live_count(), 1);
    }
}
