//! BYOND text refs: `ref(x)` / `"\ref[x]"` and their inverse, `locate(text)` and
//! the `hsrc` of a Topic href.
//!
//! The engine prints a ref as `[0x` + the lowercase hex of `type << 24 | id` + `]`
//! (the FText value printer behind opcode 0x148 and `\ref`). The OR is done in 32
//! bits, so an id of 0x1000000 or more spills into the type byte; the engine has
//! a wider `[0x<type><8 hex digits>]` form only in its client-side id printer, never
//! for `ref()`.
//!
//! Reading one back (DDEngine::LocateTextRef and the value form used by `locate()`):
//! text starting `[0x` whose hex number (read as a C `long`, so it saturates at
//! 0x7fffffff) is followed by `]` names `(type, id)` directly. The value is returned
//! only when it is live (the engine's TestRef per type id); otherwise the result is
//! null, with no tag lookup. Anything after that `]` is ignored. Any other text
//! starting `[` drops its leading `[`s and looks up the tag up to the first `]`
//! (no `]`: null). Text not starting `[` is a tag for `locate()`, and null for the
//! Topic form (which requires a `]`). tests/probes_diff/locateref.

mod short;

use super::state::*;
use short::ShortSlots;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

/// Maximum 24-bit reference number that fits in `[0xTTXXXXXX]` without
/// spilling into the type byte.
pub(crate) const MAX_TEXT_SLOT: u32 = 0x00ff_ffff;

/// Lazy 24-bit overflow mapping for namespaces whose handles rarely exceed
/// `MAX_TEXT_SLOT` (or carry high bit flags like dynamic/export `0x0c` files).
#[derive(Default)]
struct TextSlots {
    by_handle: HashMap<u32, u32>,
    by_slot: HashMap<u32, u32>,
    next: u32,
    prune_at: usize,
}

impl TextSlots {
    fn handle(&self, slot: u32) -> u32 {
        self.by_slot.get(&slot).copied().unwrap_or(slot)
    }

    fn assign(&mut self, handle: u32, max_slot: u32, live: impl Fn(u32) -> bool) -> Option<u32> {
        debug_assert!(handle > max_slot);
        if let Some(&slot) = self.by_handle.get(&handle) {
            return Some(slot);
        }
        if self.by_slot.len() >= self.prune_at {
            let mut first_free: Option<u32> = None;
            self.by_slot.retain(|slot, old| {
                if live(*old) {
                    return true;
                }
                self.by_handle.remove(old);
                first_free = Some(first_free.map_or(*slot, |first| first.min(*slot)));
                false
            });
            if let Some(slot) = first_free {
                self.next = slot;
            }
            self.prune_at = self.by_slot.len().saturating_mul(2).max(64);
        }
        let start = self.next;
        loop {
            let slot = self.next;
            self.next = if slot == max_slot { 0 } else { slot + 1 };
            let previous = self.handle(slot);
            if !live(previous) {
                self.by_handle.remove(&previous);
                self.by_slot.insert(slot, handle);
                self.by_handle.insert(handle, slot);
                return Some(slot);
            }
            if self.next == start {
                return None;
            }
        }
    }
}

/// Public 24-bit text-ref state:
/// - `by_icon`/`by_slot`: datum handles lent to `/icon` values (`0x21`).
/// - `short_*`: eager recycled 24-bit spellings for high-churn namespaces
///   (`0x0f` `/list`, `0x55` `/alist`, `0x21` `/datum` + lent icons).
/// - `overflow`: lazy overflow recycling for all other ref-able namespaces
///   (`0x01..=0x05`, `0x0d`, `0x53`, and `0x0c` dynamic/export resources).
pub(crate) struct LentIds {
    by_icon: RefCell<HashMap<u32, u32>>,
    by_slot: RefCell<HashMap<u32, u32>>,
    short_lists: RefCell<ShortSlots>,
    short_alists: RefCell<ShortSlots>,
    short_datums: RefCell<ShortSlots>,
    overflow: [OnceCell<Box<RefCell<TextSlots>>>; 256],
}

impl Default for LentIds {
    fn default() -> Self {
        Self {
            by_icon: RefCell::new(HashMap::new()),
            by_slot: RefCell::new(HashMap::new()),
            short_lists: RefCell::new(ShortSlots::default()),
            short_alists: RefCell::new(ShortSlots::default()),
            short_datums: RefCell::new(ShortSlots::default()),
            overflow: std::array::from_fn(|_| OnceCell::new()),
        }
    }
}

impl LentIds {
    fn short_for(&self, type_id: u8) -> Option<&RefCell<ShortSlots>> {
        match type_id {
            0x0f => Some(&self.short_lists),
            0x55 => Some(&self.short_alists),
            0x21 => Some(&self.short_datums),
            _ => None,
        }
    }

    pub(crate) fn new_reference(&self, type_id: u8, handle: u32) {
        if let Some(short) = self.short_for(type_id) {
            short.borrow_mut().bind(handle);
        }
    }

    pub(crate) fn release_reference(&self, type_id: u8, handle: u32) {
        if let Some(short) = self.short_for(type_id) {
            short.borrow_mut().release(handle);
        }
    }

    fn overflow_handle(&self, type_id: u8, slot: u32) -> u32 {
        self.overflow[type_id as usize]
            .get()
            .map_or(slot, |table| table.borrow().handle(slot))
    }
}

/// The `(type id, id)` of text that starts with a well-formed hex ref, and the
/// text after its `]`. None when the text is not of that form.
pub(crate) fn parse_text_ref(text: &str) -> Option<(u8, u32, &str)> {
    let hex = text.strip_prefix("[0x")?;
    let digits = hex.bytes().take_while(u8::is_ascii_hexdigit).count();
    if digits == 0 || hex.as_bytes().get(digits) != Some(&b']') {
        return None;
    }
    // strtol into a 32-bit long: an out-of-range number reads as LONG_MAX.
    let significant = hex[..digits].trim_start_matches('0');
    let value = if significant.len() > 8 {
        0x7fff_ffff
    } else {
        u64::from_str_radix(significant, 16).unwrap_or(0).min(0x7fff_ffff) as u32
    };
    Some(((value >> 24) as u8, value & 0x00ff_ffff, &hex[digits + 1..]))
}

impl Vm<'_> {
    /// The engine type id of an object instance: turf 0x01, obj 0x02, mob 0x03,
    /// area 0x04, client 0x05, image family 0x0d, anything else a /datum (0x21).
    pub(crate) fn instance_type_id(&self, id: u32) -> u8 {
        let Some(class) = self.objects.borrow().get(id as usize).map(|o| o.class_id) else { return 0x21 };
        match self.class_tags_rc.get(class as usize) {
            Some(0x0A) => 0x01,
            Some(0x09) => 0x02,
            Some(0x08) => 0x03,
            Some(0x0B) => 0x04,
            _ if self.class_is_client(class) => 0x05,
            _ if self.is_image_family(class) => 0x0d,
            _ => 0x21,
        }
    }

    /// The type id `ref()` prints for a value. TG's `GET_TYPEID()` reads it
    /// (`IS_NORMAL_LIST` tells a 0x0f list from a 0x55 alist; `isfilter()`
    /// compares a filter's 0x53).
    pub(crate) fn ref_type_id(&self, v: Val) -> u8 {
        if self.is_filter(v) {
            return 0x53;
        }
        match v.tag {
            0x29 => self.instance_type_id(v.data),
            0x28 if self.lists().is_alist(v.data) => 0x55,
            0x28 => 0x0f,
            super::icons::PIXELS => 0x21,
            tag => tag,
        }
    }

    /// Register a newly allocated live object in its 24-bit public ref table
    /// (currently high-churn `0x21` datums). Call after any `builtin_types` tagging.
    pub(crate) fn note_new_object(&self, id: u32) {
        let kind = self.ref_type_id(Val::object(id));
        self.world.lent_ids.new_reference(kind, id);
    }

    /// Seed the short-slot ref tables from all live boot-time lists and objects.
    pub(crate) fn seed_boot_text_refs(&self) {
        let list_len = self.dmlists.borrow().len();
        let lists = self.lists();
        for id in 0..list_len as u32 {
            if lists.is_live(id) {
                let kind = if lists.is_alist(id) { 0x55 } else { 0x0f };
                self.world.lent_ids.new_reference(kind, id);
            }
        }
        let ids: Vec<u32> = self.objects.borrow().entries().map(|(id, _)| id as u32).collect();
        for id in ids {
            self.note_new_object(id);
        }
    }

    fn text_handle_live(&self, type_id: u8, handle: u32) -> bool {
        match type_id {
            0x0f | 0x55 => {
                self.lists().is_live(handle) && self.lists().is_alist(handle) == (type_id == 0x55)
            }
            0x0c => {
                self.icon_store.resource(handle).is_some()
                    || self.world_exports.borrow().contains_file(handle)
            }
            0x01..=0x05 | 0x0d | 0x21 | 0x53 => {
                if type_id == 0x21 && self.world.lent_ids.by_slot.borrow().contains_key(&handle) {
                    return true;
                }
                let alive = self
                    .objects
                    .borrow()
                    .get(handle as usize)
                    .is_some_and(|o| o.class_id != DELETED_CLASS);
                alive && self.ref_type_id(Val::object(handle)) == type_id
            }
            _ => false,
        }
    }

    pub(crate) fn ref_text(&self, v: Val) -> String {
        if matches!(v.tag, 0x28 | 0x29 | super::icons::PIXELS | 0x0c)
            && v != WORLD_CONTENTS
        {
            let type_id = self.ref_type_id(v);
            let handle = if v.tag == super::icons::PIXELS {
                self.lent_icon_id(v.data)
            } else {
                v.data
            };
            if !self.text_handle_live(type_id, handle) {
                return "[0x0]".to_owned();
            }
            let slot = if let Some(short) = self.world.lent_ids.short_for(type_id) {
                let Some(slot) = short.borrow_mut().expose_handle(handle) else {
                    return "[0x0]".to_owned();
                };
                slot
            } else if handle <= MAX_TEXT_SLOT {
                handle
            } else {
                let table = self.world.lent_ids.overflow[type_id as usize].get_or_init(Default::default);
                let Some(slot) = table
                    .borrow_mut()
                    .assign(handle, MAX_TEXT_SLOT, |h| self.text_handle_live(type_id, h))
                else {
                    return "[0x0]".to_owned();
                };
                slot
            };
            return format!("[0x{:x}]", (u32::from(type_id) << 24) | slot);
        }
        format!("[0x{:x}]", (u32::from(self.ref_type_id(v)) << 24) | v.data)
    }

    /// The datum id an icon's ref uses, lent from the object table on first use.
    fn lent_icon_id(&self, icon: u32) -> u32 {
        let lent = &self.world.lent_ids;
        if let Some(&slot) = lent.by_icon.borrow().get(&icon) {
            return slot;
        }
        let slot = self.objects.borrow_mut().push(ObjSlot { class_id: DELETED_CLASS, fields: Default::default(), created: 0 });
        lent.by_icon.borrow_mut().insert(icon, slot);
        lent.by_slot.borrow_mut().insert(slot, icon);
        lent.new_reference(0x21, slot);
        slot
    }

    /// The live value a `(type id, slot)` pair names, or null (TestRef per type).
    pub(crate) fn ref_target(&self, type_id: u8, slot: u32) -> Val {
        match type_id {
            0x06 => {
                let base = self.strings.len();
                let live = (slot as usize) < base || {
                    let pool = self.dyn_strings.borrow();
                    let idx = slot as usize - base;
                    idx < pool.len() && !pool.is_free(idx)
                };
                if live {
                    Val { tag: 0x06, data: slot }
                } else {
                    Val::null()
                }
            }
            0x0e => if slot == 0 { WORLD } else { Val::null() },
            0x08..=0x0b | 0x20 => {
                if self.class_paths.get(slot as usize).is_some_and(|path| class_type_tag(path) == type_id) {
                    Val { tag: type_id, data: slot }
                } else {
                    Val::null()
                }
            }
            0x26 => if (slot as usize) < self.procs.len() { Val { tag: 0x26, data: slot } } else { Val::null() },
            0x2a => Val { tag: 0x2a, data: slot },
            0x0f | 0x55 => {
                let Some(id) = self.world.lent_ids.short_for(type_id).and_then(|s| s.borrow().handle(slot)) else {
                    return Val::null();
                };
                if self.text_handle_live(type_id, id) { Val { tag: 0x28, data: id } } else { Val::null() }
            }
            0x0c => {
                // Resource values: `locate("[0xcXXXXXX]")` is how
                // /datum/asset/json/icon_ref_map discovers every compiled DMI,
                // and overflow remapping also covers dynamic/export 0x0c handles.
                let id = self.world.lent_ids.overflow_handle(0x0c, slot);
                if self.text_handle_live(0x0c, id) { Val { tag: 0x0c, data: id } } else { Val::null() }
            }
            super::appearance::APPEARANCE => {
                if self.appearances.borrow().entries.get(slot as usize).is_some() {
                    Val { tag: super::appearance::APPEARANCE, data: slot }
                } else {
                    Val::null()
                }
            }
            0x21 => {
                let Some(id) = self.world.lent_ids.short_datums.borrow().handle(slot) else {
                    return Val::null();
                };
                if let Some(&icon) = self.world.lent_ids.by_slot.borrow().get(&id) {
                    return Val { tag: super::icons::PIXELS, data: icon };
                }
                if self.text_handle_live(0x21, id) { Val::object(id) } else { Val::null() }
            }
            0x01..=0x05 | 0x0d | 0x53 => {
                let id = self.world.lent_ids.overflow_handle(type_id, slot);
                if self.text_handle_live(type_id, id) { Val::object(id) } else { Val::null() }
            }
            _ => Val::null(),
        }
    }

    /// `locate(text)` (`bare_tag`) or a Topic href's ref (not `bare_tag`): the value,
    /// and the text after the ref's `]` when the hex form named it.
    pub(crate) fn locate_text_ref<'t>(&self, text: &'t str, bare_tag: bool) -> (Val, Option<&'t str>) {
        if let Some((type_id, id, rest)) = parse_text_ref(text) {
            return (self.ref_target(type_id, id), Some(rest));
        }
        let tag = match text.strip_prefix('[') {
            Some(inner) => match inner.trim_start_matches('[').split_once(']') {
                Some((tag, _)) => tag,
                None => return (Val::null(), None),
            },
            None if bare_tag => text,
            None => return (Val::null(), None),
        };
        (self.locate_by_tag(tag), None)
    }
}

#[cfg(test)]
mod tests {
    use super::parse_text_ref;

    #[test]
    fn hex_refs_parse_up_to_the_first_bracket() {
        assert_eq!(parse_text_ref("[0x2100002a]"), Some((0x21, 0x2a, "")));
        assert_eq!(parse_text_ref("[0xe000000]cmd"), Some((0x0e, 0, "cmd")));
        assert_eq!(parse_text_ref("[0x0]"), Some((0, 0, "")));
        // Not hex refs: these fall to the tag lookup.
        assert_eq!(parse_text_ref("[0x]"), None);
        assert_eq!(parse_text_ref("[0xzz]"), None);
        assert_eq!(parse_text_ref("[0X21000001]"), None);
        assert_eq!(parse_text_ref("[0x21000001"), None);
        assert_eq!(parse_text_ref("0x21000001]"), None);
    }

    #[test]
    fn out_of_range_refs_saturate_like_strtol() {
        // A number past 0x7fffffff reads as LONG_MAX: type 0x7f, never live.
        assert_eq!(parse_text_ref("[0x80000000]"), Some((0x7f, 0xff_ffff, "")));
        assert_eq!(parse_text_ref("[0x2101000000]"), Some((0x7f, 0xff_ffff, "")));
        assert_eq!(parse_text_ref("[0x00000000000000000021000001]"), Some((0x21, 1, "")));
    }

    #[test]
    fn text_slots_remap_high_bit_and_overflow_handles_without_clobbering_live_low_slots() {
        use super::{MAX_TEXT_SLOT, TextSlots};
        let mut slots = TextSlots::default();
        let compiled_live = |h: u32| h < 3;
        let dyn_a = 1u32 << 31;
        let dyn_b = (1u32 << 30) | 7;
        let slot_a = slots.assign(dyn_a, MAX_TEXT_SLOT, |h| compiled_live(h) || h == dyn_a).unwrap();
        assert_eq!(slot_a, 3);
        assert_eq!(slots.handle(slot_a), dyn_a);
        // Compiled resources 0..3 stay untouched.
        assert_eq!(slots.handle(0), 0);
        assert_eq!(slots.handle(2), 2);
        // Once dyn_a dies, a later overflow handle can reuse its slot on prune/wrap.
        let slot_b = slots.assign(dyn_b, MAX_TEXT_SLOT, |h| compiled_live(h) || h == dyn_b).unwrap();
        assert!(slot_b <= MAX_TEXT_SLOT);
        assert_eq!(slots.handle(slot_b), dyn_b);
        // Formatted ref keeps the 0x0c type byte intact.
        let text = format!("[0x{:x}]", (0x0cu32 << 24) | slot_b);
        assert_eq!(parse_text_ref(&text), Some((0x0c, slot_b, "")));
    }

    #[test]
    fn lent_ids_keep_list_alist_and_datum_namespaces_separate_past_24_bits() {
        use super::{LentIds, MAX_TEXT_SLOT};
        let lent = LentIds::default();
        for h in 0..4u32 {
            lent.new_reference(0x0f, h);
            lent.new_reference(0x55, h);
            lent.new_reference(0x21, h);
        }
        lent.release_reference(0x0f, 1);
        let big_list = MAX_TEXT_SLOT + 10;
        lent.new_reference(0x0f, big_list);
        let slot = lent.short_lists.borrow_mut().expose_handle(big_list).unwrap();
        assert_eq!(slot, 1);
        assert_eq!(lent.short_lists.borrow().handle(1), Some(big_list));
        // Alist and datum slot 1 still map to handle 1.
        assert_eq!(lent.short_alists.borrow().handle(1), Some(1));
        assert_eq!(lent.short_datums.borrow().handle(1), Some(1));
    }
}
