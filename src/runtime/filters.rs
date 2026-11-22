//! `filter()` values and atom `filters` lists, as far as server code observes them
//! (tests/probes_diff/filterprobe). Rendering filters is the client's job.
//!
//! dd.exe behaviour: `filter(type = "blur", size = 2)` is a non-null value whose vars
//! read back (`F.type` is the text "blur", `F.size` 2) and which prints as "". An
//! unknown type gives null. Adding a filter to `A.filters` stores a copy (the entry
//! is not `== F`) that prints as `name.filters[i]`, and changing that entry's vars
//! changes the atom's filter. Assigning `A.filters` (a list, one filter or null)
//! replaces the whole list with copies; `A.filters = null` leaves an empty list.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::state::*;

/// The `builtin_types` path that marks a filter object. It is not a type path, so
/// `istype(F, /dm_filter)` and `istype(F, /datum)` stay false as in dd.exe.
pub(crate) const FILTER_PATH: &str = "filter";

const TYPES: &[&str] = &[
    "alpha", "angular_blur", "bloom", "blur", "color", "displace", "drop_shadow", "layer",
    "motion_blur", "outline", "radial_blur", "rays", "ripple", "wave",
];

/// Filter types with an x/y offset or centre, which read as 0 when not given.
const XY_TYPES: &[&str] = &[
    "alpha", "angular_blur", "displace", "drop_shadow", "layer", "motion_blur", "radial_blur",
    "rays", "ripple", "wave",
];

thread_local! {
    /// Attached filter object -> the atom whose `filters` holds it.
    static OWNERS: RefCell<HashMap<u32, u32>> = RefCell::new(HashMap::new());
    /// Params named by the original `filter()` call. `filter()` materialises x/y
    /// zeros for server-side reads, but the wire still needs the engine's
    /// defaults for a drop shadow that did not name them.
    static EXPLICIT: RefCell<HashMap<u32, HashSet<String>>> = RefCell::new(HashMap::new());
}

impl Vm<'_> {
    /// Whether `var` is the `filters` var of an atom or image-family object.
    pub(crate) fn is_filters_var(&self, f: &Frame, var: &Var) -> bool {
        let Var::Field(id) = *var else { return false };
        if self.string_of(id) != "filters" {
            return false;
        }
        field_target(f).is_some_and(|owner| self.has_appearance_var(f, Val::object(owner as u32)))
    }

    /// The atom whose `filters` holds this attached filter.
    pub(crate) fn filter_owner(&self, v: Val) -> Option<u32> {
        OWNERS.with(|o| o.borrow().get(&v.data).copied())
    }

    pub(crate) fn is_filter(&self, v: Val) -> bool {
        v.tag == 0x29 && self.builtin_types.borrow().get(&v.data).is_some_and(|t| t.path == FILTER_PATH)
    }

    /// Whether the DM `filter()` call named this parameter. Materialised x/y
    /// zeros are deliberately not treated as explicit.
    pub(crate) fn filter_has_param(&self, v: Val, name: &str) -> bool {
        EXPLICIT.with(|e| e.borrow().get(&v.data).is_some_and(|params| params.contains(name)))
    }

    fn filter_object(&self, f: &Frame, params: Vec<(u32, Val)>, explicit: HashSet<String>) -> Val {
        let mut fields = Fields::default();
        for (id, value) in params {
            fields.insert(id, value);
        }
        let class_id = self.builtin_class(FILTER_PATH, &mut fields);
        let mut objects = f.objects.borrow_mut();
        let id = objects.len() as u32;
        objects.push(ObjSlot { class_id, fields, created: alloc_creation_seq(&f.world) });
        drop(objects);
        self.register_builtin(id, FILTER_PATH);
        EXPLICIT.with(|e| { e.borrow_mut().insert(id, explicit); });
        Val::object(id)
    }

    /// `filter(type = ..., param = ...)` from its named-argument list.
    pub(crate) fn make_filter(&self, f: &Frame, args: Val) -> Val {
        if args.tag != 0x28 {
            return Val::null();
        }
        let lists = f.lists();
        let mut params: Vec<(u32, Val)> = Vec::new();
        let mut explicit = HashSet::new();
        let mut kind = None;
        for key in lists.items(args.data) {
            let Some(value) = lists.get(args.data, key) else { continue };
            let name = self.render_val(&key);
            if name == "type" {
                kind = Some(self.render_val(&value));
                params.push((self.type_field, value));
            } else {
                params.push((self.alloc_string(name.clone()), value));
            }
            explicit.insert(name);
        }
        let Some(kind) = kind.filter(|k| TYPES.contains(&k.as_str())) else {
            return Val::null();
        };
        if XY_TYPES.contains(&kind.as_str()) {
            for axis in ["x", "y"] {
                let id = self.alloc_string(axis.to_owned());
                if !params.iter().any(|(k, _)| *k == id) {
                    params.push((id, Val::num(0.0)));
                }
            }
        }
        self.filter_object(f, params, explicit)
    }

    /// A copy of filter `v` held by `owner`'s filters list.
    fn attached_copy(&self, f: &Frame, owner: u32, v: Val) -> Val {
        let params: Vec<(u32, Val)> = f.objects.borrow().get(v.data as usize)
            .map(|slot| slot.fields.entries().collect())
            .unwrap_or_default();
        let explicit = EXPLICIT.with(|e| e.borrow().get(&v.data).cloned().unwrap_or_default());
        let copy = self.filter_object(f, params, explicit);
        OWNERS.with(|o| o.borrow_mut().insert(copy.data, owner));
        copy
    }

    /// The copies of the filters in `value` (one filter or a list of them).
    fn filter_copies(&self, f: &Frame, owner: u32, value: Val) -> Vec<Val> {
        let items = if value.tag == 0x28 { f.list_items(value.data) } else { vec![value] };
        items.into_iter().filter(|v| self.is_filter(*v)).map(|v| self.attached_copy(f, owner, v)).collect()
    }

    /// `A.filters += x`: appends copies to A's filters list.
    pub(crate) fn add_filters(&self, f: &Frame, owner: u32, list: Val, value: Val) {
        if list.tag != 0x28 {
            return;
        }
        let copies = self.filter_copies(f, owner, value);
        f.lists().append(list.data, &copies, &[]);
    }

    /// `A.filters = x`: a fresh list of copies (empty for null).
    pub(crate) fn filters_list_for(&self, f: &Frame, owner: u32, value: Val) -> Val {
        let copies = self.filter_copies(f, owner, value);
        Val { tag: 0x28, data: f.push_list(copies) }
    }

    /// How a filter prints: "" on its own, `name.filters[i]` once in a list.
    pub(crate) fn filter_text(&self, v: Val) -> String {
        let Some(owner) = OWNERS.with(|o| o.borrow().get(&v.data).copied()) else {
            return String::new();
        };
        let owner_val = Val::object(owner);
        let name = self.field_by_name(owner_val, "name").map(|n| self.render_val(&n)).unwrap_or_default();
        let list = self.field_by_name(owner_val, "filters").filter(|l| l.tag == 0x28);
        let index = list
            .map(|l| self.lists().items(l.data))
            .and_then(|items| items.iter().position(|item| *item == v))
            .map_or(0, |i| i + 1);
        format!("{name}.filters[{index}]")
    }
}
