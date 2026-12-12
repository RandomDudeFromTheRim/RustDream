use super::state::*;

fn erase_iterator(iter: &mut IterState, targets: Option<&[u32]>, deleted: impl Fn(Val) -> bool) {
    if let Some(ids) = targets {
        let index = iter
            .root_index
            .get_or_init(|| super::refcount::IteratorRoots::new(&iter.items));
        if !ids.iter().any(|&id| index.contains_object(id)) {
            return;
        }
    }
    if iter.items.iter().any(|&v| deleted(v)) {
        for value in std::rc::Rc::make_mut(&mut iter.items) {
            if deleted(*value) {
                *value = Val::null();
            }
        }
        iter.root_index = Default::default();
    }
}

impl Vm<'_> {
    /// Called only after actual deallocation, never merely after a Del override.
    pub(crate) fn erase_deleted_object(&self, dead: Val) {
        self.erase_deallocated_value(dead, false);
    }

    /// Map resize rewrites removed turf keys in alists, retaining the nodes.
    pub(super) fn erase_resized_turf(&self, dead: Val) {
        self.erase_deallocated_value(dead, true);
    }

    fn erase_deallocated_value(&self, dead: Val, resized_turf: bool) {
        let mut timer = super::deletion_stats::Timer::new(0);
        self.world.deletion_epoch.set(
            self.world
                .deletion_epoch
                .get()
                .checked_add(1)
                .expect("deletion epoch exhausted"),
        );
        {
            let mut events = self.world.deletion_events.borrow_mut();
            if events.len() == 4096 {
                events.pop_front();
            }
            events.push_back(dead.data);
        }
        let stored = self.world.ref_counts.borrow().object(dead.data);
        if stored != 0 {
            {
                let mut globals = self.globals.borrow_mut();
                for value in globals.iter_mut() {
                    if *value == dead {
                        *value = Val::null();
                        super::refcount::track_remove(dead);
                    }
                }
            }
            for value in self.world.dynamic_fields.borrow_mut().values_mut() {
                if *value == dead {
                    *value = Val::null();
                }
            }
            for (id, value) in self.dmlists.borrow_mut().unindexed_values() {
                super::refcount::remember_list_value(id, value);
            }
            let indexed = self.world.ref_counts.borrow_mut().holders.take(dead);
            let (objects, mut lists): (Vec<usize>, Vec<usize>) = if let Some(holders) = indexed {
                let mut objects = Vec::new();
                let mut lists = Vec::new();
                for holder in holders {
                    match holder {
                        super::reference_index::Holder::Object(id) => objects.push(id as usize),
                        super::reference_index::Holder::List(id) => lists.push(id as usize),
                    }
                }
                (objects, lists)
            } else {
                let objects = self.objects.borrow().entries().map(|(id, _)| id).collect();
                let mut lists: Vec<_> = self
                    .dmlists
                    .borrow()
                    .iter_entries()
                    .map(|(id, _)| id)
                    .collect();
                lists.extend(self.assoc.borrow().iter().map(|(id, _)| id));
                (objects, lists)
            };
            for owner in objects {
                let fields: Vec<u32> = self
                    .objects
                    .borrow()
                    .get(owner)
                    .map(|slot| {
                        slot.fields
                            .entries()
                            .filter_map(|(id, v)| (v == dead).then_some(id))
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(slot) = self.objects.borrow_mut().get_mut(owner) {
                    for field in fields {
                        slot.fields.insert(field, Val::null());
                    }
                }
            }
            lists.sort_unstable();
            lists.dedup();
            for id in lists {
                if !self.contents.borrow().vis.is_locs_view(id as u32) {
                    self.lists().erase_object_reference(id as u32, dead, resized_turf);
                }
            }
        }
        self.world.ref_counts.borrow_mut().holders.forget(dead);
        timer.next();
        let pending_holds = self.pending.borrow().holds_object(dead.data);
        if pending_holds {
            self.pending.borrow_mut().for_each_mut(|task| {
                for cont in &mut task.frames {
                    self.erase_frame_references(
                        &mut cont.f,
                        &mut cont.stack,
                        Some(std::slice::from_ref(&dead.data)),
                    );
                    if let ResumeAction::PushConst(value) = &mut cont.action {
                        if *value == dead {
                            *value = Val::null();
                        }
                    }
                }
                if let Some(prompt) = &mut task.prompt {
                    for value in &mut prompt.choices {
                        if *value == dead {
                            *value = Val::null();
                        }
                    }
                }
            });
        }
        timer.next();
        for reference in self
            .proc_refs
            .borrow()
            .iter()
            .filter_map(std::rc::Weak::upgrade)
        {
            if reference.src.get() == dead {
                reference.src.set(Val { tag: 0x22, data: 0 });
            }
            if reference.usr.get() == dead {
                reference.usr.set(Val::null());
            }
        }
        if self.pending_throw.get() == Some(dead) {
            self.pending_throw.set(Some(Val::null()));
        }
        if self.move_obstacle.get() == Some(dead) {
            self.move_obstacle.set(Some(Val::null()));
        }
    }

    pub(crate) fn erase_frame_references(
        &self,
        frame: &mut Frame,
        stack: &mut [Val],
        targets: Option<&[u32]>,
    ) {
        let _timer = super::deletion_stats::Timer::new(3);
        let deleted =
            |value: Val| value.tag == 0x29 && self.objects.borrow().is_deleted(value.data);
        for value in frame
            .locals
            .iter_mut()
            .chain(frame.args.iter_mut())
            .chain(stack.iter_mut())
            .chain([&mut frame.usr, &mut frame.dot])
        {
            if deleted(*value) {
                *value = Val::null();
            }
        }
        for cell in [&frame.cache, &frame.cache_key] {
            if deleted(cell.get()) {
                cell.set(Val::null());
            }
        }
        for iter in frame.iters.iter_mut().chain(frame.saved_iters.iter_mut()) {
            erase_iterator(iter, targets, deleted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn unrelated_deletes_do_not_rescan_or_clone_large_iterator_snapshots() {
        let mut iter = IterState::new((0..100_000).map(Val::object).collect(), 0);
        let original = Rc::clone(&iter.items);
        let scanned = Cell::new(0);
        for id in 200_000..201_000 {
            erase_iterator(&mut iter, Some(&[id]), |_| {
                scanned.set(scanned.get() + 1);
                false
            });
        }
        assert_eq!(scanned.get(), 0);
        assert!(Rc::ptr_eq(&original, &iter.items));
        erase_iterator(&mut iter, Some(&[98, 99]), |v| v == Val::object(99));
        assert_eq!(iter.items[99], Val::null());
        assert_eq!(original[99], Val::object(99));
        assert!(iter.root_index.get().is_none());
    }
}
