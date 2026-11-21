//! Appearances and `/mutable_appearance`.
//!
//! The DM reference ("appearance var (atom)", "mutable appearance") plus dd.exe probes:
//!
//! - `new /mutable_appearance(source)` copies the appearance of `source`, which may be
//!   an atom, an image, a mutable appearance or an appearance value. That includes
//!   `density` and `dir`. With no source, the class defaults stand (layer -1, dir 2,
//!   alpha 255, plane 0).
//! - Reading `x.appearance` on an atom, image or mutable appearance gives an immutable
//!   appearance value. It is not a datum or an image, and it prints as "". Equal
//!   appearances are shared, so `A.appearance == B.appearance` holds when they match.
//! - Assigning `x.appearance = y` copies the appearance var list (`APPEARANCE_VARS`)
//!   from `y`. When `y` is a mutable appearance, `density`, `dir`, `screen_loc` and
//!   `verbs` are copied too.
//!
//! Appearance values use the `APPEARANCE` tag and index `Vm::appearances`. The value
//! is interned on the sorted (var id, value) list, so list-valued vars such as
//! `overlays` compare by list identity, not contents. That divergence is accepted for
//! now.

use super::state::*;
use std::collections::HashMap;

/// Value tag for an immutable appearance (index into `Vm::appearances`).
pub(crate) const APPEARANCE: u8 = 0x3A;

/// Vars that assigning `appearance` copies, per the DM reference.
const APPEARANCE_VARS: &[&str] = &[
    "alpha", "appearance_flags", "blend_mode", "color", "desc", "gender", "icon",
    "icon_state", "icon_w", "icon_z", "invisibility", "infra_luminosity", "filters", "layer",
    "luminosity", "maptext", "maptext_width", "maptext_height", "maptext_x", "maptext_y",
    "mouse_over_pointer", "mouse_drag_pointer", "mouse_drop_pointer", "mouse_drop_zone",
    "mouse_opacity", "name", "opacity", "overlays", "override", "pixel_x", "pixel_y",
    "pixel_w", "pixel_z", "plane", "render_source", "render_target", "suffix", "text",
    "transform", "underlays", "vis_flags",
];

/// Also part of an appearance, but only copied from a mutable appearance (and by
/// `new /mutable_appearance(src)`).
const MUTABLE_EXTRA_VARS: &[&str] = &["density", "dir", "screen_loc", "verbs"];

#[derive(Default)]
pub(crate) struct AppearanceStore {
    pub(crate) entries: Vec<Fields>,
    index: HashMap<Vec<(u32, u8, u32)>, u32>,
}

impl<'a> Vm<'a> {
    fn var_ids(&self, names: &[&str]) -> Vec<u32> {
        names.iter().map(|n| self.alloc_string((*n).to_owned())).collect()
    }

    /// `/image`, `/mutable_appearance` and their subtypes.
    pub(crate) fn is_image_family(&self, class_id: u32) -> bool {
        let mut c = Some(class_id as usize);
        for _ in 0..64 {
            let Some(id) = c else { return false };
            match self.class_paths.get(id).map(String::as_str) {
                Some("/image" | "/mutable_appearance") => return true,
                None => return false,
                _ => {}
            }
            c = self.class_parents.get(id).copied().filter(|&p| p != 0xFFFF).map(|p| p as usize);
        }
        false
    }

    fn is_mutable_appearance(&self, f: &Frame, v: Val) -> bool {
        let class = (v.tag == 0x29).then(|| f.objects.borrow().get(v.data as usize).map(|o| o.class_id)).flatten();
        let mut c = class.map(|c| c as usize);
        for _ in 0..64 {
            let Some(id) = c else { return false };
            if self.class_paths.get(id).is_some_and(|p| p == "/mutable_appearance") {
                return true;
            }
            c = self.class_parents.get(id).copied().filter(|&p| p != 0xFFFF).map(|p| p as usize);
        }
        false
    }

    /// The value of var `id` on an object (own field, else class default) or on an
    /// appearance value.
    fn appearance_source_var(&self, f: &Frame, source: Val, id: u32) -> Option<Val> {
        match source.tag {
            0x29 => {
                let objects = f.objects.borrow();
                let slot = objects.get(source.data as usize)?;
                object_field_from(slot, id, &self.class_defaults, self.class_tags_rc.as_slice())
            }
            APPEARANCE => self.appearances.borrow().entries.get(source.data as usize)?.get(&id).copied(),
            _ => None,
        }
    }

    fn copy_appearance_vars(&self, f: &Frame, target: u32, source: Val, with_mutable_extras: bool) {
        let mut ids = self.var_ids(APPEARANCE_VARS);
        if with_mutable_extras {
            ids.extend(self.var_ids(MUTABLE_EXTRA_VARS));
        }
        let values: Vec<(u32, Val)> = ids.into_iter()
            .filter_map(|id| self.appearance_source_var(f, source, id).map(|v| (id, v)))
            .collect();
        if let Some(slot) = f.objects.borrow_mut().get_mut(target as usize) {
            for (id, v) in values {
                slot.fields.insert(id, v);
            }
        }
    }

    /// Built-in `New` for the image family: `new /mutable_appearance(source)` copies
    /// `source`'s appearance. Returns None when `src` isn't a mutable appearance.
    pub(crate) fn image_builtin_new(&self, src: Val, argv: &[Val], f: &Frame) -> Option<Result<Val, String>> {
        if !self.is_mutable_appearance(f, src) {
            // `..()` from an /image New override: the built-in takes image()'s
            // arguments. Named arguments of the DM New are bound to its
            // parameters by now, so `..()` forwards them positionally.
            if self.is_image_value(f, src) {
                return Some(self.apply_image_args(f, src.data, argv, &[]).map(|()| Val::null()));
            }
            return None;
        }
        if let Some(&source) = argv.first()
            && matches!(source.tag, 0x29 | APPEARANCE)
        {
            self.copy_appearance_vars(f, src.data, source, true);
        }
        Some(Ok(Val::null()))
    }

    /// `x.appearance` on an atom, image or mutable appearance: the interned appearance.
    pub(crate) fn read_appearance(&self, f: &Frame, owner: Val) -> Val {
        let mut ids = self.var_ids(APPEARANCE_VARS);
        ids.extend(self.var_ids(MUTABLE_EXTRA_VARS));
        let mut fields: Vec<(u32, Val)> = ids.into_iter()
            .filter_map(|id| self.appearance_source_var(f, owner, id).map(|v| (id, v)))
            .collect();
        fields.sort_by_key(|(id, _)| *id);
        let key: Vec<(u32, u8, u32)> = fields.iter().map(|(id, v)| (*id, v.tag, v.data)).collect();
        let mut store = self.appearances.borrow_mut();
        if let Some(&id) = store.index.get(&key) {
            return Val { tag: APPEARANCE, data: id };
        }
        let id = store.entries.len() as u32;
        store.entries.push(fields.into());
        store.index.insert(key, id);
        Val { tag: APPEARANCE, data: id }
    }

    /// `x.appearance = value`.
    pub(crate) fn write_appearance(&self, f: &Frame, owner: u32, value: Val) {
        let extras = self.is_mutable_appearance(f, value);
        if matches!(value.tag, 0x29 | APPEARANCE) {
            self.copy_appearance_vars(f, owner, value, extras);
        }
    }

    /// A var read on an appearance value.
    pub(crate) fn appearance_field(&self, value: Val, id: u32) -> Val {
        self.appearances.borrow().entries.get(value.data as usize)
            .and_then(|m| m.get(&id).copied())
            .unwrap_or_else(Val::null)
    }

    pub(crate) fn appearance_id(&self) -> u32 {
        if self.appearance_var.get() == u32::MAX {
            self.appearance_var.set(self.alloc_string("appearance".to_owned()));
        }
        self.appearance_var.get()
    }

    /// String ids of overlays, underlays, verbs, filters, vis_contents, vis_locs,
    /// group and locs, interned once.
    pub(crate) fn special_list_ids(&self) -> [u32; 8] {
        self.overlay_vars.get().unwrap_or_else(|| {
            let ids = ["overlays", "underlays", "verbs", "filters", "vis_contents", "vis_locs", "group", "locs"]
                .map(|name| self.alloc_string(name.to_owned()));
            self.overlay_vars.set(Some(ids));
            ids
        })
    }

    /// `overlays` / `underlays` / `verbs` / `filters` on an atom or image-family
    /// object are always lists in dd.exe. Create the empty list the first time a
    /// null one is read.
    pub(crate) fn ensure_overlay_list(&self, f: &Frame, var: &Var) {
        let Var::Field(id) = *var else { return };
        let ids = self.special_list_ids();
        let [over, under, verbs, filters, ..] = ids;
        if id != over && id != under && id != verbs && id != filters {
            if ids[4..].contains(&id) {
                self.ensure_special_list(f, id);
            }
            return;
        }
        let Some(owner) = field_target(f) else { return };
        if !self.has_appearance_var(f, Val::object(owner as u32)) {
            return;
        }
        let missing = f.objects.borrow().get(owner)
            .and_then(|o| object_field(f, o, id))
            .is_none_or(|v| v.tag == 0);
        if missing {
            let list = f.push_list(Vec::new());
            if let Some(slot) = f.objects.borrow_mut().get_mut(owner) {
                slot.fields.insert(id, Val { tag: 0x28, data: list });
            }
            return;
        }
        if id != verbs {
            return;
        }
        // A class with verb procs has one `verbs` list in its defaults, and every
        // instance starts out pointing at it. dd.exe keeps the list per object
        // (`A.verbs += X` leaves another instance's verbs alone), so hand out a
        // private copy the first time an object's still-shared list is read.
        let shared = f.objects.borrow().get(owner).and_then(|o| {
            let default = class_default_value(
                f.class_defaults.as_slice(),
                f.class_tags.as_slice(),
                o.class_id,
                id,
            )?;
            if default.tag != 0x28 {
                return None;
            }
            match o.fields.get(&id).copied() {
                None => Some(default.data),
                Some(own) if own == default => Some(own.data),
                _ => None,
            }
        });
        if let Some(shared) = shared {
            let items = f.dmlists.borrow().get(shared as usize).cloned().unwrap_or_default();
            let list = f.push_list(items);
            if let Some(slot) = f.objects.borrow_mut().get_mut(owner) {
                slot.fields.insert(id, Val { tag: 0x28, data: list });
            }
        }
    }

    /// The other built-in list vars, read through `ensure_overlay_list`
    /// (dd.exe, tests/probes_diff/atomlists and builtinwrites T7):
    /// `vis_contents` (atoms and images) and mob `group` start as empty lists;
    /// `vis_locs` and movable `locs` are computed snapshots.
    fn ensure_special_list(&self, f: &Frame, id: u32) {
        let ids = self.special_list_ids();
        let name = match ids[4..].iter().position(|&known| known == id) {
            Some(0) => "vis_contents",
            Some(1) => "vis_locs",
            Some(2) => "group",
            Some(3) => "locs",
            _ => return,
        };
        let Some(owner) = field_target(f) else { return };
        let tag = object_tag(f, owner as u32);
        let items = match name {
            "vis_contents" | "group" => {
                let applies = if name == "group" {
                    tag == 0x08
                } else {
                    tag != 0x0B && self.has_appearance_var(f, Val::object(owner as u32))
                };
                let missing = f.objects.borrow().get(owner)
                    .and_then(|o| object_field(f, o, id))
                    .is_none_or(|v| v.tag != 0x28);
                if !applies || !missing {
                    return;
                }
                Vec::new()
            }
            "vis_locs" if matches!(tag, 0x08..=0x0A) || self.has_appearance_var(f, Val::object(owner as u32)) => {
                self.vis_locs_of(f, owner as u32)
            }
            "locs" if matches!(tag, 0x08 | 0x09) => self.locs_of(f, owner as u32),
            _ => return,
        };
        let list = f.push_list(items);
        if let Some(slot) = f.objects.borrow_mut().get_mut(owner) {
            slot.fields.insert(id, Val { tag: 0x28, data: list });
        }
    }

    /// Each live atom's non-empty `vis_contents` list, as (owner, list id), in
    /// owner order. Every store into `vis_contents` (`=`, `+=`, `|=`, ...) goes
    /// through `assign_vis_contents`, which registers the list in `Vm::vis_lists`,
    /// so this never scans the object table. Empty and dead entries are dropped;
    /// a later store registers the list again. (A list filled only through
    /// `vis_contents.Add()` is not seen.)
    fn vis_contents_lists(&self, f: &Frame) -> Vec<(u32, u32)> {
        let id = self.special_list_ids()[4];
        let objects = f.objects.borrow();
        let mut out: Vec<(u32, u32)> = Vec::new();
        self.vis_lists.borrow_mut().lists.retain(|&owner, &mut list| {
            let current = objects.get(owner as usize)
                .filter(|slot| slot.class_id != super::state::DELETED_CLASS)
                .and_then(|slot| slot.fields.get(&id).copied());
            let live = current == Some(Val { tag: 0x28, data: list }) && f.lists().len(list) > 0;
            if live {
                out.push((owner, list));
            }
            live
        });
        out.sort_unstable();
        out
    }

    /// Record that `owner` keeps its `vis_contents` in `list`, holding `items`.
    pub(crate) fn register_vis_list(&self, owner: u32, list: u32, items: &[Val]) {
        let mut vis = self.vis_lists.borrow_mut();
        vis.lists.insert(owner, list);
        vis.members.extend(items.iter().filter(|v| v.tag == 0x29).map(|v| v.data));
    }

    fn was_vis_member(&self, atom: u32) -> bool {
        self.vis_lists.borrow().members.contains(&atom)
    }

    /// `A.vis_locs`: every atom whose `vis_contents` holds A.
    fn vis_locs_of(&self, f: &Frame, atom: u32) -> Vec<Val> {
        if !self.was_vis_member(atom) {
            return Vec::new();
        }
        let target = Val::object(atom);
        self.vis_contents_lists(f).into_iter()
            .filter(|&(_, list)| f.lists().contains(list, target))
            .map(|(owner, _)| Val::object(owner))
            .collect()
    }

    /// `A.vis_locs = null` takes A out of every `vis_contents`.
    pub(crate) fn clear_vis_locs(&self, f: &Frame, atom: u32) {
        if !self.was_vis_member(atom) {
            return;
        }
        let target = Val::object(atom);
        for (owner, list) in self.vis_contents_lists(f) {
            if f.lists().contains(list, target) {
                let items: Vec<Val> = f.lists().items(list).into_iter().filter(|v| *v != target).collect();
                f.lists().replace_items(list, items);
                f.world.note_mutation(MapMutation::Visual(owner));
            }
        }
    }

    /// The items a `vis_contents` list keeps from `items`: atoms (and images),
    /// once each, in order (dd.exe ignores anything else without an error).
    pub(crate) fn vis_contents_items(&self, f: &Frame, items: Vec<Val>) -> Vec<Val> {
        let mut out: Vec<Val> = Vec::with_capacity(items.len());
        for v in items {
            if self.has_appearance_var(f, v) && !out.contains(&v) {
                out.push(v);
            }
        }
        out
    }

    /// A movable's `locs`: the turfs its bounding box covers on the map, its loc
    /// alone inside a container, nothing in nullspace (dd.exe, atomlists T7).
    fn locs_of(&self, f: &Frame, atom: u32) -> Vec<Val> {
        let Some(loc) = object_loc(f, atom) else { return Vec::new() };
        if object_tag(f, loc) != 0x0A {
            return vec![Val::object(loc)];
        }
        let Some((tx, ty, tz)) = f.world.grid.borrow().positions.get(&loc).copied() else {
            return vec![Val::object(loc)];
        };
        let num = |name: &str, default: f32| {
            let id = self.alloc_string(name.to_owned());
            f.objects.borrow().get(atom as usize)
                .and_then(|slot| object_field(f, slot, id))
                .filter(|v| v.tag == 0x2A)
                .map_or(default, |v| v.as_f32())
        };
        let (tw, th) = (i32::from(f.world.tile_w).max(1), i32::from(f.world.tile_h).max(1));
        let x0 = (tx - 1) * tw + num("step_x", 0.0) as i32 + num("bound_x", 0.0) as i32;
        let y0 = (ty - 1) * th + num("step_y", 0.0) as i32 + num("bound_y", 0.0) as i32;
        let x1 = x0 + (num("bound_width", tw as f32) as i32).max(1) - 1;
        let y1 = y0 + (num("bound_height", th as f32) as i32).max(1) - 1;
        let (maxx, maxy, _) = f.world.grid.borrow().dimensions;
        let tile = |p: i32, size: i32| p.div_euclid(size) + 1;
        let mut out = Vec::new();
        for y in tile(y0, th).max(1)..=tile(y1, th).min(maxy) {
            for x in tile(x0, tw).max(1)..=tile(x1, tw).min(maxx) {
                if let Some(turf) = self.turf_at(x, y, tz) {
                    out.push(Val::object(turf));
                }
            }
        }
        if out.is_empty() {
            out.push(Val::object(loc));
        }
        out
    }

    /// Built-in defaults for a new image-family object that its class table lacks
    /// (dd.exe: an empty mutable appearance has dir 2, plane 0, alpha 255).
    /// dd.exe: a /mutable_appearance has an `override` var too (imagevars t9).
    pub(crate) fn image_defaults(&self, fields: &mut HashMap<u32, Val>) {
        let defaults = [
            ("dir", 2.0), ("plane", 0.0), ("alpha", 255.0), ("override", 0.0),
            ("pixel_x", 0.0), ("pixel_y", 0.0), ("pixel_w", 0.0), ("pixel_z", 0.0),
        ];
        for (name, value) in defaults {
            fields.entry(self.alloc_string(name.to_owned())).or_insert(Val::num(value));
        }
    }

    /// Build one of BYOND's built-in datum types.
    ///
    /// `/sound`, `/savefile`, `/generator`, `/regex`, `/matrix` and `/database`
    /// are compiled by `dm.exe` as a type-path value rather than a DMB class, so
    /// they are absent from the class table and `new` used to fail on them. They
    /// are ordinary datums with vars, so this creates a real `ObjSlot` with the
    /// documented defaults: every existing var read/write, `vars` and `type`
    /// path works with no special cases elsewhere.
    ///
    /// `path` is either the type path (`/sound`, when the compiler pushes a
    /// string) or the built-in id `0x24` carries (`"0"` for `/savefile`, and so
    /// on); `builtin_path` normalises both.
    ///
    /// Returns `None` for a path this does not model, so the caller can report
    /// an honest gap instead of inventing an object.
    pub(crate) fn builtin_datum_new(
        &self,
        path: &str,
        argv: &[Val],
        f: &Frame,
    ) -> Option<Val> {
        self.builtin_datum_new_named(path, argv, &[], f)
    }

    /// As `builtin_datum_new`, plus named arguments from an assoc arglist
    /// (`sound(f, volume = 40)`), which bind by parameter name.
    pub(crate) fn builtin_datum_new_named(
        &self,
        path: &str,
        argv: &[Val],
        named: &[(String, Val)],
        f: &Frame,
    ) -> Option<Val> {
        // Defaults from the DM reference for each built-in datum. `channel`,
        // `wait` and `repeat` are null until set, which is what dd.exe reports.
        let defaults: &[(&str, Val)] = match path {
            "/sound" => &[
                ("file", Val::null()),
                ("repeat", Val::null()),
                ("wait", Val::null()),
                ("channel", Val::null()),
                ("volume", Val::num(100.0)),
                ("status", Val::num(0.0)),
                ("pan", Val::num(0.0)),
                ("priority", Val::num(0.0)),
                ("x", Val::null()),
                ("y", Val::null()),
                ("z", Val::null()),
                ("falloff", Val::null()),
                ("environment", Val::null()),
            ],
            "/savefile" => &[],
            "/generator" => &[],
            "/regex" => &[],
            // DM reference: the default matrix is the identity.
            "/matrix" => &[
                ("a", Val::num(1.0)),
                ("b", Val::num(0.0)),
                ("c", Val::num(0.0)),
                ("d", Val::num(0.0)),
                ("e", Val::num(1.0)),
                ("f", Val::num(0.0)),
            ],
            "/database" => &[],
            _ => return None,
        };
        let class_tag = match path {
            "/sound" => 0x24u8,
            "/savefile" => 0x24,
            "/generator" => 0x24,
            "/regex" => 0x24,
            "/matrix" => 0x24,
            "/database" => 0x24,
            _ => return None,
        };
        let mut fields: HashMap<u32, Val> = HashMap::new();
        for (name, value) in defaults {
            fields.insert(self.alloc_string((*name).to_owned()), *value);
        }
        // `new /sound(path)` and `sound(path)` take the file first; the second
        // positional argument is `repeat`, matching the DM reference.
        let positional = if path == "/sound" { argv } else { &[] };
        if let Some(&file) = positional.first().filter(|v| v.tag != 0x00) {
            fields.insert(self.alloc_string("file".to_owned()), file);
        }
        if let Some(&repeat) = positional.get(1).filter(|v| v.tag != 0x00) {
            fields.insert(self.alloc_string("repeat".to_owned()), repeat);
        }
        // `sound(file, repeat, wait, channel, volume)` continues positionally
        // from the third slot; every later parameter has a name.
        for (slot, name) in ["wait", "channel", "volume"].iter().enumerate() {
            if let Some(&value) = positional.get(slot + 2).filter(|v| v.tag != 0x00) {
                fields.insert(self.alloc_string((*name).to_owned()), value);
            }
        }
        // `new /matrix(a, b, c, d, e, f)` and `new /matrix(M)`, as /matrix/New does.
        if path == "/matrix" && !argv.is_empty() {
            let source = match argv {
                [m] => self.matrix_components(f, *m),
                [..] if argv.len() == 6 => Some(std::array::from_fn(|i| argv[i].as_f32())),
                _ => None,
            };
            if let Some(m) = source {
                for (name, value) in ["a", "b", "c", "d", "e", "f"].iter().zip(m) {
                    fields.insert(self.alloc_string((*name).to_owned()), Val::num(value));
                }
            }
        }
        // Named arguments win over position, as in DM.
        for (name, value) in named {
            fields.insert(self.alloc_string(name.clone()), *value);
        }
        let _ = class_tag;
        let mut fields: Fields = fields.into();
        let class_id = self.builtin_class(path, &mut fields);
        let mut objects = f.objects.borrow_mut();
        let id = objects.len() as u32;
        objects.push(ObjSlot {
            class_id,
            fields,
            created: alloc_creation_seq(&f.world),
        });
        drop(objects);
        // Record the tag so `istype(x, /sound)` and `"[x]"` can name it.
        self.register_builtin(id, path);
        Some(Val::object(id))
    }

    /// The class a built-in datum (`/sound`, `/matrix`, ...) runs as, with its `type`
    /// var set in `fields`. dm.exe emits these types in the class table, so the
    /// class gives method dispatch (`/datum/proc/x()` on a sound, TG's
    /// `/matrix/proc/get_x_shift()`) and `parent_type` (/datum). A table without
    /// the type falls back to /datum.
    pub(crate) fn builtin_class(&self, path: &str, fields: &mut Fields) -> u32 {
        let own = self.class_paths.iter().position(|p| p == path);
        if let Some(class) = own {
            fields.insert(self.type_field, Val { tag: 0x20, data: class as u32 });
        } else if let Some(id) = (0..64).find(|&id| builtin_type_path(id) == Some(path)) {
            // /savefile is a built-in type id (0x24), not a class.
            fields.insert(self.type_field, Val { tag: 0x24, data: id });
        }
        own.or_else(|| self.class_paths.iter().position(|p| p == "/datum")).unwrap_or(0) as u32
    }

    pub(crate) fn register_builtin(&self, id: u32, path: &str) {
        self.builtin_types.borrow_mut().insert(id, BuiltinType { tag: 0x24, path: path.to_string() });
    }

    /// dd.exe's `vars` order for a built-in datum: its own built-in vars first, then
    /// the vars a codebase declares on /datum, then `tag`, `type`, `parent_type` and
    /// `vars` (tests/probes_diff/builtindatum). /savefile is not a /datum child.
    pub(crate) fn builtin_vars_order(&self, path: &str) -> Option<(&'static [&'static str], bool)> {
        Some(match path {
            "/sound" => (&[
                "x", "y", "z", "len", "file", "params", "status", "channel", "wait", "repeat",
                "frequency", "pan", "volume", "priority", "falloff", "environment", "echo",
                "transform", "offset", "pitch", "atom",
            ], true),
            "/matrix" => (&["a", "b", "c", "d", "e", "f"], true),
            "/regex" => (&["name", "text", "group", "_binobj", "flags", "index", "next", "match"], true),
            "/database" | "/generator" => (&["_binobj"], true),
            "/savefile" => (&["cd", "name", "eof", "dir", "byond_version", "byond_build"], false),
            _ => return None,
        })
    }

    /// Whether `v` is something with an appearance var: an atom or an image-family object.
    pub(crate) fn has_appearance_var(&self, f: &Frame, v: Val) -> bool {
        v.tag == 0x29 && f.objects.borrow().get(v.data as usize).is_some_and(|o| {
            matches!(f.class_tags.get(o.class_id as usize), Some(0x08..=0x0B)) || self.is_image_family(o.class_id)
        })
    }
}
