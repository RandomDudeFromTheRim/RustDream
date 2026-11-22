//! `filter()` values and atom `filters` lists, as far as server code observes them
//! (tests/probes_diff/filterprobe). Rendering filters is the client's job.
//!
//! dd.exe behaviour: `filter(type = "blur", size = 2)` is a non-null value whose vars
//! read back (`F.type` is the text "blur", `F.size` 2) and which prints as "". An
//! unknown type gives null. Adding a filter to `A.filters` stores a copy (the entry
//! is not `== F`) that prints as `name.filters[i]`, and changing that entry's vars
//! changes the atom's filter. Assigning `A.filters` (a list, one filter or null)
//! replaces the whole list with copies; `A.filters = null` leaves an empty list.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::state::*;

/// The `builtin_types` path that marks a filter object. It is not a type path, so
/// `istype(F, /dm_filter)` and `istype(F, /datum)` stay false as in dd.exe.
pub(crate) const FILTER_PATH: &str = "filter";

/// Hidden field holding a filter's tag byte: 0 for a `filter()` result, assigned
/// when the filter joins an atom's list and kept with it from then on.
pub(crate) const TAG_FIELD: &str = "__filter_tag";

const TYPES: &[&str] = &[
    "alpha", "angular_blur", "bloom", "blur", "color", "displace", "drop_shadow", "layer",
    "motion_blur", "outline", "radial_blur", "rays", "ripple", "wave",
];

/// A default parameter value.
enum Default {
    Num(f32),
    Text(&'static str),
    /// Rays: half the world's icon width.
    HalfIconWidth,
}

/// The engine's per-type defaults, which a new filter holds in every slot its
/// type has (FilterBase's default setter; tests/probes_diff/filterdefaults).
/// Slots with no listed default (icons, render sources, colour matrices,
/// transforms) start null, which the wire sends as the engine's empty value.
fn defaults(kind: &str) -> &'static [(&'static str, Default)] {
    use Default::*;
    match kind {
        "blur" => &[("size", Num(1.0))],
        "outline" => &[("size", Num(1.0)), ("color", Text("#000000")), ("flags", Num(0.0))],
        "drop_shadow" => &[
            ("x", Num(1.0)), ("y", Num(-1.0)), ("size", Num(0.0)), ("offset", Num(0.0)),
            ("color", Text("#00000080")),
        ],
        "motion_blur" => &[("x", Num(0.0)), ("y", Num(0.0))],
        "wave" => &[
            ("x", Num(0.0)), ("y", Num(0.0)), ("size", Num(1.0)), ("offset", Num(0.0)),
            ("flags", Num(0.0)),
        ],
        "ripple" => &[
            ("x", Num(0.0)), ("y", Num(0.0)), ("size", Num(1.0)), ("repeat", Num(2.0)),
            ("radius", Num(0.0)), ("falloff", Num(1.0)), ("flags", Num(0.0)),
        ],
        "alpha" => &[("x", Num(0.0)), ("y", Num(0.0)), ("flags", Num(0.0))],
        "displace" => &[("x", Num(0.0)), ("y", Num(0.0)), ("size", Num(0.0))],
        "color" => &[("space", Num(0.0))],
        "radial_blur" => &[("x", Num(0.0)), ("y", Num(0.0)), ("size", Num(1.0)), ("offset", Num(0.0))],
        "angular_blur" => &[("x", Num(0.0)), ("y", Num(0.0)), ("size", Num(0.01)), ("offset", Num(0.0))],
        "rays" => &[
            ("x", Num(0.0)), ("y", Num(0.0)), ("size", HalfIconWidth), ("density", Num(20.0)),
            ("threshold", Num(0.5)), ("factor", Num(0.0)), ("flags", Num(3.0)), ("offset", Num(0.0)),
        ],
        "layer" => &[("x", Num(0.0)), ("y", Num(0.0)), ("flags", Num(0.0)), ("blend_mode", Num(0.0))],
        "bloom" => &[
            ("threshold", Text("#00000000")), ("size", Num(0.0)), ("offset", Num(0.0)),
            ("alpha", Num(0.0)),
        ],
        _ => &[],
    }
}

thread_local! {
    /// Attached filter object -> the atom whose `filters` holds it.
    static OWNERS: RefCell<HashMap<u32, u32>> = RefCell::new(HashMap::new());
    /// String ids of `alpha`, `threshold`, the tag field and `type`, once a filter exists.
    static IDS: Cell<Option<[u32; 4]>> = const { Cell::new(None) };
}

/// After a var write to object `object`: a write to an attached filter's var
/// changes its owner's appearance (the engine copies the filter, re-interns it
/// and re-applies the owner's appearance), and bloom's `alpha` and `threshold`
/// share one colour slot.
pub(crate) fn after_var_write(f: &Frame, object: u32, field: u32) {
    // Called on every object var write: no filter exists yet, or the cheap
    // checks rule this write out, before any object lookup.
    let Some([alpha, threshold, tag, type_id]) = IDS.with(Cell::get) else { return };
    if field == tag {
        return;
    }
    if let Some(owner) = owner_of(object) {
        note_filters_changed(f, owner);
    }
    if field != alpha && field != threshold {
        return;
    }
    if !f.objects.borrow().get(object as usize).is_some_and(|slot| slot.fields.get(&tag).is_some()) {
        return;
    }
    let (kind, colour, alpha_val) = {
        let objects = f.objects.borrow();
        let Some(slot) = objects.get(object as usize) else { return };
        let get = |id: u32| slot.fields.get(&id).copied().unwrap_or(Val::null());
        (get(type_id), get(threshold), get(alpha))
    };
    if !matches!(kind.tag, 0x06 | 0x0d) || frame_string(f, kind.data) != "bloom" {
        return;
    }
    let text = if matches!(colour.tag, 0x06 | 0x0d) { frame_string(f, colour.data) } else { String::new() };
    let given = (field == alpha).then_some(alpha_val);
    let (text, a) = bloom_colour(&text, given);
    let colour = Val { tag: 0x06, data: intern_text(f, text) };
    if let Some(slot) = f.objects.borrow_mut().get_mut(object as usize) {
        slot.fields.insert(threshold, colour);
        slot.fields.insert(alpha, Val::num(f32::from(a)));
    }
}

fn frame_string(f: &Frame, id: u32) -> String {
    if let Some(s) = f.strings.get(id as usize) {
        return s.clone();
    }
    let base = f.strings.len() as u32;
    f.dyn_strings.borrow().get(id.wrapping_sub(base) as usize).cloned().unwrap_or_default()
}

/// Bloom's threshold colour text and alpha after a write: a given `alpha`
/// replaces the colour's top byte; otherwise `alpha` reads the colour's own
/// (255 when it names none).
fn bloom_colour(colour: &str, alpha: Option<Val>) -> (String, u8) {
    let (rgb, own_alpha) = super::colors::parse(colour).unwrap_or((0, Some(0)));
    let a = match alpha {
        Some(v) if v.tag == 0x2a => v.as_f32().clamp(0.0, 255.0) as u8,
        _ => own_alpha.unwrap_or(255),
    };
    let b = rgb.to_be_bytes();
    // An opaque colour reads back without its alpha digits, as dd.exe prints it.
    let text = if a == 255 {
        format!("#{:02x}{:02x}{:02x}", b[1], b[2], b[3])
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", b[1], b[2], b[3], a)
    };
    (text, a)
}

/// The atom whose `filters` holds filter object `id`, if it is attached.
pub(crate) fn owner_of(id: u32) -> Option<u32> {
    OWNERS.with(|o| o.borrow().get(&id).copied())
}

/// The tag a filter of one type gets on joining a list whose filters of that
/// type have `taken` tags (IdArray_NextFreeTagIndex): 1 when there are none or
/// all are above 0x10, else one past the largest, else the lowest free one.
fn next_tag(taken: &[u8]) -> u8 {
    let (Some(&min), Some(&max)) = (taken.iter().min(), taken.iter().max()) else { return 1 };
    if min > 0x10 {
        return 1;
    }
    if max < 0xff {
        return max + 1;
    }
    (1..=0xffu8).find(|t| !taken.contains(t)).unwrap_or(0xff)
}

/// The owner's appearance changed with its filters: journal it so clients get
/// the rebuilt appearance (the engine re-interns it, SetLocsAppearance).
pub(crate) fn note_filters_changed(f: &Frame, owner: u32) {
    if f.world.journal_enabled.get() {
        f.world.note_mutation(MapMutation::Visual(owner));
    }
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
        owner_of(v.data)
    }

    pub(crate) fn is_filter(&self, v: Val) -> bool {
        v.tag == 0x29 && self.builtin_types.borrow().get(&v.data).is_some_and(|t| t.path == FILTER_PATH)
    }

    /// A filter's tag byte (0 until it joins an atom's list).
    pub(crate) fn filter_tag(&self, v: Val) -> u8 {
        let id = self.alloc_string(TAG_FIELD.to_owned());
        self.objects.borrow().get(v.data as usize)
            .and_then(|slot| slot.fields.get(&id).copied())
            .map_or(0, |t| t.as_f32() as u8)
    }

    fn filter_type_name(&self, v: Val) -> String {
        self.field_by_name(v, "type").map(|t| self.render_val(&t)).unwrap_or_default()
    }

    fn filter_object(&self, f: &Frame, params: Vec<(u32, Val)>) -> Val {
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
        Val::object(id)
    }

    /// `filter(type = ..., param = ...)` from its named-argument list. Every
    /// slot the type has is filled: the given value or the engine default.
    pub(crate) fn make_filter(&self, f: &Frame, args: Val) -> Val {
        if args.tag != 0x28 {
            return Val::null();
        }
        let mut params: Vec<(u32, Val)> = Vec::new();
        let mut kind = None;
        let mut alpha = None;
        {
            let lists = f.lists();
            for key in lists.items(args.data) {
                let Some(value) = lists.get(args.data, key) else { continue };
                let name = self.render_val(&key);
                if name == "type" {
                    kind = Some(self.render_val(&value));
                    params.push((self.type_field, value));
                } else {
                    if name == "alpha" {
                        alpha = Some(value);
                    }
                    params.push((self.alloc_string(name), value));
                }
            }
        }
        let Some(kind) = kind.filter(|k| TYPES.contains(&k.as_str())) else {
            return Val::null();
        };
        for (name, default) in defaults(&kind) {
            let id = self.alloc_string((*name).to_owned());
            if params.iter().any(|(k, _)| *k == id) {
                continue;
            }
            let value = match default {
                Default::Num(n) => Val::num(*n),
                Default::Text(t) => Val { tag: 0x06, data: self.alloc_string((*t).to_owned()) },
                Default::HalfIconWidth => Val::num(f32::from(self.world.tile_w) * 0.5),
            };
            params.push((id, value));
        }
        let tag_id = self.alloc_string(TAG_FIELD.to_owned());
        params.push((tag_id, Val::num(0.0)));
        IDS.with(|ids| ids.set(Some([
            self.alloc_string("alpha".to_owned()),
            self.alloc_string("threshold".to_owned()),
            tag_id,
            self.type_field,
        ])));
        let filter = self.filter_object(f, params);
        if kind == "bloom" {
            // Bloom keeps `alpha` in the top byte of its threshold colour; a
            // call without `alpha` leaves the colour's own (the default 0).
            let current = self.field_by_name(filter, "threshold").unwrap_or(Val::null());
            self.set_bloom_pair(f, filter, current, alpha);
        }
        filter
    }

    /// Store bloom's `threshold` colour and `alpha` after a write to either:
    /// `alpha` (when given) replaces the colour's top byte; otherwise the
    /// colour's own alpha (255 when it names none) is what `alpha` reads
    /// (FilterBase's var setter; tests/probes_diff/filterdefaults).
    pub(crate) fn set_bloom_pair(&self, f: &Frame, filter: Val, colour: Val, alpha: Option<Val>) {
        let text = if matches!(colour.tag, 0x06 | 0x0d) { self.string_of(colour.data) } else { String::new() };
        let (text, a) = bloom_colour(&text, alpha);
        let colour = Val { tag: 0x06, data: self.alloc_string(text) };
        let (threshold, alpha_id) = (self.alloc_string("threshold".to_owned()), self.alloc_string("alpha".to_owned()));
        if let Some(slot) = f.objects.borrow_mut().get_mut(filter.data as usize) {
            slot.fields.insert(threshold, colour);
            slot.fields.insert(alpha_id, Val::num(f32::from(a)));
        }
    }

    /// A copy of filter `v` joining `owner`'s filters list, whose current
    /// entries are `siblings`. It keeps its tag unless that is 0 or another
    /// filter of its type there already has it (IdArray_AddFiltersFromValue).
    fn attached_copy(&self, f: &Frame, owner: u32, v: Val, siblings: &[Val]) -> Val {
        let params: Vec<(u32, Val)> = f.objects.borrow().get(v.data as usize)
            .map(|slot| slot.fields.entries().collect())
            .unwrap_or_default();
        let kind = self.filter_type_name(v);
        let taken: Vec<u8> = siblings.iter()
            .filter(|s| self.is_filter(**s) && self.filter_type_name(**s) == kind)
            .map(|s| self.filter_tag(*s))
            .collect();
        let own = self.filter_tag(v);
        let tag = if own != 0 && !taken.contains(&own) { own } else { next_tag(&taken) };
        let copy = self.filter_object(f, params);
        let tag_id = self.alloc_string(TAG_FIELD.to_owned());
        if let Some(slot) = f.objects.borrow_mut().get_mut(copy.data as usize) {
            slot.fields.insert(tag_id, Val::num(f32::from(tag)));
        }
        OWNERS.with(|o| o.borrow_mut().insert(copy.data, owner));
        copy
    }

    /// Copies of the filters in `value` (one filter or a list of them), each
    /// joining after `existing` and the copies before it.
    fn filter_copies(&self, f: &Frame, owner: u32, existing: Vec<Val>, value: Val) -> Vec<Val> {
        let items = if value.tag == 0x28 { f.list_items(value.data) } else { vec![value] };
        let mut siblings = existing;
        let mut copies = Vec::new();
        for item in items.into_iter().filter(|v| self.is_filter(*v)) {
            let copy = self.attached_copy(f, owner, item, &siblings);
            siblings.push(copy);
            copies.push(copy);
        }
        copies
    }

    /// `A.filters += x`: appends copies to A's filters list.
    pub(crate) fn add_filters(&self, f: &Frame, owner: u32, list: Val, value: Val) {
        if list.tag != 0x28 {
            return;
        }
        let existing = f.list_items(list.data);
        let copies = self.filter_copies(f, owner, existing, value);
        f.lists().append(list.data, &copies, &[]);
        note_filters_changed(f, owner);
    }

    /// `A.filters -= x`: removes, for each filter in `x`, the first entry that
    /// is it, has its non-empty `name`, has its type and tag, or has the same
    /// parameters whatever the tag (LocSub_filters, FilterBase::Compare).
    pub(crate) fn remove_filters(&self, f: &Frame, owner: u32, list: Val, value: Val) {
        if list.tag != 0x28 {
            return;
        }
        let tag_id = self.alloc_string(TAG_FIELD.to_owned());
        let params = |v: Val| -> Vec<(u32, Val)> {
            f.objects.borrow().get(v.data as usize)
                .map(|slot| slot.fields.entries().filter(|(k, _)| *k != tag_id).collect())
                .unwrap_or_default()
        };
        let name = |v: Val| self.field_by_name(v, "name").map(|n| self.render_val(&n)).unwrap_or_default();
        let gone = if value.tag == 0x28 { f.list_items(value.data) } else { vec![value] };
        let mut items = f.list_items(list.data);
        let mut changed = false;
        for g in gone.into_iter().filter(|v| self.is_filter(*v)) {
            let (g_name, g_kind, g_tag, g_params) = (name(g), self.filter_type_name(g), self.filter_tag(g), params(g));
            let hit = items.iter().position(|&e| {
                e == g
                    || (!g_name.is_empty() && name(e) == g_name)
                    || (g_tag != 0 && self.filter_type_name(e) == g_kind && self.filter_tag(e) == g_tag)
                    || params(e) == g_params
            });
            if let Some(i) = hit {
                items.remove(i);
                changed = true;
            }
        }
        if changed {
            f.lists().replace_items(list.data, items);
            note_filters_changed(f, owner);
        }
    }

    /// `A.filters = x`: a fresh list of copies (empty for null). The caller's
    /// var write journals the change.
    pub(crate) fn filters_list_for(&self, f: &Frame, owner: u32, value: Val) -> Val {
        let copies = self.filter_copies(f, owner, Vec::new(), value);
        Val { tag: 0x28, data: f.push_list(copies) }
    }

    /// How a filter prints: "" on its own, `name.filters[i]` once in a list.
    pub(crate) fn filter_text(&self, v: Val) -> String {
        let Some(owner) = owner_of(v.data) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_follow_the_engine_rule() {
        assert_eq!(next_tag(&[]), 1);
        assert_eq!(next_tag(&[1, 2]), 3);
        // A removed filter leaves a gap; the next one still goes past the largest.
        assert_eq!(next_tag(&[2, 3]), 4);
        // All above 0x10: start again at 1.
        assert_eq!(next_tag(&[0x11, 0x20]), 1);
        // The largest is 0xff: the lowest free value.
        assert_eq!(next_tag(&[1, 2, 0xff]), 3);
        let full: Vec<u8> = (1..=0xff).collect();
        assert_eq!(next_tag(&full), 0xff);
    }

    #[test]
    fn bloom_alpha_shares_the_threshold_colour() {
        // Alpha given: it replaces the colour's top byte.
        assert_eq!(bloom_colour("#ff8000", Some(Val::num(7.0))), ("#ff800007".to_owned(), 7));
        // No alpha: the colour's own, 255 when it names none (printed without).
        assert_eq!(bloom_colour("#ff8000", None), ("#ff8000".to_owned(), 255));
        assert_eq!(bloom_colour("#00ff0010", None), ("#00ff0010".to_owned(), 0x10));
        // The default threshold is transparent black.
        assert_eq!(bloom_colour("#00000000", None), ("#00000000".to_owned(), 0));
    }
}
