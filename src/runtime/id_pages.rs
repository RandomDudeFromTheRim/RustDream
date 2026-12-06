//! Direct lookup by stable VM handle. Empty pages release their backing and the
//! directory for each vacant group, even when later groups remain in use.

const GROUP: usize = 256;

struct Group<T> {
    entries: [Option<T>; GROUP],
    used: usize,
}

pub(super) struct Directory<T> {
    groups: Vec<Option<Box<Group<T>>>>,
    spare_group: Option<Box<Group<T>>>,
    groups_used: usize,
    pub(super) pages_used: usize,
}

impl<T> Default for Directory<T> {
    fn default() -> Self {
        Self {
            groups: Vec::new(),
            spare_group: None,
            groups_used: 0,
            pages_used: 0,
        }
    }
}

impl<T> Directory<T> {
    #[inline]
    pub(super) fn get(&self, page: usize) -> Option<&T> {
        self.groups.get(page / GROUP)?.as_ref()?.entries[page % GROUP].as_ref()
    }

    #[inline]
    pub(super) fn get_mut(&mut self, page: usize) -> Option<&mut T> {
        self.groups.get_mut(page / GROUP)?.as_mut()?.entries[page % GROUP].as_mut()
    }

    pub(super) fn entry(&mut self, page: usize, init: impl FnOnce() -> T) -> &mut T {
        let index = page / GROUP;
        if self.groups.len() <= index {
            self.groups.resize_with(index + 1, || None);
        }
        let group = self.groups[index].get_or_insert_with(|| {
            self.groups_used += 1;
            self.spare_group.take().unwrap_or_else(|| {
                Box::new(Group {
                    entries: std::array::from_fn(|_| None),
                    used: 0,
                })
            })
        });
        group.entries[page % GROUP].get_or_insert_with(|| {
            group.used += 1;
            self.pages_used += 1;
            init()
        })
    }

    pub(super) fn remove(&mut self, page: usize) -> T {
        let entry = &mut self.groups[page / GROUP];
        let group = entry.as_mut().expect("removing absent page group");
        let removed = group.entries[page % GROUP]
            .take()
            .expect("removing absent page");
        self.pages_used -= 1;
        group.used -= 1;
        if group.used == 0 {
            self.spare_group = entry.take();
            self.groups_used -= 1;
        }
        removed
    }

    pub(super) fn bytes(&self) -> usize {
        self.groups.capacity() * size_of::<Option<Box<Group<T>>>>()
            + (self.groups_used + usize::from(self.spare_group.is_some())) * size_of::<Group<T>>()
    }

    pub(super) fn iter_pages(&self) -> impl Iterator<Item = (usize, &T)> + '_ {
        self.groups.iter().enumerate().flat_map(|(gi, group)| {
            let base = gi * GROUP;
            group.iter().flat_map(move |g| {
                g.entries
                    .iter()
                    .enumerate()
                    .filter_map(move |(ei, entry)| entry.as_ref().map(|v| (base + ei, v)))
            })
        })
    }
}

/// Uniform-size bit and count pages reuse one empty allocation at the hot boundary.
pub(super) struct Pages<T> {
    directory: Directory<Box<T>>,
    spare_page: Option<Box<T>>,
}

impl<T> Default for Pages<T> {
    fn default() -> Self {
        Self {
            directory: Directory::default(),
            spare_page: None,
        }
    }
}

impl<T> Pages<T> {
    #[inline]
    pub(super) fn get(&self, page: usize) -> Option<&T> {
        self.directory.get(page).map(Box::as_ref)
    }

    #[inline]
    pub(super) fn get_mut(&mut self, page: usize) -> Option<&mut T> {
        self.directory.get_mut(page).map(Box::as_mut)
    }

    pub(super) fn entry(&mut self, page: usize, init: impl FnOnce() -> T) -> &mut T {
        self.directory.entry(page, || {
            if let Some(mut spare) = self.spare_page.take() {
                *spare = init();
                spare
            } else {
                Box::new(init())
            }
        })
    }

    pub(super) fn remove(&mut self, page: usize) {
        self.spare_page = Some(self.directory.remove(page));
    }

    pub(super) fn bytes(&self) -> usize {
        self.directory.bytes()
            + (self.directory.pages_used + usize::from(self.spare_page.is_some())) * size_of::<T>()
    }

    pub(super) fn iter_pages(&self) -> impl Iterator<Item = (usize, &T)> + '_ {
        self.directory.iter_pages().map(|(page, boxed)| (page, boxed.as_ref()))
    }
}

const BIT_WORDS: usize = 32;
const BIT_PAGE_BITS: usize = BIT_WORDS * 64;

struct BitPage {
    words: [u64; BIT_WORDS],
    count: usize,
}

/// Hybrid bitmap for stable monotonic VM handles: a bounded direct prefix for
/// hot low IDs plus sparse 2048-bit pages whose all-one pages collapse into a
/// single bit in `full` and release their page allocation.
#[derive(Default)]
pub(crate) struct IdBits {
    direct_words: usize,
    direct: Vec<u64>,
    full: Vec<u64>,
    mixed: Pages<BitPage>,
    count: usize,
}

impl IdBits {
    pub(crate) fn for_heap() -> Self {
        Self {
            direct_words: 1 << 16,
            ..Self::default()
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.count
    }

    #[allow(dead_code)]
    pub(crate) fn bytes(&self) -> usize {
        (self.direct.capacity() + self.full.capacity()) * size_of::<u64>() + self.mixed.bytes()
    }

    #[inline]
    fn is_full(&self, page: usize) -> bool {
        self.full
            .get(page / 64)
            .is_some_and(|word| (word & (1u64 << (page % 64))) != 0)
    }

    #[inline]
    pub(crate) fn word(&self, id: u32) -> u64 {
        let index = id as usize / 64;
        if index < self.direct_words {
            return self.direct.get(index).copied().unwrap_or(0);
        }
        let page = id as usize / BIT_PAGE_BITS;
        if let Some(mixed) = self.mixed.get(page) {
            mixed.words[(id as usize / 64) % BIT_WORDS]
        } else if self.is_full(page) {
            u64::MAX
        } else {
            0
        }
    }

    #[inline]
    pub(crate) fn contains(&self, id: u32) -> bool {
        self.count != 0 && (self.word(id) & (1u64 << (id % 64))) != 0
    }

    #[allow(dead_code)]
    pub(crate) fn unset_below(&self, limit: usize) -> impl Iterator<Item = usize> + '_ {
        (0..limit.div_ceil(64)).flat_map(move |word| {
            let base = word * 64;
            let mut available = !self.word(base as u32);
            std::iter::from_fn(move || {
                if available == 0 {
                    return None;
                }
                let id = base + available.trailing_zeros() as usize;
                available &= available - 1;
                (id < limit).then_some(id)
            })
        })
    }

    pub(crate) fn insert(&mut self, id: u32) {
        let index = id as usize / 64;
        if index < self.direct_words {
            if self.direct.len() <= index {
                self.direct.resize(index + 1, 0);
            }
            let bit = 1u64 << (id % 64);
            self.count += usize::from((self.direct[index] & bit) == 0);
            self.direct[index] |= bit;
            return;
        }
        let page = id as usize / BIT_PAGE_BITS;
        if self.is_full(page) {
            return;
        }
        let mixed = self.mixed.entry(page, || BitPage {
            words: [0; BIT_WORDS],
            count: 0,
        });
        let word = &mut mixed.words[(id as usize / 64) % BIT_WORDS];
        let bit = 1u64 << (id % 64);
        if (*word & bit) != 0 {
            return;
        }
        *word |= bit;
        self.count += 1;
        mixed.count += 1;
        if mixed.count == BIT_PAGE_BITS {
            self.mixed.remove(page);
            if self.full.len() <= page / 64 {
                self.full.resize(page / 64 + 1, 0);
            }
            self.full[page / 64] |= 1u64 << (page % 64);
        }
    }

    pub(crate) fn remove(&mut self, id: u32) {
        let index = id as usize / 64;
        if index < self.direct_words {
            if let Some(word) = self.direct.get_mut(index) {
                let bit = 1u64 << (id % 64);
                self.count -= usize::from((*word & bit) != 0);
                *word &= !bit;
            }
            return;
        }
        let page = id as usize / BIT_PAGE_BITS;
        let mixed = if self.is_full(page) {
            self.full[page / 64] &= !(1u64 << (page % 64));
            self.mixed.entry(page, || BitPage {
                words: [u64::MAX; BIT_WORDS],
                count: BIT_PAGE_BITS,
            })
        } else if let Some(mixed) = self.mixed.get_mut(page) {
            mixed
        } else {
            return;
        };
        let word = &mut mixed.words[(id as usize / 64) % BIT_WORDS];
        let bit = 1u64 << (id % 64);
        if (*word & bit) == 0 {
            return;
        }
        *word &= !bit;
        self.count -= 1;
        mixed.count -= 1;
        if mixed.count == 0 {
            self.mixed.remove(page);
        }
    }
}

pub(crate) const SPARSE_PAGE: usize = 128;
const SPARSE_EMPTY: u32 = u32::MAX;

struct SparsePage {
    values: [u32; SPARSE_PAGE],
    used: usize,
}

/// Sparse `usize -> u32` map backed by 128-entry pages that free themselves
/// once their last binding is removed.
#[derive(Default)]
pub(crate) struct SparseIds {
    pages: Pages<SparsePage>,
}

impl SparseIds {
    #[inline]
    pub(crate) fn get(&self, id: usize) -> Option<u32> {
        let page = self.pages.get(id / SPARSE_PAGE)?;
        let value = page.values[id % SPARSE_PAGE];
        (value != SPARSE_EMPTY).then_some(value)
    }

    pub(crate) fn set(&mut self, id: usize, value: u32) {
        debug_assert_ne!(value, SPARSE_EMPTY);
        let page = self.pages.entry(id / SPARSE_PAGE, || SparsePage {
            values: [SPARSE_EMPTY; SPARSE_PAGE],
            used: 0,
        });
        let slot = &mut page.values[id % SPARSE_PAGE];
        if *slot == SPARSE_EMPTY {
            page.used += 1;
        }
        *slot = value;
    }

    pub(crate) fn take(&mut self, id: usize) -> Option<u32> {
        let page_idx = id / SPARSE_PAGE;
        let (removed, empty) = {
            let page = self.pages.get_mut(page_idx)?;
            let slot = &mut page.values[id % SPARSE_PAGE];
            if *slot == SPARSE_EMPTY {
                return None;
            }
            let value = std::mem::replace(slot, SPARSE_EMPTY);
            page.used -= 1;
            (value, page.used == 0)
        };
        if empty {
            self.pages.remove(page_idx);
        }
        Some(removed)
    }

    #[allow(dead_code)]
    pub(crate) fn bytes(&self) -> usize {
        self.pages.bytes()
    }

    #[allow(dead_code)]
    pub(crate) fn iter_ordered(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.pages.iter_pages().flat_map(|(page_idx, page)| {
            let base = page_idx * SPARSE_PAGE;
            page.values.iter().enumerate().filter_map(move |(off, &val)| {
                (val != SPARSE_EMPTY).then_some((base + off, val))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_bits_compresses_full_pages_and_releases_empty_pages() {
        let mut bits = IdBits {
            direct_words: 32,
            ..Default::default()
        };
        for id in 0..10_000u32 {
            bits.insert(id);
        }
        assert_eq!(bits.len(), 10_000);
        for id in 0..10_000u32 {
            assert!(bits.contains(id));
        }
        assert!(!bits.contains(10_000));
        assert_eq!(bits.unset_below(10_005).collect::<Vec<_>>(), vec![10_000, 10_001, 10_002, 10_003, 10_004]);
        // Removing one bit from a full sparse page re-expands only that page.
        bits.remove(5000);
        assert!(!bits.contains(5000));
        assert_eq!(bits.len(), 9999);
        assert_eq!(bits.unset_below(10_001).collect::<Vec<_>>(), vec![5000, 10_000]);
        for id in 0..10_000u32 {
            bits.remove(id);
        }
        assert_eq!(bits.len(), 0);
        assert_eq!(bits.mixed.directory.pages_used, 0);
    }

    #[test]
    fn sparse_ids_orders_entries_and_frees_empty_pages() {
        let mut ids = SparseIds::default();
        ids.set(500, 5);
        ids.set(10, 1);
        ids.set(129, 2);
        assert_eq!(ids.get(10), Some(1));
        assert_eq!(ids.get(129), Some(2));
        assert_eq!(ids.get(500), Some(5));
        assert_eq!(ids.iter_ordered().collect::<Vec<_>>(), vec![(10, 1), (129, 2), (500, 5)]);
        assert_eq!(ids.take(129), Some(2));
        assert_eq!(ids.take(129), None);
        assert_eq!(ids.iter_ordered().collect::<Vec<_>>(), vec![(10, 1), (500, 5)]);
        assert_eq!(ids.take(10), Some(1));
        assert_eq!(ids.take(500), Some(5));
        assert_eq!(ids.pages.directory.pages_used, 0);
    }
}
