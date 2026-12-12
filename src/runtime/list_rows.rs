//! Physical `/list` vector payloads can be recycled while their public DM IDs stay stable.
//! Empty or cleared lists allocate no physical row; live items above the boot prefix
//! live in packed blocks indexed by a paged sparse directory.

use super::{
    id_pages::Pages,
    lists::{FastHashMap, equality_key},
    state::{Val, val_eq},
};
use std::collections::VecDeque;

const DIRECT_LIMIT: usize = 131_072;
const PAGE: usize = 128;
const ROWS_PER_BLOCK: usize = 1024;
const EMPTY: u32 = u32::MAX;
const MIN_MEMBERSHIP_LEN: usize = 64;
const MAX_MEMBERSHIP_LEN: usize = 131_072;
const MEMBERSHIP_ROWS: usize = 4;

struct Membership {
    owner: usize,
    counts: FastHashMap<(u8, u32), usize>,
}

struct DensePage {
    rows: [u32; PAGE],
    used: u16,
}

impl Default for DensePage {
    fn default() -> Self {
        Self {
            rows: [EMPTY; PAGE],
            used: 0,
        }
    }
}

#[derive(Default)]
struct RowIndex {
    pages: Pages<DensePage>,
}

impl RowIndex {
    #[inline]
    fn get(&self, id: usize) -> u32 {
        self.pages
            .get(id / PAGE)
            .map_or(EMPTY, |p| p.rows[id % PAGE])
    }

    fn insert_if_absent(&mut self, id: usize, row: u32) -> u32 {
        let page = self.pages.entry(id / PAGE, DensePage::default);
        let slot = &mut page.rows[id % PAGE];
        if *slot == EMPTY {
            *slot = row;
            page.used += 1;
        }
        *slot
    }

    fn move_row(&mut self, id: usize, row: u32) {
        let page = self
            .pages
            .get_mut(id / PAGE)
            .expect("moved list row has no index page");
        debug_assert_ne!(page.rows[id % PAGE], EMPTY);
        page.rows[id % PAGE] = row;
    }

    fn take(&mut self, id: usize) -> Option<u32> {
        let page_idx = id / PAGE;
        let page = self.pages.get_mut(page_idx)?;
        let row = std::mem::replace(&mut page.rows[id % PAGE], EMPTY);
        if row == EMPTY {
            return None;
        }
        page.used -= 1;
        if page.used == 0 {
            self.pages.remove(page_idx);
        }
        Some(row)
    }

    fn bytes(&self) -> usize {
        self.pages.bytes()
    }
}

struct Block {
    values: Vec<Vec<Val>>,
    owners: Vec<u32>,
}

impl Block {
    fn new() -> Self {
        Self {
            values: Vec::with_capacity(ROWS_PER_BLOCK),
            owners: Vec::with_capacity(ROWS_PER_BLOCK),
        }
    }
}

#[derive(Default)]
pub(crate) struct ListRows {
    value_pages: std::cell::RefCell<super::value_pages::ValuePages>,
    unindexed: std::collections::HashSet<usize>,
    len: usize,
    direct: Vec<Option<Vec<Val>>>,
    direct_used: usize,
    index: RowIndex,
    blocks: Vec<Block>,
    row_count: usize,
    empty: Vec<Val>,
    membership: VecDeque<Membership>,
}

impl ListRows {
    pub(crate) fn prepare_value_pages(&self, statics: u32, deadline: Option<std::time::Instant>) -> bool {
        let mut pages = self.value_pages.borrow_mut();
        pages.initialize(statics, || self.iter_entries().map(|(id, _)| id).collect());
        pages.warm(deadline, |id, visit| {
            if let Some(row) = self.get(id) { row.iter().copied().for_each(visit); }
        })
    }

    pub(crate) fn value_pages_ready(&self) -> bool { self.value_pages.borrow().ready() }
    pub(crate) fn visit_value_pages(&self, visit: impl FnMut(Val)) { self.value_pages.borrow().visit(visit); }
    pub(crate) fn value_page_report(&self) -> serde_json::Value { self.value_pages.borrow().report() }

    pub(crate) fn clear_unindexed(&mut self) { self.unindexed.clear(); }

    pub(crate) fn unindexed_values(&mut self) -> Vec<(u32, Val)> {
        let ids = std::mem::take(&mut self.unindexed);
        let mut values = Vec::new();
        for id in ids {
            if let Some(row) = self.get(id) {
                values.extend(row.iter().copied().filter(|v| matches!(v.tag, 0x28 | 0x29)).map(|v| (id as u32, v)));
            }
        }
        values
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn push(&mut self, items: Vec<Val>) -> usize {
        if !items.is_empty() { self.unindexed.insert(self.len); }
        self.push_counted(items)
    }

    pub(crate) fn push_counted(&mut self, items: Vec<Val>) -> usize {
        let id = self.len;
        self.value_pages.get_mut().touch(id);
        self.len += 1;
        if items.is_empty() {
            return id;
        }
        if id < DIRECT_LIMIT {
            if id >= self.direct.len() {
                self.direct.resize_with(id + 1, || None);
            }
            self.direct[id] = Some(items);
            self.direct_used += 1;
            return id;
        }
        let owner = u32::try_from(id).expect("list id overflow");
        let row = u32::try_from(self.row_count).expect("physical list row overflow");
        assert_ne!(row, EMPTY, "physical list row overflow");
        let block = self.row_count / ROWS_PER_BLOCK;
        if block == self.blocks.len() {
            self.blocks.push(Block::new());
        }
        self.blocks[block].values.push(items);
        self.blocks[block].owners.push(owner);
        self.row_count += 1;
        let inserted = self.index.insert_if_absent(id, row);
        debug_assert_eq!(inserted, row);
        id
    }

    #[inline]
    pub(crate) fn get(&self, id: usize) -> Option<&Vec<Val>> {
        if id >= self.len {
            return None;
        }
        if id < DIRECT_LIMIT {
            return Some(
                self.direct
                    .get(id)
                    .and_then(Option::as_ref)
                    .unwrap_or(&self.empty),
            );
        }
        let slot = self.index.get(id);
        Some(if slot == EMPTY {
            &self.empty
        } else {
            let row = slot as usize;
            &self.blocks[row / ROWS_PER_BLOCK].values[row % ROWS_PER_BLOCK]
        })
    }

    pub(crate) fn get_mut(&mut self, id: usize) -> Option<&mut Vec<Val>> {
        if id < self.len { self.unindexed.insert(id); }
        self.get_mut_counted(id)
    }

    pub(crate) fn get_mut_counted(&mut self, id: usize) -> Option<&mut Vec<Val>> {
        self.invalidate_membership(id);
        self.write_row(id)
    }

    fn invalidate_membership(&mut self, id: usize) {
        self.membership.retain(|entry| entry.owner != id);
    }

    /// An associative insert joins the vector only when the key is absent.
    /// Arbitrary writes invalidate the index. Appending and cutting update it
    /// in place so repeated mixed-map edits do not rebuild it on every insert.
    pub(crate) fn append_assoc_key(&mut self, id: usize, key: Val, known_absent: bool) -> bool {
        let Some(items) = self.get(id) else { return false };
        let len = items.len();
        let normalized = equality_key(key);
        let index = if (MIN_MEMBERSHIP_LEN..MAX_MEMBERSHIP_LEN).contains(&len)
            && normalized.is_some()
            && !known_absent
        {
            if let Some(index) = self.membership.iter().position(|entry| entry.owner == id) {
                Some(index)
            } else {
                let mut counts = FastHashMap::with_capacity_and_hasher(len, Default::default());
                for item in items.iter().copied().filter_map(equality_key) {
                    *counts.entry(item).or_default() += 1;
                }
                if self.membership.len() == MEMBERSHIP_ROWS {
                    self.membership.pop_front();
                }
                self.membership.push_back(Membership { owner: id, counts });
                Some(self.membership.len() - 1)
            }
        } else {
            None
        };
        let present = if known_absent {
            false
        } else if let Some(index) = index {
            self.membership[index].counts.contains_key(&normalized.unwrap())
        } else {
            self.get(id).unwrap().iter().any(|item| val_eq(item, &key))
        };
        if present {
            return false;
        }
        self.write_row(id).unwrap().push(key);
        if len + 1 >= MAX_MEMBERSHIP_LEN {
            self.invalidate_membership(id);
        } else if let Some(normalized) = normalized
            && let Some(entry) = self.membership.iter_mut().find(|entry| entry.owner == id)
        {
            *entry.counts.entry(normalized).or_default() += 1;
        }
        true
    }

    pub(crate) fn cut_counted(&mut self, id: usize, range: std::ops::Range<usize>, mut remove: impl FnMut(Val)) {
        let mut cached = self.membership.iter().position(|entry| entry.owner == id)
            .and_then(|index| self.membership.remove(index));
        if let Some(items) = self.write_row(id) {
            let range = range.start.min(items.len())..range.end.min(items.len());
            for value in items.drain(range) {
                if let Some(key) = equality_key(value)
                    && let Some(entry) = &mut cached
                    && let std::collections::hash_map::Entry::Occupied(mut count) = entry.counts.entry(key)
                {
                    *count.get_mut() -= 1;
                    if *count.get() == 0 { count.remove(); }
                }
                remove(value);
            }
            if items.len() >= MIN_MEMBERSHIP_LEN
                && let Some(entry) = cached
            {
                self.membership.push_back(entry);
            }
        }
    }

    fn write_row(&mut self, id: usize) -> Option<&mut Vec<Val>> {
        if id < self.len { self.value_pages.get_mut().touch(id); }
        if id >= self.len {
            return None;
        }
        if id < DIRECT_LIMIT {
            if id >= self.direct.len() {
                self.direct.resize_with(id + 1, || None);
            }
            if self.direct[id].is_none() {
                self.direct_used += 1;
                self.direct[id] = Some(Vec::new());
            }
            return self.direct[id].as_mut();
        }
        let new = u32::try_from(self.row_count).expect("physical list row overflow");
        let row = self.index.insert_if_absent(id, new) as usize;
        if row == self.row_count {
            assert_ne!(new, EMPTY, "physical list row overflow");
            let owner = u32::try_from(id).expect("list id overflow");
            let block = row / ROWS_PER_BLOCK;
            if block == self.blocks.len() {
                self.blocks.push(Block::new());
            }
            self.blocks[block].values.push(Vec::new());
            self.blocks[block].owners.push(owner);
            self.row_count += 1;
        }
        Some(&mut self.blocks[row / ROWS_PER_BLOCK].values[row % ROWS_PER_BLOCK])
    }

    pub(crate) fn take(&mut self, id: usize) -> Option<Vec<Val>> {
        self.invalidate_membership(id);
        if id < self.len { self.value_pages.get_mut().touch(id); }
        self.unindexed.remove(&id);
        if id >= self.len {
            return None;
        }
        if id < DIRECT_LIMIT {
            let taken = self.direct.get_mut(id)?.take()?;
            self.direct_used -= 1;
            return Some(taken);
        }
        let row = self.index.take(id)? as usize;
        self.row_count -= 1;
        let last = self.row_count;
        let block = &mut self.blocks[last / ROWS_PER_BLOCK];
        let owner = block.owners.pop().expect("missing physical list owner") as usize;
        let tail = block.values.pop().expect("missing physical list tail");
        let removed = if row == last {
            tail
        } else {
            let dest = &mut self.blocks[row / ROWS_PER_BLOCK];
            dest.owners[row % ROWS_PER_BLOCK] = owner as u32;
            self.index.move_row(owner, row as u32);
            std::mem::replace(&mut dest.values[row % ROWS_PER_BLOCK], tail)
        };
        // Keep at most one spare block to prevent churn at a block boundary.
        let used = self.row_count.div_ceil(ROWS_PER_BLOCK);
        if self.blocks.len() > used + 1 {
            self.blocks.pop();
        }
        if self.blocks.capacity() > 64 && self.blocks.len() <= self.blocks.capacity() / 4 {
            self.blocks
                .shrink_to(self.blocks.len().saturating_mul(2).max(64));
        }
        Some(removed)
    }

    #[inline]
    pub(crate) fn live_rows(&self) -> usize {
        self.direct_used + self.row_count
    }

    pub(crate) fn iter_allocated(&self) -> impl Iterator<Item = &Vec<Val>> {
        self.direct
            .iter()
            .flatten()
            .chain(self.blocks.iter().flat_map(|b| b.values.iter()))
    }

    pub(crate) fn iter_entries(&self) -> impl Iterator<Item = (usize, &Vec<Val>)> {
        let direct = self
            .direct
            .iter()
            .enumerate()
            .filter_map(|(id, slot)| slot.as_ref().map(|items| (id, items)));
        let blocks = self.blocks.iter().flat_map(|b| {
            b.owners
                .iter()
                .zip(b.values.iter())
                .map(|(&id, items)| (id as usize, items))
        });
        direct.chain(blocks)
    }

    pub(crate) fn header_bytes(&self) -> usize {
        self.direct.capacity() * size_of::<Option<Vec<Val>>>()
            + self.index.bytes()
            + self.blocks.capacity() * size_of::<Block>()
            + self
                .blocks
                .iter()
                .map(|b| {
                    b.values.capacity() * size_of::<Vec<Val>>()
                        + b.owners.capacity() * size_of::<u32>()
                })
                .sum::<usize>()
    }

    pub(crate) fn storage_bytes(&self) -> usize {
        self.header_bytes()
            + self.membership.iter().map(|entry| {
                entry.counts.capacity() * (size_of::<((u8, u32), usize)>() + 1)
            }).sum::<usize>()
            + self
                .iter_allocated()
                .map(|v| v.capacity() * size_of::<Val>())
                .sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn membership_survives_cut_and_rebuilds_after_untracked_write() {
        let mut rows = ListRows::default();
        let mut items = vec![Val::num(0.0), Val::num(-0.0)];
        items.extend((0..MIN_MEMBERSHIP_LEN).map(|i| Val::num(i as f32 + 1.0)));
        let id = rows.push_counted(items);
        assert!(!rows.append_assoc_key(id, Val::num(-0.0), false));
        rows.cut_counted(id, 0..1, |_| {});
        assert!(!rows.append_assoc_key(id, Val::num(0.0), false));
        rows.cut_counted(id, 0..1, |_| {});
        assert!(rows.append_assoc_key(id, Val::num(0.0), false));
        rows.get_mut(id).unwrap().pop();
        assert!(rows.append_assoc_key(id, Val::num(-0.0), false));
        rows.take(id).unwrap();
        assert!(rows.membership.is_empty());
    }

    #[test]
    fn direct_and_sparse_operations_match_dense_model() {
        let mut rows = ListRows::default();
        let mut model = BTreeMap::<usize, Vec<Val>>::new();
        let mut state = 0x51a9_4c23u32;
        for step in 0..30_000u32 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match (state >> 28) % 6 {
                0 => {
                    // Push directly into the sparse region periodically by jumping len via empty lists.
                    if rows.len() < DIRECT_LIMIT && (step % 900 == 0) {
                        while rows.len() < DIRECT_LIMIT {
                            let id = rows.push(Vec::new());
                            model.insert(id, Vec::new());
                        }
                    }
                    let id = rows.push(Vec::new());
                    model.insert(id, Vec::new());
                    assert_eq!(rows.get(id).map(Vec::as_slice), Some(&[][..]));
                }
                1 | 2 => {
                    let items = vec![Val::num(step as f32), Val::num((step ^ 7) as f32)];
                    let id = rows.push(items.clone());
                    model.insert(id, items);
                    assert_eq!(rows.get(id), model.get(&id));
                }
                3 => {
                    if !model.is_empty() {
                        let id = (state as usize) % rows.len();
                        let val = Val::num(step as f32);
                        rows.get_mut(id).unwrap().push(val);
                        model.get_mut(&id).unwrap().push(val);
                        assert_eq!(rows.get(id), model.get(&id));
                    }
                }
                4 => {
                    if !model.is_empty() {
                        let id = (state as usize) % rows.len();
                        let taken = rows.take(id).unwrap_or_default();
                        let expected = std::mem::take(model.get_mut(&id).unwrap());
                        assert_eq!(taken, expected);
                        assert_eq!(rows.get(id), Some(&Vec::new()));
                    }
                }
                _ => {
                    if !model.is_empty() {
                        let id = (state as usize) % rows.len();
                        assert_eq!(rows.get(id), model.get(&id));
                    }
                    assert!(rows.get(rows.len()).is_none());
                    assert!(rows.get_mut(rows.len()).is_none());
                    assert!(rows.take(rows.len()).is_none());
                }
            }
        }
        assert_eq!(rows.len(), model.len());
        for (id, expected) in &model {
            assert_eq!(rows.get(*id), Some(expected));
        }
        let entries: BTreeMap<_, _> = rows.iter_entries().map(|(id, v)| (id, v.clone())).collect();
        for (id, v) in &entries {
            assert!(!v.is_empty() || model.contains_key(id));
            assert_eq!(model.get(id), Some(v));
        }
        for (id, expected) in &model {
            if !expected.is_empty() {
                assert_eq!(entries.get(id), Some(expected));
            }
        }
    }

    #[test]
    fn high_water_churn_reclaims_blocks_and_pages_while_preserving_ids() {
        let mut rows = ListRows::default();
        for id in 0..20_000 {
            let pushed = rows.push(vec![Val::num(id as f32)]);
            assert_eq!(pushed, id);
        }
        while rows.len() < DIRECT_LIMIT {
            rows.push(Vec::new());
        }
        let first_sparse = rows.len();
        for n in 0..500_000usize {
            let id = rows.push(vec![Val::num(n as f32)]);
            assert_eq!(id, first_sparse + n);
        }
        for id in 1..19_999 {
            assert!(rows.take(id).is_some());
        }
        for id in first_sparse..(first_sparse + 499_999) {
            assert!(rows.take(id).is_some());
        }
        let bytes = rows.header_bytes();
        assert_eq!(rows.live_rows(), 3);
        assert!(
            bytes < 1024 * 1024,
            "retained list header bytes too high: {bytes}"
        );
        assert_eq!(rows.get(0), Some(&vec![Val::num(0.0)]));
        assert_eq!(rows.get(19_999), Some(&vec![Val::num(19_999.0)]));
        assert_eq!(
            rows.get(first_sparse + 499_999),
            Some(&vec![Val::num(499_999.0)])
        );
        assert_eq!(rows.get(first_sparse), Some(&Vec::new()));
        assert!(rows.get(first_sparse + 500_000).is_none());
    }

    #[test]
    fn empty_lists_past_direct_limit_consume_zero_physical_rows() {
        let mut rows = ListRows::default();
        while rows.len() < DIRECT_LIMIT + 100_000 {
            rows.push(Vec::new());
        }
        assert_eq!(rows.live_rows(), 0);
        assert_eq!(rows.get(DIRECT_LIMIT + 42), Some(&Vec::new()));
        assert!(rows.get(DIRECT_LIMIT + 100_000).is_none());
        rows.get_mut(DIRECT_LIMIT + 42).unwrap().push(Val::num(7.0));
        assert_eq!(rows.live_rows(), 1);
        assert_eq!(rows.get(DIRECT_LIMIT + 42), Some(&vec![Val::num(7.0)]));
    }
}
