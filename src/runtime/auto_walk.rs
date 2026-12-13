//! Engine-owned directional walkers, advanced before the sleeping-proc queue.

use super::state::*;
use std::collections::HashMap;

#[cfg(test)]
#[test]
fn backlog_leaves_unvisited_walkers_due() {
    with_test_vm(|vm| {
        // Missing movers cancel on first attempt and must still count.
        for id in 100..201 {
            vm.world.walkers.borrow_mut().set(Val::object(id), WalkMode::Direction(1), Val::null(), 1, 0.0, 0);
        }
        vm.now.set(1);
        vm.world.set_tick_deadline(std::time::Instant::now() - std::time::Duration::from_secs(1));
        vm.advance_automatic_walks();
        assert_eq!(vm.world.walkers.borrow().by_mover.len(), 1);
        assert_eq!(vm.world.walkers.borrow().slots[100].unwrap().due, 1);
        vm.now.set(2);
        vm.advance_automatic_walks();
        assert!(vm.world.walkers.borrow().by_mover.is_empty());
    });
}

#[derive(Clone, Copy)]
enum WalkMode {
    Direction(i32),
    Towards,
    To(i16),
    Away(i16),
    Random,
}

#[derive(Clone, Copy)]
struct Walker {
    mover: Val,
    mode: WalkMode,
    argument: Val,
    identity: u64,
    interval: u16,
    due: u64,
    speed: f32,
}

#[derive(Default)]
pub(crate) struct Walkers {
    slots: Vec<Option<Walker>>,
    by_mover: HashMap<u32, usize>,
    free: Vec<usize>,
    last_tick: u64,
    next_identity: u64,
}

impl Walkers {
    fn remove(&mut self, mover: u32) {
        if let Some(slot) = self.by_mover.remove(&mover) {
            if let Some(walker) = self.slots[slot].take() {
                super::refcount::track_remove(walker.mover);
                super::refcount::track_remove(walker.argument);
            }
            self.free.push(slot);
        }
    }

    fn set(&mut self, mover: Val, mode: WalkMode, argument: Val, interval: u16, speed: f32, now: u64) {
        if matches!(mode, WalkMode::Direction(0)) {
            self.remove(mover.data);
            return;
        }
        if let Some(&slot) = self.by_mover.get(&mover.data) {
            let old = self.slots[slot].as_mut().unwrap();
            let remaining = old.due.saturating_sub(now) as u16;
            let elapsed = old.interval.wrapping_sub(remaining);
            let next = if elapsed < interval { interval - elapsed } else { interval };
            super::refcount::track_add(argument);
            super::refcount::track_remove(old.argument);
            *old = Walker { mover, mode, argument, identity: old.identity, interval, due: now + u64::from(next.max(1)), speed };
            return;
        }
        self.next_identity = self.next_identity.wrapping_add(1);
        let walker = Walker { mover, mode, argument, identity: self.next_identity, interval, due: now + u64::from(interval.max(1)), speed };
        let slot = if let Some(slot) = self.free.pop() {
            self.slots[slot] = Some(walker);
            slot
        } else {
            self.slots.push(Some(walker));
            self.slots.len() - 1
        };
        self.by_mover.insert(mover.data, slot);
        super::refcount::track_add(mover);
        super::refcount::track_add(argument);
    }

    pub(crate) fn for_each_value(&self, mut visit: impl FnMut(Val)) {
        for walker in self.slots.iter().flatten() {
            visit(walker.mover);
            visit(walker.argument);
        }
    }
}

impl<'a> Vm<'a> {
    pub(crate) fn start_directional_walk(&self, f: &Frame, mover: Val, direction: Val, lag: Val, speed: f32) {
        if mover.tag != 0x29 || !matches!(object_tag(f, mover.data), 0x08 | 0x09) {
            return;
        }
        let interval = (lag.as_f32() * self.world.tick_lag.get().recip()) as u16;
        self.world.walkers.borrow_mut().set(mover, WalkMode::Direction(direction.as_f32() as i32), Val::null(), interval, speed, self.now.get());
    }

    pub(crate) fn start_walk_towards(&self, f: &Frame, mover: Val, target: Val, lag: Val, speed: f32) {
        if mover.tag != 0x29 || !matches!(object_tag(f, mover.data), 0x08 | 0x09) { return; }
        let target = if target.tag == 0x29 && matches!(object_tag(f, target.data), 0x08..=0x0b) { target } else { Val::null() };
        let interval = (lag.as_f32() * self.world.tick_lag.get().recip()) as u16;
        self.world.walkers.borrow_mut().set(mover, WalkMode::Towards, target, interval, speed, self.now.get());
    }

    pub(crate) fn start_walk_selection(&self, f: &Frame, mover: Val, target: Val, maximum: Val, lag: Val, random: bool, speed: f32) {
        if mover.tag != 0x29 || !matches!(object_tag(f, mover.data), 0x08 | 0x09) { return; }
        let interval = (lag.as_f32() * self.world.tick_lag.get().recip()) as u16;
        let (mode, argument) = if random {
            (WalkMode::Random, Val::num(1.0))
        } else {
            let mut maximum = maximum.as_f32() as u16;
            if maximum == 0 {
                let view = self.world.get(self.alloc_string("view".to_owned()));
                let radius = if view.tag == 0x06 {
                    super::vision::parse_view_size(&self.string_of(view.data))
                        .map_or(7, |(x, y)| x.max(y) / 2)
                } else { view.as_f32() as i32 };
                maximum = radius.saturating_add(1) as u16;
            }
            let target = if target.tag == 0x29 && matches!(object_tag(f, target.data), 0x08..=0x0b) { target } else { Val::null() };
            (WalkMode::Away(maximum as i16), target)
        };
        self.world.walkers.borrow_mut().set(mover, mode, argument, interval, speed, self.now.get());
    }

    fn walker_tile_allows(&self, f: &Frame, mover: Val, turf: u32) -> bool {
        if !self.atom_flag(f, mover.data, self.density_id) { return true; }
        if self.atom_flag(f, turf, self.density_id) { return false; }
        if let Some(area) = object_loc(f, turf) {
            if self.atom_flag(f, area, self.density_id) { return false; }
        }
        !f.contents.borrow().get(turf).iter().copied().any(|id| {
            id != mover.data && matches!(object_tag(f, id), 0x08 | 0x09)
                && self.atom_flag(f, id, self.density_id)
        })
    }

    fn walker_candidate(&self, f: &Frame, mover: Val, direction: i32) -> Option<Val> {
        let turf = self.step_dir(f, mover, direction);
        (turf.tag == 0x29 && self.walker_tile_allows(f, mover, turf.data)).then_some(turf)
    }

    fn random_walk_direction(&self, f: &Frame, mover: Val, state: Val) -> i32 {
        let mut choices = super::walk_selection::random31();
        let facing = if state.as_f32() == 0.0 {
            self.field_by_name(mover, "dir").unwrap_or(Val::num(2.0)).as_f32() as i32
        } else { super::walk_selection::random_direction() };
        let directions = super::walk_selection::order(facing);
        let mut fallback = 0;
        let mut suppressed = false;
        for (index, direction) in directions.into_iter().enumerate() {
            if index == 7 && choices & 3 != 0 { break; }
            let Some(turf) = self.walker_candidate(f, mover, direction) else { continue };
            let group = choices & 7;
            choices >>= 3;
            if group == 0 { suppressed = true; continue; }
            if !suppressed && [1, 2, 4, 8].into_iter().any(|dir| {
                let neighbor = self.step_dir(f, turf, dir);
                neighbor.tag != 0x29 || !self.walker_tile_allows(f, mover, neighbor.data)
            }) { return direction; }
            if fallback == 0 { fallback = direction; }
        }
        fallback
    }

    fn finish_random_walk(&self, slot: usize, identity: u64, moved: bool) {
        let mut walkers = self.world.walkers.borrow_mut();
        if let Some(walker) = walkers.slots.get_mut(slot).and_then(Option::as_mut)
            .filter(|walker| walker.identity == identity)
        {
            let state = Val::num(if moved { 0.0 } else { 1.0 });
            super::refcount::track_remove(walker.argument);
            walker.argument = state;
        }
    }

    pub(crate) fn start_walk_to(&self, f: &Frame, mover: Val, target: Val, minimum: Val, lag: Val, speed: f32) {
        if mover.tag != 0x29 || !matches!(object_tag(f, mover.data), 0x08 | 0x09) { return; }
        let target = if target.tag == 0x29 && matches!(object_tag(f, target.data), 0x08..=0x0b) { target } else { Val::null() };
        let interval = (lag.as_f32() * self.world.tick_lag.get().recip()) as u16;
        self.world.walkers.borrow_mut().set(mover, WalkMode::To(minimum.as_f32() as u16 as i16), target, interval, speed, self.now.get());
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
            self.world.path_budget.borrow_mut().advance();
        }
        let mut slot = 0;
        let mut attempted = 0;
        loop {
            // Count due attempts, including failed moves. Leave unvisited
            // deadlines unchanged so the next scan can pick them up.
            if attempted == 100 {
                if self.world.backlogged() { break; }
                attempted = 0;
            }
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
            attempted += 1;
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
            let direction = match walker.mode {
                WalkMode::Direction(direction) => direction,
                WalkMode::Random => self.random_walk_direction(&frame, walker.mover, walker.argument),
                WalkMode::Towards | WalkMode::Away(_) | WalkMode::To(_) => {
                    let target = walker.argument;
                    if target.tag != 0x29 || !matches!(object_tag(&frame, target.data), 0x08..=0x0b) {
                        self.cancel_automatic_walk(walker.mover.data);
                        continue;
                    }
                    if let WalkMode::To(minimum) = walker.mode {
                        let direction = self.walk_path_direction(&frame, walker.mover, target, minimum);
                        if direction == 0 && minimum == 0 {
                            let facing = match (atom_turf(&frame, walker.mover.data), atom_turf(&frame, target.data)) {
                                (Some(a), Some(b)) => self.dir_between(&frame, Val::object(a), Val::object(b)),
                                _ => 2.0,
                            };
                            if facing != 0.0 { self.set_field_by_name(walker.mover, "dir", Val::num(facing)); }
                        }
                        direction
                    } else {
                    let (Some(from), Some(to)) = (atom_turf(&frame, walker.mover.data), atom_turf(&frame, target.data)) else { continue };
                    let direction = self.dir_between(&frame, Val::object(from), Val::object(to)) as i32;
                    if let WalkMode::Away(maximum) = walker.mode {
                        let distance = if from == to { 0.0 } else { self.dist_between(&frame, Val::object(from), Val::object(to)) };
                        if distance > f32::from(maximum) { continue; }
                        super::walk_selection::order(super::walk_selection::opposite(direction)).into_iter()
                            .find(|&dir| self.walker_candidate(&frame, walker.mover, dir).is_some()).unwrap_or(0)
                    } else { direction }
                    }
                }
            };
            if direction == 0 {
                if matches!(walker.mode, WalkMode::Random) { self.finish_random_walk(slot - 1, walker.identity, false); }
                continue;
            }
            let args = if is_pixel_mover(&frame, walker.mover.data, false) {
                let Some(cur_turf) = atom_turf(&frame, walker.mover.data).map(Val::object) else {
                    if matches!(walker.mode, WalkMode::Random) { self.finish_random_walk(slot - 1, walker.identity, false); }
                    continue;
                };
                match self.move_dir_args(&frame, walker.mover, cur_turf, direction, walker.speed) {
                    Some(args) => args,
                    None => continue,
                }
            } else {
                let destination = self.step_dir(&frame, walker.mover, direction);
                if destination.tag == 0 || atom_turf(&frame, walker.mover.data) == Some(destination.data) {
                    if matches!(walker.mode, WalkMode::Random) { self.finish_random_walk(slot - 1, walker.identity, false); }
                    continue;
                }
                vec![destination, Val::num(direction as f32)]
            };
            let suspended = self.suspended.replace(false);
            // This is an engine entry, not a call from a synthetic DM caller:
            // counting that frame's src would inflate refcount() inside Move.
            let result = if let Some(proc) = self.dm_method(walker.mover, "Move") {
                self.call_as(proc, args, 0, walker.mover, frame.usr)
            } else {
                frame.src = Val::null();
                self.atom_builtin("Move", walker.mover, &args, &frame, 0).unwrap_or(Ok(Val::null()))
            };
            let moved = match result {
                Ok(value) => self.truthy(&value),
                Err(error) => { self.report_frame_error(usize::MAX, &frame, &error); false }
            };
            if matches!(walker.mode, WalkMode::Random) {
                self.finish_random_walk(slot - 1, walker.identity, moved);
                self.settle_zero_queue_on_exit(&frame, Val::null());
            }
            self.suspended.set(suspended);
        }
    }
}
