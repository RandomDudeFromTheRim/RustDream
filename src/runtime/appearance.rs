//! Appearances, `/mutable_appearance`, and the `overlays` / `underlays` lists.
//!
//! The DM reference ("appearance var (atom)", "mutable appearance", "overlays var")
//! plus dd.exe probes (tests/probes_diff/overlays):
//!
//! - `new /mutable_appearance(source)` copies the appearance of `source`, which may be
//!   an atom, an image, a mutable appearance or an appearance value. That includes
//!   `density` and `dir`. With no source, the class defaults stand (layer -1, dir 2,
//!   alpha 255, plane 0).
//! - Reading `x.appearance` on an atom, image or mutable appearance gives an immutable
//!   appearance value. It is not a datum or an image, and it prints as "". Equal
//!   appearances are one value: they are interned by content, list vars such as
//!   `overlays` by their items, so `A.appearance == B.appearance` holds when they match.
//! - Assigning `x.appearance = y` copies the appearance var list (`APPEARANCE_VARS`)
//!   from `y`. When `y` is a mutable appearance, `density`, `dir`, `screen_loc` and
//!   `verbs` are copied too.
//! - Every entry put into `overlays` / `underlays` becomes an appearance: text is an
//!   icon_state at FLOAT_LAYER / FLOAT_PLANE with no icon, an icon the same with that
//!   icon, a type path its prototype, an atom, image or mutable appearance a snapshot
//!   of it. Null and numbers stay null entries. `+=`, `|=`, `Add` and `Insert` all
//!   append (Insert ignores its index), duplicates are kept, and `-=` / `Remove` drop
//!   the last equal entry. `A.overlays = L` copies; `L` is not kept, and assigning
//!   anything that is not a list empties the list.
//! - A `/mutable_appearance` is the exception: its `overlays` / `underlays` are plain
//!   lists of whatever was added (text, type paths, the mutable appearances
//!   themselves), converted only when the mutable appearance becomes an appearance.
//!   An `/image` converts at once, like an atom.
//! - A snapshot of an obj or mob whose `dir` was changed at runtime, or of an image or
//!   mutable appearance whose `dir` was assigned at all, gets dir 0 (dd.exe keeps a
//!   "dir set" bit in the appearance and drops the dir of such overlays). The dir
//!   argument of `image()` / `new /image()` does not set it; `image(atom)` copies the
//!   atom's appearance, bit included.
//! - Indexed writes, `Swap` and growing `len` are runtime errors on an overlays list;
//!   `Splice(s, e, items...)` cuts `s..e` and appends the converted items, and `Cut`
//!   and shrinking `len` work as on any list.
//! - A mutable appearance that (directly or through others) holds itself drops that
//!   entry when it becomes an appearance (dd.exe).
//!
//! Appearance values use the `APPEARANCE` tag and index `Vm::appearances`.

use super::state::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Value tag for an immutable appearance (index into `Vm::appearances`).
pub(crate) const APPEARANCE: u8 = 0x3A;

const FLOAT_LAYER: f32 = -1.0;
const FLOAT_PLANE: f32 = -32767.0;

/// Pseudo var id for dd.exe's "dir was set" appearance bit. Never a real string id.
const DIR_FLAG: u32 = u32::MAX - 1;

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

/// What an appearance var reads as when the appearance does not set it. Vars not
/// listed here read as null.
const NUM_DEFAULTS: &[(&str, f32)] = &[
    ("alpha", 255.0), ("appearance_flags", 0.0), ("blend_mode", 0.0), ("density", 0.0),
    ("dir", 2.0), ("icon_w", 0.0), ("icon_z", 0.0), ("infra_luminosity", 0.0),
    ("invisibility", 0.0), ("luminosity", 0.0), ("maptext_height", 32.0),
    ("maptext_width", 32.0), ("maptext_x", 0.0), ("maptext_y", 0.0),
    ("mouse_drag_pointer", 0.0), ("mouse_drop_pointer", 0.0), ("mouse_drop_zone", 0.0),
    ("mouse_opacity", 1.0), ("mouse_over_pointer", 0.0), ("opacity", 0.0),
    ("override", 0.0), ("pixel_w", 0.0), ("pixel_x", 0.0), ("pixel_y", 0.0),
    ("pixel_z", 0.0), ("plane", 0.0), ("vis_flags", 0.0),
];

/// The objects carrying dd.exe's "dir set" bit (see the module docs). It lives in
/// `WorldState`, so it belongs to one VM and the frame-level var write can record it.
pub(crate) struct DirSet {
    dir_id: u32,
    /// Per class: `/image`, `/mutable_appearance` or a subtype.
    image_classes: Vec<bool>,
    set: RefCell<HashSet<u32>>,
}

impl DirSet {
    pub(crate) fn new(dir_id: u32, class_paths: &[String], class_parents: &[u32]) -> Self {
        let image_classes = (0..class_paths.len())
            .map(|class| {
                let mut c = Some(class);
                for _ in 0..64 {
                    let Some(id) = c else { return false };
                    if matches!(class_paths[id].as_str(), "/image" | "/mutable_appearance") {
                        return true;
                    }
                    c = class_parents.get(id).copied().filter(|&p| p != 0xFFFF)
                        .map(|p| p as usize).filter(|&p| p < class_paths.len());
                }
                false
            })
            .collect();
        Self { dir_id, image_classes, set: RefCell::new(HashSet::new()) }
    }

    /// Whether var `id` is `dir`.
    pub(crate) fn is_dir(&self, id: u32) -> bool {
        id == self.dir_id
    }

    /// A write of `dir` on `object` (class `class_id`, class tag `tag`): an obj or mob
    /// gets the bit when its dir changes to a nonzero value, an image-family object
    /// on every write. Nothing else has an appearance dir bit.
    pub(crate) fn note_write(&self, object: u32, class_id: u32, tag: u8, old: Option<Val>, new: Val) {
        let record = match tag {
            0x08 | 0x09 => old != Some(new) && new.as_f32() != 0.0,
            0x0a | 0x0b => false,
            _ => self.image_classes.get(class_id as usize).copied().unwrap_or(false),
        };
        if record {
            self.set.borrow_mut().insert(object);
        }
    }

    fn insert(&self, object: u32) {
        self.set.borrow_mut().insert(object);
    }

    fn contains(&self, object: u32) -> bool {
        self.set.borrow().contains(&object)
    }
}

/// Interned string ids of the appearance vars, built once per VM.
pub(crate) struct VarIds {
    base: Vec<u32>,
    extra: Vec<u32>,
    defaults: HashMap<u32, Val>,
    lists: [u32; 4],
    pub(crate) overlays: u32,
    pub(crate) underlays: u32,
    transform: u32,
    dir: u32,
    layer: u32,
    plane: u32,
    icon: u32,
    icon_state: u32,
    empty: u32,
}

#[derive(Default)]
pub(crate) struct AppearanceStore {
    pub(crate) entries: Vec<Fields>,
    index: HashMap<Vec<(u32, u8, u32)>, u32>,
    /// `overlays` / `underlays` list id -> (owner object, is underlays).
    special: HashMap<u32, (u32, bool)>,
    ids: Option<Rc<VarIds>>,
    /// Objects being turned into an appearance right now, to break cycles of
    /// mutable appearances that hold each other.
    converting: Vec<u32>,
}

/// The list operations that convert their operand on an overlays list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverlayOp {
    Add,
    Remove,
}

impl<'a> Vm<'a> {
    pub(crate) fn appearance_var_ids(&self) -> Rc<VarIds> {
        if let Some(ids) = self.appearances.borrow().ids.clone() {
            return ids;
        }
        let id = |n: &str| self.alloc_string(n.to_owned());
        let defaults = NUM_DEFAULTS.iter().map(|(n, v)| (id(n), Val::num(*v)))
            .chain([(id("gender"), Val { tag: 0x06, data: id("neuter") })])
            .collect();
        let ids = Rc::new(VarIds {
            base: APPEARANCE_VARS.iter().map(|n| id(n)).collect(),
            extra: MUTABLE_EXTRA_VARS.iter().map(|n| id(n)).collect(),
            defaults,
            lists: [id("overlays"), id("underlays"), id("verbs"), id("filters")],
            overlays: id("overlays"),
            underlays: id("underlays"),
            transform: id("transform"),
            dir: id("dir"),
            layer: id("layer"),
            plane: id("plane"),
            icon: id("icon"),
            icon_state: id("icon_state"),
            empty: id(""),
        });
        self.appearances.borrow_mut().ids = Some(ids.clone());
        ids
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

    /// Whether `source` (an object or an appearance) carries the "dir set" bit.
    fn source_dir_flag(&self, source: Val) -> bool {
        match source.tag {
            0x29 => self.world.dir_set.contains(source.data),
            APPEARANCE => self.appearances.borrow().entries.get(source.data as usize)
                .is_some_and(|e| e.get(&DIR_FLAG).is_some()),
            _ => false,
        }
    }

    fn copy_appearance_vars(&self, f: &Frame, target: u32, source: Val, with_mutable_extras: bool) {
        let ids = self.appearance_var_ids();
        let names = ids.base.iter().chain(if with_mutable_extras { &ids.extra[..] } else { &[] });
        let values: Vec<(u32, Val)> = names
            .filter_map(|&id| self.appearance_source_var(f, source, id).map(|v| (id, v)))
            .collect();
        let mutable = self.is_mutable_appearance(f, Val::object(target));
        let mut owned = Vec::with_capacity(values.len());
        for (id, v) in values {
            // The target gets its own overlays lists; a snapshot never aliases them.
            // A mutable appearance's are plain lists.
            let v = if (id == ids.overlays || id == ids.underlays) && v.tag == 0x28 {
                let items = self.lists().items(v.data);
                let list = if mutable {
                    self.lists().create(items, false)
                } else {
                    self.new_overlay_list(f, target, id == ids.underlays, items)
                };
                Val { tag: 0x28, data: list }
            } else {
                v
            };
            owned.push((id, v));
        }
        if let Some(slot) = f.objects.borrow_mut().get_mut(target as usize) {
            for (id, v) in owned {
                slot.fields.insert(id, v);
            }
        }
        if with_mutable_extras && self.source_dir_flag(source) {
            self.world.dir_set.insert(target);
        }
    }

    /// `image(source)` / `new /image(source)`: image `image` takes the whole
    /// appearance of `source` (an atom, image, mutable appearance or appearance),
    /// vars it leaves unset at their defaults, the "dir set" bit included.
    pub(crate) fn image_from_appearance(&self, f: &Frame, image: u32, source: Val) {
        let app = if source.tag == APPEARANCE { source } else { self.read_appearance(f, source) };
        let ids = self.appearance_var_ids();
        let mut owned: Vec<(u32, Val)> = Vec::new();
        for &id in ids.base.iter().chain(&ids.extra) {
            let v = self.appearance_field(app, id);
            let v = if (id == ids.overlays || id == ids.underlays) && v.tag == 0x28 {
                let items = self.lists().items(v.data);
                Val { tag: 0x28, data: self.new_overlay_list(f, image, id == ids.underlays, items) }
            } else {
                v
            };
            owned.push((id, v));
        }
        if let Some(slot) = f.objects.borrow_mut().get_mut(image as usize) {
            for (id, v) in owned {
                slot.fields.insert(id, v);
            }
        }
        if self.source_dir_flag(app) {
            self.world.dir_set.insert(image);
        }
    }

    /// Built-in `New` for the image family: `new /mutable_appearance(source)` copies
    /// `source`'s appearance, `new /image(...)` takes the `image()` arguments.
    /// Returns None when `src` is in neither family.
    pub(crate) fn image_builtin_new(&self, src: Val, argv: &[Val], f: &Frame) -> Option<Val> {
        if !self.is_mutable_appearance(f, src) {
            let class = f.objects.borrow().get(src.data as usize).map(|o| o.class_id)?;
            if src.tag != 0x29 || !self.is_image_family(class) {
                return None;
            }
            self.init_image_args(f, src.data, argv);
            return Some(Val::null());
        }
        if let Some(&source) = argv.first()
            && matches!(source.tag, 0x29 | APPEARANCE)
        {
            self.copy_appearance_vars(f, src.data, source, true);
        }
        Some(Val::null())
    }

    fn is_default_value(&self, ids: &VarIds, id: u32, v: Val) -> bool {
        match ids.defaults.get(&id) {
            Some(d) => v == *d || (v.tag == 0x00 && d.tag == 0x2A && d.as_f32() == 0.0),
            None => v.tag == 0x00 || (v.tag == 0x06 && v.data == ids.empty),
        }
    }

    /// Intern an appearance from its var values. Vars at their default are left
    /// out, so the same look from different sources is one appearance; list vars
    /// are keyed and stored by their items, and a matrix by its components.
    fn intern_appearance(&self, f: &Frame, mut fields: Vec<(u32, Val)>, dir_flag: bool) -> Val {
        let ids = self.appearance_var_ids();
        fields.sort_by_key(|(id, _)| *id);
        fields.dedup_by_key(|(id, _)| *id);
        let mut key: Vec<(u32, u8, u32)> = Vec::with_capacity(fields.len() + 1);
        let mut stored: Vec<(u32, Val)> = Vec::with_capacity(fields.len() + 1);
        let mut frozen: Vec<(usize, Vec<Val>)> = Vec::new();
        let mut matrices: Vec<(usize, [f32; 6])> = Vec::new();
        for (id, v) in fields {
            if v.tag == 0x28 {
                let mut items = self.lists().items(v.data);
                // A mutable appearance keeps raw overlay entries; they become
                // appearances here, when the mutable appearance itself does. An
                // entry already being converted (a cycle) is dropped, as dd.exe does.
                if id == ids.overlays || id == ids.underlays {
                    items = items.into_iter()
                        .filter(|x| !(x.tag == 0x29 && self.appearances.borrow().converting.contains(&x.data)))
                        .map(|x| self.overlay_appearance(f, x).0)
                        .collect();
                }
                if items.is_empty() && ids.lists.contains(&id) {
                    continue;
                }
                key.push((id, 0x28, items.len() as u32));
                key.extend(items.iter().map(|x| (u32::MAX, x.tag, x.data)));
                frozen.push((stored.len(), items));
                stored.push((id, v));
                continue;
            }
            if id == ids.transform && v.tag == 0x29
                && let Some(m) = self.matrix_components(f, v)
            {
                if m == [1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
                    continue;
                }
                key.push((id, 0x29, 6));
                key.extend(m.iter().map(|c| (u32::MAX, 0x2A, c.to_bits())));
                // The appearance keeps its own matrix: editing `v` later must
                // not change it.
                matrices.push((stored.len(), m));
                stored.push((id, v));
                continue;
            }
            if self.is_default_value(&ids, id, v) {
                continue;
            }
            key.push((id, v.tag, v.data));
            stored.push((id, v));
        }
        if dir_flag {
            key.push((DIR_FLAG, 0x2A, 1));
            stored.push((DIR_FLAG, Val::num(1.0)));
        }
        if let Some(&id) = self.appearances.borrow().index.get(&key) {
            return Val { tag: APPEARANCE, data: id };
        }
        for (at, items) in frozen {
            stored[at].1 = Val { tag: 0x28, data: self.lists().create(items, false) };
        }
        for (at, m) in matrices {
            if let Some(copy) = self.new_matrix(f, m) {
                stored[at].1 = copy;
            }
        }
        let mut store = self.appearances.borrow_mut();
        let id = store.entries.len() as u32;
        store.entries.push(stored.into());
        store.index.insert(key, id);
        Val { tag: APPEARANCE, data: id }
    }

    /// `x.appearance` on an atom, image or mutable appearance: the interned appearance.
    pub(crate) fn read_appearance(&self, f: &Frame, owner: Val) -> Val {
        let ids = self.appearance_var_ids();
        let fields: Vec<(u32, Val)> = ids.base.iter().chain(&ids.extra)
            .filter_map(|&id| self.appearance_source_var(f, owner, id).map(|v| (id, v)))
            .collect();
        let object = (owner.tag == 0x29).then_some(owner.data);
        if let Some(object) = object {
            self.appearances.borrow_mut().converting.push(object);
        }
        let value = self.intern_appearance(f, fields, self.source_dir_flag(owner));
        if object.is_some() {
            self.appearances.borrow_mut().converting.pop();
        }
        value
    }

    /// The appearance of type path `class`: its prototype's var values.
    fn prototype_appearance(&self, f: &Frame, class: u32) -> Val {
        let ids = self.appearance_var_ids();
        let fields: Vec<(u32, Val)> = ids.base.iter().chain(&ids.extra)
            .filter_map(|&id| {
                class_default_value(&self.class_defaults, self.class_tags_rc.as_slice(), class, id)
                    .map(|v| (id, v))
            })
            .collect();
        self.intern_appearance(f, fields, false)
    }

    /// `x.appearance = value`.
    pub(crate) fn write_appearance(&self, f: &Frame, owner: u32, value: Val) {
        let extras = self.is_mutable_appearance(f, value);
        if matches!(value.tag, 0x29 | APPEARANCE) {
            self.copy_appearance_vars(f, owner, value, extras);
        }
    }

    /// A var read on an appearance value. A list var gives a fresh copy, so the
    /// interned appearance cannot be edited through it.
    pub(crate) fn appearance_field(&self, value: Val, id: u32) -> Val {
        let ids = self.appearance_var_ids();
        let own = self.appearances.borrow().entries.get(value.data as usize)
            .and_then(|m| m.get(&id).copied());
        match own {
            Some(v) if v.tag == 0x28 => Val { tag: 0x28, data: self.lists().copy(v.data, None) },
            Some(v) => v,
            None if ids.lists.contains(&id) => Val { tag: 0x28, data: self.lists().create(Vec::new(), false) },
            None => ids.defaults.get(&id).copied().unwrap_or_else(Val::null),
        }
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

    /// The appearance an overlay entry `v` becomes, before and after dd.exe drops
    /// a set dir. Null and numbers (anything that has no appearance) stay null.
    fn overlay_appearance(&self, f: &Frame, v: Val) -> (Val, Val) {
        let ids = self.appearance_var_ids();
        let floating = |key: u32, v: Val| vec![
            (key, v),
            (ids.layer, Val::num(FLOAT_LAYER)),
            (ids.plane, Val::num(FLOAT_PLANE)),
        ];
        let raw = match v.tag {
            APPEARANCE => v,
            0x06 => self.intern_appearance(f, floating(ids.icon_state, v), false),
            0x0c | 0x27 | super::icons::PIXELS => self.intern_appearance(f, floating(ids.icon, v), false),
            0x29 if self.is_icon(v) => self.intern_appearance(f, floating(ids.icon, v), false),
            0x29 if self.has_appearance_var(f, v) => self.read_appearance(f, v),
            0x08..=0x0B | 0x20 => self.prototype_appearance(f, v.data),
            _ => return (Val::null(), Val::null()),
        };
        if !self.source_dir_flag(raw) {
            return (raw, raw);
        }
        let mut fields: Vec<(u32, Val)> = self.appearances.borrow().entries
            .get(raw.data as usize)
            .map(|e| e.entries().filter(|(id, _)| *id != DIR_FLAG).collect())
            .unwrap_or_default();
        fields.retain(|(id, _)| *id != ids.dir);
        fields.push((ids.dir, Val::num(0.0)));
        (self.intern_appearance(f, fields, true), raw)
    }

    /// The overlay entries `v` gives: one per item of a list, else one.
    fn overlay_entries(&self, f: &Frame, v: Val) -> Vec<(Val, Val)> {
        let items = if v.tag == 0x28 { f.list_keys(v.data) } else { vec![v] };
        items.into_iter().map(|item| self.overlay_appearance(f, item)).collect()
    }

    /// A fresh `overlays` / `underlays` list for `owner` holding `items` converted.
    fn new_overlay_list(&self, f: &Frame, owner: u32, under: bool, items: Vec<Val>) -> u32 {
        let id = self.lists().create(Vec::new(), false);
        self.appearances.borrow_mut().special.insert(id, (owner, under));
        if !items.is_empty() {
            let list = Val { tag: 0x28, data: self.lists().create(items, false) };
            self.overlay_list_edit(f, id, OverlayOp::Add, list);
        }
        id
    }

    /// The overlay and underlay entries of an atom, image-family object or
    /// appearance value, in list order, for the network side. Null entries stay.
    pub(crate) fn layered_appearances(&self, source: Val) -> (Vec<Val>, Vec<Val>) {
        let ids = self.appearance_var_ids();
        let read = |id: u32| -> Vec<Val> {
            let list = match source.tag {
                APPEARANCE => self.appearances.borrow().entries.get(source.data as usize)
                    .and_then(|e| e.get(&id).copied()),
                0x29 => self.objects.borrow().get(source.data as usize).and_then(|slot| {
                    object_field_from(slot, id, &self.class_defaults, self.class_tags_rc.as_slice())
                }),
                _ => None,
            };
            list.filter(|l| l.tag == 0x28).map(|l| self.lists().items(l.data)).unwrap_or_default()
        };
        (read(ids.overlays), read(ids.underlays))
    }

    /// The owner and kind of a live `overlays` / `underlays` list.
    pub(crate) fn overlay_list_owner(&self, list: u32) -> Option<(u32, bool)> {
        self.appearances.borrow().special.get(&list).copied()
    }

    /// Whether `var` is `overlays` or `underlays` on an atom or image-family object.
    fn overlay_var(&self, f: &Frame, var: &Var) -> Option<(u32, bool)> {
        let Var::Field(id) = *var else { return None };
        let ids = self.appearance_var_ids();
        if id != ids.overlays && id != ids.underlays {
            return None;
        }
        let owner = Val::object(field_target(f)? as u32);
        (self.has_appearance_var(f, owner) && !self.is_mutable_appearance(f, owner))
            .then_some((owner.data, id == ids.underlays))
    }

    /// Mark an atom's look as changed for the network side.
    fn overlay_owner_changed(&self, f: &Frame, owner: u32) {
        if matches!(object_tag(f, owner), 0x08..=0x0B) {
            f.world.note_mutation(MapMutation::Visual(owner));
        }
    }

    /// `L += v`, `L |= v` (both append) or `L -= v` on overlays list `list`.
    /// Returns false when `list` is not an overlays list.
    pub(crate) fn overlay_list_edit(&self, f: &Frame, list: u32, op: OverlayOp, v: Val) -> bool {
        let Some((owner, under)) = self.overlay_list_owner(list) else { return false };
        let entries = self.overlay_entries(f, v);
        let lists = self.lists();
        match op {
            OverlayOp::Add => {
                let items: Vec<Val> = entries.into_iter().map(|(app, _)| app).collect();
                lists.append(list, &items, &[]);
            }
            OverlayOp::Remove => {
                for (app, raw) in entries {
                    let current = lists.items(list);
                    // Overlays retry with the appearance as given; underlays don't.
                    let at = current.iter().rposition(|x| *x == app).or_else(|| {
                        (!under && raw != app).then(|| current.iter().rposition(|x| *x == raw)).flatten()
                    });
                    if let Some(at) = at {
                        lists.cut(list, at..at + 1);
                    }
                }
            }
        }
        self.overlay_owner_changed(f, owner);
        true
    }

    /// `A.overlays = value` / `A.underlays = value`: a new list holding converted
    /// copies of the items. Anything but a list (null, text, an atom) leaves the
    /// list empty (dd.exe). None when `var` is neither.
    pub(crate) fn overlay_assign(&self, f: &Frame, var: &Var, value: Val) -> Option<Val> {
        let (owner, under) = self.overlay_var(f, var)?;
        let items = if value.tag == 0x28 { f.list_keys(value.data) } else { Vec::new() };
        let list = self.new_overlay_list(f, owner, under, items);
        self.overlay_owner_changed(f, owner);
        Some(Val { tag: 0x28, data: list })
    }

    /// `Add`, `Insert`, `Remove`, `RemoveAll` and `Splice` on an overlays list convert
    /// their arguments; `Insert` appends whatever index it is given, `Swap` is an
    /// error, and `Cut` falls through to the generic list code (dd.exe).
    pub(crate) fn overlay_list_method(&self, name: &str, list: u32, argv: &[Val], f: &Frame) -> Option<Result<Val, String>> {
        let (owner, _) = self.overlay_list_owner(list)?;
        let args = |skip: usize| -> Val {
            let items: Vec<Val> = argv.iter().skip(skip)
                .flat_map(|a| if a.tag == 0x28 { f.list_keys(a.data) } else { vec![*a] })
                .collect();
            Val { tag: 0x28, data: self.lists().create(items, false) }
        };
        match name {
            "Add" => {
                self.overlay_list_edit(f, list, OverlayOp::Add, args(0));
                Some(Ok(Val::null()))
            }
            "Insert" => {
                self.overlay_list_edit(f, list, OverlayOp::Add, args(1));
                Some(Ok(Val::num(self.lists().len(list) as f32)))
            }
            "Remove" => {
                let before = self.lists().len(list);
                self.overlay_list_edit(f, list, OverlayOp::Remove, args(0));
                Some(Ok(Val::num(f32::from(u8::from(self.lists().len(list) < before)))))
            }
            "RemoveAll" => {
                let converted: Vec<Val> = self.overlay_entries(f, args(0)).into_iter().map(|(a, _)| a).collect();
                let kept: Vec<Val> = self.lists().items(list).into_iter().filter(|x| !converted.contains(x)).collect();
                let removed = self.lists().len(list) - kept.len();
                self.lists().replace_items(list, kept);
                self.overlay_owner_changed(f, owner);
                Some(Ok(Val::num(removed as f32)))
            }
            "Swap" => Some(Err("swap not allowed for this list".into())),
            // `Splice(start, end, items...)`: cut `start..end`, then append the
            // converted items, wherever `start` was (dd.exe).
            "Splice" => {
                let len = self.lists().len(list);
                let num = |i: usize, default: usize| argv.get(i).filter(|v| v.tag != 0x00)
                    .map_or(default as f32, |v| v.as_f32());
                let start = num(0, 1);
                let end = num(1, 0);
                let end = if end == 0.0 { len as f32 + 1.0 } else { end };
                if start < 1.0 || start > len as f32 + 1.0 || end < start || end > len as f32 + 1.0 {
                    return Some(Err("list index out of bounds".into()));
                }
                let (start, end) = (start as usize - 1, end as usize - 1);
                if end > start {
                    self.lists().cut(list, start..end);
                }
                self.overlay_list_edit(f, list, OverlayOp::Add, args(2));
                Some(Ok(Val::null()))
            }
            // The generic list code does the work; the owner's look changes.
            "Cut" => {
                self.overlay_owner_changed(f, owner);
                None
            }
            _ => None,
        }
    }

    /// `L[i] = v` on an overlays list is a runtime error (dd.exe).
    pub(crate) fn overlay_index_write(&self, list: Val) -> Result<(), String> {
        if list.tag == 0x28 && self.overlay_list_owner(list.data).is_some() {
            return Err("cannot write to indexed value in this type of list".into());
        }
        Ok(())
    }

    /// `L.len = n` on an overlays list: growing it is a runtime error, shrinking it
    /// cuts the tail (dd.exe). Returns false when `list` is not an overlays list.
    pub(crate) fn overlay_len_write(&self, f: &Frame, list: Val, value: Val) -> Result<bool, String> {
        if list.tag != 0x28 {
            return Ok(false);
        }
        let Some((owner, _)) = self.overlay_list_owner(list.data) else { return Ok(false) };
        let len = self.lists().len(list.data);
        let new = value.as_f32().max(0.0) as usize;
        if new > len {
            return Err("list index out of bounds".into());
        }
        self.lists().resize(list.data, new);
        self.overlay_owner_changed(f, owner);
        Ok(true)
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
        let current = f.objects.borrow().get(owner).and_then(|o| object_field(f, o, id));
        if (id == over || id == under) && !self.is_mutable_appearance(f, Val::object(owner as u32)) {
            // The atom's own overlays list; a class default list or one stored
            // behind our back becomes a converted private copy.
            let own = current.filter(|v| v.tag == 0x28)
                .is_some_and(|v| self.overlay_list_owner(v.data) == Some((owner as u32, id == under)));
            if !own {
                let items = current.filter(|v| v.tag == 0x28).map(|v| f.list_keys(v.data)).unwrap_or_default();
                let list = self.new_overlay_list(f, owner as u32, id == under, items);
                if let Some(slot) = f.objects.borrow_mut().get_mut(owner) {
                    slot.fields.insert(id, Val { tag: 0x28, data: list });
                }
            }
            return;
        }
        let missing = current.is_none_or(|v| v.tag == 0);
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
    /// (dd.exe: an empty mutable appearance has dir 2, plane 0, alpha 255; an image
    /// is on FLOAT_PLANE).
    pub(crate) fn image_defaults(&self, class_id: u32, fields: &mut HashMap<u32, Val>) {
        let mut c = Some(class_id as usize);
        let mut mutable = false;
        for _ in 0..64 {
            let Some(id) = c else { break };
            if self.class_paths.get(id).is_some_and(|p| p == "/mutable_appearance") {
                mutable = true;
                break;
            }
            c = self.class_parents.get(id).copied().filter(|&p| p != 0xFFFF).map(|p| p as usize);
        }
        let plane = if mutable { 0.0 } else { FLOAT_PLANE };
        for (name, value) in [("dir", 2.0), ("plane", plane), ("alpha", 255.0)] {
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
