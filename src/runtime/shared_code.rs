use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

#[derive(Default)]
pub(crate) struct CodeSnapshots(RefCell<HashMap<u32, Weak<Vec<u32>>>>);

impl CodeSnapshots {
    pub(crate) fn capture(
        &self,
        current: &RefCell<Option<Rc<Vec<u32>>>>,
        compiled: Option<u32>,
        words: &[u32],
    ) -> Rc<Vec<u32>> {
        if let Some(saved) = current.borrow().as_ref()
            && std::ptr::eq(saved.as_slice(), words)
        {
            return saved.clone();
        }
        let cached = compiled.and_then(|id| self.0.borrow().get(&id).and_then(Weak::upgrade));
        let saved = cached.unwrap_or_else(|| Rc::new(words.to_vec()));
        if let Some(id) = compiled {
            self.0.borrow_mut().insert(id, Rc::downgrade(&saved));
        }
        *current.borrow_mut() = Some(saved.clone());
        saved
    }
}

impl super::state::Vm<'_> {
    pub(crate) fn capture_code(&self, f: &super::state::Frame, words: &[u32]) -> Rc<Vec<u32>> {
        let compiled = self.procs.get(self.cur_proc.get()).and_then(|p| {
            self.lists
                .get(p.code)
                .filter(|code| std::ptr::eq(code.as_slice(), words))
                .map(|_| p.code as u32)
        });
        self.world
            .code_snapshots
            .capture(&f.code_snapshot, compiled, words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_sleepers_share_ownership_and_resleeps_reuse_the_snapshot() {
        let cache = CodeSnapshots::default();
        let source = vec![1; 100_000];
        let a = RefCell::new(None);
        let b = RefCell::new(None);
        let first = cache.capture(&a, Some(7), &source);
        let second = cache.capture(&b, Some(7), &source);
        assert!(Rc::ptr_eq(&first, &second));
        assert!(Rc::ptr_eq(&first, &cache.capture(&a, None, &first)));
        drop(source);
        assert_eq!(first.len(), 100_000);
        drop(a);
        drop(b);
        drop(first);
        drop(second);
        assert!(cache.0.borrow().get(&7).unwrap().upgrade().is_none());
    }

    #[test]
    fn alternate_programs_are_frozen_and_are_not_aliased_by_equal_contents() {
        let cache = CodeSnapshots::default();
        let frame = RefCell::new(None);
        let mut source = vec![1, 2, 3];
        let old = cache.capture(&frame, None, &source);
        source[0] = 9;
        let new = cache.capture(&frame, None, &source);
        assert_eq!(&*old, &[1, 2, 3]);
        assert_eq!(&*new, &[9, 2, 3]);
        let copy = cache.capture(&RefCell::new(None), None, &source);
        assert!(!Rc::ptr_eq(&new, &copy));
    }
}
