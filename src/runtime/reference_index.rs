//! Non-owning reverse edges maintained beside stored-reference counts.
use super::{lists::FastHashMap, state::Val};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Holder {
    Object(u32),
    List(u32),
}

enum Slots {
    One(Holder),
    Many(Vec<Holder>),
    Overflow,
}
const MAX_HOLDERS: usize = 128;

#[derive(Default)]
pub(super) struct Holders {
    values: FastHashMap<(u8, u32), Slots>,
}

impl Holders {
    #[inline]
    pub(super) fn remember(&mut self, value: Val, holder: Holder) {
        if !matches!(value.tag, 0x28 | 0x29) {
            return;
        }
        use std::collections::hash_map::Entry;
        match self.values.entry((value.tag, value.data)) {
            Entry::Vacant(slot) => {
                slot.insert(Slots::One(holder));
            }
            Entry::Occupied(mut slot) => match slot.get_mut() {
                Slots::One(old) if *old != holder => {
                    *slot.get_mut() = Slots::Many(vec![*old, holder])
                }
                Slots::Many(holders) if !holders.contains(&holder) => {
                    if holders.len() == MAX_HOLDERS {
                        *slot.get_mut() = Slots::Overflow;
                    } else {
                        holders.push(holder);
                    }
                }
                _ => {}
            },
        }
    }

    pub(super) fn forget(&mut self, value: Val) {
        self.values.remove(&(value.tag, value.data));
        if self.values.capacity() > 1024 && self.values.len() < self.values.capacity() / 4 {
            self.values.shrink_to_fit();
        }
    }

    /// Old holders may remain after a write removes an edge; the caller checks
    /// current contents. None denotes overflow and requires the complete scan.
    pub(super) fn take(&mut self, value: Val) -> Option<Vec<Holder>> {
        let mut result = match self.values.remove(&(value.tag, value.data)) {
            None => Vec::new(),
            Some(Slots::One(holder)) => vec![holder],
            Some(Slots::Many(holders)) => holders,
            Some(Slots::Overflow) => return None,
        };
        result.sort_unstable();
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holders_deduplicate_and_keep_reference_namespaces_distinct() {
        let mut index = Holders::default();
        let object = Val::object(7);
        let list = Val { tag: 0x28, data: 7 };
        index.remember(object, Holder::Object(3));
        index.remember(object, Holder::Object(3));
        index.remember(object, Holder::List(9));
        index.remember(list, Holder::List(2));
        assert_eq!(index.take(object).unwrap().len(), 2);
        assert!(matches!(
            index.take(list).unwrap().as_slice(),
            [Holder::List(2)]
        ));
        assert!(index.take(object).unwrap().is_empty());
    }

    #[test]
    fn overflow_requires_full_scan_and_zero_count_churn_releases_metadata() {
        let mut index = Holders::default();
        let value = Val::object(u32::MAX - 1);
        for id in 0..MAX_HOLDERS + 1 {
            index.remember(value, Holder::Object(id as u32));
        }
        assert!(index.take(value).is_none());
        for id in 0..100_000 {
            let value = Val::object(id);
            index.remember(value, Holder::List(1));
            index.forget(value);
        }
        assert!(index.values.is_empty());
        assert!(index.values.capacity() <= 1024);
        for id in 0..100_000 {
            index.remember(Val::object(id), Holder::List(1));
        }
        assert_eq!(index.values.len(), 100_000);
        for id in 0..100_000 {
            index.forget(Val::object(id));
        }
        assert!(index.values.is_empty());
        assert!(index.values.capacity() <= 1024);
    }
}
