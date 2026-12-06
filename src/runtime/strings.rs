//! Dynamic string pool with ID-only open-addressing lookup, paged short-string
//! storage, deflate-archived large strings, computed recipes for `[0x...]`,
//! decimal integers and hex colors, and two-phase slot/page reclamation.

use std::borrow::Cow;
use std::collections::{HashMap, hash_map::RandomState};
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use serde_json::{Value, json};

const EMPTY: u32 = u32::MAX;
const TOMBSTONE: u32 = u32::MAX - 1;
const NONE: u32 = u32::MAX;
const PAGE_ROWS: usize = 256;
const LARGE: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Recipe {
    Reference(u32),
    Decimal(i32),
    Rgb(u32),
    Rgba(u32),
}

impl Recipe {
    fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        match bytes.first()? {
            b'[' => {
                let digits = text.strip_prefix("[0x")?.strip_suffix(']')?;
                if digits.is_empty()
                    || digits.len() > 8
                    || (digits.len() > 1 && digits.starts_with('0'))
                {
                    return None;
                }
                lower_hex(digits).map(Self::Reference)
            }
            b'#' => match bytes.len() {
                7 => lower_hex(&text[1..]).map(Self::Rgb),
                9 => lower_hex(&text[1..]).map(Self::Rgba),
                _ => None,
            },
            b'-' | b'0'..=b'9' => {
                let digits = text.strip_prefix('-').unwrap_or(text);
                if digits.is_empty()
                    || digits.len() > 10
                    || text == "-0"
                    || (digits.len() > 1 && digits.starts_with('0'))
                    || !digits.as_bytes()[0].is_ascii_digit()
                {
                    return None;
                }
                text.parse().ok().map(Self::Decimal)
            }
            _ => None,
        }
    }

    fn render(self) -> String {
        match self {
            Self::Reference(value) => format!("[0x{value:x}]"),
            Self::Decimal(value) => value.to_string(),
            Self::Rgb(value) => format!("#{value:06x}"),
            Self::Rgba(value) => format!("#{value:08x}"),
        }
    }
}

fn lower_hex(digits: &str) -> Option<u32> {
    digits.bytes().try_fold(0u32, |value, byte| {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => return None,
        };
        Some((value << 4) | u32::from(digit))
    })
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Key<'a> {
    Literal(&'a str),
    Computed(Recipe),
}

impl<'a> Key<'a> {
    fn new(text: &'a str) -> Self {
        Recipe::parse(text).map_or(Self::Literal(text), Self::Computed)
    }
}

/// Compact open-addressing hash table storing only `(hash32, id)` pairs.
/// Avoids duplicating strings as HashMap keys and needs no external crate.
#[derive(Default)]
struct IdTable {
    slots: Vec<(u32, u32)>,
    len: usize,
    tombstones: usize,
}

impl IdTable {
    fn with_capacity(count: usize) -> Self {
        if count == 0 {
            return Self::default();
        }
        let cap = (count.saturating_mul(10) / 7 + 1).next_power_of_two().max(16);
        Self { slots: vec![(0, EMPTY); cap], len: 0, tombstones: 0 }
    }

    #[inline]
    fn tag(hash: u64) -> u32 {
        (hash ^ (hash >> 32)) as u32
    }

    fn len(&self) -> usize {
        self.len
    }

    fn allocation_size(&self) -> usize {
        self.slots.capacity() * size_of::<(u32, u32)>()
    }

    fn find(&self, hash: u64, mut eq: impl FnMut(u32) -> bool) -> Option<u32> {
        if self.slots.is_empty() {
            return None;
        }
        let mask = self.slots.len() - 1;
        let tag = Self::tag(hash);
        let mut idx = (hash as usize) & mask;
        loop {
            let (slot_tag, id) = self.slots[idx];
            if id == EMPTY {
                return None;
            }
            if id != TOMBSTONE && slot_tag == tag && eq(id) {
                return Some(id);
            }
            idx = (idx + 1) & mask;
        }
    }

    fn find_slot(&mut self, hash: u64, mut eq: impl FnMut(u32) -> bool) -> Option<usize> {
        if self.slots.is_empty() {
            return None;
        }
        let mask = self.slots.len() - 1;
        let tag = Self::tag(hash);
        let mut idx = (hash as usize) & mask;
        loop {
            let (slot_tag, id) = self.slots[idx];
            if id == EMPTY {
                return None;
            }
            if id != TOMBSTONE && slot_tag == tag && eq(id) {
                return Some(idx);
            }
            idx = (idx + 1) & mask;
        }
    }

    fn replace_slot(&mut self, slot: usize, hash: u64, new_id: u32) {
        self.slots[slot] = (Self::tag(hash), new_id);
    }

    fn remove_id(&mut self, hash: u64, target: u32) -> bool {
        if let Some(slot) = self.find_slot(hash, |id| id == target) {
            self.slots[slot] = (0, TOMBSTONE);
            self.len -= 1;
            self.tombstones += 1;
            true
        } else {
            false
        }
    }

    fn reserve(&mut self, additional: usize, hasher: impl FnMut(u32) -> u64) {
        let needed = self.len.saturating_add(additional);
        let max_load = (self.slots.len() * 7) / 10;
        if needed > max_load {
            let new_cap = (needed.saturating_mul(10) / 7 + 1).next_power_of_two().max(16);
            self.rehash(new_cap, hasher);
        }
    }

    fn insert_unique(&mut self, hash: u64, id: u32, hasher: impl FnMut(u32) -> u64) {
        if self.slots.is_empty() || (self.len + self.tombstones + 1) * 10 >= self.slots.len() * 7 {
            let new_cap = if self.slots.is_empty() {
                16
            } else if (self.len + 1) * 10 >= self.slots.len() * 5 {
                self.slots.len() * 2
            } else {
                // Reclaim tombstones in place without growing.
                self.slots.len()
            };
            self.rehash(new_cap, hasher);
        }
        let mask = self.slots.len() - 1;
        let tag = Self::tag(hash);
        let mut idx = (hash as usize) & mask;
        loop {
            let existing = self.slots[idx].1;
            if existing == EMPTY || existing == TOMBSTONE {
                if existing == TOMBSTONE {
                    self.tombstones -= 1;
                }
                self.slots[idx] = (tag, id);
                self.len += 1;
                return;
            }
            idx = (idx + 1) & mask;
        }
    }

    fn rehash(&mut self, new_cap: usize, mut hasher: impl FnMut(u32) -> u64) {
        let old = std::mem::replace(&mut self.slots, vec![(0, EMPTY); new_cap]);
        let mask = new_cap - 1;
        self.len = 0;
        self.tombstones = 0;
        for (_, id) in old {
            if id == EMPTY || id == TOMBSTONE {
                continue;
            }
            let hash = hasher(id);
            let tag = Self::tag(hash);
            let mut idx = (hash as usize) & mask;
            while self.slots[idx].1 != EMPTY {
                idx = (idx + 1) & mask;
            }
            self.slots[idx] = (tag, id);
            self.len += 1;
        }
    }
}

/// All DMB string-table aliases for each spelling, in DMB order, without
/// duplicating the ~386k static DMB strings on the heap.
pub(crate) struct StaticNames {
    ids: IdTable,
    duplicates: HashMap<u32, Vec<u32>>,
    hashes: RandomState,
}

impl StaticNames {
    pub(crate) fn new(dmb: &[String]) -> Self {
        let mut names = Self {
            ids: IdTable::with_capacity(dmb.len()),
            duplicates: HashMap::new(),
            hashes: RandomState::new(),
        };
        for (i, text) in dmb.iter().enumerate() {
            let hash = names.hashes.hash_one(text.as_str());
            if let Some(first) = names.ids.find(hash, |id| dmb[id as usize] == *text) {
                names.duplicates.entry(first).or_insert_with(|| vec![first]).push(i as u32);
            } else {
                let hashes = &names.hashes;
                names.ids.insert_unique(hash, i as u32, |id| hashes.hash_one(dmb[id as usize].as_str()));
            }
        }
        names
    }

    pub(crate) fn get(&self, dmb: &[String], text: &str) -> Vec<u32> {
        let Some(first) = self.ids.find(self.hashes.hash_one(text), |id| dmb[id as usize] == text) else {
            return Vec::new();
        };
        self.duplicates.get(&first).cloned().unwrap_or_else(|| vec![first])
    }

    pub(crate) fn first(&self, dmb: &[String], text: &str) -> Option<u32> {
        self.ids.find(self.hashes.hash_one(text), |id| dmb[id as usize] == text)
    }
}

#[derive(Clone, Copy)]
enum Entry {
    Small(u32),
    Large(u32),
    Computed(Recipe),
    /// A released dynamic ID: next free index, or `NONE`.
    Free(u32),
}

#[derive(Default)]
struct Pages {
    live: Vec<u16>,
    live_bytes: Vec<u32>,
    owner: Vec<u32>,
    free_pages: Vec<u32>,
    free_head: Option<u32>,
    free_ids: usize,
}

#[derive(Default)]
struct Storage {
    entries: Vec<Entry>,
    pages: Vec<String>,
    ends: Vec<u32>,
    large: super::string_archive::Archive,
    current: Option<(u32, u16)>,
    reclaim: Option<Box<Pages>>,
    page_bytes: usize,
}

impl Storage {
    fn key(&self, index: usize) -> Option<Key<'_>> {
        match *self.entries.get(index)? {
            Entry::Computed(recipe) => Some(Key::Computed(recipe)),
            Entry::Large(_) | Entry::Free(_) => None,
            Entry::Small(i) => {
                let i = i as usize;
                let start = if i % PAGE_ROWS == 0 { 0 } else { self.ends[i - 1] };
                let end = self.ends[i];
                Some(Key::Literal(&self.pages[i / PAGE_ROWS][start as usize..end as usize]))
            }
        }
    }

    fn hash(&self, dmb: &[String], id: u32, hashes: &RandomState) -> u64 {
        if let Some(text) = dmb.get(id as usize) {
            return hashes.hash_one(Key::new(text));
        }
        let index = id as usize - dmb.len();
        match self.entries[index] {
            Entry::Large(i) => self.large.hash(i),
            _ => hashes.hash_one(self.key(index).expect("issued string id")),
        }
    }

    fn matches_dynamic(&self, index: usize, key: Key<'_>, text: &str) -> bool {
        match self.entries.get(index) {
            Some(Entry::Large(i)) => self.large.matches(*i, text),
            _ => self.key(index) == Some(key),
        }
    }

    #[inline]
    fn matches(&self, dmb: &[String], id: u32, key: Key<'_>, text: &str) -> bool {
        match dmb.get(id as usize) {
            Some(existing) => existing == text,
            None => self.matches_dynamic(id as usize - dmb.len(), key, text),
        }
    }

    fn small_row(&self, row: usize) -> &str {
        let start = if row % PAGE_ROWS == 0 { 0 } else { self.ends[row - 1] };
        &self.pages[row / PAGE_ROWS][start as usize..self.ends[row] as usize]
    }

    fn write_row(&mut self, text: String) -> usize {
        let fixed = self.page_bytes;
        let (page, used) = match self.current {
            Some((page, used))
                if (used as usize) < PAGE_ROWS
                    && (fixed == 0 || self.pages[page as usize].len() + text.len() <= fixed) =>
            {
                (page as usize, used as usize)
            }
            full => {
                if let Some((page, used)) = full {
                    let page = page as usize;
                    if fixed == 0 {
                        self.pages[page].shrink_to_fit();
                    } else {
                        let end = self.pages[page].len() as u32;
                        for row in page * PAGE_ROWS + used as usize..(page + 1) * PAGE_ROWS {
                            if row == self.ends.len() {
                                self.ends.push(end);
                            } else {
                                self.ends[row] = end;
                            }
                        }
                        if let Some(r) = self.reclaim.as_mut()
                            && r.owner.len() < (page + 1) * PAGE_ROWS
                        {
                            r.owner.resize((page + 1) * PAGE_ROWS, NONE);
                        }
                    }
                    if let Some(r) = self.reclaim.as_mut()
                        && r.live[page] == 0
                    {
                        self.pages[page] = String::new();
                        r.free_pages.push(page as u32);
                    }
                }
                let recycled = self.reclaim.as_mut().and_then(|r| r.free_pages.pop());
                (recycled.map_or(self.pages.len(), |p| p as usize), 0)
            }
        };
        let row = page * PAGE_ROWS + used;
        let len = text.len() as u32;
        if used == 0 {
            let text = if fixed == 0 {
                text
            } else {
                let mut page_text = String::with_capacity(fixed);
                page_text.push_str(&text);
                page_text
            };
            if page == self.pages.len() {
                self.pages.push(text);
            } else {
                self.pages[page] = text;
            }
        } else {
            self.pages[page].push_str(&text);
        }
        let end = self.pages[page].len() as u32;
        if row == self.ends.len() {
            self.ends.push(end);
        } else {
            self.ends[row] = end;
        }
        self.current = Some((page as u32, used as u16 + 1));
        if let Some(r) = self.reclaim.as_mut() {
            if r.live.len() <= page {
                r.live.resize(page + 1, 0);
                r.live_bytes.resize(page + 1, 0);
            }
            r.live[page] += 1;
            r.live_bytes[page] += len;
            if r.owner.len() <= row {
                r.owner.resize(row + 1, NONE);
            }
        }
        row
    }

    fn push(&mut self, text: String, recipe: Option<Recipe>, hash: u64, at: Option<usize>) -> usize {
        let index = at.unwrap_or(self.entries.len());
        let entry = if let Some(recipe) = recipe {
            Entry::Computed(recipe)
        } else if text.len() > LARGE {
            Entry::Large(self.large.push(text, hash))
        } else {
            let row = self.write_row(text);
            if let Some(r) = self.reclaim.as_mut() {
                r.owner[row] = index as u32;
            }
            Entry::Small(row as u32)
        };
        if index == self.entries.len() {
            self.entries.push(entry);
        } else {
            self.entries[index] = entry;
        }
        index
    }

    fn take_free(&mut self) -> Option<usize> {
        let r = self.reclaim.as_mut()?;
        let head = r.free_head?;
        let Entry::Free(next) = self.entries[head as usize] else {
            unreachable!("free list entry");
        };
        r.free_head = (next != NONE).then_some(next);
        r.free_ids -= 1;
        Some(head as usize)
    }

    fn release(&mut self, index: usize, reuse: bool) -> usize {
        let r = self.reclaim.as_mut().expect("release without reclaim");
        let bytes = match self.entries[index] {
            Entry::Free(_) => return 0,
            Entry::Computed(_) => 0,
            Entry::Large(i) => self.large.free(i),
            Entry::Small(row) => {
                let row = row as usize;
                let page = row / PAGE_ROWS;
                let start = if row % PAGE_ROWS == 0 { 0 } else { self.ends[row - 1] };
                let bytes = (self.ends[row] - start) as usize;
                r.owner[row] = NONE;
                r.live[page] -= 1;
                r.live_bytes[page] -= bytes as u32;
                if r.live[page] == 0 && self.current.map(|c| c.0 as usize) != Some(page) {
                    self.pages[page] = String::new();
                    r.free_pages.push(page as u32);
                }
                bytes
            }
        };
        let next = if reuse {
            r.free_ids += 1;
            r.free_head.replace(index as u32).unwrap_or(NONE)
        } else {
            NONE
        };
        self.entries[index] = Entry::Free(next);
        bytes
    }

    /// Move the live rows of sparse pages (< 50% live) onto the current page
    /// so the sparse pages can be dropped. String IDs do not move.
    fn evacuate(&mut self, budget: usize) -> (usize, usize) {
        let Some(r) = self.reclaim.as_ref() else {
            return (0, 0);
        };
        let current = self.current.map(|c| c.0 as usize);
        let fixed = self.page_bytes;
        let sparse: Vec<usize> = (0..r.live.len())
            .filter(|&p| {
                Some(p) != current
                    && r.live[p] > 0
                    && if fixed == 0 {
                        (r.live[p] as usize) * 2 < PAGE_ROWS
                    } else {
                        (r.live_bytes[p] as usize) * 2 < fixed
                    }
            })
            .collect();
        let (mut pages, mut copied) = (0, 0);
        for page in sparse {
            let r = self.reclaim.as_ref().unwrap();
            if copied + r.live_bytes[page] as usize > budget {
                break;
            }
            let rows: Vec<(usize, u32)> = (page * PAGE_ROWS..(page + 1) * PAGE_ROWS)
                .filter_map(|row| r.owner.get(row).filter(|&&o| o != NONE).map(|&o| (row, o)))
                .collect();
            for (row, owner) in rows {
                let text = self.small_row(row).to_owned();
                copied += text.len();
                let new = self.write_row(text);
                let r = self.reclaim.as_mut().unwrap();
                r.owner[new] = owner;
                r.owner[row] = NONE;
                self.entries[owner as usize] = Entry::Small(new as u32);
            }
            let r = self.reclaim.as_mut().unwrap();
            r.live[page] = 0;
            r.live_bytes[page] = 0;
            self.pages[page] = String::new();
            r.free_pages.push(page as u32);
            pages += 1;
        }
        (pages, copied)
    }
}

pub(crate) struct StringPool {
    storage: Storage,
    ids: IdTable,
    dmb_loaded: bool,
    hashes: RandomState,
    /// Guard mode / deferred sweep: rows the last scan found unheld.
    pub(crate) guard: Option<Box<super::reclaim::Condemned>>,
    /// Never-freed rows by dynamic index (structural names, byondapi IDs,
    /// DMB spelling twins).
    pinned: Vec<u64>,
    /// In `RUSTYOND_VALUE_GC=guard` mode, released IDs are never reissued.
    no_reuse: bool,
    /// Reads by ID of a released row (should stay 0).
    late_reads: AtomicU64,
    /// `[released_strings, released_bytes, pinned_skipped]`.
    reclaimed: [u64; 3],
    /// Monotonic count of dynamic string insertions (triggers periodic scans).
    pub(crate) allocations: u64,
}

impl Default for StringPool {
    fn default() -> Self {
        Self {
            storage: Storage::default(),
            ids: IdTable::default(),
            dmb_loaded: false,
            hashes: RandomState::new(),
            guard: None,
            pinned: Vec::new(),
            no_reuse: super::reclaim::mode() == super::reclaim::Mode::Guard,
            late_reads: AtomicU64::new(0),
            reclaimed: [0; 3],
            allocations: 0,
        }
        .with_reclaim(super::reclaim::string_reclaim())
        .with_page_bytes(super::reclaim::string_page_bytes())
    }
}

impl StringPool {
    pub(crate) fn with_reclaim(mut self, on: bool) -> Self {
        self.storage.reclaim = on.then(Default::default);
        self
    }

    pub(crate) fn with_page_bytes(mut self, bytes: usize) -> Self {
        debug_assert!(self.storage.pages.is_empty() && (bytes == 0 || bytes >= LARGE));
        self.storage.page_bytes = bytes;
        self
    }

    pub(crate) fn reclaiming(&self) -> bool {
        self.storage.reclaim.is_some()
    }

    pub(crate) fn is_free(&self, index: usize) -> bool {
        matches!(self.storage.entries.get(index), Some(Entry::Free(_)))
    }

    pub(crate) fn is_pinned(&self, index: usize) -> bool {
        self.pinned.get(index / 64).is_some_and(|w| w & (1 << (index % 64)) != 0)
    }

    pub(crate) fn pin(&mut self, dmb: &[String], id: u32) {
        if self.storage.reclaim.is_none() {
            return;
        }
        let Some(index) = (id as usize).checked_sub(dmb.len()) else {
            return;
        };
        if self.pinned.len() <= index / 64 {
            self.pinned.resize(index / 64 + 1, 0);
        }
        self.pinned[index / 64] |= 1 << (index % 64);
    }

    fn unpin(&mut self, index: usize) {
        if let Some(w) = self.pinned.get_mut(index / 64) {
            *w &= !(1 << (index % 64));
        }
    }

    pub(crate) fn release(&mut self, dmb: &[String], index: usize) -> Option<usize> {
        if self.storage.reclaim.is_none() || self.is_free(index) {
            return None;
        }
        if self.is_pinned(index) {
            self.reclaimed[2] += 1;
            return None;
        }
        let id = (dmb.len() + index) as u32;
        let hash = self.storage.hash(dmb, id, &self.hashes);
        self.ids.remove_id(hash, id);
        let bytes = self.storage.release(index, !self.no_reuse);
        self.reclaimed[0] += 1;
        self.reclaimed[1] += bytes as u64;
        Some(bytes)
    }

    pub(crate) fn compact(&mut self, budget: usize) -> (usize, usize) {
        self.storage.evacuate(budget)
    }

    pub(crate) fn reclaim_stats(&self) -> Value {
        let Some(r) = self.storage.reclaim.as_ref() else {
            return Value::Null;
        };
        json!({
            "released": self.reclaimed[0],
            "released_bytes": self.reclaimed[1],
            "pinned_kept": self.reclaimed[2],
            "pinned": self.pinned.iter().map(|w| w.count_ones() as u64).sum::<u64>(),
            "free_ids": r.free_ids,
            "free_pages": r.free_pages.len(),
            "pages": self.storage.pages.len(),
            "late_reads": self.late_reads.load(Relaxed),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.storage.entries.len()
    }

    pub(crate) fn live_count(&self) -> usize {
        let free = self.storage.reclaim.as_ref().map_or(0, |r| r.free_ids);
        self.storage.entries.len().saturating_sub(free)
    }

    pub(crate) fn index_bytes(&self) -> usize {
        self.ids.allocation_size()
    }

    pub(crate) fn literal_bytes(&self) -> usize {
        self.storage.pages.iter().map(String::len).sum::<usize>() + self.storage.large.logical_bytes()
    }

    pub(crate) fn buffer_bytes(&self) -> usize {
        let (_, large_buffers, _, _) = self.storage.large.memory();
        self.storage.pages.iter().map(String::capacity).sum::<usize>() + large_buffers
    }

    pub(crate) fn get(&self, index: usize) -> Option<Cow<'_, str>> {
        if let Some(guard) = &self.guard {
            guard.read(index);
        }
        match *self.storage.entries.get(index)? {
            Entry::Large(i) => return Some(self.storage.large.get(i)),
            Entry::Free(_) => {
                self.late_reads.fetch_add(1, Relaxed);
                return None;
            }
            _ => {}
        }
        Some(match self.storage.key(index)? {
            Key::Literal(text) => Cow::Borrowed(text),
            Key::Computed(recipe) => Cow::Owned(recipe.render()),
        })
    }

    /// Kind (`0` short, `1` archived, `2` computed) and logical text bytes of a
    /// dynamic row, without triggering the guard.
    pub(crate) fn row_size(&self, index: usize) -> (u8, usize) {
        let s = &self.storage;
        match s.entries[index] {
            Entry::Small(i) => {
                let i = i as usize;
                let start = if i % PAGE_ROWS == 0 { 0 } else { s.ends[i - 1] };
                (0, (s.ends[i] - start) as usize)
            }
            Entry::Large(i) => (1, s.large.row_len(i)),
            Entry::Computed(_) | Entry::Free(_) => (2, 0),
        }
    }

    /// All live dynamic indices whose spelling equals `name`, without reading
    /// through the guard.
    pub(crate) fn matching_dynamic_ids(&self, base: u32, name: &str) -> Vec<u32> {
        let key = Key::new(name);
        (0..self.storage.entries.len())
            .filter(|&i| !self.is_free(i) && self.storage.matches_dynamic(i, key, name))
            .map(|i| base + i as u32)
            .collect()
    }

    pub(crate) fn load_dmb(&mut self, dmb: &[String]) {
        if self.dmb_loaded {
            return;
        }
        self.dmb_loaded = true;
        if dmb.is_empty() {
            return;
        }
        let hashes = &self.hashes;
        let storage = &self.storage;
        self.ids.reserve(dmb.len(), |id| storage.hash(dmb, id, hashes));
        for (i, text) in dmb.iter().enumerate() {
            let key = Key::new(text);
            let hash = hashes.hash_one(key);
            if self.ids.find(hash, |id| dmb[id as usize] == *text).is_none() {
                self.ids.insert_unique(hash, i as u32, |id| hashes.hash_one(Key::new(&dmb[id as usize])));
            }
        }
    }

    pub(crate) fn find(&mut self, dmb: &[String], text: &str) -> Option<u32> {
        self.load_dmb(dmb);
        let key = Key::new(text);
        let hash = self.hashes.hash_one(key);
        let storage = &self.storage;
        let id = self.ids.find(hash, |id| storage.matches(dmb, id, key, text))?;
        if let Some(guard) = &self.guard
            && let Some(index) = (id as usize).checked_sub(dmb.len())
        {
            guard.revive(index);
        }
        Some(id)
    }

    pub(crate) fn intern(
        &mut self,
        dmb: &[String],
        text: String,
        pin: bool,
        accepts: impl FnOnce(u32, &str) -> bool,
    ) -> u32 {
        self.load_dmb(dmb);
        let key = Key::new(&text);
        let hash = self.hashes.hash_one(key);
        let existing_slot = {
            let storage = &self.storage;
            self.ids.find_slot(hash, |id| storage.matches(dmb, id, key, &text))
        };
        if let Some(slot) = existing_slot {
            let existing_id = self.ids.slots[slot].1;
            if accepts(existing_id, &text) {
                if let Some(guard) = &self.guard
                    && let Some(index) = (existing_id as usize).checked_sub(dmb.len())
                {
                    guard.revive(index);
                }
                if pin {
                    self.pin(dmb, existing_id);
                }
                return existing_id;
            }
        }
        let recipe = match key {
            Key::Computed(recipe) => Some(recipe),
            Key::Literal(_) => None,
        };
        let reuse = if self.no_reuse { None } else { self.storage.take_free() };
        let index = reuse.unwrap_or(self.storage.entries.len());
        let id = u32::try_from(dmb.len() + index).expect("string id overflow");
        self.storage.push(text, recipe, hash, reuse);
        self.allocations += 1;
        // A dynamic twin that displaces a DMB spelling in the lookup table stays pinned.
        let should_pin = self.storage.reclaim.is_some() && (pin || existing_slot.is_some());
        if let Some(slot) = existing_slot {
            self.ids.replace_slot(slot, hash, id);
        } else {
            let storage = &self.storage;
            let hashes = &self.hashes;
            self.ids.insert_unique(hash, id, |old| storage.hash(dmb, old, hashes));
        }
        if should_pin {
            self.pin(dmb, id);
        } else if reuse.is_some() {
            self.unpin(index);
        }
        id
    }

    pub(crate) fn memory(&self) -> Value {
        let s = &self.storage;
        let (large_headers, large_buffers, archived, compressed) = s.large.memory();
        let computed = s.entries.iter().filter(|e| matches!(e, Entry::Computed(_))).count();
        json!({
            "dynamic_count": self.len(),
            "live_count": self.live_count(),
            "computed_count": computed,
            "literal_bytes": self.literal_bytes(),
            "dynamic_header_bytes": s.entries.capacity() * size_of::<Entry>()
                + s.ends.capacity() * size_of::<u32>()
                + s.pages.capacity() * size_of::<String>()
                + large_headers,
            "dynamic_buffer_bytes": s.pages.iter().map(String::capacity).sum::<usize>() + large_buffers,
            "archived_input_bytes": archived,
            "archived_bytes": compressed,
            "intern_count": self.ids.len(),
            "intern_table_bytes": self.index_bytes(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_name_lookup_preserves_every_duplicate_in_dmb_order() {
        let dmb: Vec<_> = ["loc", "", "loc", "name", "loc", ""].into_iter().map(str::to_owned).collect();
        let names = StaticNames::new(&dmb);
        assert_eq!(names.get(&dmb, "loc"), vec![0, 2, 4]);
        assert_eq!(names.get(&dmb, ""), vec![1, 5]);
        assert_eq!(names.get(&dmb, "name"), vec![3]);
        assert!(names.get(&dmb, "unknown").is_empty());
        assert_eq!(names.duplicates.len(), 2);
    }

    #[test]
    fn generated_text_preserves_spelling_id_and_static_precedence() {
        let dmb = vec!["[0x1]".into(), "[0x1]".into()];
        let mut pool = StringPool::default().with_reclaim(true);
        for (text, computed) in [
            ("[0x7fffffff]", true), ("[0xffffffff]", true), ("0", true), ("-2147483648", true),
            ("#0012ab", true), ("#000000ff", true), ("-0", false), ("+1", false),
            ("[0x000]", false), ("[0xA]", false), ("[0x123456789]", false), ("#AB0000", false),
            ("#ééé", false), ("-01", false), ("-+1", false), ("--1", false), ("", false),
        ] {
            let id = pool.intern(&dmb, text.into(), false, |_, _| true);
            let index = id as usize - dmb.len();
            assert_eq!(pool.get(index).as_deref(), Some(text));
            assert_eq!(matches!(pool.storage.key(index), Some(Key::Computed(_))), computed);
            assert_eq!(pool.find(&dmb, text), Some(id));
            assert_eq!(pool.intern(&dmb, text.into(), false, |_, _| true), id);
        }
        assert_eq!(pool.intern(&dmb, "[0x1]".into(), false, |_, _| true), 0);
        let twin = pool.intern(&dmb, "[0x1]".into(), false, |_, _| false);
        assert_eq!(pool.find(&dmb, "[0x1]"), Some(twin));
        assert_eq!(pool.get(twin as usize - dmb.len()).as_deref(), Some("[0x1]"));
        assert!(pool.is_pinned(twin as usize - dmb.len()));
    }

    #[test]
    fn reclaim_reuses_ids_lifo_evacuates_sparse_pages_and_handles_tombstones() {
        let dmb = vec!["static".to_owned()];
        let mut pool = StringPool::default().with_reclaim(true);
        let mut ids = Vec::new();
        for i in 0..(PAGE_ROWS * 3) {
            ids.push(pool.intern(&dmb, format!("row {i}"), false, |_, _| true));
        }
        ids.push(pool.intern(&dmb, "123456".into(), false, |_, _| true));
        let text = |i: usize| format!("row {i}");
        let freed: Vec<usize> = (0..PAGE_ROWS)
            .chain((PAGE_ROWS..PAGE_ROWS * 2).filter(|i| i % 4 != 0))
            .collect();
        for &i in &freed {
            assert!(pool.release(&dmb, i).is_some());
        }
        assert!(pool.release(&dmb, freed[0]).is_none());
        let stats = pool.reclaim_stats();
        assert_eq!(stats["free_ids"], freed.len());
        assert_eq!(stats["free_pages"], 1);
        for &i in &freed {
            assert!(pool.is_free(i) && pool.find(&dmb, &text(i)).is_none());
        }
        let (pages, _) = pool.compact(usize::MAX);
        assert_eq!(pages, 1);
        for i in (0..PAGE_ROWS * 3).filter(|i| !freed.contains(i)) {
            assert_eq!(pool.get(i).as_deref(), Some(text(i).as_str()), "row {i}");
            assert_eq!(pool.find(&dmb, &text(i)), Some(ids[i]));
        }
        // LIFO reuse: last freed comes back first.
        let a = pool.intern(&dmb, "new a".into(), false, |_, _| true);
        let b = pool.intern(&dmb, "new b".into(), false, |_, _| true);
        assert_eq!((a, b), (ids[*freed.last().unwrap()], ids[freed[freed.len() - 2]]));
        assert_eq!(pool.get(a as usize - 1).as_deref(), Some("new a"));
        assert_eq!(pool.find(&dmb, "new b"), Some(b));
        // Pinned rows cannot be released.
        let pinned = pool.intern(&dmb, "pinned".into(), true, |_, _| true);
        assert!(pool.release(&dmb, pinned as usize - 1).is_none());
        assert_eq!(pool.get(pinned as usize - 1).as_deref(), Some("pinned"));
        // Late read counter increments on reading a free slot.
        assert!(pool.get(freed[0]).is_none());
        assert_eq!(pool.reclaim_stats()["late_reads"], 1);
        // Large archived strings release their bytes.
        let long = "L".repeat(LARGE * 2);
        let id = pool.intern(&dmb, long.clone(), false, |_, _| true);
        assert_eq!(pool.release(&dmb, id as usize - 1), Some(long.len()));
        assert_eq!(pool.find(&dmb, &long), None);
        assert_eq!(pool.storage.large.logical_bytes(), 0);
    }

    #[test]
    fn fixed_pages_stay_fixed_and_reuse_freed_slots() {
        const FIXED: usize = 8192;
        let dmb = vec!["static".to_owned()];
        let mut pool = StringPool::default().with_reclaim(true).with_page_bytes(FIXED);
        let text = |i: usize| if i % 7 == 3 { format!("{i:0>3000}") } else { format!("row {i}") };
        let ids: Vec<u32> = (0..PAGE_ROWS * 4)
            .map(|i| pool.intern(&dmb, text(i), false, |_, _| true))
            .collect();
        assert!(pool.storage.pages.len() > 4);
        for page in &pool.storage.pages {
            assert_eq!(page.capacity(), FIXED);
            assert!(page.len() <= FIXED);
        }
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(pool.get(id as usize - 1).as_deref(), Some(text(i).as_str()));
            assert_eq!(pool.find(&dmb, &text(i)), Some(id));
        }
        let pages_before = pool.storage.pages.len();
        for i in (0..PAGE_ROWS * 4).filter(|i| i % 7 == 3 || i % 5 != 0) {
            assert!(pool.release(&dmb, ids[i] as usize - 1).is_some());
        }
        let (moved, _) = pool.compact(usize::MAX);
        assert!(moved > 0 && pool.reclaim_stats()["free_pages"].as_u64().unwrap() > 0);
        for i in (0..PAGE_ROWS * 4).filter(|i| !(i % 7 == 3 || i % 5 != 0)) {
            assert_eq!(pool.get(ids[i] as usize - 1).as_deref(), Some(text(i).as_str()));
        }
        for i in 0..PAGE_ROWS * 2 {
            pool.intern(&dmb, format!("{i:0>2000} new"), false, |_, _| true);
        }
        assert!(pool.storage.pages.iter().all(|p| p.capacity() == FIXED || p.capacity() == 0));
        assert!(pool.storage.pages.len() < pages_before + (PAGE_ROWS * 2 * 2005) / FIXED + 1);
    }
}
