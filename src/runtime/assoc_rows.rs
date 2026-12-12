//! Association trees exist only for lists with at least one associated value.
//! The page index translates a stable list ID to a movable packed row.
use super::{id_pages::Pages, lists::{AKey, Assoc}, state::Val};

const PAGE: usize = 256;
const VACANT: u32 = u32::MAX;

struct RowIndex {
    rows: [u32; PAGE],
    used: u16,
}

#[derive(Default)]
pub(crate) struct AssocRows {
    value_pages: std::cell::RefCell<super::value_pages::ValuePages>,
    index: Pages<RowIndex>,
    rows: Vec<(usize, Assoc)>,
}

impl AssocRows {
    pub(crate) fn prepare_value_pages(&self, statics: u32, deadline: Option<std::time::Instant>) -> bool {
        let mut pages = self.value_pages.borrow_mut();
        pages.initialize(statics, || self.iter().map(|(id, _)| id).collect());
        pages.warm(deadline, |id, visit| {
            if let Some(row) = self.get(id) {
                for (key, value) in row.iter() { visit(key); visit(value); }
            }
        })
    }

    pub(crate) fn value_pages_ready(&self) -> bool { self.value_pages.borrow().ready() }
    pub(crate) fn visit_value_pages(&self, visit: impl FnMut(Val)) { self.value_pages.borrow().visit(visit); }
    pub(crate) fn value_page_report(&self) -> serde_json::Value { self.value_pages.borrow().report() }

    #[inline]
    fn row(&self, id: usize) -> Option<usize> {
        let row = self.index.get(id / PAGE)?.rows[id % PAGE];
        (row != VACANT).then_some(row as usize)
    }

    #[inline]
    pub(crate) fn get(&self, id: usize) -> Option<&Assoc> {
        Some(&self.rows[self.row(id)?].1)
    }

    #[cfg(test)]
    pub(crate) fn set(&mut self, id: usize, key: AKey, value_key: Val, value: Val) {
        self.set_replace(id, key, value_key, value, true);
    }

    #[inline]
    pub(crate) fn set_replace(
        &mut self,
        id: usize,
        key: AKey,
        value_key: Val,
        value: Val,
        ordered: bool,
    ) -> (Option<Val>, usize) {
        self.value_pages.get_mut().touch(id);
        super::refcount::remember_list_value(id as u32, value_key);
        super::refcount::remember_list_value(id as u32, value);
        if let Some(row) = self.row(id) {
            self.rows[row].1.set_replace(key, value_key, value, ordered)
        } else {
            let mut tree = Assoc::default();
            let res = tree.set_replace(key, value_key, value, ordered);
            self.insert_absent(id, tree);
            res
        }
    }

    #[cfg(test)]
    pub(crate) fn replace_value(&mut self, id: usize, key: AKey, value: Val) -> Option<Val> {
        let row = self.row(id)?;
        self.value_pages.get_mut().touch(id);
        let old = self.rows[row].1.replace_value(key, value)?;
        super::refcount::remember_list_value(id as u32, value);
        Some(old)
    }

    pub(crate) fn erase_reference(&mut self, id: usize, dead: Val, ordered: bool, rewrite_key: bool) {
        let Some(row) = self.row(id) else { return };
        self.value_pages.get_mut().touch(id);
        let tree = &mut self.rows[row].1;
        tree.erase_reference(dead, ordered, rewrite_key);
        if tree.is_empty() {
            self.remove_row(id, row);
        }
    }

    pub(crate) fn insert_absent(&mut self, id: usize, tree: Assoc) {
        self.value_pages.get_mut().touch(id);
        for (key, value) in tree.iter() {
            super::refcount::remember_list_value(id as u32, key);
            super::refcount::remember_list_value(id as u32, value);
        }
        if tree.is_empty() {
            return;
        }
        let row = u32::try_from(self.rows.len()).expect("association row overflow");
        assert_ne!(row, VACANT, "association row overflow");
        let page = self.index.entry(id / PAGE, || RowIndex { rows: [VACANT; PAGE], used: 0 });
        assert_eq!(page.rows[id % PAGE], VACANT, "association row already exists");
        page.rows[id % PAGE] = row;
        page.used += 1;
        self.rows.push((id, tree));
    }

    pub(crate) fn remove_key(&mut self, id: usize, key: AKey) -> Option<Val> {
        self.value_pages.get_mut().touch(id);
        let row = self.row(id)?;
        let tree = &mut self.rows[row].1;
        let old = tree.remove(key)?;
        if tree.is_empty() {
            self.remove_row(id, row);
        }
        Some(old)
    }

    pub(crate) fn take(&mut self, id: usize) -> Option<Assoc> {
        self.value_pages.get_mut().touch(id);
        self.row(id).map(|row| self.remove_row(id, row))
    }

    fn remove_row(&mut self, id: usize, row: usize) -> Assoc {
        self.value_pages.get_mut().touch(id);
        let page = self.index.get_mut(id / PAGE).expect("missing association page");
        page.rows[id % PAGE] = VACANT;
        page.used -= 1;
        if page.used == 0 {
            self.index.remove(id / PAGE);
        }
        let (_, tree) = self.rows.swap_remove(row);
        if let Some(&(moved, _)) = self.rows.get(row) {
            let page = self.index.get_mut(moved / PAGE).expect("missing moved association page");
            page.rows[moved % PAGE] = row as u32;
        }
        // Avoid repeated reallocations at a busy boundary, but do not reserve
        // the historical peak after substantial attrition.
        if self.rows.capacity() > 1024 && self.rows.len() <= self.rows.capacity() / 4 {
            self.rows.shrink_to(self.rows.len().saturating_mul(2).max(1024));
        }
        tree
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, &Assoc)> {
        self.rows.iter().map(|(id, tree)| (*id, tree))
    }

    pub(crate) fn header_bytes(&self) -> usize {
        self.index.bytes() + self.rows.capacity() * size_of::<(usize, Assoc)>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn shifted_rows_and_reused_pages_keep_their_ids() {
        let mut rows = AssocRows::default();
        let mut dense = BTreeMap::<usize, Assoc>::new();
        let mut state = 0x316a_2d75u32;
        let key = |n: u32| AKey::numeric_for_test(n);
        for i in 0..30_000 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let id = (state as usize % 93) * 1123;
            let n = (state >> 16) % 4;
            match (state >> 24) % 5 {
                0 => {
                    let detached = rows.take(id).map(|t| t.iter().collect::<Vec<_>>());
                    let expected = dense.remove(&id).map(|t| t.iter().collect::<Vec<_>>());
                    assert_eq!(detached, expected);
                }
                1 => {
                    let actual = rows.remove_key(id, key(n));
                    let expected = dense.get_mut(&id).and_then(|t| t.remove(key(n)));
                    if dense.get(&id).is_some_and(Assoc::is_empty) { dense.remove(&id); }
                    assert_eq!(actual, expected);
                }
                _ => {
                    let value = Val::num(i as f32);
                    rows.set(id, key(n), Val::num(n as f32), value);
                    dense.entry(id).or_default().set(key(n), Val::num(n as f32), value);
                }
            }
            assert_eq!(rows.len(), dense.len());
            assert_eq!(
                rows.get(id).map(|t| t.iter().collect::<Vec<_>>()),
                dense.get(&id).map(|t| t.iter().collect::<Vec<_>>()),
            );
        }
        let actual: BTreeMap<_, _> = rows.iter().map(|(id, t)| (id, t.iter().collect::<Vec<_>>())).collect();
        let expected: BTreeMap<_, _> = dense.iter().map(|(&id, t)| (id, t.iter().collect::<Vec<_>>())).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn allocation_tracks_live_rows_not_historical_list_ids() {
        let mut rows = AssocRows::default();
        for id in 0..20_000 {
            rows.set(id, AKey::default(), Val::null(), Val::num(id as f32));
        }
        for id in 1..19_999 {
            assert!(rows.take(id).is_some());
        }
        for id in 2_000_000..2_500_000 {
            rows.set(id, AKey::default(), Val::null(), Val::num(id as f32));
            assert!(rows.take(id).is_some());
        }
        let bytes = rows.header_bytes();
        assert_eq!(rows.len(), 2);
        assert!(bytes < 128 * 1024, "retained association headers: {bytes} bytes");
        assert_eq!(rows.get(0).unwrap().get(AKey::default()), Some(Val::num(0.0)));
        assert_eq!(rows.get(19_999).unwrap().get(AKey::default()), Some(Val::num(19_999.0)));
        assert!(rows.get(2_499_999).is_none());
    }
}
