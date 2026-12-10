//! Non-owning, invalidated summaries for incremental preparation of exact marks.
use super::{appearance::APPEARANCE, state::Val};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::time::Instant;

const PAGE: usize = 256;
const MAX_PAGES_PER_SLICE: usize = 64;
type Key = (u8, u32);

#[derive(Default)]
pub(super) struct ValuePages {
    statics: Option<u32>,
    dirty: HashSet<usize>,
    order: VecDeque<usize>,
    pages: HashMap<usize, Vec<Key>>,
    rebuilt: u64,
    max_page_us: u64,
}

impl ValuePages {
    pub(super) fn initialize(&mut self, statics: u32, owners: impl FnOnce() -> Vec<usize>) {
        if self.statics == Some(statics) {
            return;
        }
        self.pages.clear();
        let pages: BTreeSet<_> = owners().into_iter().map(|id| id / PAGE).collect();
        self.order = pages.iter().copied().collect();
        self.dirty = pages.into_iter().collect();
        self.statics = Some(statics);
    }

    #[inline]
    pub(super) fn touch(&mut self, owner: usize) {
        if self.statics.is_some() {
            let page = owner / PAGE;
            self.pages.remove(&page);
            if self.dirty.insert(page) {
                self.order.push_back(page);
            }
        }
    }

    /// A page is published only when its complete contents have been summarized.
    /// The deadline is checked between pages, not inside a potentially large row.
    pub(super) fn warm(
        &mut self,
        deadline: Option<Instant>,
        mut read: impl FnMut(usize, &mut dyn FnMut(Val)),
    ) -> bool {
        let statics = self.statics.expect("uninitialized mark pages");
        let mut prepared = 0;
        while let Some(&page) = self.order.front() {
            if deadline.is_some_and(|end| Instant::now() >= end) {
                return false;
            }
            if deadline.is_some() && prepared == MAX_PAGES_PER_SLICE {
                return false;
            }
            let mut keys = Vec::new();
            let started = Instant::now();
            for owner in page * PAGE..page * PAGE + PAGE {
                read(owner, &mut |value| match value.tag {
                    0x06 | 0x0d | 0x27 if value.data >= statics => keys.push((0x06, value.data)),
                    APPEARANCE => keys.push((APPEARANCE, value.data)),
                    _ => {}
                });
            }
            keys.sort_unstable();
            keys.dedup();
            if !keys.is_empty() {
                self.pages.insert(page, keys);
            }
            self.dirty.remove(&page);
            self.order.pop_front();
            self.rebuilt += 1;
            prepared += 1;
            self.max_page_us = self.max_page_us.max(started.elapsed().as_micros() as u64);
        }
        if self.pages.capacity() > 1024 && self.pages.len() < self.pages.capacity() / 4 {
            self.pages.shrink_to_fit();
        }
        self.ready()
    }

    pub(super) fn visit(&self, mut visit: impl FnMut(Val)) {
        assert!(self.ready(), "marking from incomplete pages");
        for keys in self.pages.values() {
            for &(tag, data) in keys {
                visit(Val { tag, data });
            }
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.statics.is_some() && self.dirty.is_empty()
    }

    pub(super) fn stats(&self) -> (usize, usize, usize, u64) {
        (
            self.pages.len(),
            self.dirty.len(),
            self.pages.values().map(Vec::len).sum(),
            self.rebuilt,
        )
    }

    pub(super) fn report(&self) -> serde_json::Value {
        let (pages, dirty, keys, rebuilt) = self.stats();
        serde_json::json!({"ready": self.ready(), "cached_pages": pages, "dirty_pages": dirty, "keys": keys,
            "rebuilt_pages": rebuilt, "max_page_us": self.max_page_us,
            "summary_payload_bytes": self.pages.values().map(|v| v.capacity() * std::mem::size_of::<Key>()).sum::<usize>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_defers_marks_and_modified_pages_are_rebuilt() {
        let mut pages = ValuePages::default();
        let mut rows = vec![
            vec![Val {
                tag: 0x06,
                data: 100
            }];
            PAGE + 1
        ];
        pages.initialize(20, || (0..rows.len()).collect());
        assert!(!pages.warm(Some(Instant::now()), |_, _| panic!(
            "expired budget must defer work"
        )));
        assert_eq!(pages.stats().1, 2);
        let read = |rows: &Vec<Vec<Val>>, owner: usize, visit: &mut dyn FnMut(Val)| {
            if let Some(row) = rows.get(owner) {
                row.iter().copied().for_each(visit);
            }
        };
        assert!(pages.warm(None, |owner, visit| read(&rows, owner, visit)));
        assert_eq!(pages.stats().3, 2);
        rows[0] = vec![
            Val {
                tag: 0x06,
                data: 101,
            },
            Val {
                tag: APPEARANCE,
                data: 9,
            },
        ];
        pages.touch(0);
        assert!(pages.warm(None, |owner, visit| read(&rows, owner, visit)));
        assert_eq!(pages.stats().3, 3, "unchanged page must not be rescanned");
        let mut found = Vec::new();
        pages.visit(|v| found.push((v.tag, v.data)));
        assert!(found.contains(&(0x06, 101)) && found.contains(&(0x06, 100)));
        assert!(found.contains(&(APPEARANCE, 9)));
    }

    #[test]
    fn cleared_high_id_pages_retain_no_historical_summary() {
        let mut pages = ValuePages::default();
        pages.initialize(10, Vec::new);
        for owner in (1_000_000..1_002_000).step_by(PAGE) {
            pages.touch(owner);
            pages.warm(None, |_, _| {});
        }
        assert_eq!(pages.stats().0, 0);
        assert_eq!(pages.stats().1, 0);
    }

    #[test]
    fn hot_pages_do_not_jump_ahead_of_unprepared_pages() {
        let mut pages = ValuePages::default();
        pages.initialize(10, || (0..65).map(|p| p * PAGE).collect());
        let end = || Some(Instant::now() + std::time::Duration::from_secs(10));
        assert!(!pages.warm(end(), |_, _| {}));
        pages.touch(0);
        assert_eq!(pages.order.front(), Some(&64));
        assert!(pages.warm(end(), |_, _| {}));
        assert!(pages.ready());
        assert_eq!(pages.stats().3, 66);
    }
}
