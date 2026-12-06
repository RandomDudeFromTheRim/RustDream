//! Recycled 24-bit public spellings for high-churn VM handles (`0x0f`, `0x55`,
//! `0x21`). Internal VM handles remain strictly monotonic 32-bit IDs; only the
//! public 24-bit text-ref number is reused once a handle dies.
//!
//! Direct bindings (`slot == handle`) store only a single occupancy bit in
//! `IdBits`. Both directions are stored explicitly only when a freed 24-bit
//! number is reassigned to a newer handle.

use std::collections::HashMap;

use super::MAX_TEXT_SLOT;
use crate::runtime::id_pages::{IdBits, SparseIds};

const RECENT: usize = 256;
const UNBOUND: u32 = u32::MAX;

/// Direct-indexed window for the latest 256-handle page so short-lived remaps
/// allocate and die without touching the `by_handle` hash map.
struct RecentPage {
    base: u32,
    slots: [u32; RECENT],
    used: usize,
}

impl Default for RecentPage {
    fn default() -> Self {
        Self {
            base: 0,
            slots: [UNBOUND; RECENT],
            used: 0,
        }
    }
}

impl RecentPage {
    #[inline]
    fn index(&self, handle: u32) -> Option<usize> {
        let offset = handle.wrapping_sub(self.base);
        (offset < RECENT as u32).then_some(offset as usize)
    }
}

/// Maps recycled 24-bit public slot -> owning 32-bit VM handle. Keeps the hot
/// low prefix flat and uses sparse 128-entry pages above `LIMIT`.
#[derive(Default)]
struct SlotOwners {
    low: Vec<u32>,
    high: SparseIds,
}

impl SlotOwners {
    const LIMIT: usize = 4096;

    #[inline]
    fn get(&self, slot: usize) -> Option<u32> {
        if slot >= Self::LIMIT {
            return self.high.get(slot);
        }
        self.low.get(slot).copied().filter(|&owner| owner != UNBOUND)
    }

    fn set(&mut self, slot: usize, owner: u32) {
        if slot >= Self::LIMIT {
            self.high.set(slot, owner);
            return;
        }
        if self.low.len() <= slot {
            self.low.resize(slot + 1, UNBOUND);
        }
        self.low[slot] = owner;
    }

    fn clear(&mut self, slot: usize) {
        if slot >= Self::LIMIT {
            self.high.take(slot);
        } else if let Some(entry) = self.low.get_mut(slot) {
            *entry = UNBOUND;
        }
    }

    #[allow(dead_code)]
    fn bytes(&self) -> usize {
        self.low.capacity() * size_of::<u32>() + self.high.bytes()
    }
}

#[derive(Default)]
pub(super) struct ShortSlots {
    direct: IdBits,
    exposed: IdBits,
    recent: RecentPage,
    by_handle: HashMap<u32, u32>,
    by_slot: SlotOwners,
    free: Vec<u32>,
    /// Next candidate never-issued 24-bit slot when handles exceed 24 bits.
    next: u32,
}

impl ShortSlots {
    #[inline]
    pub(super) fn handle(&self, slot: u32) -> Option<u32> {
        self.by_slot
            .get(slot as usize)
            .or_else(|| self.direct.contains(slot).then_some(slot))
    }

    pub(super) fn spelling(&self, handle: u32) -> Option<u32> {
        let remapped = if let Some(offset) = self.recent.index(handle) {
            let slot = self.recent.slots[offset];
            (slot != UNBOUND).then_some(slot)
        } else {
            self.by_handle.get(&handle).copied()
        };
        remapped.or_else(|| (handle <= MAX_TEXT_SLOT && self.direct.contains(handle)).then_some(handle))
    }

    /// Return the public 24-bit slot for `handle`, binding one lazily if the
    /// value was created during temporary exhaustion or missed eager binding.
    pub(super) fn expose_handle(&mut self, handle: u32) -> Option<u32> {
        let slot = self.spelling(handle).or_else(|| {
            self.bind(handle);
            self.spelling(handle)
        })?;
        self.expose(slot);
        Some(slot)
    }

    pub(super) fn expose(&mut self, slot: u32) {
        self.exposed.insert(slot);
    }

    fn unused(&mut self, handle: u32) -> Option<u32> {
        if handle <= MAX_TEXT_SLOT && self.handle(handle).is_none() {
            return Some(handle);
        }
        while self.next <= MAX_TEXT_SLOT {
            let base = self.next & !63;
            let mut available = !self.direct.word(base) & (u64::MAX << (self.next % 64));
            while available != 0 {
                let slot = base + available.trailing_zeros();
                if self.by_slot.get(slot as usize).is_none() {
                    self.next = slot + 1;
                    return Some(slot);
                }
                available &= available - 1;
            }
            self.next = base + 64;
        }
        None
    }

    fn remember_remap(&mut self, handle: u32, slot: u32) {
        let base = handle & !(RECENT as u32 - 1);
        if base > self.recent.base {
            if self.recent.used != 0 {
                for (offset, old) in self.recent.slots.iter_mut().enumerate() {
                    if *old == UNBOUND {
                        continue;
                    }
                    let key = self.recent.base + offset as u32;
                    self.by_handle.insert(key, *old);
                    *old = UNBOUND;
                }
                self.recent.used = 0;
            }
            self.recent.base = base;
        }
        self.by_slot.set(slot as usize, handle);
        if let Some(offset) = self.recent.index(handle) {
            debug_assert_eq!(self.recent.slots[offset], UNBOUND);
            self.recent.slots[offset] = slot;
            self.recent.used += 1;
        } else {
            self.by_handle.insert(handle, slot);
        }
    }

    pub(super) fn bind(&mut self, handle: u32) -> bool {
        if let Some(existing) = self.spelling(handle) {
            return self.exposed.contains(existing);
        }
        let Some(slot) = self.free.pop().or_else(|| self.unused(handle)) else {
            return false;
        };
        if slot == handle {
            self.direct.insert(slot);
        } else {
            self.remember_remap(handle, slot);
        }
        self.exposed.contains(slot)
    }

    pub(super) fn release(&mut self, handle: u32) {
        let remapped = if let Some(offset) = self.recent.index(handle) {
            let slot = std::mem::replace(&mut self.recent.slots[offset], UNBOUND);
            if slot != UNBOUND {
                self.recent.used -= 1;
            }
            (slot != UNBOUND).then_some(slot)
        } else {
            self.by_handle.remove(&handle)
        };
        let slot = if let Some(slot) = remapped {
            self.by_slot.clear(slot as usize);
            slot
        } else if handle <= MAX_TEXT_SLOT && self.direct.contains(handle) {
            self.direct.remove(handle);
            handle
        } else {
            return;
        };
        self.free.push(slot);
    }

    #[cfg(test)]
    pub(super) fn stats(&self) -> (usize, usize, usize, usize) {
        let remapped = self.by_handle.len() + self.recent.used;
        let bytes = self.by_handle.capacity() * (size_of::<u32>() * 2 + 1)
            + self.by_slot.bytes()
            + size_of::<RecentPage>()
            + self.free.capacity() * size_of::<u32>()
            + self.direct.bytes()
            + self.exposed.bytes();
        (self.direct.len() + remapped, remapped, self.free.len(), bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycled_numbers_do_not_alias_retired_handles() {
        let mut slots = ShortSlots::default();
        for id in 0..4 {
            assert!(!slots.bind(id));
        }
        slots.expose(1);
        slots.release(2);
        assert!(!slots.bind(8));
        assert_eq!(slots.handle(2), Some(8));
        assert_eq!(slots.spelling(2), None);
        assert_eq!(slots.handle(8), None);
        slots.release(2); // Idempotent second release of retired handle.
        slots.release(1);
        assert!(slots.bind(MAX_TEXT_SLOT + 2));
        assert_eq!(slots.handle(1), Some(MAX_TEXT_SLOT + 2));
        assert!(!slots.bind(MAX_TEXT_SLOT + 3));
        assert_eq!(slots.handle(4), Some(MAX_TEXT_SLOT + 3));
        assert_eq!(slots.stats().0, 5);
    }

    #[test]
    fn live_value_without_slot_claims_one_after_exhaustion() {
        let mut slots = ShortSlots::default();
        slots.bind(0);
        slots.next = MAX_TEXT_SLOT + 1;
        let late = MAX_TEXT_SLOT + 2;
        slots.bind(late);
        assert_eq!(slots.spelling(late), None);
        slots.release(0);
        assert_eq!(slots.expose_handle(late), Some(0));
        assert_eq!(slots.handle(0), Some(late));
    }

    #[test]
    fn live_remaps_survive_recent_page_rollover_and_out_of_order_binding() {
        let mut slots = ShortSlots::default();
        for id in 0..4 {
            slots.bind(id);
        }
        for id in (0..4).rev() {
            slots.release(id);
        }
        let first = MAX_TEXT_SLOT + 1;
        let next_page = first + RECENT as u32;
        slots.bind(first);
        slots.bind(next_page);
        slots.bind(first + 1);
        for (slot, handle) in [(0, first), (1, next_page), (2, first + 1)] {
            assert_eq!(slots.handle(slot), Some(handle));
            assert_eq!(slots.spelling(handle), Some(slot));
            slots.release(handle);
            assert_eq!(slots.handle(slot), None);
        }
        assert_eq!(slots.stats().0, 0);
    }

    #[test]
    fn one_million_churned_handles_keep_bounded_metadata() {
        const COUNT: u32 = 1_000_000;
        let mut slots = ShortSlots::default();
        for id in 0..COUNT {
            slots.bind(id);
            slots.release(id);
        }
        let survivor = MAX_TEXT_SLOT + 42;
        slots.bind(survivor);
        let slot = slots.expose_handle(survivor).unwrap();
        assert!(slot <= MAX_TEXT_SLOT);
        assert_eq!(slots.handle(slot), Some(survivor));
        let (live, remapped, free, bytes) = slots.stats();
        assert_eq!(live, 1);
        assert_eq!(remapped, 1);
        assert!(free <= 2);
        assert!(bytes < 64 * 1024, "unexpected metadata growth: {bytes} bytes");
    }
}
