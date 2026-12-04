//! Engine-owned directional walkers, advanced before the sleeping-proc queue.

use super::state::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Walker {
    mover: Val,
    direction: i32,
    interval: u16,
    due: u64,
}

#[derive(Default)]
pub(crate) struct Walkers {
    slots: Vec<Option<Walker>>,
    by_mover: HashMap<u32, usize>,
    free: Vec<usize>,
    last_tick: u64,
}

impl Walkers {
    fn remove(&mut self, mover: u32) {
        if let Some(slot) = self.by_mover.remove(&mover) {
            if let Some(walker) = self.slots[slot].take() {
                super::refcount::track_remove(walker.mover);
            }
            self.free.push(slot);
        }
    }

    fn set(&mut self, mover: Val, direction: i32, interval: u16, now: u64) {
        if direction == 0 {
            self.remove(mover.data);
            return;
        }
        if let Some(&slot) = self.by_mover.get(&mover.data) {
            let old = self.slots[slot].as_mut().unwrap();
            let remaining = old.due.saturating_sub(now) as u16;
            let elapsed = old.interval.wrapping_sub(remaining);
            let next = if elapsed < interval { interval - elapsed } else { interval };
            *old = Walker { mover, direction, interval, due: now + u64::from(next.max(1)) };
            return;
        }
        let walker = Walker { mover, direction, interval, due: now + u64::from(interval.max(1)) };
        let slot = if let Some(slot) = self.free.pop() {
            self.slots[slot] = Some(walker);
            slot
        } else {
            self.slots.push(Some(walker));
            self.slots.len() - 1
        };
        self.by_mover.insert(mover.data, slot);
        super::refcount::track_add(mover);
    }

    pub(crate) fn for_each_value(&self, mut visit: impl FnMut(Val)) {
        for walker in self.slots.iter().flatten() {
            visit(walker.mover);
        }
    }
}

impl<'a> Vm<'a> {
    pub(crate) fn start_directional_walk(&self, f: &Frame, mover: Val, direction: Val, lag: Val) {
        if mover.tag != 0x29 || !matches!(object_tag(f, mover.data), 0x08 | 0x09) {
            return;
        }
        let interval = (lag.as_f32() / self.world.tick_lag.get()) as u16;
        self.world.walkers.borrow_mut().set(mover, direction.as_f32() as i32, interval, self.now.get());
    }

    pub(crate) fn cancel_automatic_walk(&self, mover: u32) {
        self.world.walkers.borrow_mut().remove(mover);
    }

    pub(crate) fn advance_automatic_walks(&self) {
        let now = self.now.get();
        {
            let mut walkers = self.world.walkers.borrow_mut();
            if walkers.last_tick == now { return; }
            walkers.last_tick = now;
        }
        let mut slot = 0;
        loop {
            let next = {
                let mut walkers = self.world.walkers.borrow_mut();
                if slot >= walkers.slots.len() { break; }
                let walker = walkers.slots[slot].as_mut();
                slot += 1;
                walker.filter(|walker| walker.due <= now).map(|walker| {
                    walker.due = now + u64::from(walker.interval.max(1));
                    *walker
                })
            };
            let Some(walker) = next else { continue };
            // Move may replace/cancel a walk, delete its mover, or sleep. Never
            // keep the pool borrowed across DM, and protect the invocation's
            // actor even if its walker is removed by a callback.
            let _actor = self.world.native_root_scopes.hold(&self.world.ref_counts, vec![walker.mover]);
            let mut frame = self.standalone_frame(walker.mover, 0);
            let kind = object_tag(&frame, walker.mover.data);
            if !matches!(kind, 0x08 | 0x09) {
                self.cancel_automatic_walk(walker.mover.data);
                continue;
            }
            frame.usr = if kind == 0x08 { walker.mover } else { Val::num(0.0) };
            let destination = self.step_dir(&frame, walker.mover, walker.direction);
            if destination.tag == 0 || atom_turf(&frame, walker.mover.data) == Some(destination.data) {
                continue;
            }
            let suspended = self.suspended.replace(false);
            let args = vec![destination, Val::num(walker.direction as f32)];
            // This is an engine entry, not a call from a synthetic DM caller:
            // counting that frame's src would inflate refcount() inside Move.
            let result = if let Some(proc) = self.dm_method(walker.mover, "Move") {
                self.call_as(proc, args, 0, walker.mover, frame.usr)
            } else {
                frame.src = Val::null();
                self.atom_builtin("Move", walker.mover, &args, &frame, 0).unwrap_or(Ok(Val::null()))
            };
            if let Err(error) = result {
                self.report_frame_error(usize::MAX, &frame, &error);
            }
            self.suspended.set(suspended);
        }
    }
}
