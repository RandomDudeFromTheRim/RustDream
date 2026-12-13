//! Monomorphic per-PC field-site caches for compiled DMB procedures.
//!
//! Each `0x33` (GetVar) / `0x34` (SetVar) / `0x35` (SetVarExpr) site whose
//! operand accesses a field caches:
//! - the decoded receiver path without allocating `Box<Var>` on every hit,
//! - the resolved access plan keyed by receiver `class_id`,
//! - a slot-position hint into `Fields::Inline` / `Fields::Dense` for O(1)
//!   reads and overwrites.
//!
//! Synchronous reference counting (`ScratchValues`, `BorrowedValueRoots`,
//! `replace_cache`, `settle_zero_queue_in_frame`), atom coercion, visual
//! journaling, and dead-list nullification are preserved identically to the
//! uncached path.

use std::cell::{Cell, OnceCell};

use crate::bytecode::{AM_SET_CACHE, is_access_modifier};
use super::predecode::{Slot, live_val};
use super::refcount::{BorrowedValueRoots, ScratchValues};
use super::state::{
    DELETED_CLASS, Frame, MapMutation, Val, Var, Vm, atom_contents, atom_coords,
    class_default_value, coerce_atom_var, decode_var, is_coerced_atom_var, is_visual_field_name,
    set_loc,
};

pub(crate) struct Procedures {
    enabled: bool,
    rows: OnceCell<Vec<OnceCell<Box<FieldSites>>>>,
}

impl Default for Procedures {
    fn default() -> Self {
        let enabled = !matches!(
            std::env::var("RUSTYOND_FIELD_SITES").as_deref(),
            Ok("0") | Ok("off") | Ok("false")
        );
        Self { enabled, rows: OnceCell::new() }
    }
}

/// Sparse PC index: 1 bitmap word + 1 base offset per 64 bytecode words.
pub(super) struct FieldSites {
    pages: Vec<(u64, usize)>,
    sites: Vec<OnceCell<Option<FieldSite>>>,
}

pub(super) struct FieldSite {
    pub(super) next: usize,
    receiver: Receiver,
    field: u32,
    plan: Cell<Option<(u32, Access)>>,
    position: Cell<usize>,
}

enum Receiver {
    Implicit,
    Slot(Slot),
    Chain(Box<[Var]>),
}

#[derive(Clone, Copy)]
enum Access {
    Ordinary {
        default: Option<Val>,
        writable: bool,
        is_atom: bool,
        coerced: bool,
        visual: bool,
    },
    Coordinate { axis: u8, tag: u8 },
    Contents(u8),
    Location(u8),
    Type,
    Generic,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum NumericFieldExit {
    MissingSite,
    Invalidated,
    ReceiverMode,
    NullReceiver,
    ReceiverTag,
    DeadReceiver,
    SpecialReceiver,
    SpecialField,
    CoordinateField,
    ContentsField,
    LocationField,
    TypeField,
    BorrowConflict,
    NullValue,
    NonnumericValue,
    NonfiniteValue,
    Panic,
}

impl NumericFieldExit {
    pub(super) const ALL: [Self; 17] = [
        Self::MissingSite, Self::Invalidated, Self::ReceiverMode, Self::NullReceiver,
        Self::ReceiverTag, Self::DeadReceiver, Self::SpecialReceiver, Self::SpecialField,
        Self::CoordinateField, Self::ContentsField, Self::LocationField, Self::TypeField,
        Self::BorrowConflict, Self::NullValue, Self::NonnumericValue, Self::NonfiniteValue,
        Self::Panic,
    ];
}

impl Procedures {
    pub(super) fn get(&self, vm: &Vm<'_>, index: usize, words: &[u32]) -> Option<&FieldSites> {
        if !self.enabled {
            return None;
        }
        let original = vm.lists.get(vm.procs.get(index)?.code)?;
        if !std::ptr::eq(original.as_slice(), words) {
            return None;
        }
        let rows = self
            .rows
            .get_or_init(|| (0..vm.procs.len()).map(|_| OnceCell::new()).collect());
        let sites = rows[index].get_or_init(|| Box::new(FieldSites::new(words)));
        (!sites.sites.is_empty()).then_some(sites)
    }
}

impl FieldSites {
    fn new(words: &[u32]) -> Self {
        let mut sites = Vec::new();
        let mut pages = Vec::with_capacity(words.len().div_ceil(64));
        for (page, chunk) in words.chunks(64).enumerate() {
            let start = sites.len();
            let mut bits = 0u64;
            for (bit, &op) in chunk.iter().enumerate() {
                if matches!(op, 0x33..=0x35)
                    && words
                        .get(page * 64 + bit + 1)
                        .is_some_and(|&v| v == AM_SET_CACHE || !is_access_modifier(v))
                {
                    bits |= 1u64 << bit;
                    sites.push(OnceCell::new());
                }
            }
            pages.push((bits, start));
        }
        if sites.is_empty() {
            pages = Vec::new();
        }
        Self { pages, sites }
    }

    #[inline]
    pub(super) fn at(&self, words: &[u32], pc: usize) -> Option<&FieldSite> {
        let (bits, start) = *self.pages.get(pc / 64)?;
        let bit = 1u64 << (pc % 64);
        if bits & bit == 0 {
            return None;
        }
        let entry = &self.sites[start + (bits & (bit - 1)).count_ones() as usize];
        entry.get_or_init(|| FieldSite::decode(words, pc + 1)).as_ref()
    }
}

impl FieldSite {
    fn decode(words: &[u32], mut pc: usize) -> Option<Self> {
        let receiver = if *words.get(pc)? != AM_SET_CACHE {
            Receiver::Implicit
        } else {
            let mut next = pc + 1;
            if let Some(slot) = Slot::decode(words, &mut next)
                && words.get(next).is_some_and(|&v| !is_access_modifier(v))
            {
                pc = next;
                Receiver::Slot(slot)
            } else {
                let mut chain = Vec::new();
                while words.get(pc) == Some(&AM_SET_CACHE) {
                    pc += 1;
                    chain.push(decode_var(words, &mut pc));
                }
                Receiver::Chain(chain.into_boxed_slice())
            }
        };
        let field = *words.get(pc)?;
        if is_access_modifier(field) {
            return None;
        }
        Some(Self {
            next: pc + 1,
            receiver,
            field: field & !0x1000_0000,
            plan: Cell::new(None),
            position: Cell::new(0),
        })
    }

    fn eval_receiver(
        &self,
        vm: &Vm<'_>,
        f: &Frame,
        stack: &[Val],
        scratch: &ScratchValues,
    ) -> Result<Val, String> {
        match &self.receiver {
            Receiver::Implicit => Ok(f.cache.get()),
            Receiver::Slot(base) => {
                let receiver = base.read(vm, f)?;
                if vm.debug.scratch || matches!(scratch.get(0).tag, 0x28 | 0x29) {
                    vm.scratch_replace(f, stack, scratch, 0, receiver);
                    scratch.take(0);
                }
                vm.replace_cache(f, stack, receiver);
                Ok(receiver)
            }
            Receiver::Chain(path) => {
                for var in path {
                    let receiver = vm.read_scratch_target(f, stack, scratch, var)?;
                    scratch.take(0);
                    vm.replace_cache(f, stack, receiver);
                }
                Ok(f.cache.get())
            }
        }
    }

    fn class_access(&self, vm: &Vm<'_>, receiver: Val, class: u32) -> Option<Access> {
        if class == DELETED_CLASS {
            return None;
        }
        let access = match self.plan.get() {
            Some((last, access)) if last == class => access,
            _ => {
                let access = self.resolve(vm, class);
                self.plan.set(Some((class, access)));
                self.position.set(0);
                access
            }
        };
        // Dynamic native datums (filters, savefiles) can share their class ID with /datum.
        if vm.class_tags_rc.get(class as usize) == Some(&0x20)
            && (vm.is_filter_with_class(receiver, class) || vm.is_savefile(receiver))
        {
            return None;
        }
        Some(access)
    }

    fn resolve(&self, vm: &Vm<'_>, class: u32) -> Access {
        let tag = vm.class_tags_rc.get(class as usize).copied().unwrap_or(0);
        let atom = matches!(tag, 0x08..=0x0b);
        if (!atom && tag != 0x20) || vm.class_is_client(class) || vm.is_image_family(class) {
            return Access::Generic;
        }
        let id = self.field;
        if atom {
            if id == vm.x_id {
                return Access::Coordinate { axis: 0, tag };
            }
            if id == vm.y_id {
                return Access::Coordinate { axis: 1, tag };
            }
            if id == vm.z_id {
                return Access::Coordinate { axis: 2, tag };
            }
            if id == vm.contents_id {
                return Access::Contents(tag);
            }
            if id == vm.loc_id_spatial {
                return Access::Location(tag);
            }
            if id == vm.type_field {
                return Access::Type;
            }
        }
        if !vm.is_plain_field(class, id) {
            return Access::Generic;
        }
        let dyn_name;
        let name = match vm.strings.get(id as usize) {
            Some(s) => Some(s.as_str()),
            None => {
                dyn_name = vm.string_of(id);
                (!dyn_name.is_empty()).then_some(dyn_name.as_str())
            }
        };
        if atom
            && (vm.world.pixel_fields.is_bounds_field(id)
                || name.is_some_and(super::state::is_bounds_field_name))
        {
            return Access::Generic;
        }
        let writable = id != vm.client_field
            && !vm.is_matrix_alpha_field(id)
            && name.is_none_or(|s| !super::builtin_vars::is_rule_var(s));
        let coerced = atom && name.is_some_and(is_coerced_atom_var);
        let visual = atom && name.is_some_and(is_visual_field_name);
        Access::Ordinary {
            default: class_default_value(&vm.class_defaults, &vm.class_tags_rc, class, id),
            writable,
            is_atom: atom,
            coerced,
            visual,
        }
    }

    pub(super) fn read(
        &self,
        vm: &Vm<'_>,
        f: &Frame,
        stack: &[Val],
        scratch: &ScratchValues,
    ) -> Result<Val, String> {
        let receiver = self.eval_receiver(vm, f, stack, scratch)?;
        let var = Var::Field(self.field);
        let resolved = if receiver.tag == 0x29 {
            let objects = f.objects.borrow();
            objects.get(receiver.data as usize).and_then(|slot| {
                let access = self.class_access(vm, receiver, slot.class_id)?;
                let value = match access {
                    Access::Ordinary { default, .. } => {
                        Some(self.ordinary_value(&slot.fields, default))
                    }
                    Access::Coordinate { axis, tag: 0x0A } => {
                        let (x, y, z) = f.world.grid.borrow().positions.get(&receiver.data).copied().unwrap_or_default();
                        Some(Val::num([x, y, z][axis as usize] as f32))
                    }
                    Access::Coordinate { axis, tag: 0x08 | 0x09 } => {
                        let coords = slot
                            .fields
                            .get(&f.loc_id_spatial)
                            .filter(|loc| loc.tag == 0x29)
                            .and_then(|loc| {
                                let loc_slot = objects.get(loc.data as usize)?;
                                (vm.class_tags_rc.get(loc_slot.class_id as usize) == Some(&0x0A))
                                    .then(|| f.world.grid.borrow().positions.get(&loc.data).copied())
                                    .flatten()
                            })
                            .unwrap_or_default();
                        Some(Val::num([coords.0, coords.1, coords.2][axis as usize] as f32))
                    }
                    Access::Location(_) | Access::Type => {
                        slot.fields.get_hint(self.field, &self.position).filter(|v| v.tag != 0)
                    }
                    _ => None,
                };
                Some((access, value))
            })
        } else {
            None
        };
        let Some((access, cached_val)) = resolved else {
            return vm.read_scratch_target(f, stack, scratch, &var);
        };
        let out = match access {
            Access::Ordinary { .. } => cached_val.unwrap_or_else(Val::null),
            Access::Coordinate { axis, .. } => match cached_val {
                Some(v) => v,
                None => {
                    let (x, y, z) = atom_coords(f, receiver.data).unwrap_or_default();
                    Val::num([x, y, z][axis as usize] as f32)
                }
            },
            Access::Contents(tag) => atom_contents(f, receiver.data, tag),
            Access::Location(_) | Access::Type => match cached_val {
                Some(v) => v,
                None => return vm.read_scratch_target(f, stack, scratch, &var),
            },
            Access::Generic => return vm.read_scratch_target(f, stack, scratch, &var),
        };
        let out = live_val(f, out);
        if vm.debug.scratch || matches!(scratch.get(0).tag, 0x28 | 0x29) {
            vm.scratch_replace(f, stack, scratch, 0, out);
        }
        Ok(out)
    }

    fn ordinary_value(&self, fields: &super::state::Fields, default: Option<Val>) -> Val {
        fields.get_hint(self.field, &self.position).or(default).unwrap_or_else(Val::null)
    }

    pub(super) fn numeric_read(&self, vm: &Vm<'_>, f: &Frame, cache: Val) -> Result<(f32, Val), NumericFieldExit> {
        use NumericFieldExit::*;
        // A transition from an owned cache value can synchronously release it.
        // Only a null cache or the already-rooted src can be changed by this helper.
        let receiver = match self.receiver {
            Receiver::Implicit => cache,
            Receiver::Slot(Slot::Src) if cache == Val::null() || cache == f.src => f.src,
            _ => return Err(ReceiverMode),
        };
        if receiver == Val::null() {
            return Err(NullReceiver);
        }
        if receiver.tag != 0x29 {
            return Err(ReceiverTag);
        }
        let objects = f.objects.try_borrow().map_err(|_| BorrowConflict)?;
        let slot = objects.get(receiver.data as usize).ok_or(DeadReceiver)?;
        if slot.class_id == DELETED_CLASS {
            return Err(DeadReceiver);
        }
        let default = match self.class_access(vm, receiver, slot.class_id).ok_or(SpecialReceiver)? {
            Access::Ordinary { default, .. } => default,
            Access::Coordinate { .. } => return Err(CoordinateField),
            Access::Contents(_) => return Err(ContentsField),
            Access::Location(_) => return Err(LocationField),
            Access::Type => return Err(TypeField),
            Access::Generic => return Err(SpecialField),
        };
        let value = self.ordinary_value(&slot.fields, default);
        if value == Val::null() {
            return Err(NullValue);
        }
        if value.tag != 0x2a {
            return Err(NonnumericValue);
        }
        let number = value.as_f32();
        if !number.is_finite() {
            return Err(NonfiniteValue);
        }
        Ok((number, receiver))
    }

    pub(super) fn write(
        &self,
        vm: &Vm<'_>,
        f: &mut Frame,
        stack: &[Val],
        scratch: &ScratchValues,
        value: Val,
        keep_expr: bool,
        depth: usize,
    ) -> Result<(), String> {
        let expr_values = [value];
        let _expr = (keep_expr && matches!(value.tag, 0x28 | 0x29))
            .then(|| BorrowedValueRoots::stack(&expr_values, &vm.world.ref_counts));
        if vm.debug.scratch || matches!(scratch.get(0).tag, 0x28 | 0x29) {
            vm.scratch_replace(f, stack, scratch, 0, value);
        } else {
            scratch.replace(0, value);
        }
        let receiver = match &self.receiver {
            Receiver::Implicit => f.cache.get(),
            Receiver::Slot(base) if !vm.debug.scratch => {
                let receiver = base.read(vm, f)?;
                vm.replace_cache(f, stack, receiver);
                receiver
            }
            _ => {
                let assigned = [scratch.take(0)];
                let temporary = matches!(assigned[0].tag, 0x28 | 0x29)
                    .then(|| BorrowedValueRoots::stack(&assigned, &vm.world.ref_counts));
                let receiver = self.eval_receiver(vm, f, stack, scratch)?;
                if vm.debug.scratch || matches!(scratch.get(0).tag, 0x28 | 0x29) {
                    vm.scratch_replace(f, stack, scratch, 0, assigned[0]);
                } else {
                    scratch.replace(0, assigned[0]);
                }
                drop(temporary);
                receiver
            }
        };
        if !matches!(self.receiver, Receiver::Implicit) && matches!(receiver.tag, 0x00 | 0x06 | 0x2a) {
            return Err(format!(
                "Cannot modify {}.{}.",
                vm.describe_arg(f, receiver),
                vm.string_of(self.field)
            ));
        }
        if receiver.tag == 0x29 {
            let mut objects = f.objects.borrow_mut();
            let resolved = objects.get_mut(receiver.data as usize).and_then(|slot| {
                let access = self.class_access(vm, receiver, slot.class_id)?;
                if let Access::Ordinary { writable: true, is_atom, coerced, .. } = access
                    && !(is_atom && coerced)
                {
                    slot.fields.insert_hint(self.field, value, &self.position);
                    return Some((access, true));
                }
                Some((access, false))
            });
            drop(objects);
            if let Some((access, written)) = resolved {
                match access {
                    Access::Ordinary { writable: true, visual, .. } => {
                        if !written {
                            let val = coerce_atom_var(f, receiver.data as usize, self.field, value);
                            if let Some(slot) = f.objects.borrow_mut().get_mut(receiver.data as usize) {
                                slot.fields.insert_hint(self.field, val, &self.position);
                            }
                        }
                        if visual && f.world.journal_enabled.get() {
                            f.world.note_mutation(MapMutation::Visual(receiver.data));
                        }
                        if vm.world.ref_counts.borrow().has_zero() {
                            vm.with_operand_roots(stack, || vm.settle_zero_queue_in_frame(f, stack, Val::null()));
                        }
                        return Ok(());
                    }
                    Access::Location(0x08 | 0x09) => {
                        vm.with_operand_roots(stack, || {
                            set_loc(f, receiver.data, value);
                            if vm.world.ref_counts.borrow().has_zero() {
                                vm.settle_zero_queue_in_frame(f, stack, Val::null());
                            }
                        });
                        return Ok(());
                    }
                    Access::Contents(0x08..=0x0a) => {
                        return vm.with_operand_roots(stack, || {
                            vm.replace_contents(f, receiver.data, value)?;
                            if vm.world.ref_counts.borrow().has_zero() {
                                vm.settle_zero_queue_in_frame(f, stack, Val::null());
                            }
                            Ok(())
                        });
                    }
                    _ => {}
                }
            }
        }
        vm.with_operand_roots(stack, || vm.assign_scratch(f, scratch, Var::Field(self.field), value, depth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::AM_SRC;
    use crate::runtime::with_test_vm;

    #[test]
    fn field_site_caches_plain_reads_writes_and_updates_position_hint() {
        with_test_vm(|vm| {
            let field_a = vm.alloc_name("hp");
            let field_b = vm.alloc_name("armor");
            vm.plain_class_fields.set(vec![[field_a, field_b].into_iter().collect()]).ok();
            let obj1 = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                class_id: 0,
                fields: vec![(field_a, Val::num(10.0))].into(),
                created: 1,
            });
            let obj2 = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                class_id: 0,
                fields: vec![(0, Val::num(1.0)), (1, Val::num(2.0)), (field_a, Val::num(20.0)), (field_b, Val::num(5.0))].into(),
                created: 2,
            });
            let mut frame = vm.standalone_frame(Val::object(obj1), 0);
            let scratch = ScratchValues::new();
            let mut words = vec![0; 63];
            words.extend([0x33, AM_SET_CACHE, AM_SRC, field_a, 0x35, AM_SET_CACHE, AM_SRC, field_a]);
            let sites = FieldSites::new(&words);
            let read = sites.at(&words, 63).expect("read site");
            let write = sites.at(&words, 67).expect("write site");
            assert!(sites.at(&words, 64).is_none());

            assert_eq!(read.read(vm, &frame, &[], &scratch), Ok(Val::num(10.0)));
            frame.src = Val::object(obj2);
            assert_eq!(read.read(vm, &frame, &[], &scratch), Ok(Val::num(20.0)));
            write.write(vm, &mut frame, &[], &scratch, Val::num(99.0), false, 0).unwrap();
            assert_eq!(read.read(vm, &frame, &[], &scratch), Ok(Val::num(99.0)));

            // Null receiver returns the exact runtime error.
            frame.src = Val::null();
            assert_eq!(
                write.write(vm, &mut frame, &[], &scratch, Val::num(1.0), false, 0),
                Err("Cannot modify null.hp.".into())
            );
        });
    }

    #[test]
    fn bounds_fields_never_bypass_overhang_updates_even_if_marked_plain() {
        with_test_vm(|vm| {
            let pf = vm.world.pixel_fields;
            let bounds = [
                pf.bound_width,
                pf.bound_height,
                pf.bound_x,
                pf.bound_y,
                pf.step_x,
                pf.step_y,
            ];
            assert!(bounds.iter().all(|&id| id != u32::MAX));
            // Intentionally mark all 6 bounds/step fields as "plain" on both
            // class 0 (/datum) and class 1 (/obj) to prove FieldSite::resolve()
            // independently refuses direct writes for atom bounds fields.
            let plain: std::collections::HashSet<u32> = bounds.into_iter().collect();
            vm.plain_class_fields.set(vec![plain.clone(), plain]).ok();

            // Populate a 3x3 turf grid (class 2 = /turf) and place a movable
            // /obj (class 1) on (1, 1, 1).
            let mut turfs = Vec::with_capacity(9);
            let mut positions = std::collections::HashMap::new();
            for y in 1..=3 {
                for x in 1..=3 {
                    let tid = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                        class_id: 2,
                        fields: Default::default(),
                        created: 1,
                    });
                    turfs.push(tid);
                    positions.insert(tid, (x, y, 1));
                }
            }
            let turf_1_1 = turfs[0];
            let turf_2_1 = turfs[1];
            let turf_1_2 = turfs[3];
            *vm.world.grid.borrow_mut() = super::super::state::MapGrid {
                dimensions: (3, 3, 1),
                turfs,
                positions,
            };
            let movable = vm.objects.borrow_mut().push(super::super::state::ObjSlot {
                class_id: 1,
                fields: Default::default(),
                created: 2,
            });
            let mut frame = vm.standalone_frame(Val::object(movable), 0);
            set_loc(&frame, movable, Val::object(turf_1_1));

            let mut words = vec![0; 63];
            for &id in &bounds {
                words.extend([0x35, AM_SET_CACHE, AM_SRC, id]);
            }
            let sites = FieldSites::new(&words);
            let field_sites: Vec<_> = (0..bounds.len())
                .map(|i| sites.at(&words, 63 + i * 4).expect("bounds write site"))
                .collect();

            // Non-atom /datum (class 0) keeps Ordinary access; /obj (class 1) must fall back to Generic.
            for site in &field_sites {
                assert!(matches!(site.resolve(vm, 0), Access::Ordinary { .. }));
                assert!(matches!(site.resolve(vm, 1), Access::Generic));
            }

            let scratch = ScratchValues::new();
            let bw_site = field_sites[0];
            let bh_site = field_sites[1];
            let sx_site = field_sites[4];

            // Growing bound_width via FieldSite::write must register overhang on (2, 1).
            bw_site.write(vm, &mut frame, &[], &scratch, Val::num(64.0), false, 0).unwrap();
            assert_eq!(vm.contents.borrow().overhangs_of(turf_2_1), &[movable]);
            assert!(vm.contents.borrow().overhangs_of(turf_1_2).is_empty());

            // Shrinking bound_width back to 32 must clear the overhang.
            bw_site.write(vm, &mut frame, &[], &scratch, Val::num(32.0), false, 0).unwrap();
            assert!(vm.contents.borrow().overhangs_of(turf_2_1).is_empty());

            // Offsetting step_x must register overhang on (2, 1).
            sx_site.write(vm, &mut frame, &[], &scratch, Val::num(16.0), false, 0).unwrap();
            assert_eq!(vm.contents.borrow().overhangs_of(turf_2_1), &[movable]);

            // Resetting step_x and growing bound_height must move the overhang to (1, 2).
            sx_site.write(vm, &mut frame, &[], &scratch, Val::num(0.0), false, 0).unwrap();
            bh_site.write(vm, &mut frame, &[], &scratch, Val::num(64.0), false, 0).unwrap();
            assert!(vm.contents.borrow().overhangs_of(turf_2_1).is_empty());
            assert_eq!(vm.contents.borrow().overhangs_of(turf_1_2), &[movable]);
        });
    }
}
