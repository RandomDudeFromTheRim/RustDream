//! VM-derived desktop wire snapshot.
//!
//! This module reads the modular VM's map, objects and atom variables and
//! turns them into the plaintext s2c bodies stock DreamSeeker expects. The
//! captured minimal-world bodies in `world.rs` are kept only as appearance
//! templates and as regression fixtures; no world content is replayed here.

use std::collections::{HashMap, HashSet};

use super::appearance::{appearance, short_label, AppearanceParams, AppearanceVars};
use super::bytes::Writer;
use super::resource::res_id;
use super::server::ResourceFile;
use super::world;
use crate::format::MobVision;
use crate::runtime::{class_default_value, Val, Vm};

pub const DIR_NORTH: u8 = 1;
pub const DIR_SOUTH: u8 = 2;
pub const DIR_EAST: u8 = 4;
pub const DIR_WEST: u8 = 8;

/// `world.map_format` constants as stored in the DMB tail.
pub const MAP_TOPDOWN: u16 = 0;
pub const MAP_ISOMETRIC: u16 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct VisualKey {
    kind: u8,
    name: String,
    icon: u32,
    icon_state: String,
    dir: u8,
    layer_bits: u32,
}

#[derive(Clone, Debug)]
struct Visual {
    key: VisualKey,
    body: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct WireObject {
    pub object_id: u32,
    pub appid: u32,
    pub x: u16,
    pub y: u16,
    pub z: u16,
    pub dir: u8,
    pub kind: u8,
    /// Stable wire record id, allocated per table at snapshot time.
    pub reference: u32,
    /// Monotonic generation key paired with `reference` in inview records.
    pub key: u16,
}

/// Viewport geometry for one client. The DMB supplies the boot defaults, but
/// TG changes `client.view` at runtime (square/widescreen and zoom), so the wire
/// bodies that depend on view size take this explicitly instead of reading the
/// snapshot's baked-in dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub view_w: u16,
    pub view_h: u16,
    pub win_w: u16,
    pub win_h: u16,
}

impl Viewport {
    /// Stock derives the wire extents from the client's view diameter: the
    /// displayed view adds two tiles and the window adds ten.
    pub fn from_view(view_w: u16, view_h: u16) -> Self {
        Self {
            view_w: view_w.saturating_add(2),
            view_h: view_h.saturating_add(2),
            win_w: view_w.saturating_add(10),
            win_h: view_h.saturating_add(10),
        }
    }

    /// Expanded window sent in the second `0x003e`, which is also the footprint
    /// armed by the following `0x0061`.
    fn cache(&self) -> (u16, u16) {
        (self.win_w.saturating_add(2), self.win_h.saturating_add(2))
    }
}

#[derive(Clone, Debug)]
pub struct WireWorld {
    pub width: u16,
    pub height: u16,
    pub depth: u16,
    pub win_w: u16,
    pub win_h: u16,
    pub view_w: u16,
    pub view_h: u16,
    /// Live `world.name`, sent by the `0x0072` world-info frame.
    pub world_name: String,
    /// VM turf object id per z-major grid cell; `u32::MAX` means no turf.
    pub turf_ids: Vec<u32>,
    /// Appearance id per z-major grid cell. `0` is the implicit default turf;
    /// no cell uses the `0xffff` sentinel in a normal map cache.
    pub turf_appids: Vec<u32>,
    /// Compact area index per z-major grid cell, matching the first word of an
    /// `area_appids` binding. `0` is the implicit default area and `0xffff`
    /// means no area.
    pub turf_area_index: Vec<u32>,
    /// `(compact area index, appearance id)` bindings sent by `0x0020`.
    pub area_appids: Vec<(u32, u32)>,
    pub objects: Vec<WireObject>,
    pub player: WireObject,
    /// The player's base appearance, used by the initial `0x0007`.
    pub base_appid: u32,
    /// Player appearance id for each of the four BYOND directions.
    pub player_apps: HashMap<u8, u32>,
    pub client_appid: u32,
    pub appearances: Vec<(u32, Vec<u8>)>,
    /// One past the highest appid allocated for this snapshot. This is higher
    /// than the highest appearance body: stock leaves gaps for hidden atoms and
    /// for the client/mob boundary, and dynamic updates must not reuse them.
    pub allocated_appid_high: u32,
    /// First low-range appid stock DD uses for a post-login visual change. It is
    /// deliberately lower than the player's boot appearance in a small world.
    pub dynamic_appid_base: u32,
    /// Next id handed to a live map/appearance mutation.
    pub next_dynamic_appid: u32,
    /// Ids already used by the boot scene. The low-range dynamic allocator must
    /// skip these even though it starts below the player's appearance.
    pub reserved_appids: HashSet<u32>,
    /// Next `0x0008` generation key for a dynamically created movable.
    pub next_object_key: u16,
    /// Next stable record id for dynamically created movables.
    pub next_object_ref: u32,
    /// Current appearance id per VM object, including boot turfs and areas.
    pub visual_appids: HashMap<u32, u32>,
    /// Projection reported by `0x0007`'s eye block. This is the wire camera
    /// mode, not the DM `world.map_format` constant.
    pub view_mode: u8,
    /// Raw `world.icon_size` components sent by `0x00c8`.
    pub tile_w: u16,
    pub tile_h: u16,
    /// Raw `world.map_format` constant sent by `0x00c8`. Tiled icons use
    /// `0x8000`.
    pub map_format: u16,
    /// The eye's `glide_size` (TG: 8.0, minimal world: 0.0).
    pub glide_size: f32,
    /// The mob's `sight` mask (minimal world: 0, stock TG: 0x3c).
    pub sight: u8,
    /// The mob's `see_in_dark`, the vision block's first payload byte.
    pub see_in_dark: u8,
    /// The mob's `see_invisible`, the vision block's second payload byte.
    pub see_invisible: u8,
    /// The player's `appearance_flags` for the initial frame: the same word its
    /// `0x0026` record carries (minimal world 0x86, stock TG 0x60200000).
    pub eye_flags: u32,
}

/// The eye/vision values a `0x0007` frame carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeState {
    pub eye_flags: u32,
    pub see_in_dark: u8,
    pub see_invisible: u8,
    pub sight: u8,
    pub view_mode: u8,
    pub glide_size: f32,
}

/// One live `/client/screen` entry, ready for an `0x0076` record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireHudPlacement {
    /// VM object this placement tracks. Runtime `flick()` targets name it.
    pub object_id: u32,
    /// Stable inview record id, allocated after the snapshot's map objects.
    pub ref_id: u32,
    /// Generation key published alongside `ref_id` in boot `0x0008`.
    pub key: u16,
    pub ver: u16,
    pub appid: u32,
    /// Wire atom kind used by `0x00c7`/`0x006c`: 1 turf, 2 obj, 3 mob, 4 area.
    pub kind: u8,
    /// Resource ordinal of this placement's current icon, reused by `0x006c`.
    pub icon: u32,
}

impl WireHudPlacement {
    /// `op` is 2 for an initial add and 3 for a later update. The end offset
    /// is cumulative from the body start, not relative to the record.
    fn append_body(&self, w: &mut Writer, op: u8) {
        let start = w.len();
        w.u8(op).u16le(0).u8(2).u32le(self.ref_id).u16le(self.ver).u32le(self.appid);
        let end = w.len() as u16;
        w.buf[start + 1..start + 3].copy_from_slice(&end.to_le_bytes());
    }

    pub(crate) fn body(&self, op: u8) -> Vec<u8> {
        let mut w = Writer::with_capacity(14);
        self.append_body(&mut w, op);
        w.into_vec()
    }
}

/// Per-client HUD appearances and the frames that place them in screen order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireHud {
    pub appearances: Vec<(u32, Vec<u8>)>,
    pub placements: Vec<WireHudPlacement>,
}

/// Reverse lookup for refs DreamSeeker echoes in click and verb input. Wire
/// snapshots use compact table refs, while the VM resolves atoms by object id.
pub type WireRefMap = HashMap<u32, u32>;

/// Build one client's wire-ref -> VM-object-id table from the world snapshot it
/// was sent and its current HUD snapshot. HUD refs continue the world table, so
/// the two can share a map without collisions in a valid snapshot.
pub fn wire_ref_map(world: Option<&WireWorld>, hud: Option<&WireHud>) -> WireRefMap {
    let mut map = WireRefMap::new();
    if let Some(world) = world {
        for object in &world.objects {
            map.insert(object.reference, object.object_id);
        }
        if world.player.object_id != 0 {
            map.insert(world.player.reference, world.player.object_id);
        }
    }
    if let Some(hud) = hud {
        for placement in &hud.placements {
            map.insert(placement.ref_id, placement.object_id);
        }
    }
    map
}

fn append_removal(w: &mut Writer, position: usize) {
    let start = w.len();
    w.u8(1).u16le(0).u32le(position as u32).u16le(1);
    let end = w.len() as u16;
    w.buf[start + 1..start + 3].copy_from_slice(&end.to_le_bytes());
}

impl WireHud {
    /// `op` is 2 for an initial add and 3 for a later update.
    pub fn placement_body(&self, op: u8) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.placements.len() * 14);
        for p in &self.placements {
            p.append_body(&mut w, op);
        }
        w.into_vec()
    }

    /// Build `0x0076` op 1 records. The index is a list position, not a ref, so
    /// callers remove positions in descending order to keep earlier ones valid.
    pub fn removal_body(positions: &[usize]) -> Vec<u8> {
        let mut w = Writer::with_capacity(positions.len() * 9);
        for &position in positions {
            append_removal(&mut w, position);
        }
        w.into_vec()
    }
}

/// One stock-shaped `0x0076` refresh plus the appearances it references.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireHudDiff {
    pub body: Vec<u8>,
    /// Appids in the order their records appear, for sending `0x0026` bodies
    /// before the `0x0076` frame that points at them.
    pub appids: Vec<u32>,
    pub removals: usize,
    pub adds: usize,
    pub updates: usize,
}

impl WireHudDiff {
    /// Diff two screen snapshots the way stock DD does:
    /// walk the old list and emit an update or a positional removal for each
    /// entry, then walk the new list and emit additions. All records share one
    /// `0x0076` frame.
    pub fn between(old: Option<&WireHud>, new: &WireHud) -> Self {
        let old_placements: &[WireHudPlacement] = old
            .map(|h| h.placements.as_slice())
            .unwrap_or(&[]);
        let mut diff = Self::default();
        let mut w = Writer::with_capacity(
            (old_placements.len() + new.placements.len()) * 14,
        );

        for (position, p) in old_placements.iter().enumerate() {
            if let Some(q) = new.placements.iter().find(|q| q.object_id == p.object_id) {
                if q != p {
                    q.append_body(&mut w, 3);
                    diff.push_appid(q.appid);
                    diff.updates += 1;
                }
            } else {
                // Stock computes each removal index against the list as it
                // would be after earlier removals in the same frame, so a run
                // of deletes can repeat the same index.
                append_removal(&mut w, position - diff.removals);
                diff.removals += 1;
            }
        }
        for p in &new.placements {
            if !old_placements.iter().any(|q| q.object_id == p.object_id) {
                p.append_body(&mut w, 2);
                diff.push_appid(p.appid);
                diff.adds += 1;
            }
        }
        diff.body = w.into_vec();
        diff
    }

    fn push_appid(&mut self, appid: u32) {
        if !self.appids.contains(&appid) {
            self.appids.push(appid);
        }
    }
}

struct Builder<'a, 'b> {
    vm: &'a Vm<'b>,
    resources: &'a [ResourceFile],
    next_appid: u32,
    /// Current appid per screen object, used to detect appearance changes.
    by_object: HashMap<u32, u32>,
    /// Last body sent for each appid, so a changed appearance gets a new appid
    /// the way stock DD does instead of reusing the old one.
    old_bodies: HashMap<u32, Vec<u8>>,
    by_key: HashMap<VisualKey, u32>,
    /// Appids whose `0x0026` is already on the wire. Invisible objects still
    /// consume an id, but stock does not send their appearance body.
    sent_appids: HashSet<u32>,
    default_turf_registered: bool,
    default_area_registered: bool,
    appearances: Vec<(u32, Vec<u8>)>,
    /// VM object ids whose appearance is inside the current map footprint.
    visible_objects: HashSet<u32>,
    /// Compact `0x0020` indices. Index 0 is always the implicit default area;
    /// custom areas are numbered in creation order from 1.
    area_appids: Vec<(u32, u32)>,
    by_area: HashMap<u32, u32>,
    next_area_index: u32,
}

fn field_id(vm: &Vm<'_>, name: &str) -> Option<u32> {
    vm.strings.iter().position(|s| s == name).map(|i| i as u32)
}

/// Every interned id for a var name. DMBs can intern built-in names more than
/// once, so structural reads must consider all of them. The result is cached:
/// these names are fixed by the DMB, and scanning its ~386k strings once per
/// screen atom per tick is orders of magnitude more expensive than the lookup.
fn field_ids(vm: &Vm<'_>, name: &str) -> Vec<u32> {
    if let Some(ids) = vm.wire_field_ids.borrow().get(name) {
        return ids.clone();
    }
    let mut ids: Vec<u32> = vm.strings.iter().enumerate()
        .filter(|(_, text)| text.as_str() == name)
        .map(|(i, _)| i as u32)
        .collect();
    let base = vm.strings.len() as u32;
    ids.extend(vm.dyn_strings.borrow().iter().enumerate()
        .filter(|(_, text)| text.as_str() == name)
        .map(|(i, _)| base + i as u32));
    vm.wire_field_ids.borrow_mut().insert(name.to_owned(), ids.clone());
    ids
}

fn non_null(value: Val) -> Option<Val> {
    (value.tag != 0).then_some(value)
}

fn field_any_ex(vm: &Vm<'_>, id: u32, name: &str, honor_null_own: bool) -> Option<Val> {
    let ids = field_ids(vm, name);
    let class_id = {
        let objects = vm.objects.borrow();
        objects.get(id as usize)?.class_id
    };
    if let Some(value) = ids.iter()
        .find_map(|&field| vm.objects.borrow().get(id as usize)
            .and_then(|slot| slot.fields.get(&field).copied())
            .filter(|value| honor_null_own || non_null(*value).is_some())) {
        return Some(value);
    }
    let mut class_id = class_id;
    for _ in 0..64 {
        if let Some(defaults) = vm.class_defaults.get(class_id as usize) {
            if let Some(value) = ids.iter().find_map(|&field| {
                defaults.iter().find(|(key, _)| *key == field).map(|(_, value)| *value).and_then(non_null)
            }) {
                return Some(value);
            }
        }
        // Compile-time DMB defaults are a separate map: applying them to the
        // runtime broke TG initialization, but the wire still needs values such
        // as `screen_loc` that failed to materialize on the live instance.
        if let Some(defaults) = vm.dmb_defaults.get(class_id as usize) {
            if let Some(value) = ids.iter().find_map(|&field| {
                defaults.iter().find(|(key, _)| *key == field).map(|(_, value)| *value).and_then(non_null)
            }) {
                return Some(value);
            }
        }
        let Some(parent) = vm.class_parents.get(class_id as usize).copied()
            .filter(|&parent| parent != 0xFFFF) else { break };
        class_id = parent;
    }
    None
}

/// Own field or inherited class default. A null own field is ignored so a
/// failed runtime proc cannot hide a DMB default from the wire snapshot.
fn field_any(vm: &Vm<'_>, id: u32, name: &str) -> Option<Val> {
    field_any_ex(vm, id, name, false)
}

/// Like `field_any`, but an explicit runtime `null` wins over the class
/// default. `screen_loc = null` is how TG hides HUD elements.
fn field_any_live(vm: &Vm<'_>, id: u32, name: &str) -> Option<Val> {
    field_any_ex(vm, id, name, true)
}

/// Structural class defaults only. TG's runtime often leaves HUD vars at a
/// class value that DD materialises from the DMB, so these win over a live zero
/// when the live object did not actually initialise the var.
fn dmb_any(vm: &Vm<'_>, id: u32, name: &str) -> Option<Val> {
    let ids = field_ids(vm, name);
    let mut class_id = {
        let objects = vm.objects.borrow();
        objects.get(id as usize)?.class_id
    };
    for _ in 0..64 {
        if let Some(defaults) = vm.dmb_defaults.get(class_id as usize) {
            if let Some(value) = ids.iter().find_map(|&field| {
                defaults.iter().find(|(key, _)| *key == field).map(|(_, value)| *value).and_then(non_null)
            }) {
                return Some(value);
            }
        }
        let Some(parent) = vm.class_parents.get(class_id as usize).copied()
            .filter(|&parent| parent != 0xFFFF) else { break };
        class_id = parent;
    }
    None
}

/// A live zero can be an unmaterialised var rather than a deliberate wire value.
/// Prefer an explicit live value, then fall back to a nonzero DMB class default.
fn hud_number(vm: &Vm<'_>, id: u32, name: &str) -> Option<f32> {
    let nonzero = |v: f32| v.is_finite() && v != 0.0;
    number_any(vm, id, name).filter(|&v| nonzero(v)).or_else(|| {
        dmb_any(vm, id, name)
            .filter(|v| v.tag == 0x2A)
            .map(|v| v.as_f32())
            .filter(|&v| nonzero(v))
    })
}

fn field_of(vm: &Vm<'_>, id: u32, field: Option<u32>) -> Option<Val> {
    let field = field?;
    let objects = vm.objects.borrow();
    let slot = objects.get(id as usize)?;
    if let Some(v) = slot.fields.get(&field) {
        return Some(*v);
    }
    class_default_value(
        &vm.class_defaults,
        vm.class_tags_rc.as_slice(),
        slot.class_id,
        field,
    )
}

fn text_of(vm: &Vm<'_>, value: Option<Val>) -> String {
    match value {
        Some(Val { tag: 0x06 | 0x0d, data }) => vm.string_of(data),
        _ => String::new(),
    }
}

fn num_of(value: Option<Val>, default: f32) -> f32 {
    value
        .filter(|v| v.tag == 0x2a)
        .map(|v| v.as_f32())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

/// Read a numeric `world` var, falling back to `default` when the DMB does not
/// define it or holds a non-finite value.
fn world_num(vm: &Vm<'_>, name: &str, default: f32) -> f32 {
    field_id(vm, name)
        .map(|id| vm.world.get(id))
        .and_then(|value| {
            let n = num_of(Some(value), default);
            n.is_finite().then_some(n)
        })
        .unwrap_or(default)
}

fn number_any(vm: &Vm<'_>, id: u32, name: &str) -> Option<f32> {
    field_any(vm, id, name)
        .filter(|v| v.tag == 0x2a)
        .map(|v| v.as_f32())
        .filter(|v| v.is_finite())
}

/// BYOND stores extended `sight`, `see_in_dark` and `see_invisible` in the DMB
/// mob type table, not in class defaults. Resolve the nearest class with an
/// extended entry so a player mob inherits its base mob's vision.
fn mob_vision(vm: &Vm<'_>, id: u32) -> Option<MobVision> {
    let mut class_id = {
        let objects = vm.objects.borrow();
        objects.get(id as usize)?.class_id
    };
    for _ in 0..64 {
        if let Some(vision) = vm.mob_vision.get(class_id as usize).copied().flatten() {
            return Some(vision);
        }
        let Some(parent) = vm.class_parents.get(class_id as usize).copied()
            .filter(|&parent| parent != 0xFFFF) else { break };
        class_id = parent;
    }
    None
}

/// Eye/vision vars are frequently left at an inherited or DMB default on the
/// live instance. DD sends the effective value, so gather every nonzero numeric
/// candidate from the live field, the runtime class chain and the DMB defaults.
/// A zero own field is an unmaterialised var here, not an override: BYOND's
/// `field_any` stops at it, which hid TG's inherited appearance and vision vars.
fn eye_values(vm: &Vm<'_>, id: u32, name: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let ids = field_ids(vm, name);
    if let Some(vision) = mob_vision(vm, id) {
        let value = match name {
            "sight" => Some(vision.sight as f32),
            "see_in_dark" => Some(vision.see_in_dark as f32),
            "see_invisible" => Some(vision.see_invisible as f32),
            _ => None,
        };
        if let Some(value) = value.filter(|n| *n != 0.0) {
            out.push(value);
        }
    }
    let mut push = |value: Option<Val>| {
        if let Some(value) = value {
            if value.tag == 0x2a {
                let n = value.as_f32();
                if n.is_finite() && n != 0.0 {
                    out.push(n);
                }
            }
        }
    };

    let class_id = {
        let objects = vm.objects.borrow();
        let Some(slot) = objects.get(id as usize) else { return out };
        for &field in &ids {
            push(slot.fields.get(&field).copied());
        }
        slot.class_id
    };
    let mut class_id = class_id;
    for _ in 0..64 {
        if let Some(row) = vm.class_defaults.get(class_id as usize) {
            for &field in &ids {
                push(row.iter().find(|(key, _)| *key == field).map(|(_, value)| *value));
            }
        }
        if let Some(row) = vm.dmb_defaults.get(class_id as usize) {
            for &field in &ids {
                push(row.iter().find(|(key, _)| *key == field).map(|(_, value)| *value));
            }
        }
        let Some(parent) = vm.class_parents.get(class_id as usize).copied()
            .filter(|&parent| parent != 0xFFFF) else { break };
        class_id = parent;
    }
    out
}

fn eye_number(vm: &Vm<'_>, id: u32, name: &str, fallback: f32) -> f32 {
    eye_values(vm, id, name)
        .into_iter()
        .chain(std::iter::once(fallback))
        .fold(0.0, f32::max)
}

/// Bits DD reserves in the wire appearance word but does not expose as a DM
/// `appearance_flags` value. Small-ID DMBs use `0x86`. Large-ID DMBs have no
/// global reservation: their wire word is the compiled class/DM value, and a
/// reserve here would add a bit stock only reports when the DMB actually has it.
fn reserved_flags(vm: &Vm<'_>) -> u32 {
    if vm.large_ids { 0 } else { 0x86 }
}

/// Appearance flags combine: a mob inherits base bits from `/atom/movable`
/// and its class chain, while DD also keeps the built-in `/mob` bits. Taking
/// only the largest candidate would drop those lower bits.
fn eye_flags(vm: &Vm<'_>, id: u32) -> u32 {
    let mut flags = eye_values(vm, id, "appearance_flags")
        .into_iter()
        .fold(0u32, |flags, value| flags | value as u32);
    let reserved = reserved_flags(vm);
    let mut class_id = {
        let objects = vm.objects.borrow();
        let Some(slot) = objects.get(id as usize) else { return flags | reserved };
        slot.class_id
    };
    // In large-ID DMBs the class word's lowest seven bits carry animation bits
    // that DD does not put in the `0x0007` appearance word. Bit 0x80 is a real
    // compiled appearance bit and must survive. Small-ID worlds expose the full
    // class word.
    let class_mask = if vm.large_ids { !0x7f } else { !0 };
    for _ in 0..64 {
        flags |= vm.class_flags_rc.get(class_id as usize).copied().unwrap_or(0) & class_mask;
        let Some(parent) = vm.class_parents.get(class_id as usize).copied()
            .filter(|&parent| parent != 0xFFFF) else { break };
        class_id = parent;
    }
    flags | reserved
}

/// Effective eye/vision values for the mob a client is actually bound to. The
/// boot snapshot is built before `/client/New` runs, so TG's initial preview mob
/// would otherwise supply the first `0x0007` even after the client has switched
/// to its real (/observer) mob.
pub fn eye_state_for_vm(vm: &Vm<'_>, id: u32, view_mode: u8) -> Option<EyeState> {
    if id == 0 || id == u32::MAX {
        return None;
    }
    let objects = vm.objects.borrow();
    let slot = objects.get(id as usize)?;
    if slot.class_id == crate::runtime::DELETED_CLASS {
        return None;
    }
    Some(EyeState {
        eye_flags: eye_flags(vm, id),
        see_in_dark: eye_number(vm, id, "see_in_dark", 2.0) as u8,
        see_invisible: eye_number(vm, id, "see_invisible", 0.0) as u8,
        sight: eye_number(vm, id, "sight", 0.0) as u8,
        view_mode,
        glide_size: eye_number(vm, id, "glide_size", 0.0),
    })
}

fn text_any(vm: &Vm<'_>, id: u32, name: &str) -> String {
    text_of(vm, field_any(vm, id, name))
}

fn text_any_live(vm: &Vm<'_>, id: u32, name: &str) -> String {
    text_of(vm, field_any_live(vm, id, name))
}

fn color_any(vm: &Vm<'_>, id: u32) -> Option<[u8; 4]> {
    let text = text_any(vm, id, "color");
    let hex = text.strip_prefix('#')?;
    let byte = |at: usize| -> Option<u8> { u8::from_str_radix(hex.get(at..at + 2)?, 16).ok() };
    match hex.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

/// DM matrices store their six components on the object under single-letter
/// names. Read whichever spelling the DMB interned.
fn transform_any(vm: &Vm<'_>, id: u32) -> Option<[f32; 6]> {
    let candidates = ["a", "b", "c", "d", "e", "f"];
    let mut out = [0.0; 6];
    for (slot, name) in candidates.iter().enumerate() {
        out[slot] = hud_number(vm, id, name)?;
    }
    Some(out)
}

/// Collect the procpath values in a DM `verbs` list. Stock DD puts these ids in
/// the 0x0026 appearance record so DreamSeeker can resolve verb commands.
///
/// The list is reversed relative to the VM's DM list: stock TG's client
/// appearance is exactly the reverse of ours today, and DreamSeeker only
/// resolves client verbs when the ids arrive in stock's order.
fn verb_ids(vm: &Vm<'_>, value: Option<Val>) -> Vec<u16> {
    let Some(value) = value else { return Vec::new() };
    if value.tag != 0x28 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in vm.dmlists.borrow().get(value.data as usize).into_iter().flatten() {
        if item.tag == 0x26 && let Ok(id) = u16::try_from(item.data) {
            out.push(id);
        }
    }
    out.reverse();
    out
}

/// Extract the proc ids from an object's live `verbs` field, for dynamic updates.
/// TG's `add_verb` can add the same proc more than once across a round; stock DD
/// advertises each id once per appearance.
pub fn live_verb_ids(vm: &Vm<'_>, object: Val) -> Vec<u16> {
    let mut ids = verb_ids(vm, vm.field_by_name(object, "verbs"));
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    ids
}

fn verbs_for_class(vm: &Vm<'_>, path: &str) -> Vec<u16> {
    let Some(class_id) = vm.class_paths.iter().position(|p| p == path) else {
        return Vec::new();
    };
    let field = field_id(vm, "verbs");
    let value = vm.class_defaults.get(class_id).and_then(|defaults| {
        defaults.iter().find(|(key, _)| Some(*key) == field).map(|(_, value)| *value)
    });
    verb_ids(vm, value)
}

fn default_layer(kind: u8) -> f32 {
    match kind {
        0x0b => 1.0,
        0x0a => 2.0,
        0x09 => 3.0,
        0x08 => 4.0,
        _ => 0.0,
    }
}

/// Atom kind used by the desktop appearance tail. The DMB class tag marks both
/// `/obj` and `/mob` as 0x08, so the class path disambiguates them.
fn visual_kind(vm: &Vm<'_>, class_id: u32, fallback: u8) -> u8 {
    let path = vm.class_paths.get(class_id as usize).map_or("", String::as_str);
    match crate::runtime::class_type_tag(path) {
        0x20 => fallback,
        kind => kind,
    }
}

/// Map the DMB class tag used by appearances to the atom kind named by the
/// flick frames. `0x08`/`0x09` are the desktop's obj/screen and mob records.
fn flick_target_kind(kind: u8) -> u8 {
    match kind {
        0x08 => 3,
        0x09 => 2,
        0x0A => 1,
        0x0B => 4,
        _ => 2,
    }
}

fn template(kind: u8, dir: u8) -> &'static [u8] {
    match kind {
        0x0b => world::APP_AREA,
        0x0a => world::APP_FLOOR,
        0x09 => world::APP_OBSTACLE,
        0x08 => match dir {
            DIR_NORTH => world::APP_DIR_NORTH,
            DIR_EAST => world::APP_DIR_EAST,
            DIR_WEST => world::APP_DIR_WEST,
            _ => world::APP_DIR_SOUTH,
        },
        0x20 => world::APP_CLIENT,
        _ => world::APP_OBSTACLE,
    }
}

fn icon_ordinal_for(vm: &Vm<'_>, resources: &[ResourceFile], value: Option<Val>) -> u32 {
    let Some(value) = value else { return 0xffff };
    if !matches!(value.tag, 0x0c | 0x27) {
        return 0xffff;
    }
    let crc = if value.data & 0x8000_0000 != 0 {
        // Runtime-generated icons live in the icon store's dynamic table.
        // Their CRC is the identity used by the desktop resource list.
        let Some(data) = vm.icon_store.resource(value.data) else {
            return 0xffff;
        };
        res_id(data.as_ref())
    } else {
        let Some(key) = vm.icon_store.resources().ok().and_then(|r| r.cache_key(value.data)) else {
            return 0xffff;
        };
        key.0
    };
    resources
        .iter()
        .position(|r| r.id == crc)
        .map(|i| i as u32)
        .unwrap_or(0xffff)
}

impl<'a, 'b> Builder<'a, 'b> {
    fn icon_ordinal(&self, value: Option<Val>) -> u32 {
        icon_ordinal_for(self.vm, self.resources, value)
    }

    fn alloc_appid(&mut self) -> u32 {
        let appid = self.next_appid;
        self.next_appid = self.next_appid.saturating_add(1);
        appid
    }

    fn visual_key(
        kind: u8,
        name: &str,
        icon: u32,
        icon_state: &str,
        dir: u8,
        layer: f32,
    ) -> VisualKey {
        VisualKey {
            kind,
            name: name.to_owned(),
            icon,
            icon_state: icon_state.to_owned(),
            dir,
            layer_bits: layer.to_bits(),
        }
    }

    fn put_visual(
        &mut self,
        appid: u32,
        kind: u8,
        name: String,
        icon: u32,
        icon_state: String,
        dir: u8,
        layer: f32,
        verbs: &[u16],
        visible: bool,
    ) -> u32 {
        self.by_key.insert(
            Self::visual_key(kind, &name, icon, &icon_state, dir, layer),
            appid,
        );
        // Every visual key owns one body. Hidden atoms keep theirs in the
        // snapshot too: a later viewport scroll can expose a turf whose body
        // was outside the snapshot's original cache footprint. The login burst
        // and resyncs filter `appearances` down to the ids they actually send.
        // A visible reuse refreshes the cached body because `verbs` is not part
        // of the visual key and must match the atom that is actually published.
        if self.sent_appids.contains(&appid) && !visible {
            return appid;
        }
        let short = short_label(kind, &icon_state, &name);
        let body = appearance(&AppearanceParams {
            template: template(kind, dir),
            id: appid,
            name: &name,
            icon,
            icon_state: &icon_state,
            short: &short,
            dir,
            layer: Some(layer),
            verbs,
            ..Default::default()
        }).unwrap_or_else(|| world::APP_OBSTACLE.to_vec());
        if let Some(slot) = self.appearances.iter_mut().find(|(id, _)| *id == appid) {
            slot.1 = body;
        } else {
            self.appearances.push((appid, body));
        }
        self.sent_appids.insert(appid);
        appid
    }

    fn register_visual(
        &mut self,
        kind: u8,
        name: String,
        icon: u32,
        icon_state: String,
        dir: u8,
        layer: f32,
        verbs: &[u16],
        visible: bool,
    ) -> u32 {
        let key = Self::visual_key(kind, &name, icon, &icon_state, dir, layer);
        let appid = self.by_key.get(&key).copied().unwrap_or_else(|| self.alloc_appid());
        self.put_visual(appid, kind, name, icon, icon_state, dir, layer, verbs, visible)
    }

    /// Appearance 0 is the implicit default `/turf`. Stock only puts its
    /// `0x0026` on the wire when a map cell actually uses it.
    fn register_default_turf(&mut self, visible: bool) -> u32 {
        if self.default_turf_registered {
            if visible {
                let _ = self.put_visual(
                    0,
                    0x0a,
                    "turf".to_string(),
                    0xffff,
                    String::new(),
                    DIR_SOUTH,
                    default_layer(0x0a),
                    &[],
                    true,
                );
            }
            return 0;
        }
        self.default_turf_registered = true;
        self.put_visual(
            0,
            0x0a,
            "turf".to_string(),
            0xffff,
            String::new(),
            DIR_SOUTH,
            default_layer(0x0a),
            &[],
            visible,
        )
    }

    /// Appearance 1 is always the implicit default `/area`, even when no cell
    /// uses it. Stock only puts its `0x0026` on the wire when a cell binds it.
    fn register_default_area(&mut self, visible: bool) -> u32 {
        if self.default_area_registered {
            if visible {
                let _ = self.put_visual(
                    1,
                    0x0b,
                    "area".to_string(),
                    0xffff,
                    String::new(),
                    DIR_SOUTH,
                    default_layer(0x0b),
                    &[],
                    true,
                );
            }
            return 1;
        }
        self.default_area_registered = true;
        self.put_visual(
            1,
            0x0b,
            "area".to_string(),
            0xffff,
            String::new(),
            DIR_SOUTH,
            default_layer(0x0b),
            &[],
            visible,
        )
    }

    /// Build the appearance body for one live `/client/screen` object.
    fn hud_appearance_body(
        &self,
        object_id: u32,
        class_id: usize,
        kind: u8,
        appid: u32,
    ) -> Option<Vec<u8>> {
        let mut name = text_any(self.vm, object_id, "name");
        if name.is_empty() {
            name = self.vm.class_paths.get(class_id)
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or("object")
                .to_string();
        }
        let icon = self.icon_ordinal(field_any(self.vm, object_id, "icon"));
        let icon_state = text_any(self.vm, object_id, "icon_state");
        // HUD appearances use the first character of the object name, not the
        // icon state; the controlled screen probe pins this down.
        let short = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
        let dir = number_any(self.vm, object_id, "dir").unwrap_or(2.0) as u8;
        let layer = number_any(self.vm, object_id, "layer").unwrap_or_else(|| default_layer(kind));
        // BYOND compiles the appearance word (high `appearance_flags` plus the
        // low animation/mouse bits) into the class record. The VM may never
        // materialise these vars on a live screen object, so read the compiled
        // word instead of the runtime value. `0x200` is the obj/screen base bit
        // that the class record does not include.
        let class_flags = self.vm.class_flags_rc.get(class_id).copied().unwrap_or(0);
        let invisibility = number_any(self.vm, object_id, "invisibility");
        // A compile-time invisibility clears the visible bit in `class_flags`,
        // but TG sets it later through `SetInvisibility()`, so clear it again
        // from the live value.
        let mut wire_flags = class_flags | 0x200;
        if invisibility.map(|v| v != 0.0).unwrap_or(false) {
            wire_flags &= !0x4;
        }
        let aflags = Some(wire_flags);
        // TILE_MOVER is compiled into a separate var bit and travels in the
        // variable tail rather than the appearance word.
        let tile_mover = number_any(self.vm, object_id, "appearance_flags")
            .map(|v| (v as u32) & 0x800 != 0)
            .unwrap_or(false);
        // `screen_loc = null` is meaningful: TG uses it to hide HUD buttons.
        let screen_loc = text_any_live(self.vm, object_id, "screen_loc");
        let render_source = text_any(self.vm, object_id, "render_source");
        let render_target = text_any(self.vm, object_id, "render_target");
        let pixel = [
            hud_number(self.vm, object_id, "pixel_x").unwrap_or(0.0) as i16,
            hud_number(self.vm, object_id, "pixel_y").unwrap_or(0.0) as i16,
            hud_number(self.vm, object_id, "pixel_w").unwrap_or(0.0) as i16,
            hud_number(self.vm, object_id, "pixel_z").unwrap_or(0.0) as i16,
        ];
        let transform = transform_any(self.vm, object_id);
        let vars = AppearanceVars {
            alpha: hud_number(self.vm, object_id, "alpha").map(|v| v as u8).filter(|&v| v != 255),
            invisibility: invisibility.map(|v| v as u8).filter(|&v| v != 0),
            pixel: (pixel != [0; 4]).then_some(pixel),
            glide_size: hud_number(self.vm, object_id, "glide_size"),
            transform: transform.filter(|m| *m != [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            color: color_any(self.vm, object_id).filter(|c| *c != [255, 255, 255, 255]),
            blend_mode: hud_number(self.vm, object_id, "blend_mode").map(|v| v as u8).filter(|&v| v != 0),
            plane: hud_number(self.vm, object_id, "plane").map(|v| v as i16).filter(|&v| v != 0),
            tile_mover,
            render_source: &render_source,
            render_target: &render_target,
        };
        let verbs = verb_ids(self.vm, field_any(self.vm, object_id, "verbs"));
        appearance(&AppearanceParams {
            template: template(kind, dir),
            id: appid,
            name: &name,
            icon,
            icon_state: &icon_state,
            short: &short,
            dir,
            layer: Some(layer),
            verbs: &verbs,
            aflags,
            screen_loc: Some(&screen_loc),
            vars: Some(&vars),
        })
    }

    /// Build one live `/client/screen` entry. Stock DD keeps a fresh appid for
    /// each appearance change; the `0x0076` version is the atom's inview key and
    /// is supplied by the caller so it stays with the atom for its lifetime.
    fn register_hud(&mut self, object_id: u32) -> Option<(u32, u8, u32)> {
        let class_id = {
            let objects = self.vm.objects.borrow();
            objects.get(object_id as usize)?.class_id
        };
        let tag = self.vm.class_tags_rc.get(class_id as usize).copied().unwrap_or(0x20);
        let kind = visual_kind(self.vm, class_id, tag);
        let icon = self.icon_ordinal(field_any(self.vm, object_id, "icon"));

        let existing = self.by_object.get(&object_id).copied();
        let mut appid = existing.unwrap_or_else(|| self.alloc_appid());
        let mut body = self.hud_appearance_body(object_id, class_id as usize, kind, appid)?;
        if let Some(old_appid) = existing {
            let unchanged = self.old_bodies.get(&old_appid)
                .is_some_and(|old| old == &body);
            if !unchanged {
                appid = self.alloc_appid();
                body = self.hud_appearance_body(object_id, class_id as usize, kind, appid)?;
            }
        }
        if appid > u16::MAX as u32 {
            return None;
        }
        self.by_object.insert(object_id, appid);
        if self.sent_appids.insert(appid) {
            self.appearances.push((appid, body));
        }
        Some((appid, flick_target_kind(kind), icon))
    }

    fn appid_for(&mut self, id: u32) -> u32 {
        if let Some(&appid) = self.by_object.get(&id) {
            return appid;
        }
        let objects = self.vm.objects.borrow();
        let Some(slot) = objects.get(id as usize) else { return 0xffff };
        let tag = self.vm.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0x20);
        let kind = visual_kind(self.vm, slot.class_id, tag);
        // Structural reads must use every interned id for a built-in name, not
        // the first one: DMBs can intern `icon` more than once, and a mapped turf
        // with the wrong id would get icon 0xffff and render as empty space.
        let mut name = text_of(self.vm, field_any(self.vm, id, "name"));
        if name.is_empty() {
            name = self.vm.class_paths.get(slot.class_id as usize)
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or("object")
                .to_string();
        }
        let icon = self.icon_ordinal(field_any(self.vm, id, "icon"));
        let icon_state = text_of(self.vm, field_any(self.vm, id, "icon_state"));
        let dir = num_of(field_any(self.vm, id, "dir"), 2.0) as u8;
        let layer = num_of(field_any(self.vm, id, "layer"), default_layer(kind));
        let verbs = verb_ids(self.vm, field_any(self.vm, id, "verbs"));
        drop(objects);
        let visible = self.visible_objects.contains(&id);
        let appid = self.register_visual(kind, name, icon, icon_state, dir, layer, &verbs, visible);
        self.by_object.insert(id, appid);
        appid
    }

    /// Return the compact `0x0020` index for an area object id. The appid is
    /// allocated in creation order; the bind trailer is emitted only once the
    /// area is actually visible in the map footprint.
    fn area_appid(&mut self, id: u32) -> u32 {
        // Object id 0 is a valid mapped area. Only the explicit sentinel means
        // "no area".
        if id == u32::MAX {
            return 0xffff;
        }
        let visible = self.visible_objects.contains(&id);
        let (index, appid) = if let Some(&index) = self.by_area.get(&id) {
            let appid = if id == 0 {
                self.register_default_area(visible)
            } else {
                self.appid_for(id)
            };
            (index, appid)
        } else if id == 0 {
            let appid = self.register_default_area(visible);
            self.by_area.insert(id, 0);
            (0, appid)
        } else {
            let appid = self.appid_for(id);
            let index = self.next_area_index;
            self.next_area_index = self.next_area_index.saturating_add(1);
            self.by_area.insert(id, index);
            (index, appid)
        };
        if visible && !self.area_appids.iter().any(|&(bound, _)| bound == index) {
            self.area_appids.push((index, appid));
        }
        index
    }
}

fn grid_index(x: usize, y: usize, z: usize, width: usize, height: usize) -> usize {
    (z * height + y) * width + x
}

fn object_class_id(vm: &Vm<'_>, id: u32) -> Option<u32> {
    vm.objects.borrow().get(id as usize).map(|slot| slot.class_id)
}

fn object_created(vm: &Vm<'_>, id: u32) -> Option<u32> {
    vm.objects.borrow().get(id as usize).map(|slot| slot.created)
}

fn object_visual_kind(vm: &Vm<'_>, id: u32) -> Option<u8> {
    let slot = vm.objects.borrow().get(id as usize)?.clone();
    let tag = vm.class_tags_rc.get(slot.class_id as usize).copied().unwrap_or(0x20);
    Some(visual_kind(vm, slot.class_id, tag))
}

/// Public entry point for the network journal, which needs the same atom-kind
/// mapping the snapshot builder uses.
pub fn live_object_kind(vm: &Vm<'_>, id: u32) -> Option<u8> {
    object_visual_kind(vm, id)
}

fn object_area_id(vm: &Vm<'_>, id: u32) -> Option<u32> {
    let value = field_of(vm, id, Some(vm.loc_id_spatial))?;
    (value.tag == 0x29 && value.data != u32::MAX).then_some(value.data)
}

/// Read the current VM state into a wire-serializable snapshot.
pub fn from_vm(vm: &Vm<'_>, resources: &[ResourceFile]) -> WireWorld {
    #[derive(Clone, Copy)]
    struct VisualRecord {
        created: u32,
        id: u32,
        is_area: bool,
    }

    let (grid_w, grid_h, depth) = vm.world.grid.borrow().dimensions;
    // TG expands `world.maxx/maxy` at boot when map templates are loaded. The
    // static DMB grid is only the initial 17x30 lobby; stock DD sends the
    // expanded 25x32 world, so the wire snapshot must follow the live fields.
    let runtime_dim = |name: &str, fallback: i32| -> i32 {
        field_id(vm, name)
            .map(|id| vm.world.get(id))
            .and_then(|value| {
                let n = num_of(Some(value), fallback as f32);
                (n.is_finite() && n >= 1.0).then_some(n as i32)
            })
            .unwrap_or(fallback)
            .max(1)
    };
    let width = runtime_dim("maxx", grid_w).max(1).min(u16::MAX as i32) as u16;
    let height = runtime_dim("maxy", grid_h).max(1).min(u16::MAX as i32) as u16;
    let depth = depth.max(1).min(u16::MAX as i32) as u16;
    // The DMB stores the client's odd view diameter (world.view * 2 + 1).
    // Stock DD's bounds frame adds two tiles for the inner view and ten for
    // the initial window, then expands both by two after resource refresh.
    let clamp_view = |n: i32| n.max(1).min(0x7fff) as u16;
    let client_view_w = clamp_view(vm.view_size.0);
    let client_view_h = clamp_view(vm.view_size.1);
    let viewport = Viewport::from_view(client_view_w, client_view_h);
    let view_w = viewport.view_w;
    let view_h = viewport.view_h;
    let win_w = viewport.win_w;
    let win_h = viewport.win_h;
    let world_name = field_id(vm, "name")
        .map(|id| text_of(vm, Some(vm.world.get(id))))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Rustyond Test".to_string());
    let tile_w = vm.world.tile_w;
    let tile_h = vm.world.tile_h;
    let map_format = vm.world.map_format;
    // Stock uses the lazy-eye camera descriptor (48) only when the map fits
    // the viewport. Isometric maps suppress inview camera extras, but keep the
    // normal projection descriptor (3) on a scrolling grid.
    let map_scrolls = width >= view_w && height >= view_h;
    let view_mode = if map_scrolls { 3 } else { 48 };
    let grid = vm.world.grid.borrow();
    let mut turfs = grid.turfs.clone();
    drop(grid);
    if turfs.len() < width as usize * height as usize {
        turfs.resize(width as usize * height as usize, vm.world.default_turf);
    }

    // Split the map into the wire identity used in the grid and the VM object
    // that stores it. Instances of the world's default turf share appid 0 with
    // an empty cell; every other turf owns a creation-ordered appid.
    let mut turf_object_ids = Vec::with_capacity(turfs.len());
    let mut turf_default = Vec::with_capacity(turfs.len());
    let mut turf_area_ids = vec![0u32; turfs.len()];
    for (index, &id) in turfs.iter().enumerate() {
        let empty = id == 0 || id == u32::MAX;
        let default = empty || object_class_id(vm, id) == Some(vm.world.default_turf);
        turf_default.push(default);
        turf_object_ids.push(if default { 0 } else { id });
        if let Some(area) = object_area_id(vm, id) {
            turf_area_ids[index] = area;
        }
    }

    // Movables live in turf contents. Collect every z plane so a client that
    // changes z does not need a new boot snapshot, then pick the mob whose class
    // path names the player. Most worlds use the first mob when no such path
    // exists. The player's own appearance is allocated after the client, so it
    // is excluded from map appid allocation.
    let mut movable_items = Vec::new();
    let mut seen_movables = std::collections::HashSet::new();
    let mut player = None;
    let mut player_score = 0u8;
    {
        let contents = vm.contents.borrow();
        for z in 0..depth {
            for y in 0..height {
                for x in 0..width {
                    let index = grid_index(x as usize, y as usize, z as usize, width as usize, height as usize);
                    let Some(&turf) = turfs.get(index) else { continue };
                    for id in contents.get(turf).to_vec() {
                        if id == 0 || id == u32::MAX || !seen_movables.insert(id) {
                            continue;
                        }
                        let Some(kind) = object_visual_kind(vm, id) else { continue };
                        if kind != 0x08 && kind != 0x09 {
                            continue;
                        }
                        let named_player = object_class_id(vm, id)
                            .and_then(|class| vm.class_paths.get(class as usize))
                            .is_some_and(|path| path.contains("player"));
                        let dir = num_of(field_any(vm, id, "dir"), 2.0) as u8;
                        let item = WireObject {
                            object_id: id,
                            reference: 0,
                            key: 0,
                            appid: 0,
                            x: x as u16,
                            y: y as u16,
                            z: z as u16,
                            dir,
                            kind,
                        };
                        if kind == 0x08 {
                            let score = if named_player { 2 } else { 1 };
                            if score > player_score {
                                player = Some(item.clone());
                                player_score = score;
                            }
                        }
                        movable_items.push(item);
                    }
                }
            }
        }
    }

    let mut player = player.unwrap_or_else(|| WireObject {
        object_id: 0,
        reference: 0,
        key: 1,
        appid: 0,
        x: (width / 2).saturating_sub(1),
        y: (height / 2).saturating_sub(1),
        z: 0,
        dir: DIR_SOUTH,
        kind: 0x08,
    });

    // 0x0061 arms a cache centred on the player and clamped to the world. Its
    // footprint defines which atoms get an appearance body; atoms outside it
    // still reserve a creation-ordered appid.
    let (cache_w, cache_h) = viewport.cache();
    let half_x = cache_w / 2;
    let half_y = cache_h / 2;
    let origin_x = player.x.saturating_sub(half_x).min(width.saturating_sub(cache_w));
    let origin_y = player.y.saturating_sub(half_y).min(height.saturating_sub(cache_h));
    let mut visible_objects = std::collections::HashSet::new();
    let mut default_turf_used = false;
    let mut default_area_used = false;
    {
        let contents = vm.contents.borrow();
        for gy in 0..cache_h {
            for gx in 0..cache_w {
                let wx = origin_x as i32 + gx as i32;
                let wy = origin_y as i32 + gy as i32;
                if wx < 0 || wy < 0 || wx >= width as i32 || wy >= height as i32 {
                    continue;
                }
                let index = grid_index(wx as usize, wy as usize, player.z as usize, width as usize, height as usize);
                let Some(&turf) = turfs.get(index) else { continue };
                if turf_default[index] {
                    default_turf_used = true;
                } else {
                    visible_objects.insert(turf);
                }
                let area = turf_area_ids[index];
                if area == 0 {
                    default_area_used = true;
                    visible_objects.insert(0);
                } else if area != u32::MAX {
                    visible_objects.insert(area);
                }
                for id in contents.get(turf).to_vec() {
                    if id != 0 && id != u32::MAX {
                        visible_objects.insert(id);
                    }
                }
            }
        }
    }
    if player.object_id != 0 {
        visible_objects.insert(player.object_id);
    }

    // One list, ordered by VM creation sequence, drives both appid allocation
    // and compact area indexing. A hidden object keeps its id but gets no body.
    let mut records = Vec::new();
    let mut seen_records = std::collections::HashSet::new();
    for index in 0..turfs.len() {
        let turf = turfs[index];
        if turf_default[index] {
            continue;
        }
        if seen_records.insert((turf, false)) {
            if let Some(created) = object_created(vm, turf) {
                records.push(VisualRecord { created, id: turf, is_area: false });
            }
        }
        let area = turf_area_ids[index];
        let default_area = object_class_id(vm, area) == Some(vm.world.default_area);
        if area != 0 && area != u32::MAX && !default_area && seen_records.insert((area, true)) {
            if let Some(created) = object_created(vm, area) {
                records.push(VisualRecord { created, id: area, is_area: true });
            }
        }
    }
    for item in &movable_items {
        if item.object_id == player.object_id {
            continue;
        }
        if seen_records.insert((item.object_id, false)) {
            if let Some(created) = object_created(vm, item.object_id) {
                records.push(VisualRecord { created, id: item.object_id, is_area: false });
            }
        }
    }
    records.sort_by_key(|record| (record.created, record.id, record.is_area));

    let mut builder = Builder {
        vm,
        resources,
        // Appids 0 and 1 are the implicit default turf and area. Stock starts
        // its allocator at 2 even when neither default body is on the wire.
        next_appid: 2,
        by_object: HashMap::new(),
        old_bodies: HashMap::new(),
        by_key: HashMap::new(),
        sent_appids: HashSet::new(),
        default_turf_registered: false,
        default_area_registered: false,
        appearances: Vec::new(),
        visible_objects,
        area_appids: Vec::new(),
        by_area: HashMap::from([(0, 0)]),
        next_area_index: 1,
    };
    if default_turf_used {
        builder.register_default_turf(true);
    }
    if default_area_used {
        builder.register_default_area(true);
    }
    for record in records {
        if record.is_area {
            builder.area_appid(record.id);
        } else {
            builder.appid_for(record.id);
        }
    }

    let mut turf_appids = Vec::with_capacity(turfs.len());
    for &id in &turf_object_ids {
        let appid = if id == 0 {
            0
        } else {
            builder.by_object.get(&id).copied().unwrap_or(0xffff)
        };
        turf_appids.push(appid);
    }
    let mut turf_area_index = Vec::with_capacity(turf_area_ids.len());
    for &area in &turf_area_ids {
        turf_area_index.push(if area == u32::MAX { 0xffff } else { builder.area_appid(area) });
    }

    let mut objects: Vec<WireObject> = movable_items
        .into_iter()
        .filter(|item| item.object_id != player.object_id && builder.visible_objects.contains(&item.object_id))
        .collect();
    for object in &mut objects {
        object.appid = builder.by_object.get(&object.object_id).copied().unwrap_or(0xffff);
    }
    player.reference = 0;
    let mut next_obj = 0u32;
    let mut next_mob = 0u32;
    for (index, object) in objects.iter_mut().enumerate() {
        if object.kind == 0x08 {
            object.reference = next_mob;
            next_mob = next_mob.saturating_add(1);
        } else {
            object.reference = next_obj;
            next_obj = next_obj.saturating_add(1);
        }
        object.key = (index as u16).saturating_add(1);
    }
    player.key = objects.len() as u16 + 1;

    let mut player_name = if player.object_id != 0 {
        text_of(vm, field_any(vm, player.object_id, "name"))
    } else {
        String::new()
    };
    if player_name.is_empty() {
        player_name = "player".to_string();
    }
    let player_icon = if player.object_id != 0 {
        builder.icon_ordinal(field_any(vm, player.object_id, "icon"))
    } else {
        0xffff
    };
    let player_state = if player.object_id != 0 {
        text_of(vm, field_any(vm, player.object_id, "icon_state"))
    } else {
        String::new()
    };
    let player_layer = if player.object_id != 0 {
        num_of(field_any(vm, player.object_id, "layer"), 4.0)
    } else {
        4.0
    };
    let player_verbs = if player.object_id != 0 {
        verb_ids(vm, field_any(vm, player.object_id, "verbs"))
    } else {
        Vec::new()
    };
    let client_verbs = verbs_for_class(vm, "/client");
    // The initial bind order is client, one reserved id, then mob. Assigning
    // the bodies directly keeps those ids distinct even if another atom shares
    // the same visual key.
    let client_appid = builder.alloc_appid();
    builder.put_visual(
        client_appid,
        0x20,
        "client".to_string(),
        0xffff,
        String::new(),
        DIR_SOUTH,
        0.0,
        &client_verbs,
        true,
    );
    // Stock reserves two ids between the client and the player's boot
    // appearance. The first is also the allocator's first post-login id (6 in a
    // minimal world), so dynamic appearances land below the player exactly as
    // DreamDaemon's do.
    builder.alloc_appid();
    builder.alloc_appid();
    let player_appid = builder.alloc_appid();
    // Stock DD's initial player record uses the non-directional mob template.
    // The directional variants are only sent after the first movement. The
    // atom flags in that record are also the word the initial `0x0007` eye
    // block reports. TG inherits these from `/atom/movable`; DD reports the
    // inherited value even when the live instance left the var unmaterialised.
    let player_flags = if player.object_id != 0 {
        eye_flags(vm, player.object_id)
    } else {
        reserved_flags(vm)
    };
    let short = short_label(0x08, &player_state, &player_name);
    let player_body = appearance(&AppearanceParams {
        template: world::APP_MOB,
        id: player_appid,
        name: &player_name,
        icon: player_icon,
        icon_state: &player_state,
        short: &short,
        dir: player.dir,
        layer: Some(player_layer),
        verbs: &player_verbs,
        aflags: Some(player_flags),
        ..Default::default()
    }).unwrap_or_else(|| world::APP_MOB.to_vec());
    builder.appearances.push((player_appid, player_body));
    builder.sent_appids.insert(player_appid);
    let mut player_apps = HashMap::new();
    for dir in [DIR_NORTH, DIR_SOUTH, DIR_EAST, DIR_WEST] {
        player_apps.insert(dir, player_appid);
    }
    player.appid = player_appid;

    // Stock sends one player body, then the client, then the visible map atoms,
    // and finally the area bodies that the 0x0020 trailer binds. Keep that
    // grouping instead of sorting purely by appid.
    builder.area_appids.sort_by_key(|(index, _)| *index);
    builder.area_appids.dedup_by_key(|(index, _)| *index);
    let mut area_body_ids: Vec<u32> = builder.area_appids.iter().map(|(_, appid)| *appid).collect();
    area_body_ids.sort_unstable();
    area_body_ids.dedup();
    let area_body_set: std::collections::HashSet<u32> = area_body_ids.iter().copied().collect();
    let mut visual_appids = builder.by_object.clone();
    for (area_id, index) in &builder.by_area {
        if let Some((_, appid)) = builder.area_appids.iter().find(|(idx, _)| idx == index) {
            visual_appids.insert(*area_id, *appid);
        }
    }
    let reserved_appids = builder.appearances.iter()
        .map(|(id, _)| *id)
        .chain([client_appid, player_appid])
        .collect();
    let mut map_body_ids: Vec<u32> = builder.appearances.iter()
        .map(|(id, _)| *id)
        .filter(|id| *id != client_appid && *id != player_appid && !area_body_set.contains(id))
        .collect();
    map_body_ids.sort_unstable();
    map_body_ids.dedup();
    let bodies: HashMap<u32, Vec<u8>> = builder.appearances.into_iter().collect();
    let mut appearances = Vec::new();
    let mut push_body = |id: u32| {
        if let Some(body) = bodies.get(&id) {
            appearances.push((id, body.clone()));
        }
    };
    push_body(player_appid);
    push_body(client_appid);
    for id in map_body_ids {
        push_body(id);
    }
    for id in area_body_ids {
        push_body(id);
    }

    let next_object_key = player.key.max(objects.len() as u16 + 1).saturating_add(1);
    let next_object_ref = objects.iter().map(|o| o.reference).max().map_or(0, |r| r + 1);
    WireWorld {
        width,
        height,
        depth,
        win_w,
        win_h,
        view_w,
        view_h,
        world_name,
        turf_ids: turfs,
        turf_appids,
        turf_area_index,
        area_appids: builder.area_appids,
        objects,
        player: player.clone(),
        base_appid: player_appid,
        player_apps,
        client_appid,
        appearances,
        allocated_appid_high: builder.next_appid,
        dynamic_appid_base: 6,
        next_dynamic_appid: 6,
        reserved_appids,
        next_object_key,
        next_object_ref,
        visual_appids,
        view_mode,
        tile_w,
        tile_h,
        map_format,
        glide_size: if player.object_id != 0 {
            eye_number(vm, player.object_id, "glide_size", 0.0)
        } else {
            0.0
        },
        sight: if player.object_id != 0 {
            eye_number(vm, player.object_id, "sight", 0.0) as u8
        } else {
            0
        },
        see_in_dark: if player.object_id != 0 {
            eye_number(vm, player.object_id, "see_in_dark", 2.0) as u8
        } else {
            2
        },
        see_invisible: if player.object_id != 0 {
            eye_number(vm, player.object_id, "see_invisible", 0.0) as u8
        } else {
            0
        },
        eye_flags: player_flags,
    }
}

/// Resolve a VM icon var to the ordinal used in a `0x0026` body.
fn icon_ordinal_value(vm: &Vm<'_>, resources: &[ResourceFile], value: Option<Val>) -> u32 {
    let Some(value) = value else { return 0xffff };
    if !matches!(value.tag, 0x0c | 0x27) {
        return 0xffff;
    }
    let crc = if value.data & 0x8000_0000 != 0 {
        let Some(data) = vm.icon_store.resource(value.data) else { return 0xffff };
        res_id(data.as_ref())
    } else {
        let Some(key) = vm.icon_store.resources().ok().and_then(|r| r.cache_key(value.data)) else {
            return 0xffff;
        };
        key.0
    };
    resources.iter().position(|r| r.id == crc).map(|i| i as u32).unwrap_or(0xffff)
}

/// Build a map atom's current `0x0026` record for a live appearance change.
///
/// Boot appearances come from the snapshot's `Builder`. A journaled change must
/// produce the same body from the live VM, including the variable tail that
/// carries `color`, `alpha`, `plane` and the other appearance vars.
pub fn map_appearance_body(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    object_id: u32,
    appid: u32,
) -> Option<Vec<u8>> {
    let class_id = vm.objects.borrow().get(object_id as usize)?.class_id;
    let tag = vm.class_tags_rc.get(class_id as usize).copied().unwrap_or(0x20);
    let kind = visual_kind(vm, class_id, tag);
    let mut name = text_any(vm, object_id, "name");
    if name.is_empty() {
        name = vm.class_paths.get(class_id as usize)
            .and_then(|path| path.rsplit('/').next())
            .unwrap_or("object")
            .to_string();
    }
    let icon = icon_ordinal_value(vm, resources, field_any(vm, object_id, "icon"));
    let icon_state = text_any(vm, object_id, "icon_state");
    let dir = number_any(vm, object_id, "dir").unwrap_or(2.0) as u8;
    let layer = number_any(vm, object_id, "layer").unwrap_or_else(|| default_layer(kind));
    let short = short_label(kind, &icon_state, &name);
    let verbs = verb_ids(vm, field_any(vm, object_id, "verbs"));
    let render_source = text_any(vm, object_id, "render_source");
    let render_target = text_any(vm, object_id, "render_target");
    let pixel = [
        hud_number(vm, object_id, "pixel_x").unwrap_or(0.0) as i16,
        hud_number(vm, object_id, "pixel_y").unwrap_or(0.0) as i16,
        hud_number(vm, object_id, "pixel_w").unwrap_or(0.0) as i16,
        hud_number(vm, object_id, "pixel_z").unwrap_or(0.0) as i16,
    ];
    let transform = transform_any(vm, object_id);
    let invisibility = number_any(vm, object_id, "invisibility");
    let vars = AppearanceVars {
        alpha: hud_number(vm, object_id, "alpha").map(|v| v as u8).filter(|&v| v != 255),
        invisibility: invisibility.map(|v| v as u8).filter(|&v| v != 0),
        pixel: (pixel != [0; 4]).then_some(pixel),
        glide_size: hud_number(vm, object_id, "glide_size"),
        transform: transform.filter(|m| *m != [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        color: color_any(vm, object_id).filter(|c| *c != [255, 255, 255, 255]),
        blend_mode: hud_number(vm, object_id, "blend_mode").map(|v| v as u8).filter(|&v| v != 0),
        plane: hud_number(vm, object_id, "plane").map(|v| v as i16).filter(|&v| v != 0),
        tile_mover: number_any(vm, object_id, "appearance_flags")
            .map(|v| (v as u32) & 0x800 != 0).unwrap_or(false),
        render_source: &render_source,
        render_target: &render_target,
    };
    let has_vars = vars.alpha.is_some()
        || vars.invisibility.is_some()
        || vars.pixel.is_some()
        || vars.glide_size.is_some()
        || vars.transform.is_some()
        || vars.color.is_some()
        || vars.blend_mode.is_some()
        || vars.plane.is_some()
        || vars.tile_mover
        || !render_source.is_empty()
        || !render_target.is_empty();
    appearance(&AppearanceParams {
        template: template(kind, dir),
        id: appid,
        name: &name,
        icon,
        icon_state: &icon_state,
        short: &short,
        dir,
        layer: Some(layer),
        verbs: &verbs,
        // The obstacle template carries a direction bit that stock's live map
        // `/obj` appearances do not set; captured adds use the plain atom flags.
        aflags: (kind == 0x09).then_some(0x04),
        vars: has_vars.then_some(&vars),
        ..Default::default()
    })
}

/// Read one client's live `screen` list into generated HUD frames.
///
/// `appid_base` continues the world snapshot's allocator: stock DD gives screen
/// atoms the first appearance ids after the client/mob pair. `ref_base` and
/// `key_base` continue the snapshot's inview table, so screen atoms can share
/// boot `0x0008` with map movables without colliding with their wire ids.
pub fn hud_from_vm_with_bases(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    client_id: u32,
    previous: Option<&WireHud>,
    appid_base: u32,
    ref_base: u32,
    key_base: u16,
) -> WireHud {
    let mut by_object = HashMap::new();
    let mut old_bodies = HashMap::new();
    let mut sent_appids = HashSet::new();
    let mut hud_refs = HashMap::new();
    let mut hud_keys = HashMap::new();
    let mut next_appid = appid_base;
    let mut next_ref = ref_base;
    let mut next_key = key_base;
    if let Some(previous) = previous {
        for (appid, body) in &previous.appearances {
            old_bodies.insert(*appid, body.clone());
            sent_appids.insert(*appid);
            next_appid = next_appid.max(appid.saturating_add(1));
        }
        for p in &previous.placements {
            by_object.insert(p.object_id, p.appid);
            hud_refs.insert(p.object_id, p.ref_id);
            hud_keys.insert(p.object_id, p.key);
            next_ref = next_ref.max(p.ref_id.saturating_add(1));
            next_key = next_key.max(p.key.saturating_add(1));
        }
    }
    let mut builder = Builder {
        vm,
        resources,
        next_appid,
        by_object,
        old_bodies,
        by_key: HashMap::new(),
        sent_appids,
        default_turf_registered: false,
        default_area_registered: false,
        appearances: Vec::new(),
        visible_objects: HashSet::new(),
        area_appids: Vec::new(),
        by_area: HashMap::new(),
        next_area_index: 1,
    };
    let Some(screen) = vm.field_by_name(Val::object(client_id), "screen").filter(|v| v.tag == 0x28) else {
        return WireHud::default();
    };
    let items = vm.dmlists.borrow().get(screen.data as usize).cloned().unwrap_or_default();
    let mut placements = Vec::with_capacity(items.len());
    for item in items {
        if item.tag != 0x29 {
            continue;
        }
        let object_id = item.data;
        let ref_id = *hud_refs.entry(object_id).or_insert_with(|| {
            let id = next_ref;
            next_ref = next_ref.saturating_add(1);
            id
        });
        let key = *hud_keys.entry(object_id).or_insert_with(|| {
            let key = next_key;
            next_key = next_key.saturating_add(1);
            key
        });
        if let Some((appid, kind, icon)) = builder.register_hud(object_id) {
            // Stock's `0x0076` version is the same generation key published in
            // boot `0x0008` for that inview record.
            placements.push(WireHudPlacement { object_id, ref_id, key, ver: key, appid, kind, icon });
        }
    }
    builder.appearances.sort_by_key(|(id, _)| *id);
    WireHud { appearances: builder.appearances, placements }
}

fn encode_rle(w: &mut Writer, ids: &[u32]) {
    // The decoder holds a current value. Stock DD emits that value once per
    // chunk (up to 256 cells), followed by a repeat marker for the remaining
    // cells in the chunk. It only omits the very first literal when the value
    // already equals the decoder's initial 0xffff.
    let mut current = 0xffffu32;
    let mut emitted = false;
    let mut i = 0usize;
    while i < ids.len() {
        let value = ids[i];
        let mut run = 1usize;
        while i + run < ids.len() && ids[i + run] == value {
            run += 1;
        }
        let mut remaining = run;
        let mut first_chunk = true;
        while remaining > 0 {
            let omit_literal = first_chunk && !emitted && value == current;
            if !omit_literal {
                w.u32le(value);
            }
            let n = remaining.min(256);
            if n > 1 {
                w.u32le(0xffff_ffff).u8((n - 2) as u8);
            }
            remaining -= n;
            first_chunk = false;
        }
        current = value;
        emitted = true;
        i += run;
    }
}

/// Build the `0x0026` body for a live `/client/mob` at an existing player appid.
///
/// The boot snapshot's player atom and its inview record already use that id.
/// Rebinding `0x0009` to a fresh high id would leave the drawn self atom on the
/// old appearance, so identity changes refresh the body in place instead.
pub fn live_mob_appearance(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    mob: u32,
    appid: u32,
    dir: u8,
) -> Option<Vec<u8>> {
    if vm.objects.borrow().get(mob as usize).is_none() {
        return None;
    }
    let name = text_of(vm, field_any(vm, mob, "name"));
    let icon_state = text_of(vm, field_any(vm, mob, "icon_state"));
    let icon = icon_ordinal_for(vm, resources, field_any(vm, mob, "icon"));
    let layer = num_of(field_any(vm, mob, "layer"), 4.0);
    let verbs = verb_ids(vm, field_any(vm, mob, "verbs"));
    let flags = field_any(vm, mob, "appearance_flags")
        .filter(|value| value.tag == 0x2a)
        .map(|value| value.as_f32())
        .filter(|value| value.is_finite() && *value != 0.0)
        .map(|value| value as u32)
        .unwrap_or(6);
    let short = short_label(0x08, &icon_state, &name);
    appearance(&AppearanceParams {
        template: world::APP_MOB,
        id: appid,
        name: &name,
        icon,
        icon_state: &icon_state,
        short: &short,
        dir,
        layer: Some(layer),
        verbs: &verbs,
        aflags: Some(flags),
        ..Default::default()
    })
}

impl WireWorld {
    pub fn viewport(&self) -> Viewport {
        Viewport { view_w: self.view_w, view_h: self.view_h, win_w: self.win_w, win_h: self.win_h }
    }

    /// 0x003e map/view bounds. `second` is the post-refresh expansion stock DD
    /// sends after the client has loaded its resources.
    pub fn bounds_body(&self, second: bool) -> Vec<u8> {
        self.bounds_body_with(second, self.viewport())
    }

    pub fn bounds_body_with(&self, second: bool, view: Viewport) -> Vec<u8> {
        let marker = if second { 2 } else { 1 };
        let extra = if second { 2u16 } else { 0u16 };
        let mut w = Writer::with_capacity(24);
        w.u16le(self.width)
            .u16le(self.height)
            .u16le(view.win_w.saturating_add(extra))
            .u16le(view.win_h.saturating_add(extra))
            .u16le(view.view_w.saturating_add(extra))
            .u16le(view.view_h.saturating_add(extra))
            .u16le(view.view_w.saturating_sub(2))
            .u16le(view.view_h.saturating_sub(2))
            .u16le(marker)
            .u16le(marker)
            .u16le(marker)
            .u16le(marker);
        w.into_vec()
    }

    /// Side of the square map cache Stock DD sends in `0x0061`/`0x0020`.
    /// Kept for the capture tests; live bodies use the rectangular `Viewport`.
    fn map_span(&self) -> u16 {
        self.view_w.saturating_add(10)
    }

    fn footprint(&self, origin_x: u16, origin_y: u16, view: Viewport) -> Vec<(u16, u16)> {
        let (cache_w, cache_h) = view.cache();
        let mut cells = Vec::with_capacity(cache_w as usize * cache_h as usize);
        for y in 0..cache_h {
            for x in 0..cache_w {
                let wx = origin_x as i32 + x as i32;
                let wy = origin_y as i32 + y as i32;
                if wx >= 0 && wy >= 0 && wx < self.width as i32 && wy < self.height as i32 {
                    cells.push((wx as u16, wy as u16));
                }
            }
        }
        cells
    }

    /// Top-left of the map cache. Stock DD centres the expanded cache on the
    /// player with half its width/height, then clamps it to the world edges.
    fn origin(&self, x: u16, y: u16, view: Viewport) -> (u16, u16) {
        let (cache_w, cache_h) = view.cache();
        (
            x.saturating_sub(cache_w / 2).min(self.width.saturating_sub(cache_w)),
            y.saturating_sub(cache_h / 2).min(self.height.saturating_sub(cache_h)),
        )
    }

    fn turf_appid(&self, x: u16, y: u16, z: u16) -> u32 {
        if z >= self.depth || x >= self.width || y >= self.height {
            return 0xffff;
        }
        // `turf_appids` is z-major over the same grid the VM loaded. A client
        // whose eye is on a mapped upper level must reference that level's
        // appearances, not layer 0's (or the `0xffff` empty sentinel).
        let index = grid_index(x as usize, y as usize, z as usize, self.width as usize, self.height as usize);
        self.turf_appids.get(index).copied().unwrap_or(0xffff)
    }

    /// 0x0061: y-outer/x-inner RLE of turf appearance ids.
    pub fn map_grid_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        self.map_grid_body_with(x, y, z, self.viewport())
    }

    pub fn map_grid_body_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y, view);
        let cells = self.footprint(ox, oy, view);
        let mut w = Writer::with_capacity(cells.len() * 5 + 8);
        w.u16le(ox).u16le(oy).u16le(z);
        let ids: Vec<u32> = cells.iter().map(|&(cx, cy)| self.turf_appid(cx, cy, z)).collect();
        encode_rle(&mut w, &ids);
        w.into_vec()
    }

    /// 0x0020: terrain overlay indices plus area appearance bindings.
    pub fn turf_grid_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        self.turf_grid_body_with(x, y, z, self.viewport())
    }

    pub fn turf_grid_body_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y, view);
        let cells = self.footprint(ox, oy, view);
        let mut w = Writer::with_capacity(cells.len() * 5 + 16);
        // Unlike 0x0061, 0x0020 has no origin or layer header. The footprint
        // armed by the preceding 0x0061 is implicit; the first word here is the
        // first RLE value.
        let ids: Vec<u32> = cells.iter().map(|&(cx, cy)| self.area_index(cx, cy, z)).collect();
        encode_rle(&mut w, &ids);
        w.u16le(self.area_appids.len().min(0xffff) as u16);
        for &(area_id, appid) in &self.area_appids {
            w.u32le(area_id).u32le(appid);
        }
        w.into_vec()
    }

    fn area_index(&self, x: u16, y: u16, z: u16) -> u32 {
        if z >= self.depth || x >= self.width || y >= self.height {
            return 0xffff;
        }
        let index = grid_index(
            x as usize,
            y as usize,
            z as usize,
            self.width as usize,
            self.height as usize,
        );
        self.turf_area_index.get(index).copied().unwrap_or(0xffff)
    }

    /// The record id of every object the client would hold at `(x, y, z)`.
    pub fn visible_ids(&self, x: u16, y: u16, z: u16) -> Vec<u32> {
        self.visible_ids_with(x, y, z, self.viewport())
    }

    pub fn visible_ids_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> Vec<u32> {
        let (ox, oy) = self.origin(x, y, view);
        let (cache_w, cache_h) = view.cache();
        self.objects.iter()
            .filter(|o| {
                let dx = o.x as i32 - ox as i32;
                let dy = o.y as i32 - oy as i32;
                dx >= 0 && dy >= 0 && dx < cache_w as i32 && dy < cache_h as i32 && o.z == z
            })
            .map(|o| o.reference)
            .collect()
    }

    /// Appearance ids the map grids and inview records at `(x, y, z)` reference.
    ///
    /// `appearances` now contains every visual key in the snapshot, but a login
    /// or viewport refresh must only publish the subset this client can see.
    pub fn view_appids(&self, x: u16, y: u16, z: u16) -> HashSet<u32> {
        self.view_appids_with(x, y, z, self.viewport())
    }

    pub fn view_appids_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> HashSet<u32> {
        let (ox, oy) = self.origin(x, y, view);
        let mut ids = HashSet::new();
        for (cx, cy) in self.footprint(ox, oy, view) {
            ids.insert(self.turf_appid(cx, cy, z));
            let area = self.area_index(cx, cy, z);
            if area != 0 && area != 0xffff {
                if let Some((_, appid)) = self.area_appids.iter().find(|(id, _)| *id == area) {
                    ids.insert(*appid);
                }
            }
        }
        for object in self.visible_objects_with(x, y, z, view) {
            ids.insert(object.appid);
        }
        ids.remove(&0xffff);
        ids
    }

    /// The `0x0008` queued to take an object out of the client's view: a `pos`
    /// record at the `(0xffff, 0xffff)` OffView sentinel. There is no separate
    /// removal opcode, and `0x000a` is the `usr.contents` delta.
    pub fn offview_body(&self, id: u32) -> Vec<u8> {
        let mut w = Writer::new();
        w.u8(1); // flags
        w.u8(0); // new
        w.u8(1);
        w.u32le(id).u16le(1).u16le(0xffff).u16le(0xffff).u16le(0);
        w.u8(0).u8(0).u8(0).u8(0).u8(0);
        w.into_vec()
    }

    pub fn self_ref_body(&self) -> Vec<u8> {
        0u32.to_le_bytes().to_vec()
    }

    pub fn refbind_body(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(9);
        w.u32le(0).u32le(self.player.appid).u8(0);
        w.into_vec()
    }

    pub fn clientbind_body(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(12);
        w.u32le(self.client_appid).u16le(0).u16le(0).u16le(0).u16le(0);
        w.into_vec()
    }

    pub fn appearance_body(&self, appid: u32) -> Option<&[u8]> {
        self.appearances.iter().find(|(id, _)| *id == appid).map(|(_, b)| b.as_slice())
    }

    /// Grid index of a VM turf object id, for converting a moved mob's turf back
    /// to wire coordinates.
    pub fn turf_index_of(&self, turf: u32) -> Option<usize> {
        self.turf_ids.iter().position(|&id| id == turf)
    }

    /// Build a client appearance `0x0026` body from a live DM `verbs` list. Stock
    /// DD sends one of these whenever `add_verb`/`remove_verb` changes the list.
    pub fn client_appearance_with_verbs(&self, verbs: &[u16], appid: u32) -> Option<Vec<u8>> {
        appearance(&AppearanceParams {
            template: world::APP_CLIENT,
            id: appid,
            name: "client",
            icon: 0xffff,
            icon_state: "",
            short: "c",
            dir: DIR_SOUTH,
            layer: Some(0.0),
            verbs,
            ..Default::default()
        })
    }

    /// Rebase the wire map cache onto a new VM grid after `world.maxx/maxy/maxz`
    /// changed. This is only a layout operation: old cells keep their published
    /// appearance and area bindings, while newly exposed cells use the implicit
    /// default turf/area. Atom changes are still delivered by journaled deltas.
    pub fn resize_from_vm(&mut self, vm: &Vm<'_>) -> bool {
        let (grid_w, grid_h, grid_z) = vm.world.grid.borrow().dimensions;
        let width = grid_w.max(1).min(u16::MAX as i32) as u16;
        let height = grid_h.max(1).min(u16::MAX as i32) as u16;
        let depth = grid_z.max(1).min(u16::MAX as i32) as u16;
        self.resize_grid(width, height, depth)
    }

    /// Re-index the z-major map arrays without rebuilding appearances.
    fn resize_grid(&mut self, width: u16, height: u16, depth: u16) -> bool {
        if (width, height, depth) == (self.width, self.height, self.depth) {
            return false;
        }
        let (old_w, old_h, old_d) = (self.width as usize, self.height as usize, self.depth as usize);
        let (new_w, new_h, new_d) = (width as usize, height as usize, depth as usize);
        let mut turf_ids = vec![0u32; new_w * new_h * new_d];
        let mut turf_appids = vec![0u32; turf_ids.len()];
        let mut turf_area_index = vec![0u32; turf_ids.len()];
        for z in 0..old_d.min(new_d) {
            for y in 0..old_h.min(new_h) {
                for x in 0..old_w.min(new_w) {
                    let old = grid_index(x, y, z, old_w, old_h);
                    let new = grid_index(x, y, z, new_w, new_h);
                    if let Some(&id) = self.turf_ids.get(old) {
                        turf_ids[new] = id;
                    }
                    if let Some(&appid) = self.turf_appids.get(old) {
                        turf_appids[new] = appid;
                    }
                    if let Some(&area) = self.turf_area_index.get(old) {
                        turf_area_index[new] = area;
                    }
                }
            }
        }
        self.width = width;
        self.height = height;
        self.depth = depth;
        self.turf_ids = turf_ids;
        self.turf_appids = turf_appids;
        self.turf_area_index = turf_area_index;
        if self.turf_area_index.iter().any(|&index| index == 0)
            && !self.area_appids.iter().any(|(index, _)| *index == 0)
        {
            self.area_appids.insert(0, (0, 1));
        }
        self.view_mode = if self.width >= self.view_w && self.height >= self.view_h {
            3
        } else {
            48
        };
        true
    }

    /// Next appearance id safe for a new post-boot visual. HUD screen atoms and
    /// journaled map updates share the client's id space, so both must continue
    /// after the highest id either allocator has published.
    pub fn next_appid(&self) -> u32 {
        self.allocated_appid_high.max(self.next_dynamic_appid)
    }

    /// Reserve ids already owned by another visual source, such as a client's
    /// `screen` atoms. Dynamic map updates must continue past them.
    pub fn reserve_appids(&mut self, ids: impl IntoIterator<Item = u32>) -> u32 {
        let mut high = 0;
        for id in ids {
            high = high.max(id);
            self.reserved_appids.insert(id);
        }
        if high != 0 {
            self.next_dynamic_appid = self.next_dynamic_appid.max(high.saturating_add(1));
        }
        high
    }

    /// Allocate the next low-range appearance id shared by every client.
    pub fn alloc_dynamic_appid(&mut self) -> u32 {
        loop {
            let id = self.next_dynamic_appid;
            self.next_dynamic_appid = self.next_dynamic_appid.saturating_add(1);
            if id != 0 && id != 0xffff && self.reserved_appids.insert(id) {
                return id;
            }
        }
    }

    /// Replace a published appearance body without changing its id.
    pub fn set_appearance_body(&mut self, appid: u32, body: Vec<u8>) {
        if let Some(slot) = self.appearances.iter_mut().find(|(id, _)| *id == appid) {
            slot.1 = body;
        } else {
            self.appearances.push((appid, body));
            self.appearances.sort_by_key(|(id, _)| *id);
        }
    }

    /// Wire (zero-based) coordinates of a flat map cell.
    pub fn cell_wire_coords(&self, cell: usize) -> Option<(u16, u16, u16)> {
        if cell >= self.width as usize * self.height as usize * self.depth as usize {
            return None;
        }
        let plane = self.width as usize * self.height as usize;
        Some((
            (cell % self.width as usize) as u16,
            ((cell / self.width as usize) % self.height as usize) as u16,
            (cell / plane) as u16,
        ))
    }

    pub fn visual_appid(&self, object: u32) -> Option<u32> {
        self.visual_appids.get(&object).copied()
    }

    pub fn set_visual_appid(&mut self, object: u32, appid: u32) {
        self.visual_appids.insert(object, appid);
    }

    /// Every map cell occupied by one VM turf id.
    pub fn turf_cells(&self, turf: u32) -> Vec<usize> {
        self.turf_ids.iter().enumerate()
            .filter_map(|(i, &id)| (id == turf).then_some(i))
            .collect()
    }

    pub fn set_turf_appid(&mut self, cell: usize, appid: u32) {
        if let Some(id) = self.turf_appids.get_mut(cell) {
            *id = appid;
        }
    }

    pub fn add_dynamic_object(&mut self, object: WireObject) {
        self.next_object_key = self.next_object_key.max(object.key.saturating_add(1));
        self.next_object_ref = self.next_object_ref.max(object.reference.saturating_add(1));
        self.objects.push(object);
    }

    pub fn remove_dynamic_object(&mut self, object: u32) -> Option<WireObject> {
        let at = self.objects.iter().position(|o| o.object_id == object)?;
        Some(self.objects.remove(at))
    }

    /// Targeted turf refresh (`0x00f1`). Each tuple is the flat cell index,
    /// the new appearance id and the compact area index.
    pub fn cell_refresh_body(cells: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut w = Writer::with_capacity(2 + cells.len() * 12);
        w.u16le(cells.len() as u16);
        for (cell, _, _) in cells {
            w.u32le(*cell);
        }
        for (_, appid, _) in cells {
            w.u32le(*appid);
        }
        for (_, _, area) in cells {
            w.u32le(*area);
        }
        w.into_vec()
    }

    /// `0x0008` for one newly visible movable. Stock's add record carries a
    /// zeroed pixel entry in addition to the four identity arrays; the generic
    /// boot/move writer omits it, so targeted adds need their own body.
    pub fn object_add_body(object: &WireObject) -> Vec<u8> {
        let mut w = Writer::with_capacity(65);
        w.u8(1); // flags
        w.u8(0); // new
        w.u8(1);
        w.u32le(object.reference).u16le(object.key)
            .u16le(object.x).u16le(object.y).u16le(object.z);
        w.u8(1);
        w.u32le(object.reference).u16le(object.key).u32le(0xffff);
        w.u8(1);
        w.u32le(object.reference).u16le(object.key).u8(object.dir);
        w.u8(1);
        w.u32le(object.reference).u16le(object.key).u32le(object.appid);
        w.u8(1);
        w.u32le(object.reference).u16le(object.key);
        for _ in 0..4 {
            w.u16le(0);
        }
        // bounds, step, vis_contents, particles and the final tail byte.
        for _ in 0..5 {
            w.u8(0);
        }
        w.into_vec()
    }

    /// `0x0008` that retracts one movable by naming it in the `new` array.
    pub fn object_delete_body(reference: u32, key: u16) -> Vec<u8> {
        let mut w = Writer::with_capacity(18);
        w.u8(1); // flags
        w.u8(1); // new
        w.u32le(reference).u16le(key);
        // Nine empty arrays plus the trailing tail byte.
        for _ in 0..10 {
            w.u8(0);
        }
        w.into_vec()
    }

    /// Compact `0x0007` for a teleport: X axis and eye only, the flags&0x08
    /// camera extra, then a position/bind-only object array pair. No direction or
    /// appearance change is sent; the client keeps the sprite it already has.
    pub fn teleport_worldstate_body(&self, x: u16, y: u16, z: u16, key: u16) -> Vec<u8> {
        self.teleport_worldstate_body_with_eye(x, y, z, key, &self.eye_state())
    }

    /// As `teleport_worldstate_body`, with the eye values of the client's bound
    /// mob rather than the boot snapshot's preview mob.
    pub fn teleport_worldstate_body_with_eye(
        &self,
        x: u16,
        y: u16,
        z: u16,
        key: u16,
        state: &EyeState,
    ) -> Vec<u8> {
        let mut w = Writer::with_capacity(62);
        w.u8(0x0b);
        w.u16le(x).u16le(x);
        w.u8(1).u8(state.view_mode);
        // The teleport eye block keeps sight enabled even when the live
        // mob's `appearance_flags` word omits that bit.
        w.u32le(state.eye_flags | 0x80).u32le(0);
        w.f32le(state.glide_size).f32le(self.tile_w as f32);
        w.u16le(x).u16le(y);
        // flags&0x08: the view's left origin tile.
        let view_span = self.view_w.saturating_add(2);
        w.u16le(x.saturating_sub((view_span.saturating_sub(1)) / 2));
        w.u8(0); // new
        w.u8(1);
        w.u32le(0).u16le(key).u16le(x).u16le(y).u16le(z);
        w.u8(1);
        w.u32le(0).u16le(key).u32le(0xffff);
        for _ in 0..8 {
            w.u8(0);
        }
        w.into_vec()
    }

    pub fn teleport_preamble_body() -> Vec<u8> {
        let mut w = Writer::with_capacity(14);
        w.u8(3).u16le(8);
        for _ in 0..11 {
            w.u8(0);
        }
        w.into_vec()
    }

    pub fn teleport_stat_body() -> Vec<u8> {
        vec![8, 1, 1, 0x88, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    }

    /// Generate one client's HUD snapshot in this world's id space. Screen atoms
    /// continue both the appearance allocator and the inview table after the
    /// boot map objects, which is why stock can place them in `0x0008`.
    pub fn hud_from_vm(
        &self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        client_id: u32,
        previous: Option<&WireHud>,
    ) -> WireHud {
        let player_key = if self.player.key != 0 { self.player.key } else { self.objects.len() as u16 + 1 };
        hud_from_vm_with_bases(
            vm,
            resources,
            client_id,
            previous,
            self.next_appid(),
            self.objects.len() as u32,
            player_key.saturating_add(1),
        )
    }

    pub fn player_appid(&self, dir: u8) -> u32 {
        self.player_apps.get(&dir).copied().unwrap_or(self.player.appid)
    }

    /// Whether the camera can move over the map. Vision bounds still follow
    /// this even when the inview camera extras are suppressed by map format.
    fn scrolls(&self, view: Viewport) -> bool {
        self.width >= view.view_w && self.height >= view.view_h
    }

    /// Unclamped left/top origin of the viewport extras in an initial `0x0007`.
    /// Stock omits an extra when this origin is at the world edge instead of
    /// sending a zero field, but still clamps the value it writes.
    fn view_origin(&self, x: u16, y: u16, view: Viewport) -> (i32, i32) {
        let width = i32::from(view.view_w) + 2;
        let height = i32::from(view.view_h) + 2;
        (
            i32::from(x) - (width - 1) / 2,
            i32::from(y) - (height - 1) / 2,
        )
    }

    /// Initial `0x0007` flags. Isometric maps and maps that fit the viewport
    /// suppress both camera extras; scrolling maps send only the axes whose
    /// viewport origin is past the world edge.
    fn initial_worldstate_flags(&self, x: u16, y: u16, view: Viewport) -> u8 {
        if self.map_format == MAP_ISOMETRIC || !self.scrolls(view) {
            return 0xe7;
        }
        let (ox, oy) = self.view_origin(x, y, view);
        let mut flags = 0xe7;
        if ox > 0 { flags |= 0x08; }
        if oy > 0 { flags |= 0x10; }
        flags
    }

    /// Half-extent of the client view after it has been clamped to a map that
    /// is smaller than the view. These are the values stock DD puts in the
    /// first eight bytes of the initial `0x0007` frame.
    fn half_view(&self, view: Viewport) -> (u16, u16) {
        (
            (view.view_w.saturating_sub(2) / 2).min(self.width / 2),
            (view.view_h.saturating_sub(2) / 2).min(self.height / 2),
        )
    }

    /// 0x0007 world state. Written from typed fields (Fugue's grammar) rather
    /// than patched into a captured buffer.
    ///
    /// The initial frame carries the full eye/vision block; a movement frame
    /// carries only the changed axis plus the player's object record.
    pub fn worldstate_body(&self, x: u16, y: u16, z: u16, dir: u8, initial: bool) -> Vec<u8> {
        self.worldstate_body_with_eye(x, y, z, dir, initial, self.viewport(), &self.eye_state())
    }

    /// As `worldstate_body`, but for a runtime-negotiated viewport.
    pub fn worldstate_body_with(
        &self,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        initial: bool,
        view: Viewport,
    ) -> Vec<u8> {
        self.worldstate_body_with_eye(x, y, z, dir, initial, view, &self.eye_state())
    }

    /// As `worldstate_body_with`, but with the eye/vision of the client's bound
    /// mob rather than the boot snapshot's preview mob.
    pub fn worldstate_body_with_eye(
        &self,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        initial: bool,
        view: Viewport,
        eye: &EyeState,
    ) -> Vec<u8> {
        self.worldstate_body_at_with_eye(x, y, z, dir, initial, self.eye_position(x, y, view), view, eye)
    }

    /// The eye's position as `0x0007` reports it. A map too small to scroll
    /// reports the centre of the view; a larger one reports the tile.
    fn eye_position(&self, x: u16, y: u16, view: Viewport) -> (u16, u16) {
        let (half_x, half_y) = self.half_view(view);
        let eye_x = if self.width < view.view_w { half_x } else { x };
        let eye_y = if self.height < view.view_h { half_y } else { y };
        (eye_x, eye_y)
    }

    /// Snapshot of the eye/vision values `0x0007` carries. The two stock
    /// captures disagree on several of these, so they are world data.
    pub fn eye_state(&self) -> EyeState {
        EyeState {
            eye_flags: self.base_appid_flags(),
            see_in_dark: self.see_in_dark,
            see_invisible: self.see_invisible,
            sight: self.sight,
            view_mode: self.view_mode,
            glide_size: self.glide_size,
        }
    }

    fn base_appid_flags(&self) -> u32 {
        self.eye_flags
    }

    /// As `worldstate_body`, with an explicit eye position in window tiles.
    pub fn worldstate_body_at(
        &self,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        initial: bool,
        eye: (u16, u16),
    ) -> Vec<u8> {
        self.worldstate_body_at_with_eye(x, y, z, dir, initial, eye, self.viewport(), &self.eye_state())
    }

    /// As `worldstate_body_at`, for a runtime-negotiated viewport.
    pub fn worldstate_body_at_with(
        &self,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        initial: bool,
        eye: (u16, u16),
        view: Viewport,
    ) -> Vec<u8> {
        self.worldstate_body_at_with_eye(x, y, z, dir, initial, eye, view, &self.eye_state())
    }

    /// As `worldstate_body_at_with`, but with the bound mob's eye/vision state.
    fn worldstate_body_at_with_eye(
        &self,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        initial: bool,
        eye: (u16, u16),
        view: Viewport,
        state: &EyeState,
    ) -> Vec<u8> {
        // The initial frame carries the player's base appearance (7), while a
        // movement frame carries the directional one (6/8/9/10).
        let appid = if initial { self.base_appid } else { self.player_appid(dir) };
        let mut w = Writer::with_capacity(if initial { 128 } else { 77 });
        // Flag bits: 0x02 X axis, 0x04 Y axis, 0x06 eye block, 0x20 sight,
        // 0x40 DM value, 0x80 vision sub-block. The initial frame also carries
        // 0x08/0x10 (the view's origin tile) for a scrolling non-isometric map.
        let scrolls = self.scrolls(view);
        let flags: u8 = if initial {
            self.initial_worldstate_flags(x, y, view)
        } else if dir & (DIR_NORTH | DIR_SOUTH) != 0 {
            0x05
        } else {
            0x03
        };
        w.u8(flags);
        if flags & 0x02 != 0 {
            w.u16le(x).u16le(eye.0);
        }
        if flags & 0x04 != 0 {
            w.u16le(y).u16le(eye.1);
        }
        if flags & 0x06 != 0 {
            // Eye descriptor: kind 1 = the player's own mob; no type/value pair.
            w.u8(1);
            w.u8(state.view_mode);
            w.u32le(state.eye_flags).u32le(0);
            // The eye descriptor's step size is the world's tile width.
            w.f32le(state.glide_size).f32le(self.tile_w as f32);
            // The eye descriptor's trailing pair is the player's current tile.
            w.u16le(x).u16le(y);
        }
        if flags & 0x08 != 0 {
            // Stock centres the displayed view on the eye and clamps the origin
            // at the world edge, just like the larger map cache in 0x0061.
            let (ox, _) = self.view_origin(x, y, view);
            let width = view.view_w.saturating_add(2);
            w.u16le((ox.max(0) as u16).min(self.width.saturating_sub(width)));
        }
        if flags & 0x10 != 0 {
            let (_, oy) = self.view_origin(x, y, view);
            let height = view.view_h.saturating_add(2);
            w.u16le((oy.max(0) as u16).min(self.height.saturating_sub(height)));

        }
        if flags & 0x20 != 0 {
            w.u8(state.sight);
        }
        if flags & 0x40 != 0 {
            // A DM list value: kind 4, then two refs, captured order (0, 1).
            w.u8(4).u32le(0).u32le(1);
        }
        if flags & 0x80 != 0 {
            w.u8(0x73);
            w.u8(state.see_in_dark).u8(state.see_invisible);
            w.u16le(0).u16le(0);
            w.u16le(0).u16le(0).u16le(0).u16le(0);
            // Vision bounds: the last tile the camera may reach, or 0xffff when
            // the whole map already fits the view.
            let (bx, by) = if scrolls {
                (self.width.saturating_sub(1), self.height.saturating_sub(1))
            } else {
                (0xffff, 0xffff)
            };
            w.u16le(0).u16le(0).u16le(bx).u16le(by);
        }
        // Object arrays: only the player's record. The initial frame adds a
        // zeroed pixel record; movement frames carry only the four arrays.
        // Generation key of the player's mob record. Stock allocates the key
        // after any visible movable records already placed in the inview table;
        // a map with an /obj gets key 2, a bare map gets key 1.
        let key: u16 = if self.player.key != 0 { self.player.key } else { self.objects.len() as u16 + 1 };
        w.u8(0); // new
        for array in 0..4 {
            w.u8(1);
            w.u32le(0).u16le(key);
            match array {
                0 => { w.u16le(x).u16le(y).u16le(z); }
                1 => { w.u32le(0xffff); }
                2 => { w.u8(dir); }
                _ => { w.u32le(appid); }
            }
        }
        if initial {
            w.u8(1);
            w.u32le(0).u16le(key).u16le(0).u16le(0).u16le(0).u16le(0);
            w.u8(0).u8(0).u8(0).u8(0).u8(0);
        } else {
            w.u8(0).u8(0).u8(0).u8(0).u8(0).u8(0);
        }
        w.into_vec()
    }

    /// 0x0008: nearby movable object update. Record ids are the stable per-table
    /// ids allocated at snapshot time; the frame is split so each array stays
    /// within its u8 count.
    pub fn inview_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        self.inview_body_with(x, y, z, self.viewport())
    }

    pub fn inview_body_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> Vec<u8> {
        let items = self.visible_objects_with(x, y, z, view);
        self.inview_frames(&items).into_iter().next().unwrap_or_default()
    }

    /// Boot-only variant of `0x0008`. Stock DD's first inview frame declares
    /// the eye's two camera arrays before the ordinary movable records; later
    /// movement frames use the shorter form. An empty boot frame still carries
    /// those declarations followed by eleven zero bytes.
    pub fn initial_inview_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        self.initial_inview_body_with(x, y, z, self.viewport())
    }

    pub fn initial_inview_body_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> Vec<u8> {
        let items = self.visible_objects_with(x, y, z, view);
        self.initial_inview_body_for_with(&items, view)
    }

    /// As `initial_inview_body`, with an explicit item list. Boot HUD atoms are
    /// appended to the map movables here so one frame declares both.
    pub fn initial_inview_body_for(&self, items: &[&WireObject]) -> Vec<u8> {
        self.initial_inview_body_for_with(items, self.viewport())
    }

    pub fn initial_inview_body_for_with(&self, items: &[&WireObject], view: Viewport) -> Vec<u8> {
        let body = self.inview_frames(items).into_iter().next().unwrap_or_default();
        // Stock's header depends on the camera and map format. A world that
        // fits the view and an isometric world use the short form; other
        // scrolling projections declare the camera extras.
        let mut out = if !self.scrolls(view) || self.map_format == MAP_ISOMETRIC {
            vec![0x01]
        } else {
            // Minimal captures show the same camera-extras header with and
            // without boot HUD records; screen atoms only change the body.
            vec![0x07, 0x03, 0x00, 0x03, 0x00]
        };
        out.extend_from_slice(body.get(1..).unwrap_or(&[]));
        if items.is_empty() {
            out.extend_from_slice(&[0, 0]);
        }
        out
    }

    /// Replace the name cstring in a `0x0026` body. Login identity is only known
    /// when the burst is released, after the snapshot has been built.
    pub fn appearance_with_name(body: &[u8], name: &str) -> Vec<u8> {
        if body.len() < 5 {
            return body.to_vec();
        }
        let end = body[4..].iter().position(|&b| b == 0).map(|n| n + 4).unwrap_or(body.len());
        let mut out = Vec::with_capacity(body.len() + name.len());
        out.extend_from_slice(&body[..4]);
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        if end < body.len() {
            out.extend_from_slice(&body[end + 1..]);
        }
        out
    }

    pub fn visible_objects(&self, x: u16, y: u16, z: u16) -> Vec<&WireObject> {
        self.visible_objects_with(x, y, z, self.viewport())
    }

    pub fn visible_objects_with(&self, x: u16, y: u16, z: u16, view: Viewport) -> Vec<&WireObject> {
        let (ox, oy) = self.origin(x, y, view);
        let (cache_w, cache_h) = view.cache();
        self.objects.iter()
            .filter(|o| {
                let dx = o.x as i32 - ox as i32;
                let dy = o.y as i32 - oy as i32;
                dx >= 0 && dy >= 0 && dx < cache_w as i32 && dy < cache_h as i32 && o.z == z
            })
            .collect()
    }

    /// Every `0x0008` frame needed for the given objects. Each of the ten arrays
    /// is independently u8-counted, so a full view is split into several complete
    /// frames; chunking each array separately corrupted the stream above 255.
    ///
    /// `new` stays empty: `pos` creates the record, and sending both retracts
    /// the position that follows.
    pub fn inview_frames(&self, items: &[&WireObject]) -> Vec<Vec<u8>> {
        if items.is_empty() {
            let mut w = Writer::new();
            w.u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0);
            return vec![w.into_vec()];
        }
        const MAX_RECORDS: usize = 255;
        items
            .chunks(MAX_RECORDS)
            .map(|chunk| {
                let mut w = Writer::new();
                w.u8(1); // flags
                w.u8(0); // new: `pos` creates the record
                w.u8(chunk.len() as u8);
                for o in chunk {
                    w.u32le(o.reference).u16le(o.key).u16le(o.x).u16le(o.y).u16le(o.z);
                }
                w.u8(chunk.len() as u8);
                for o in chunk {
                    w.u32le(o.reference).u16le(o.key).u32le(0xffff);
                }
                w.u8(chunk.len() as u8);
                for o in chunk {
                    w.u32le(o.reference).u16le(o.key).u8(o.dir);
                }
                w.u8(chunk.len() as u8);
                for o in chunk {
                    w.u32le(o.reference).u16le(o.key).u32le(o.appid);
                }
                w.u8(chunk.len() as u8);
                for o in chunk {
                    w.u32le(o.reference).u16le(o.key).u16le(0).u16le(0).u16le(0).u16le(0);
                }
                w.u8(0).u8(0).u8(0).u8(0).u8(0);
                w.into_vec()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_records_match_stock_wire_layout() {
        let p = WireHudPlacement {
            object_id: 1, ref_id: 7, key: 9, ver: 3, appid: 0x2000, kind: 2, icon: 11,
        };
        assert_eq!(
            p.body(2),
            [2, 0x0e, 0, 2, 7, 0, 0, 0, 3, 0, 0, 0x20, 0, 0]
        );
        assert_eq!(
            WireHud::removal_body(&[0, 4]),
            [1, 9, 0, 0, 0, 0, 0, 1, 0, 1, 18, 0, 4, 0, 0, 0, 1, 0]
        );
        let hud = WireHud {
            placements: vec![p, WireHudPlacement { object_id: 2, ref_id: 8, key: 10, ..p }],
            ..WireHud::default()
        };
        assert_eq!(
            hud.placement_body(2),
            [
                2, 14, 0, 2, 7, 0, 0, 0, 3, 0, 0, 0x20, 0, 0,
                2, 28, 0, 2, 8, 0, 0, 0, 3, 0, 0, 0x20, 0, 0,
            ]
        );
    }

    #[test]
    fn wire_ref_map_translates_compact_refs() {
        let world = WireWorld {
            objects: vec![WireObject {
                object_id: 501,
                reference: 1,
                key: 1,
                appid: 3,
                x: 4,
                y: 5,
                z: 0,
                dir: DIR_SOUTH,
                kind: 0x09,
            }],
            player: WireObject {
                object_id: 700,
                reference: 0,
                key: 2,
                appid: 7,
                x: 4,
                y: 5,
                z: 0,
                dir: DIR_SOUTH,
                kind: 0x08,
            },
            ..capture_defaults()
        };
        let hud = WireHud {
            placements: vec![WireHudPlacement {
                object_id: 900,
                ref_id: 2,
                key: 3,
                ver: 3,
                appid: 8,
                kind: 2,
                icon: 11,
            }],
            ..WireHud::default()
        };
        let map = wire_ref_map(Some(&world), Some(&hud));
        assert_eq!(map.get(&0), Some(&700));
        assert_eq!(map.get(&1), Some(&501));
        assert_eq!(map.get(&2), Some(&900));
    }

    #[test]
    fn hud_diff_matches_stock_mixed_frames() {
        let p = |id: u32, ver: u16, appid: u32| WireHudPlacement {
            object_id: id,
            ref_id: id,
            key: id as u16 + 2,
            ver,
            appid,
            kind: 2,
            icon: 0,
        };
        let a = p(1, 2, 6);
        let b = p(2, 3, 7);
        let old = WireHud { placements: vec![a, b], ..WireHud::default() };
        let new = WireHud {
            placements: vec![p(1, 2, 10), p(3, 4, 8)],
            ..WireHud::default()
        };
        let diff = WireHudDiff::between(Some(&old), &new);
        assert_eq!(diff.appids, [10, 8]);
        assert_eq!((diff.updates, diff.removals, diff.adds), (1, 1, 1));
        let mut w = Writer::new();
        new.placements[0].append_body(&mut w, 3);
        append_removal(&mut w, 1);
        new.placements[1].append_body(&mut w, 2);
        assert_eq!(diff.body, w.into_vec());

        let old2 = WireHud {
            placements: vec![a, b, p(3, 4, 8)],
            ..WireHud::default()
        };
        let new2 = WireHud {
            placements: vec![p(4, 5, 9), b, p(3, 4, 10)],
            ..WireHud::default()
        };
        let diff2 = WireHudDiff::between(Some(&old2), &new2);
        assert_eq!(diff2.appids, [10, 9]);
        assert_eq!((diff2.updates, diff2.removals, diff2.adds), (1, 1, 1));
        let mut w2 = Writer::new();
        append_removal(&mut w2, 0);
        new2.placements[2].append_body(&mut w2, 3);
        new2.placements[0].append_body(&mut w2, 2);
        assert_eq!(diff2.body, w2.into_vec());

        // Three deletes from [0,1,2,3,4,5] leave [0,3,5]. Stock emits
        // positions 1,1,2 because each delete shifts the next one down.
        let old3 = WireHud {
            placements: (0..6).map(|i| p(i, i as u16 + 2, i as u32 + 6)).collect(),
            ..WireHud::default()
        };
        let new3 = WireHud {
            placements: vec![old3.placements[0], old3.placements[3], old3.placements[5]],
            ..WireHud::default()
        };
        let diff3 = WireHudDiff::between(Some(&old3), &new3);
        assert_eq!(diff3.removals, 3);
        let mut w3 = Writer::new();
        append_removal(&mut w3, 1);
        append_removal(&mut w3, 1);
        append_removal(&mut w3, 2);
        assert_eq!(diff3.body, w3.into_vec());
    }

    #[test]
    fn rle_matches_captured_turf_run() {
        let mut ids = vec![2u32];
        ids.extend(std::iter::repeat(2u32).take(143));
        let mut w = Writer::new();
        encode_rle(&mut w, &ids);
        assert_eq!(w.buf[..5], [2, 0, 0, 0, 0xff]);
        assert_eq!(w.buf[5], 0xff);
        assert_eq!(w.buf[6], 0xff);
        assert_eq!(w.buf[7], 0xff);
        assert_eq!(w.buf[8], 0x8e);
        assert_eq!(w.buf.len(), 9);
    }

    #[test]
    fn map_format_controls_camera_extras() {
        let mut world = capture_defaults();
        world.width = 25;
        world.height = 25;
        world.view_w = 17;
        world.view_h = 17;
        assert_eq!(world.worldstate_body(12, 12, 0, DIR_SOUTH, true)[0], 0xff);
        assert_eq!(&world.initial_inview_body_for(&[])[..5], &[0x07, 0x03, 0x00, 0x03, 0x00]);

        world.map_format = MAP_ISOMETRIC;
        assert_eq!(world.worldstate_body(12, 12, 0, DIR_SOUTH, true)[0], 0xe7);
        assert_eq!(&world.initial_inview_body_for(&[])[..1], &[0x01]);
    }

    #[test]
    fn origin_is_clamped_to_world() {
        let world = WireWorld {
            width: 12,
            height: 12,
            depth: 1,
            win_w: 15,
            win_h: 15,
            view_w: 13,
            view_h: 13,
            turf_appids: vec![0xffff; 144],
            area_appids: vec![(0, 1)],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, key: 1, appid: 7, x: 4, y: 5, z: 0, dir: 2, kind: 8 },
            base_appid: 7,
            player_apps: HashMap::from([(DIR_SOUTH, 7)]),
            client_appid: 4,
            appearances: Vec::new(),
            ..capture_defaults()
        };
        let view = world.viewport();
        assert_eq!(world.origin(4, 5, view), (0, 0));
        assert_eq!(world.footprint(0, 0, view).len(), 144);
    }

    #[test]
    fn tg_map_cache_origin_and_span_match_stock() {
        let world = WireWorld {
            width: 25,
            height: 32,
            depth: 3,
            win_w: 25,
            win_h: 25,
            view_w: 17,
            view_h: 17,
            turf_appids: vec![0xffff; 25 * 32],
            area_appids: vec![(0, 1)],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, key: 1, appid: 8, x: 7, y: 22, z: 0, dir: 2, kind: 8 },
            base_appid: 8,
            player_apps: HashMap::from([(DIR_SOUTH, 8)]),
            client_appid: 4,
            appearances: Vec::new(),
            ..capture_defaults()
        };
        let view = world.viewport();
        assert_eq!(world.map_span(), 27);
        assert_eq!(world.origin(7, 22, view), (0, 5));
        assert_eq!(world.footprint(0, 5, view).len(), 25 * 27);

        // The eye is close enough to the left edge that the x origin clamps to
        // zero; stock omits that extra instead of sending a zero field.
        let state = world.worldstate_body(7, 22, 0, DIR_SOUTH, true);
        assert_eq!(state[0], 0xf7);
        assert_eq!(state[31..33], [13, 0]);

    }

    #[test]
    fn bounds_match_stock_capture() {
        let world = WireWorld {
            width: 12,
            height: 12,
            depth: 1,
            win_w: 23,
            win_h: 23,
            view_w: 15,
            view_h: 15,
            turf_appids: vec![0xffff; 144],
            area_appids: vec![(0, 1)],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, key: 1, appid: 7, x: 4, y: 5, z: 0, dir: 2, kind: 8 },
            base_appid: 7,
            player_apps: HashMap::from([(DIR_SOUTH, 7)]),
            client_appid: 4,
            appearances: Vec::new(),
            ..capture_defaults()
        };
        assert_eq!(world.bounds_body(false), world::INIT_BOUNDS_1);
        assert_eq!(world.bounds_body(true), world::INIT_BOUNDS_2);
    }

    #[test]
    fn resize_grid_rebases_old_cells_and_defaults_new_cells() {
        let mut world = WireWorld {
            width: 2,
            height: 2,
            depth: 1,
            view_w: 1,
            view_h: 1,
            turf_ids: vec![10, 11, 12, 13],
            turf_appids: vec![20, 21, 22, 23],
            turf_area_index: vec![1, 1, 2, 2],
            area_appids: vec![(1, 100), (2, 101)],
            ..capture_defaults()
        };
        assert!(world.resize_grid(3, 3, 2));
        assert_eq!(world.turf_ids, vec![10, 11, 0, 12, 13, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(world.turf_appids, vec![20, 21, 0, 22, 23, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(world.turf_area_index, vec![1, 1, 0, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(world.area_appids.first(), Some(&(0, 1)));
        assert_eq!(world.view_mode, 3);
    }

    /// The world-data defaults for `0x0007`'s eye/vision block: the
    /// minimal-world capture's values.
    fn capture_defaults() -> WireWorld {
        WireWorld {
            width: 0,
            height: 0,
            depth: 0,
            win_w: 0,
            win_h: 0,
            view_w: 0,
            view_h: 0,
            world_name: "Rustyond Test".to_string(),
            turf_ids: Vec::new(),
            turf_appids: Vec::new(),
            turf_area_index: Vec::new(),
            area_appids: Vec::new(),
            objects: Vec::new(),
            player: WireObject {
                object_id: 0, reference: 0, key: 1, appid: 0,
                x: 0, y: 0, z: 0, dir: DIR_SOUTH, kind: 0x08,
            },
            base_appid: 0,
            player_apps: HashMap::new(),
            client_appid: 0,
            appearances: Vec::new(),
            allocated_appid_high: 11,
            dynamic_appid_base: 6,
            next_dynamic_appid: 6,
            reserved_appids: HashSet::new(),
            next_object_key: 1,
            next_object_ref: 0,
            visual_appids: HashMap::new(),
            view_mode: 48,
            tile_w: 32,
            tile_h: 32,
            map_format: MAP_TOPDOWN,
            glide_size: 0.0,
            sight: 0,
            see_in_dark: 2,
            see_invisible: 0,
            eye_flags: 0x86,
        }
    }

    fn capture_world() -> WireWorld {
        WireWorld {
            width: 12,
            height: 12,
            depth: 1,
            win_w: 23,
            win_h: 23,
            view_w: 15,
            view_h: 15,
            turf_ids: vec![1; 144],
            turf_appids: vec![2; 144],
            // The stock 0x0020 capture carries an all-default-area run.
            turf_area_index: vec![0; 144],
            area_appids: vec![(0, 1)],
            objects: vec![WireObject {
                object_id: 1,
                reference: 0,
                key: 1,
                appid: 3,
                x: 8,
                y: 5,
                z: 0,
                dir: DIR_SOUTH,
                kind: 0x09,
            }],
            player: WireObject { object_id: 0, reference: 0, key: 2, appid: 8, x: 4, y: 5, z: 0, dir: DIR_SOUTH, kind: 0x08 },
            base_appid: 7,
            player_apps: HashMap::from([
                (DIR_NORTH, 10),
                (DIR_SOUTH, 8),
                (DIR_EAST, 6),
                (DIR_WEST, 9),
            ]),
            client_appid: 4,
            appearances: Vec::new(),
            ..capture_defaults()
        }
    }

    #[test]
    fn generated_world_bodies_match_stock_capture() {
        let world = capture_world();
        assert_eq!(world.map_grid_body(4, 5, 0), world::MAP_GRID);
        assert_eq!(world.turf_grid_body(4, 5, 0), world::TURF_GRID);
        assert_eq!(world.inview_body(4, 5, 0), world::INVIEW_OBSTACLE);
    }

    #[test]
    fn hud_appids_are_reserved_before_dynamic_map_appids() {
        // Minimal world: boot high-water 8, HUD screen atom takes 8, so the
        // first journaled turf appearance must be 9, not the HUD's own id.
        let mut world = WireWorld {
            allocated_appid_high: 8,
            ..capture_defaults()
        };
        assert_eq!(world.reserve_appids([8]), 8);
        assert_eq!(world.next_appid(), 9);
        assert_eq!(world.alloc_dynamic_appid(), 9);
        assert_eq!(world.next_appid(), 10);
    }

    #[test]
    fn view_appids_cover_the_map_and_its_objects() {
        let world = capture_world();
        let ids = world.view_appids(4, 5, 0);
        assert!(ids.contains(&2), "turf appid missing: {ids:?}");
        assert!(ids.contains(&3), "object appid missing: {ids:?}");
        assert!(!ids.contains(&0xffff), "sentinel must not be published");
    }

    #[test]
    fn worldstate_reports_inherited_eye_and_vision_values() {
        let mut world = capture_defaults();
        world.eye_flags = 0x6020_0000;
        world.see_in_dark = 64;
        world.see_invisible = 60;
        world.sight = 60;
        world.glide_size = 32.0;

        let initial = world.worldstate_body_at(4, 5, 0, DIR_SOUTH, true, (4, 5));
        assert!(initial.windows(4).any(|w| w == 0x6020_0000u32.to_le_bytes()));
        assert!(initial.windows(5).any(|w| w == [0x73, 64, 60, 0, 0]));

        let moving = world.worldstate_body_at(4, 5, 0, DIR_SOUTH, false, (4, 5));
        assert!(moving.windows(4).any(|w| w == 0x6020_0000u32.to_le_bytes()));
        assert!(!moving.windows(4).any(|w| w == 0x6020_0200u32.to_le_bytes()));
    }

    #[test]
    fn turf_appids_come_from_the_requested_z_level() {
        // grid_index is x + y * width + z * width * height. Keep the layers
        // distinct so a layer-0 regression cannot pass by accident.
        let world = WireWorld {
            width: 2,
            height: 1,
            depth: 2,
            view_w: 3,
            view_h: 3,
            win_w: 5,
            win_h: 5,
            turf_ids: vec![1, 2, 3, 4],
            turf_appids: vec![10, 20, 30, 40],
            turf_area_index: vec![0; 4],
            ..capture_defaults()
        };
        assert_eq!(world.turf_appid(0, 0, 0), 10);
        assert_eq!(world.turf_appid(1, 0, 0), 20);
        assert_eq!(world.turf_appid(0, 0, 1), 30);
        assert_eq!(world.turf_appid(1, 0, 1), 40);
        assert_eq!(world.turf_appid(0, 0, 2), 0xffff);
        let ids = world.view_appids(0, 0, 1);
        assert!(ids.contains(&30), "upper-level turf missing: {ids:?}");
        assert!(ids.contains(&40), "upper-level turf missing: {ids:?}");
        assert!(!ids.contains(&10), "layer-0 turf leaked into z=1: {ids:?}");
    }
}
