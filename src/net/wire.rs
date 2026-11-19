//! VM-derived desktop wire snapshot.
//!
//! This module reads the modular VM's map, objects and atom variables and
//! turns them into the plaintext s2c bodies stock DreamSeeker expects. The
//! captured minimal-world bodies in `world.rs` are kept only as appearance
//! templates and as regression fixtures; no world content is replayed here.

use std::collections::HashMap;

use super::appearance::{appearance, short_label, AppearanceParams, AppearanceVars};
use super::bytes::Writer;
use super::resource::res_id;
use super::server::ResourceFile;
use super::world;
use crate::runtime::{Val, Vm};

pub const DIR_NORTH: u8 = 1;
pub const DIR_SOUTH: u8 = 2;
pub const DIR_EAST: u8 = 4;
pub const DIR_WEST: u8 = 8;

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

/// Stock DD assigns a few well-known appearance ids before any other atom.
/// The desktop client uses them for its client/mob bindings and map RLE, so
/// matching them is part of the wire contract rather than a cosmetic detail.
#[derive(Clone, Copy, Debug)]
enum VisualRole {
    Area,
    Floor,
    Obstacle,
    Client,
    Player(u8),
    Other,
}

fn reserved_appid(role: VisualRole) -> Option<u32> {
    match role {
        VisualRole::Area => Some(1),
        VisualRole::Floor => Some(2),
        VisualRole::Obstacle => Some(3),
        VisualRole::Client => Some(4),
        VisualRole::Player(DIR_EAST) => Some(6),
        VisualRole::Player(DIR_SOUTH) => Some(8),
        VisualRole::Player(DIR_WEST) => Some(9),
        VisualRole::Player(DIR_NORTH) => Some(10),
        VisualRole::Player(_) | VisualRole::Other => None,
    }
}

fn is_reserved_appid(id: u32) -> bool {
    matches!(id, 1 | 2 | 3 | 4 | 6 | 8 | 9 | 10)
}

/// Stock DreamSeeker stores appearance ids in a 16-bit icon table. Map ids
/// never get near this range; screen ids start above both the reserved ids and
/// the stock TG appearance range (`0x199b`) so they cannot alias a map icon.
const HUD_APPID_BASE: u32 = 0x2000;

#[derive(Clone, Debug)]
pub struct WireObject {
    pub object_id: u32,
    pub appid: u32,
    pub x: u16,
    pub y: u16,
    pub z: u16,
    pub dir: u8,
    pub kind: u8,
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
    /// Appearance id per z-major grid cell; `0xffff` means no turf.
    pub turf_appids: Vec<u32>,
    pub area_appids: Vec<u32>,
    pub objects: Vec<WireObject>,
    pub player: WireObject,
    /// Player appearance id for each of the four BYOND directions.
    pub player_apps: HashMap<u8, u32>,
    pub client_appid: u32,
    pub appearances: Vec<(u32, Vec<u8>)>,
}

/// One live `/client/screen` entry, ready for an `0x0076` record.
#[derive(Clone, Debug)]
pub struct WireHudPlacement {
    pub ref_id: u32,
    pub ver: u16,
    pub appid: u32,
    /// Wire atom kind used by `0x00c7`/`0x006c`: 1 turf, 2 obj, 3 mob, 4 area.
    pub kind: u8,
    /// Resource ordinal of this placement's current icon, reused by `0x006c`.
    pub icon: u32,
}

/// Per-client HUD appearances and the frames that place them in screen order.
#[derive(Clone, Debug, Default)]
pub struct WireHud {
    pub appearances: Vec<(u32, Vec<u8>)>,
    pub placements: Vec<WireHudPlacement>,
}

impl WireHud {
    /// `op` is 2 for an initial add and 3 for a later update.
    pub fn placement_body(&self, op: u8) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.placements.len() * 14);
        for p in &self.placements {
            let start = w.len();
            w.u8(op).u16le(0).u8(2).u32le(p.ref_id).u16le(p.ver).u32le(p.appid);
            let end = w.len() as u16;
            w.buf[start + 1..start + 3].copy_from_slice(&end.to_le_bytes());
        }
        w.into_vec()
    }
}

#[derive(Clone, Copy, Default)]
struct Fields {
    name: Option<u32>,
    icon: Option<u32>,
    icon_state: Option<u32>,
    dir: Option<u32>,
    layer: Option<u32>,
    verbs: Option<u32>,
}

struct Builder<'a, 'b> {
    vm: &'a Vm<'b>,
    resources: &'a [ResourceFile],
    fields: Fields,
    next_appid: u32,
    used_reserved: Vec<u32>,
    by_object: HashMap<u32, u32>,
    by_key: HashMap<VisualKey, u32>,
    appearances: Vec<(u32, Vec<u8>)>,
    area_appids: Vec<u32>,
    by_area: HashMap<u32, u32>,
}

fn field_id(vm: &Vm<'_>, name: &str) -> Option<u32> {
    vm.strings.iter().position(|s| s == name).map(|i| i as u32)
}

/// Every interned id for a var name. DMBs can intern built-in names more than
/// once, so structural reads must consider all of them.
fn field_ids(vm: &Vm<'_>, name: &str) -> Vec<u32> {
    let mut ids: Vec<u32> = vm.strings.iter().enumerate()
        .filter(|(_, text)| text.as_str() == name)
        .map(|(i, _)| i as u32)
        .collect();
    let base = vm.strings.len() as u32;
    ids.extend(vm.dyn_strings.borrow().iter().enumerate()
        .filter(|(_, text)| text.as_str() == name)
        .map(|(i, _)| base + i as u32));
    ids
}

fn non_null(value: Val) -> Option<Val> {
    (value.tag != 0).then_some(value)
}

/// Own field or inherited class default, across every interned id for the name.
/// A null own field is ignored so a failed runtime proc cannot hide a DMB
/// default from the wire snapshot.
fn field_any(vm: &Vm<'_>, id: u32, name: &str) -> Option<Val> {
    let ids = field_ids(vm, name);
    let class_id = {
        let objects = vm.objects.borrow();
        objects.get(id as usize)?.class_id
    };
    if let Some(value) = ids.iter()
        .find_map(|&field| vm.objects.borrow().get(id as usize)
            .and_then(|slot| slot.fields.get(&field).copied())
            .and_then(non_null)) {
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
    vm.class_defaults
        .get(slot.class_id as usize)?
        .iter()
        .find(|(key, _)| *key == field)
        .map(|(_, value)| *value)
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

fn number_any(vm: &Vm<'_>, id: u32, name: &str) -> Option<f32> {
    field_any(vm, id, name)
        .filter(|v| v.tag == 0x2a)
        .map(|v| v.as_f32())
        .filter(|v| v.is_finite())
}

fn text_any(vm: &Vm<'_>, id: u32, name: &str) -> String {
    text_of(vm, field_any(vm, id, name))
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

fn role_for(kind: u8, dir: u8) -> VisualRole {
    match kind {
        0x0b => VisualRole::Area,
        0x0a => VisualRole::Floor,
        0x09 => VisualRole::Obstacle,
        0x08 => VisualRole::Player(dir),
        _ => VisualRole::Other,
    }
}

impl<'a, 'b> Builder<'a, 'b> {
    fn icon_ordinal(&self, value: Option<Val>) -> u32 {
        let Some(value) = value else { return 0xffff };
        if !matches!(value.tag, 0x0c | 0x27) {
            return 0xffff;
        }
        let crc = if value.data & 0x8000_0000 != 0 {
            // Runtime-generated icons live in the icon store's dynamic table.
            // Their CRC is the identity used by the desktop resource list.
            let Some(data) = self.vm.icon_store.resource(value.data) else {
                return 0xffff;
            };
            res_id(data.as_ref())
        } else {
            let Some(key) = self.vm.icon_store.resources().ok().and_then(|r| r.cache_key(value.data)) else {
                return 0xffff;
            };
            key.0
        };
        self.resources
            .iter()
            .position(|r| r.id == crc)
            .map(|i| i as u32)
            .unwrap_or(0xffff)
    }

    fn alloc_appid(&mut self) -> u32 {
        while is_reserved_appid(self.next_appid) {
            self.next_appid += 1;
        }
        let appid = self.next_appid;
        self.next_appid += 1;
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
        role: VisualRole,
        verbs: &[u16],
    ) -> u32 {
        let short = short_label(&icon_state, &name);
        let key = VisualKey {
            kind,
            name: name.clone(),
            icon,
            icon_state: icon_state.clone(),
            dir,
            layer_bits: layer.to_bits(),
        };
        if let Some(&appid) = self.by_key.get(&key) {
            return appid;
        }
        let appid = match reserved_appid(role) {
            Some(reserved) if !self.used_reserved.contains(&reserved) => {
                self.used_reserved.push(reserved);
                reserved
            }
            _ => self.alloc_appid(),
        };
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
        self.appearances.push((appid, body));
        self.by_key.insert(key, appid);
        appid
    }

    /// Build the appearance for one live `/client/screen` object. Its appid is
    /// allocated from a 16-bit range above the map icons and cached per object,
    /// so it is stable across refreshes without overflowing DreamSeeker's
    /// icon table.
    fn register_hud(&mut self, object_id: u32) -> Option<(u32, u8, u32)> {
        let class_id = {
            let objects = self.vm.objects.borrow();
            objects.get(object_id as usize)?.class_id
        };
        let tag = self.vm.class_tags_rc.get(class_id as usize).copied().unwrap_or(0x20);
        let kind = visual_kind(self.vm, class_id, tag);

        let appid = if let Some(&appid) = self.by_object.get(&object_id) {
            appid
        } else {
            let appid = self.alloc_appid();
            if appid > u16::MAX as u32 {
                return None;
            }
            self.by_object.insert(object_id, appid);
            appid
        };
        let mut name = text_any(self.vm, object_id, "name");
        if name.is_empty() {
            name = self.vm.class_paths.get(class_id as usize)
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
        let class_flags = self.vm.class_flags_rc.get(class_id as usize).copied().unwrap_or(0);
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
        let screen_loc = text_any(self.vm, object_id, "screen_loc");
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
        let body = appearance(&AppearanceParams {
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
        })?;
        if !self.appearances.iter().any(|(id, _)| *id == appid) {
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
        let mut name = text_of(self.vm, field_of(self.vm, id, self.fields.name));
        if name.is_empty() {
            name = self.vm.class_paths.get(slot.class_id as usize)
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or("object")
                .to_string();
        }
        let icon = self.icon_ordinal(field_of(self.vm, id, self.fields.icon));
        let icon_state = text_of(self.vm, field_of(self.vm, id, self.fields.icon_state));
        let dir = num_of(field_of(self.vm, id, self.fields.dir), 2.0) as u8;
        let layer = num_of(field_of(self.vm, id, self.fields.layer), default_layer(kind));
        let verbs = verb_ids(self.vm, field_of(self.vm, id, self.fields.verbs));
        drop(objects);
        let role = role_for(kind, dir);
        let appid = self.register_visual(kind, name, icon, icon_state, dir, layer, role, &verbs);
        self.by_object.insert(id, appid);
        appid
    }

    fn area_appid(&mut self, id: u32) -> u32 {
        // Object id 0 is a valid mapped area. Only the explicit sentinel means
        // "no area".
        if id == u32::MAX {
            return 0xffff;
        }
        if let Some(&appid) = self.by_area.get(&id) {
            return appid;
        }
        let appid = self.appid_for(id);
        self.by_area.insert(id, appid);
        if !self.area_appids.contains(&appid) {
            self.area_appids.push(appid);
        }
        appid
    }
}

fn grid_index(x: usize, y: usize, z: usize, width: usize, height: usize) -> usize {
    (z * height + y) * width + x
}

/// Read the current VM state into a wire-serializable snapshot.
pub fn from_vm(vm: &Vm<'_>, resources: &[ResourceFile]) -> WireWorld {
    let fields = Fields {
        name: field_id(vm, "name"),
        icon: field_id(vm, "icon"),
        icon_state: field_id(vm, "icon_state"),
        dir: field_id(vm, "dir"),
        layer: field_id(vm, "layer"),
        verbs: field_id(vm, "verbs"),
    };
    let mut builder = Builder {
        vm,
        resources,
        fields,
        next_appid: 5,
        used_reserved: Vec::new(),
        by_object: HashMap::new(),
        by_key: HashMap::new(),
        appearances: Vec::new(),
        area_appids: Vec::new(),
        by_area: HashMap::new(),
    };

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
    let client_view = vm.view_size.0.max(1).min(0x7fff) as u16;
    let view_w = client_view.saturating_add(2);
    let view_h = client_view.saturating_add(2);
    let win_w = client_view.saturating_add(10);
    let win_h = client_view.saturating_add(10);
    let grid = vm.world.grid.borrow();
    let mut turfs = grid.turfs.clone();
    drop(grid);
    if turfs.len() < width as usize * height as usize {
        turfs.resize(width as usize * height as usize, vm.world.default_turf);
    }

    let mut turf_appids = Vec::with_capacity(turfs.len());
    for (index, &id) in turfs.iter().enumerate() {
        if id == 0 || id == u32::MAX {
            turf_appids.push(0xffff);
            continue;
        }
        let appid = builder.appid_for(id);
        let loc = field_of(vm, id, Some(vm.loc_id_spatial)).filter(|v| v.tag == 0x29);
        if let Some(loc) = loc {
            builder.area_appid(loc.data);
        }
        turf_appids.push(appid);
    }

    // Movables live in turf contents. Only the first z plane is sent to the
    // desktop client; deeper levels become relevant when the player changes z.
    let mut objects = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut player = None;
    for z in 0..depth.min(1) {
        for y in 0..height {
            for x in 0..width {
                let index = grid_index(x as usize, y as usize, z as usize, width as usize, height as usize);
                let Some(&turf) = turfs.get(index) else { continue };
                let members = vm.contents.borrow().get(turf).to_vec();
                for id in members {
                    if id == 0 || id == u32::MAX || !seen.insert(id) {
                        continue;
                    }
                    let objects_ref = vm.objects.borrow();
                    let Some(slot) = objects_ref.get(id as usize) else { continue };
                    let class_id = slot.class_id as usize;
                    let tag = vm.class_tags_rc.get(class_id).copied().unwrap_or(0x20);
                    let kind = visual_kind(vm, slot.class_id, tag);
                    let is_player = kind == 0x08
                        && vm.class_paths.get(class_id).is_some_and(|p| p.contains("player"));
                    drop(objects_ref);
                    if kind != 0x08 && kind != 0x09 {
                        continue;
                    }
                    let appid = builder.appid_for(id);
                    let dir = num_of(field_of(vm, id, builder.fields.dir), 2.0) as u8;
                    let item = WireObject {
                        object_id: id,
                        appid,
                        x: x as u16,
                        y: y as u16,
                        z: z as u16,
                        dir,
                        kind,
                    };
                    if kind == 0x08 && (player.is_none() || is_player) {
                        player = Some(item.clone());
                    }
                    if !is_player {
                        objects.push(item);
                    }
                }
            }
        }
    }

    let mut player = player.unwrap_or_else(|| WireObject {
        object_id: 0,
        appid: 0,
        x: (width / 2).saturating_sub(1),
        y: (height / 2).saturating_sub(1),
        z: 0,
        dir: DIR_SOUTH,
        kind: 0x08,
    });

    // Stock DS re-sends the player's appearance whenever it turns, so prepare
    // all four directional variants from the same VM-derived visual fields.
    let fields_copy = builder.fields;
    let mut player_name = if player.object_id != 0 {
        text_of(vm, field_of(vm, player.object_id, fields_copy.name))
    } else {
        String::new()
    };
    if player_name.is_empty() {
        player_name = "player".to_string();
    }
    let player_icon = if player.object_id != 0 {
        builder.icon_ordinal(field_of(vm, player.object_id, fields_copy.icon))
    } else {
        0xffff
    };
    let player_state = if player.object_id != 0 {
        text_of(vm, field_of(vm, player.object_id, fields_copy.icon_state))
    } else {
        String::new()
    };
    let player_layer = if player.object_id != 0 {
        num_of(field_of(vm, player.object_id, fields_copy.layer), 4.0)
    } else {
        4.0
    };
    let player_verbs = if player.object_id != 0 {
        verb_ids(vm, field_of(vm, player.object_id, fields_copy.verbs))
    } else {
        Vec::new()
    };
    let mut player_apps = HashMap::new();
    for dir in [DIR_NORTH, DIR_SOUTH, DIR_EAST, DIR_WEST] {
        let appid = builder.register_visual(
            0x08,
            player_name.clone(),
            player_icon,
            player_state.clone(),
            dir,
            player_layer,
            VisualRole::Player(dir),
            &player_verbs,
        );
        player_apps.insert(dir, appid);
    }
    player.appid = *player_apps.get(&player.dir).unwrap_or(&player.appid);

    let client_verbs = verbs_for_class(vm, "/client");
    let client_appid = builder.register_visual(
        0x20,
        "client".to_string(),
        0xffff,
        String::new(),
        DIR_SOUTH,
        0.0,
        VisualRole::Client,
        &client_verbs,
    );

    let mut appearances = builder.appearances;
    appearances.sort_by_key(|(id, _)| *id);

    WireWorld {
        width,
        height,
        depth,
        win_w,
        win_h,
        view_w,
        view_h,
        turf_appids,
        area_appids: builder.area_appids,
        objects,
        player,
        player_apps,
        client_appid,
        appearances,
    }
}

/// Read one client's live `screen` list into generated HUD frames.
pub fn hud_from_vm(vm: &Vm<'_>, resources: &[ResourceFile], client_id: u32) -> WireHud {
    let mut builder = Builder {
        vm,
        resources,
        fields: Fields::default(),
        next_appid: HUD_APPID_BASE,
        used_reserved: Vec::new(),
        by_object: HashMap::new(),
        by_key: HashMap::new(),
        appearances: Vec::new(),
        area_appids: Vec::new(),
        by_area: HashMap::new(),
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
        if let Some((appid, kind, icon)) = builder.register_hud(item.data) {
            placements.push(WireHudPlacement { ref_id: item.data, ver: 3, appid, kind, icon });
        }
    }
    builder.appearances.sort_by_key(|(id, _)| *id);
    WireHud { appearances: builder.appearances, placements }
}

fn encode_rle(w: &mut Writer, ids: &[u32]) {
    let mut last = 0xffffu32;
    let mut i = 0usize;
    while i < ids.len() {
        let value = ids[i];
        let mut run = 1usize;
        while i + run < ids.len() && ids[i + run] == value {
            run += 1;
        }
        let mut remaining = run;
        // Stock RLE omits the explicit value when it equals the decoder's
        // initial 0xffff, which is what the all-overlay 0x0020 run uses. The
        // implicit first cell still counts towards this run.
        if last != value {
            w.u32le(value);
        }
        remaining -= 1;
        while remaining > 0 {
            let n = remaining.min(256);
            w.u32le(0xffff_ffff).u8((n - 1) as u8);
            remaining -= n;
        }
        last = value;
        i += run;
    }
}

impl WireWorld {
    /// 0x003e map/view bounds. `second` is the post-refresh expansion stock DD
    /// sends after the client has loaded its resources.
    pub fn bounds_body(&self, second: bool) -> Vec<u8> {
        let marker = if second { 2 } else { 1 };
        let extra = if second { 2u16 } else { 0u16 };
        let client_view = self.view_w.saturating_sub(2);
        let mut w = Writer::with_capacity(24);
        w.u16le(self.width)
            .u16le(self.height)
            .u16le(self.win_w.saturating_add(extra))
            .u16le(self.win_h.saturating_add(extra))
            .u16le(self.view_w.saturating_add(extra))
            .u16le(self.view_h.saturating_add(extra))
            .u16le(client_view)
            .u16le(client_view)
            .u16le(marker)
            .u16le(marker)
            .u16le(marker)
            .u16le(marker);
        w.into_vec()
    }

    /// Side of the square map cache Stock DD sends in `0x0061`/`0x0020`.
    /// The first `0x003e` advertises `view + 8`; the expanded one after the
    /// resource refresh adds two more tiles. The cache always uses the
    /// expanded size, even though both bounds frames are sent to the client.
    fn map_span(&self) -> u16 {
        self.view_w.saturating_add(10)
    }

    fn footprint(&self, origin_x: u16, origin_y: u16) -> Vec<(u16, u16)> {
        let span = self.map_span();
        let mut cells = Vec::with_capacity(span as usize * span as usize);
        for y in 0..span {
            for x in 0..span {
                let wx = origin_x as i32 + x as i32;
                let wy = origin_y as i32 + y as i32;
                if wx >= 0 && wy >= 0 && wx < self.width as i32 && wy < self.height as i32 {
                    cells.push((wx as u16, wy as u16));
                }
            }
        }
        cells
    }

    /// Top-left of the square map cache. Stock DD leaves `view` tiles between
    /// the cache top and the player, then clamps the cache to the world edges.
    fn origin(&self, x: u16, y: u16) -> (u16, u16) {
        let span = self.map_span();
        let max_x = self.width.saturating_sub(span);
        let max_y = self.height.saturating_sub(span);
        (
            x.saturating_sub(self.view_w).min(max_x),
            y.saturating_sub(self.view_w).min(max_y),
        )
    }

    fn turf_appid(&self, x: u16, y: u16, z: u16) -> u32 {
        if z != 0 || x >= self.width || y >= self.height {
            return 0xffff;
        }
        let index = grid_index(x as usize, y as usize, 0, self.width as usize, self.height as usize);
        self.turf_appids.get(index).copied().unwrap_or(0xffff)
    }

    /// 0x0061: y-outer/x-inner RLE of turf appearance ids.
    pub fn map_grid_body(&self, x: u16, y: u16) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y);
        let cells = self.footprint(ox, oy);
        let mut w = Writer::with_capacity(cells.len() * 5 + 8);
        w.u16le(ox).u16le(oy).u16le(0);
        let ids: Vec<u32> = cells.iter().map(|&(cx, cy)| self.turf_appid(cx, cy, 0)).collect();
        encode_rle(&mut w, &ids);
        w.into_vec()
    }

    /// 0x0020: terrain overlay indices plus area appearance bindings.
    pub fn turf_grid_body(&self, x: u16, y: u16) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y);
        let cells = self.footprint(ox, oy);
        let mut w = Writer::with_capacity(cells.len() * 5 + 16);
        w.u16le(ox).u16le(oy);
        // Unlike 0x0061, 0x0020 has no extra layer/z field: the RLE decoder's
        // implicit initial 0xffffffff is the overlay value, so an all-overlay
        // run emits only the repeat marker and count.
        encode_rle(&mut w, &vec![0xffff; cells.len()]);
        w.u16le(self.area_appids.len().min(0xffff) as u16);
        for (index, &appid) in self.area_appids.iter().enumerate() {
            w.u32le(index as u32).u32le(appid);
        }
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

    /// Highest appearance id currently in use, for allocating dynamic updates.
    pub fn next_appid(&self) -> u32 {
        self.appearances.iter().map(|(id, _)| *id).max().unwrap_or(4) + 1
    }

    pub fn player_appid(&self, dir: u8) -> u32 {
        self.player_apps.get(&dir).copied().unwrap_or(self.player.appid)
    }

    /// Half-extent of the client view after it has been clamped to a map that
    /// is smaller than the view. These are the values stock DD puts in the
    /// first eight bytes of the initial `0x0007` frame.
    fn half_view(&self) -> (u16, u16) {
        let half = self.view_w.saturating_sub(2) / 2;
        (half.min(self.width / 2), half.min(self.height / 2))
    }

    /// 0x0007: full world state for initial login, or the compact stock shape
    /// for a movement update.
    pub fn worldstate_body(&self, x: u16, y: u16, dir: u8, initial: bool) -> Vec<u8> {
        let template = if initial {
            world::WORLDSTATE_INIT
        } else {
            match dir {
                DIR_NORTH => world::WORLDSTATE_NORTH,
                DIR_EAST => world::WORLDSTATE_EAST,
                DIR_WEST => world::WORLDSTATE_WEST,
                _ => world::WORLDSTATE_SOUTH,
            }
        };
        let mut body = template.to_vec();
        let put_u16 = |body: &mut Vec<u8>, at: usize, value: u16| {
            if body.len() >= at + 2 {
                body[at..at + 2].copy_from_slice(&value.to_le_bytes());
            }
        };
        let put_u32 = |body: &mut Vec<u8>, at: usize, value: u32| {
            if body.len() >= at + 4 {
                body[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        };
        if initial {
            let (half_x, half_y) = self.half_view();
            put_u16(&mut body, 1, x);
            put_u16(&mut body, 3, half_x);
            put_u16(&mut body, 5, y);
            put_u16(&mut body, 7, half_y);
            put_u16(&mut body, 27, x);
            put_u16(&mut body, 29, y);
            put_u16(&mut body, 72, x);
            put_u16(&mut body, 74, y);
        } else {
            let appid = self.player_appid(dir);
            let flags32 = 0x86u32 | ((dir as u32) << 8);
            if let Some(b) = body.get_mut(1) {
                *b = x as u8;
            }
            put_u16(&mut body, 23, x);
            put_u16(&mut body, 25, y);
            put_u32(&mut body, 7, flags32);
            put_u16(&mut body, 35, x);
            put_u16(&mut body, 37, y);
            if let Some(b) = body.get_mut(59) {
                *b = dir;
            }
            put_u32(&mut body, 64, appid);
        }
        body
    }

    /// 0x0008: nearby movable object update. Record ids stay zero, as in the
    /// stock capture; key 1 selects the position/appearance update slot.
    pub fn inview_body(&self, x: u16, y: u16) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y);
        let mut items: Vec<&WireObject> = self.objects.iter()
            .filter(|o| {
                let dx = o.x as i32 - ox as i32;
                let dy = o.y as i32 - oy as i32;
                dx >= 0 && dy >= 0 && dx < self.win_w as i32 && dy < self.win_h as i32 && o.z == 0
            })
            .take(64)
            .collect();
        if items.is_empty() {
            // Keep a syntactically valid empty update instead of sending nothing.
            let mut w = Writer::new();
            w.u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0);
            return w.into_vec();
        }
        let mut w = Writer::new();
        w.u8(1); // flags
        w.u8(0); // new
        w.u8(items.len() as u8);
        for o in &items {
            w.u32le(0).u16le(1).u16le(o.x).u16le(o.y).u16le(o.z);
        }
        w.u8(items.len() as u8);
        for o in &items {
            w.u32le(0).u16le(1).u32le(0xffff);
        }
        w.u8(items.len() as u8);
        for o in &items {
            w.u32le(0).u16le(1).u8(o.dir);
        }
        w.u8(items.len() as u8);
        for o in &items {
            w.u32le(0).u16le(1).u32le(o.appid);
        }
        w.u8(items.len() as u8);
        for _ in &items {
            w.u32le(0).u16le(1).u16le(0).u16le(0).u16le(0).u16le(0);
        }
        w.u8(0).u8(0).u8(0).u8(0).u8(0);
        w.into_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, appid: 7, x: 4, y: 5, z: 0, dir: 2, kind: 8 },
            player_apps: HashMap::from([(DIR_SOUTH, 7)]),
            client_appid: 4,
            appearances: Vec::new(),
        };
        assert_eq!(world.origin(4, 5), (0, 0));
        assert_eq!(world.footprint(0, 0).len(), 144);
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
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, appid: 8, x: 7, y: 22, z: 0, dir: 2, kind: 8 },
            player_apps: HashMap::from([(DIR_SOUTH, 8)]),
            client_appid: 4,
            appearances: Vec::new(),
        };
        assert_eq!(world.map_span(), 27);
        assert_eq!(world.origin(7, 22), (0, 5));
        assert_eq!(world.footprint(0, 5).len(), 25 * 27);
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
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, appid: 7, x: 4, y: 5, z: 0, dir: 2, kind: 8 },
            player_apps: HashMap::from([(DIR_SOUTH, 7)]),
            client_appid: 4,
            appearances: Vec::new(),
        };
        assert_eq!(world.bounds_body(false), world::INIT_BOUNDS_1);
        assert_eq!(world.bounds_body(true), world::INIT_BOUNDS_2);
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
            turf_appids: vec![2; 144],
            area_appids: vec![1],
            objects: vec![WireObject {
                object_id: 1,
                appid: 3,
                x: 8,
                y: 5,
                z: 0,
                dir: DIR_SOUTH,
                kind: 0x09,
            }],
            player: WireObject { object_id: 0, appid: 8, x: 4, y: 5, z: 0, dir: DIR_SOUTH, kind: 0x08 },
            player_apps: HashMap::from([(DIR_SOUTH, 8)]),
            client_appid: 4,
            appearances: Vec::new(),
        }
    }

    #[test]
    fn generated_world_bodies_match_stock_capture() {
        let world = capture_world();
        assert_eq!(world.map_grid_body(4, 5), world::MAP_GRID);
        assert_eq!(world.turf_grid_body(4, 5), world::TURF_GRID);
        assert_eq!(world.inview_body(4, 5), world::INVIEW_OBSTACLE);
    }
}
