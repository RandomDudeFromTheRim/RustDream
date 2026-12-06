//! Borrowed-or-owned bytecode references for suspended continuations.
//!
//! Compiled DMB procedures live for the lifetime of the VM in `Vm::lists`, so
//! storing their list index avoids copying bytecode when a proc sleeps or
//! spawns and preserves `std::ptr::eq` against `Vm::lists[proc.code]` so
//! predecoding and field-site caches remain active across resumes.

use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) enum CodeRef {
    /// Compiled bytecode slice at `Vm::lists[index]`.
    List(usize),
    /// Alternate / synthetic bytecode slice (e.g. initializer programs).
    Owned(Rc<[u32]>),
}

impl CodeRef {
    #[inline]
    pub(crate) fn slice<'a>(&'a self, lists: &'a [Vec<u32>]) -> &'a [u32] {
        match self {
            Self::List(index) => lists.get(*index).map(Vec::as_slice).unwrap_or(&[]),
            Self::Owned(words) => words,
        }
    }
}

#[derive(Default)]
pub(crate) struct CodeSnapshots;

impl CodeSnapshots {
    pub(crate) fn capture(
        &self,
        current: &RefCell<Option<Rc<[u32]>>>,
        compiled: Option<usize>,
        words: &[u32],
    ) -> CodeRef {
        if let Some(index) = compiled {
            return CodeRef::List(index);
        }
        if let Some(saved) = current.borrow().as_ref()
            && std::ptr::eq(saved.as_ref(), words)
        {
            return CodeRef::Owned(saved.clone());
        }
        let saved: Rc<[u32]> = Rc::from(words);
        *current.borrow_mut() = Some(saved.clone());
        CodeRef::Owned(saved)
    }
}

impl super::state::Vm<'_> {
    pub(crate) fn capture_code(&self, f: &super::state::Frame, words: &[u32]) -> CodeRef {
        let compiled = self.procs.get(self.cur_proc.get()).and_then(|p| {
            self.lists
                .get(p.code)
                .filter(|code| std::ptr::eq(code.as_slice(), words))
                .map(|_| p.code)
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
    fn compiled_sleepers_keep_list_index_and_pointer_identity() {
        let cache = CodeSnapshots::default();
        let lists = vec![vec![0x50, 1, 0x12], vec![0x33, 0x00, 0x12]];
        let frame = RefCell::new(None);
        let captured = cache.capture(&frame, Some(1), &lists[1]);
        assert!(matches!(captured, CodeRef::List(1)));
        assert!(std::ptr::eq(captured.slice(&lists), lists[1].as_slice()));
    }

    #[test]
    fn alternate_programs_are_frozen_and_resleeps_reuse_snapshot() {
        let cache = CodeSnapshots::default();
        let frame = RefCell::new(None);
        let mut source = vec![1, 2, 3];
        let old = cache.capture(&frame, None, &source);
        let again = cache.capture(&frame, None, old.slice(&[]));
        source[0] = 9;
        let new = cache.capture(&frame, None, &source);
        assert_eq!(old.slice(&[]), &[1, 2, 3]);
        assert!(std::ptr::eq(old.slice(&[]), again.slice(&[])));
        assert_eq!(new.slice(&[]), &[9, 2, 3]);
    }
}
