//! VM-derived desktop wire snapshot.
//!
//! This module reads the modular VM's map, objects and atom variables and
//! turns them into the plaintext s2c bodies stock DreamSeeker expects. The
//! captured minimal-world bodies in `world.rs` are kept only as appearance
//! templates and as regression fixtures; no world content is replayed here.

use std::collections::HashMap;

use super::appearance::{
    appearance, short_label, AppearanceParams, KindDefaults, AREA_DEFAULTS, CLIENT_DEFAULTS,
    FLOOR_DEFAULTS, MOB_DEFAULTS, MOB_MOVING_FLAGS, OBSTACLE_DEFAULTS,
};
use super::bytes::Writer;
use super::resource::res_id;
use super::server::ResourceFile;
use super::world;
use crate::runtime::{Val, Vm};

pub const DIR_NORTH: u8 = 1;
pub const DIR_SOUTH: u8 = 2;
pub const DIR_EAST: u8 = 4;
pub const DIR_WEST: u8 = 8;

/// Mob records in `0x0007`/`0x0009`/`0x000a` carry this bit; objs do not.
pub const MOB_REGISTRY: u32 = 0x8000_0000;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct VisualKey {
    kind: u8,
    name: String,
    icon: u32,
    icon_state: String,
    dir: u8,
    layer_bits: u32,
    /// Verb proc ids are part of the 0x0026 body, so they must distinguish
    /// otherwise-identical appearances.
    verbs: Vec<u16>,
    /// The base player record and its directional frames differ only in this
    /// flag word, so it must be part of the identity too.
    flags: u32,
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

#[derive(Clone, Debug)]
pub struct WireObject {
    pub object_id: u32,
    /// Record generation within the update (`InViewRec.key`). `0x0008`'s first
    /// array carries only records newly entering the client's view; the
    /// remaining arrays name the same ids from that first array.
    pub reference: u32,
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
    /// VM turf object id per z-major grid cell; `0`/`u32::MAX` means no turf.
    pub turf_ids: Vec<u32>,
    /// Appearance id per z-major grid cell; `0xffff` means no turf.
    pub turf_appids: Vec<u32>,
    /// Area index per z-major grid cell, indexing `area_appids`; `0xffff` means
    /// no area. `0x0020` carries these indices, not appearance ids.
    pub turf_area_index: Vec<u32>,
    pub area_appids: Vec<u32>,
    pub objects: Vec<WireObject>,
    pub player: WireObject,
    /// The player's base appearance, used by the initial `0x0007`.
    pub base_appid: u32,
    /// Player appearance id for each of the four BYOND directions.
    pub player_apps: HashMap<u8, u32>,
    pub client_appid: u32,
    pub appearances: Vec<(u32, Vec<u8>)>,
    /// View mode byte in the eye block. Stock sends 3 for TG and 48 for the
    /// minimal probe world, so it is world data rather than a constant.
    pub view_mode: u8,
    /// The eye's `glide_size` (TG: 8.0, minimal world: 0.0).
    pub glide_size: f32,
    /// `client.sight`, as `0x0007` reports it. This is a real DM var: the
    /// minimal-world probe world never sets it (the capture carries 0), while
    /// stock TG sends 0x3c. Reading it from the mob keeps both correct instead
    /// of hardcoding either byte.
    pub sight: u8,
    /// The player's `appearance_flags` for the initial frame (the base record).
    ///
    /// The stock TG capture sends `0x60304880` here and the same word as the
    /// player's `0x0026` `appearance_flags`, while the minimal world sends
    /// `0x86` for both — the eye block reports the eye atom's appearance flags,
    /// so it is one value, not a separate constant.
    pub eye_flags: u32,
    /// The same word for movement frames: the atom's flags plus the
    /// directional `0x200` bit (minimal world: 0x286, TG: 0x60304a80).
    pub moving_flags: u32,
    /// The mob's `see_in_dark`, which is the vision block's first payload byte
    /// (minimal world: the DM default 2; stock TG: 0x40).
    pub see_in_dark: u8,
}

#[derive(Clone, Copy, Default)]
struct Fields {
    name: Option<u32>,
    icon: Option<u32>,
    icon_state: Option<u32>,
    dir: Option<u32>,
    layer: Option<u32>,
    verbs: Option<u32>,
    /// The atom's own `appearance_flags`. Stock DD sends this verbatim in
    /// `0x0026`, so an atom whose DM code sets it (TG's player mob carries
    /// `PIXEL_SCALE|LONG_GLIDE|...` = 0x60304880) must not get a per-kind
    /// default instead.
    appearance_flags: Option<u32>,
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

fn num_of(value: Option<Val>, default: f32) -> f32 {    value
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

/// The per-kind appearance defaults stock DD uses. A mob frame other than the
/// initial south-facing record carries the extra `0x200` flag.
fn kind_defaults(kind: u8, dir: u8) -> KindDefaults {
    match kind {
        0x0b => AREA_DEFAULTS,
        0x0a => FLOOR_DEFAULTS,
        0x09 => OBSTACLE_DEFAULTS,
        0x08 => {
            let mut defaults = MOB_DEFAULTS;
            if dir != DIR_SOUTH {
                defaults.flags = MOB_MOVING_FLAGS;
            }
            defaults
        }
        0x20 => CLIENT_DEFAULTS,
        _ => OBSTACLE_DEFAULTS,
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
        flags: Option<u32>,
    ) -> u32 {
        let short = short_label(&icon_state, &name);
        let defaults = kind_defaults(kind, dir);
        let flags = flags.unwrap_or(defaults.flags);
        let key = VisualKey {
            kind,
            name: name.clone(),
            icon,
            icon_state: icon_state.clone(),
            dir,
            layer_bits: layer.to_bits(),
            verbs: verbs.to_vec(),
            flags,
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
        let mut params = AppearanceParams::new(appid, &name, &icon_state, dir, layer);
        params.icon = icon;
        params.short = &short;
        params.verbs = verbs;
        params.flags = flags;
        params.vars_mask = defaults.vars_mask;
        params.vars = defaults.vars;
        let body = appearance(&params);
        self.appearances.push((appid, body));
        self.by_key.insert(key, appid);
        appid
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
        // A DM-set `appearance_flags` wins over the per-kind default; an atom
        // that never sets it keeps the kind's stock value.
        let atom_flags = field_of(self.vm, id, self.fields.appearance_flags)
            .filter(|v| v.tag == 0x2a)
            .map(|v| v.as_f32())
            .filter(|v| v.is_finite() && *v != 0.0)
            .map(|v| v as u32);
        drop(objects);
        let role = role_for(kind, dir);
        let appid = self.register_visual(kind, name, icon, icon_state, dir, layer, role, &verbs, atom_flags);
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

/// The type path a `0x24` built-in type id names.
///
/// `dm.exe` emits these as a small integer instead of a string: a savefile is
/// id 0 (verified by disassembling `new /savefile()`). The others are compiled
/// as real DMB classes, so only ids seen in practice are mapped; an unknown id
/// reports as `builtin#<id>` rather than guessing a path.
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
        appearance_flags: field_id(vm, "appearance_flags"),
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
    let mut turf_area_index = Vec::with_capacity(turfs.len());
    for &id in turfs.iter() {
        if id == 0 || id == u32::MAX {
            turf_appids.push(0xffff);
            turf_area_index.push(0xffff);
            continue;
        }
        let appid = builder.appid_for(id);
        let loc = field_of(vm, id, Some(vm.loc_id_spatial)).filter(|v| v.tag == 0x29);
        if let Some(loc) = loc {
            let area_appid = builder.area_appid(loc.data);
            // The cell table stores area *indices* into the bind list, not
            // appearance ids; find (or append) this area's slot.
            let index = builder
                .area_appids
                .iter()
                .position(|&a| a == area_appid)
                .unwrap_or_else(|| {
                    let index = builder.area_appids.len();
                    builder.area_appids.push(area_appid);
                    index
                });
            turf_area_index.push(index as u32);
        } else {
            turf_area_index.push(0xffff);
        }
        turf_appids.push(appid);
    }

    // Movables live in turf contents. Collect every z plane: the per-client
    // view filters to its own z, so a player who changes z does not need a new
    // boot snapshot.
    let mut objects = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut player = None;
    for z in 0..depth {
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
                        reference: 0,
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
        reference: 0,
        appid: 0,
        x: (width / 2).saturating_sub(1),
        y: (height / 2).saturating_sub(1),
        z: 0,
        dir: DIR_SOUTH,
        kind: 0x08,
    });
    // Allocate stable per-table record ids. The single-object stock capture has
    // its only obj at id 0, and ids are per table (mobs and objs are numbered
    // independently), so a contiguous run from 0 reproduces it exactly.
    player.reference = 0;
    let mut next_obj = 0u32;
    let mut next_mob = 0u32;
    for object in &mut objects {
        if object.kind == 0x08 {
            object.reference = next_mob;
            next_mob = next_mob.saturating_add(1);
        } else {
            object.reference = next_obj;
            next_obj = next_obj.saturating_add(1);
        }
    }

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
    // A DM-set `appearance_flags` (TG's player mob: PIXEL_SCALE|LONG_GLIDE|...)
    // replaces the per-kind default for every directional record too.
    let player_atom_flags = if player.object_id != 0 {
        field_of(vm, player.object_id, fields_copy.appearance_flags)
            .filter(|v| v.tag == 0x2a)
            .map(|v| v.as_f32())
            .filter(|v| v.is_finite() && *v != 0.0)
            .map(|v| v as u32)
    } else {
        None
    };
    // Movement frames carry the directional `0x200` bit on top of the atom's
    // own flags; the initial base record does not.
    let moving_flags = player_atom_flags.map_or(MOB_MOVING_FLAGS, |f| f | 0x200);
    let base_flags = player_atom_flags.unwrap_or(MOB_DEFAULTS.flags);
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
            Some(moving_flags),
        );
        player_apps.insert(dir, appid);
    }
    // The initial world state names a separate base record (flags 0x86) rather
    // than a directional one; stock DD sends the directional frames from the
    // first movement onward.
    let base_visual = builder.register_visual(
        0x08,
        player_name.clone(),
        player_icon,
        player_state.clone(),
        player.dir,
        player_layer,
        VisualRole::Player(player.dir),
        &player_verbs,
        Some(base_flags),
    );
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
        None,
    );

    let mut appearances = builder.appearances;
    appearances.sort_by_key(|(id, _)| *id);

    // The eye block's world-dependent bytes. `view_mode` is `world.map_format`
    // and `sight`/`glide_size` are mob vars, so both captures come out right
    // instead of pinning one world's constants.
    let view_mode = world_num(vm, "map_format", 0x30f32 as f32) as u8;
    let sight = if player.object_id != 0 {
        num_of(field_of(vm, player.object_id, field_id(vm, "sight")), 0.0) as u8
    } else {
        0
    };
    let glide_size = if player.object_id != 0 {
        num_of(field_of(vm, player.object_id, field_id(vm, "glide_size")), 0.0)
    } else {
        0.0
    };
    // The eye block repeats the player's appearance flags. Stock TG sends the
    // same word its player `0x0026` carries (0x60304880); the minimal world
    // sends the mob default (0x86).
    let eye_flags = base_flags;
    let moving_flags = moving_flags;
    let see_in_dark = if player.object_id != 0 {
        num_of(field_of(vm, player.object_id, field_id(vm, "see_in_dark")), 2.0) as u8
    } else {
        2
    };

    WireWorld {
        width,
        height,
        depth,
        win_w,
        win_h,
        view_w,
        view_h,
        turf_ids: turfs,
        turf_appids,
        turf_area_index,
        area_appids: builder.area_appids,
        objects,
        player,
        base_appid: base_visual,
        player_apps,
        client_appid,
        appearances,
        view_mode,
        glide_size,
        sight,
        eye_flags,
        moving_flags,
        see_in_dark,
    }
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

    /// Top-left of the square map cache: the cache is centred on the eye, so
    /// the eye sits at `(span - 1) / 2` inside it, then the whole cache is
    /// clamped to the world edges.
    ///
    /// The stock TG login capture pins this down: a 255x255 lobby with the eye
    /// at wire x 238 sends origin 225, and `238 - (27 - 1) / 2 == 225`.
    fn origin(&self, x: u16, y: u16) -> (u16, u16) {
        let span = self.map_span();
        let half = (span - 1) / 2;
        let max_x = self.width.saturating_sub(span);
        let max_y = self.height.saturating_sub(span);
        (
            x.saturating_sub(half).min(max_x),
            y.saturating_sub(half).min(max_y),
        )
    }

    fn turf_appid(&self, x: u16, y: u16, z: u16) -> u32 {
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
        self.turf_appids.get(index).copied().unwrap_or(0xffff)
    }

    /// Live objects in the same z plane and visible window, without the old
    /// hard 64-object ceiling. `0x0008` encodes at most 255 records per section,
    /// so `inview_body` chunks this list rather than discarding the rest.
    ///
    /// The footprint is the full map-cache span (`win` tiles), the same grid
    /// `0x0061` refreshes: anything inside it is what the client can draw.
    fn visible_objects(&self, x: u16, y: u16, z: u16) -> Vec<&WireObject> {
        let (ox, oy) = self.origin(x, y);
        self.objects.iter()
            .filter(|o| {
                let dx = o.x as i32 - ox as i32;
                let dy = o.y as i32 - oy as i32;
                dx >= 0 && dy >= 0 && dx < self.win_w as i32 && dy < self.win_h as i32 && o.z == z
            })
            .collect()
    }

    /// The record id of every object the client would hold at `(x, y, z)`.
    pub fn visible_ids(&self, x: u16, y: u16, z: u16) -> Vec<u32> {
        self.visible_objects(x, y, z)
            .iter()
            .map(|o| self.record_id(o))
            .collect()
    }

    /// The `0x0008` queued to take an object out of the client's view.
    ///
    /// There is no separate "remove" opcode for this. A `pos` record whose
    /// coordinates are the `(0xffff, 0xffff)` OffView sentinel retracts the
    /// atom's position, which is exactly what stock DD sends when an atom
    /// leaves the view; the record (and its appearance) survives, so a later
    /// in-view `pos` is a plain move rather than a re-create. `0x000a` is the
    /// unrelated `usr.contents` delta, and `0x006e`/`0x006f` answer a resync
    /// poll, so neither is the right message for scrolling the viewport.
    ///
    /// The record is sent with `key` 1, matching everything else this encoder
    /// emits; `new` stays empty for the same reason as `inview_frames`.
    pub fn offview_body(&self, id: u32) -> Vec<u8> {
        let mut w = Writer::new();
        w.u8(1); // flags
        w.u8(0); // new
        w.u8(1);
        w.u32le(id).u16le(1).u16le(0xffff).u16le(0xffff).u16le(0);
        w.u8(0).u8(0).u8(0).u8(0).u8(0);
        w.into_vec()
    }

    /// 0x0061: y-outer/x-inner RLE of turf appearance ids for the player's z.
    pub fn map_grid_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y);
        let cells = self.footprint(ox, oy);
        let mut w = Writer::with_capacity(cells.len() * 5 + 8);
        w.u16le(ox).u16le(oy).u16le(z);
        let ids: Vec<u32> = cells.iter().map(|&(cx, cy)| self.turf_appid(cx, cy, z)).collect();
        encode_rle(&mut w, &ids);
        w.into_vec()
    }

    /// 0x0020: the per-cell area-index grid plus the index→appearance binds.
    /// The cell stream is the same wide RLE as `0x0061`, and each entry is an
    /// index into the bind table (not an appearance id).
    pub fn turf_grid_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        let (ox, oy) = self.origin(x, y);
        let cells = self.footprint(ox, oy);
        let mut w = Writer::with_capacity(cells.len() * 5 + 16);
        w.u16le(ox).u16le(oy);
        // Unlike 0x0061, 0x0020 has no z field: the cells belong to the z of the
        // refresh that armed this grid.
        let ids: Vec<u32> = cells.iter().map(|&(cx, cy)| self.area_index(cx, cy, z)).collect();
        encode_rle(&mut w, &ids);
        w.u16le(self.area_appids.len().min(0xffff) as u16);
        for (index, &appid) in self.area_appids.iter().enumerate() {
            w.u32le(index as u32).u32le(appid);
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
        let mut params = AppearanceParams::new(appid, "client", "", DIR_SOUTH, 0.0);
        params.short = "c";
        params.verbs = verbs;
        params.flags = CLIENT_DEFAULTS.flags;
        Some(appearance(&params))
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

    /// The eye's position as `0x0007` reports it.
    ///
    /// The two captures pin this down and disagree, in exactly one situation:
    ///
    /// * a map at least as large as the client view (TG's 255x255 lobby, eye at
    ///   tile 238) reports the eye at the *tile*: `(238, 238)`;
    /// * a map smaller than the view (the 12x12 minimal world, eye at tile 4)
    ///   cannot scroll, so the eye sits at the centre of the view: `(6, 6)`.
    ///
    /// So: centre when the world is too small to move the camera, the tile
    /// otherwise. One capture of a large world near its edge would confirm the
    /// clamped case; until then this is the rule that reproduces both.
    fn eye_position(&self, x: u16, y: u16) -> (u16, u16) {
        let (half_x, half_y) = self.half_view();
        let eye_x = if self.width < self.view_w { half_x } else { x };
        let eye_y = if self.height < self.view_h { half_y } else { y };
        (eye_x, eye_y)
    }


    /// 0x0007 world state. Written from typed fields (Fugue's grammar) rather
    /// than patched into a captured buffer.
    ///
    /// The initial frame carries the full eye/vision block; a movement frame
    /// carries only the changed axis plus the player's object record.
    pub fn worldstate_body(&self, x: u16, y: u16, z: u16, dir: u8, initial: bool) -> Vec<u8> {
        self.worldstate_body_at(x, y, z, dir, initial, self.eye_position(x, y))
    }

    /// The eye's tile inside the client view. Stock DD reports the centre of the
    /// 13-tile visible view as 6 on both axes, i.e. `(view - 1) / 2`; the window
    /// is two tiles larger than the view.
    fn eye_on_screen(&self, _x: u16, _y: u16) -> (u16, u16) {
        let view_x = self.view_w.saturating_sub(2);
        let view_y = self.view_h.saturating_sub(2);
        (view_x.saturating_sub(1) / 2, view_y.saturating_sub(1) / 2)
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
        // The initial frame carries the player's base appearance (7), while a
        // movement frame carries the directional one (6/8/9/10).
        let appid = if initial { self.base_appid } else { self.player_appid(dir) };
        let mut w = Writer::with_capacity(if initial { 128 } else { 77 });
        // Flag bits: 0x02 X axis, 0x04 Y axis, 0x06 eye block, 0x20 sight,
        // 0x40 DM value, 0x80 vision sub-block. The initial frame also carries
        // the 0x01/0x20/0x40/0x80 optional blocks the stock capture shows, plus
        // 0x08/0x10 (the view's origin tile) when the map can scroll.
        let scrolls = self.width >= self.view_w && self.height >= self.view_h;
        let flags: u8 = if initial {
            if scrolls { 0xff } else { 0xe7 }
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
            // viewMode, two format words, glide size, icon size, view origin.
            w.u8(self.view_mode);
            let flags32 = if initial { self.eye_flags } else { self.moving_flags };
            w.u32le(flags32).u32le(0);
            w.f32le(self.glide_size).f32le(32.0);
            // The eye descriptor's trailing pair is the player's current tile
            // (viewX/viewY), not the screen-space eye position above.
            w.u16le(x).u16le(y);
        }
        if flags & 0x08 != 0 {
            // The view's top-left tile on x. The view is `view_w + 2` tiles wide
            // (the 19 in the expanded `0x003e`), so the origin is the eye minus
            // its half-extent: TG's capture has the eye at 238 and sends 229,
            // and 238 - (19 - 1) / 2 == 229.
            let width = self.view_w.saturating_add(2);
            w.u16le(x.saturating_sub((width.saturating_sub(1)) / 2));
        }
        if flags & 0x10 != 0 {
            let height = self.view_h.saturating_add(2);
            w.u16le(y.saturating_sub((height.saturating_sub(1)) / 2));
        }
        if flags & 0x20 != 0 {
            w.u8(self.sight);
        }
        if flags & 0x40 != 0 {
            // A DM list value: kind 4, then two refs. The captured order is
            // (0, 1); an earlier version had these swapped.
            w.u8(4).u32le(0).u32le(1);
        }
        if flags & 0x80 != 0 {
            // Vision sub-block. Sub-bits here are 0x01 seeInDark, 0x02
            // seeInvisible, 0x10 view origin, 0x20 screen offset, 0x40 bounds.
            // (0x04 sightWide is not set in the capture and must not be
            // written; writing it shifted every following field.)
            w.u8(0x73);
            w.u8(self.see_in_dark).u8(0);
            w.u16le(0).u16le(0);
            w.u16le(0).u16le(0).u16le(0).u16le(0);
            // The vision bounds: the last tile the camera may reach. `maxx-1`
            // in a world that can scroll (TG sends 254 for its 255x255 map),
            // and 0xffff when the whole map already fits the view.
            let (bx, by) = if self.width >= self.view_w && self.height >= self.view_h {
                (self.width.saturating_sub(1), self.height.saturating_sub(1))
            } else {
                (0xffff, 0xffff)
            };
            w.u16le(0).u16le(0).u16le(bx).u16le(by);
        }
        // Object arrays: only the player's record, key 2 in every capture. The
        // initial frame adds a zeroed pixel record; movement frames carry only
        // the five remaining arrays.
        let key: u16 = 2;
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

    /// The stable wire record id for an object.
    ///
    /// Record ids are allocated once, when the snapshot is built, so an atom
    /// keeps its id as the viewport scrolls. They are per table: `0x0008`
    /// addresses the obj table and `0x0007`/`0x0009` the mob table (the client
    /// sets the registry bit itself), so a mob and an obj may both be id 0.
    fn record_id(&self, o: &WireObject) -> u32 {
        o.reference
    }

    /// One `0x0008` frame for at most 255 records.
    ///
    /// Each of the ten arrays is independently u8-counted, so a full station
    /// view is split into several complete frames; the old code chunked each
    /// array separately, which corrupts the stream above 255 objects.
    ///
    /// `new` stays empty: the stock capture introduces the player through
    /// `pos`, and Fugue's model treats `pos` as record-creating. Sending `new`
    /// as well would retract the position that follows it.
    pub fn inview_body(&self, x: u16, y: u16, z: u16) -> Vec<u8> {
        let items = self.visible_objects(x, y, z);
        self.inview_frames(&items).into_iter().next().unwrap_or_default()
    }

    /// Every `0x0008` frame needed for the given objects.
    pub fn inview_frames(&self, items: &[&WireObject]) -> Vec<Vec<u8>> {
        if items.is_empty() {
            // A syntactically valid empty update (ten zero counts).
            let mut w = Writer::new();
            w.u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0).u8(0);
            return vec![w.into_vec()];
        }
        const MAX_RECORDS: usize = 255;
        items
            .chunks(MAX_RECORDS)
            .map(|chunk| {
                let records: Vec<(u32, &WireObject)> =
                    chunk.iter().map(|o| (self.record_id(o), *o)).collect();
                let mut w = Writer::new();
                w.u8(1); // flags
                w.u8(0); // new: `pos` creates the record
                w.u8(records.len() as u8);
                for (id, o) in &records {
                    w.u32le(*id).u16le(1).u16le(o.x).u16le(o.y).u16le(o.z);
                }
                w.u8(records.len() as u8);
                for (id, _) in &records {
                    w.u32le(*id).u16le(1).u32le(0xffff);
                }
                w.u8(records.len() as u8);
                for (id, o) in &records {
                    w.u32le(*id).u16le(1).u8(o.dir);
                }
                w.u8(records.len() as u8);
                for (id, o) in &records {
                    w.u32le(*id).u16le(1).u32le(o.appid);
                }
                // The stock capture always carries a zeroed pixel-offset record
                // per object, then bounds/step/visContents/particles as zero
                // counts, then the parser's tail byte.
                w.u8(records.len() as u8);
                for (id, _) in &records {
                    w.u32le(*id).u16le(1);
                    w.u16le(0).u16le(0).u16le(0).u16le(0);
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
            turf_ids: vec![0; 144],
            turf_appids: vec![0xffff; 144],
            turf_area_index: vec![0; 144],
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, appid: 7, x: 4, y: 5, z: 0, dir: 2, kind: 8 },
            base_appid: 7,
            player_apps: HashMap::from([(DIR_SOUTH, 7)]),
            client_appid: 4,
            appearances: Vec::new(),
            view_mode: 48,
            glide_size: 0.0,
            sight: 0,
            eye_flags: 0x86,
            moving_flags: 0x286,
            see_in_dark: 2,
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
            turf_ids: vec![0; 25 * 32],
            turf_appids: vec![0xffff; 25 * 32],
            turf_area_index: vec![0xffff; 25 * 32],
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, appid: 8, x: 7, y: 22, z: 0, dir: 2, kind: 8 },
            base_appid: 7,
            player_apps: HashMap::from([(DIR_SOUTH, 8)]),
            client_appid: 4,
            appearances: Vec::new(),
            view_mode: 48,
            glide_size: 0.0,
            sight: 0,
            eye_flags: 0x86,
            moving_flags: 0x286,
            see_in_dark: 2,
        };
        assert_eq!(world.map_span(), 27);
        assert_eq!(world.origin(7, 22), (0, 5));
        assert_eq!(world.footprint(0, 5).len(), 25 * 27);
    }

    #[test]
    fn tg_capture_cache_origin_matches_stock() {
        // Stock TG login: 255x255 world, view 15 (so cache span 27), eye at wire
        // (238, 238), and the server sends origin 225 with 729 cells.
        let world = WireWorld {
            width: 255,
            height: 255,
            depth: 1,
            win_w: 25,
            win_h: 25,
            view_w: 17,
            view_h: 17,
            turf_ids: vec![0; 255 * 255],
            turf_appids: vec![0xffff; 255 * 255],
            turf_area_index: vec![0xffff; 255 * 255],
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, appid: 8, x: 238, y: 238, z: 0, dir: 2, kind: 8 },
            base_appid: 7,
            player_apps: HashMap::from([(DIR_SOUTH, 8)]),
            client_appid: 4,
            appearances: Vec::new(),
            view_mode: 48,
            glide_size: 0.0,
            sight: 0,
            eye_flags: 0x86,
            moving_flags: 0x286,
            see_in_dark: 2,
        };
        assert_eq!(world.origin(238, 238), (225, 225));
        assert_eq!(world.footprint(225, 225).len(), 729);
    }

    #[test]
    fn offview_record_retracts_position() {
        let world = capture_world();
        let body = world.offview_body(3);
        // flags, `new` count, one `pos` record, then five empty optional arrays.
        assert_eq!(body[0], 1);
        assert_eq!(body[1], 0);
        assert_eq!(body[2], 1);
        assert_eq!(u32::from_le_bytes(body[3..7].try_into().unwrap()), 3);
        assert_eq!(u16::from_le_bytes(body[7..9].try_into().unwrap()), 1);
        // The OffView sentinel, not a coordinate.
        assert_eq!(u16::from_le_bytes(body[9..11].try_into().unwrap()), 0xffff);
        assert_eq!(u16::from_le_bytes(body[11..13].try_into().unwrap()), 0xffff);
        assert_eq!(&body[15..], &[0, 0, 0, 0, 0]);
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
            turf_ids: vec![0; 144],
            turf_appids: vec![0xffff; 144],
            turf_area_index: vec![0; 144],
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, appid: 7, x: 4, y: 5, z: 0, dir: 2, kind: 8 },
            base_appid: 7,
            player_apps: HashMap::from([(DIR_SOUTH, 7)]),
            client_appid: 4,
            appearances: Vec::new(),
            view_mode: 48,
            glide_size: 0.0,
            sight: 0,
            eye_flags: 0x86,
            moving_flags: 0x286,
            see_in_dark: 2,
        };
        assert_eq!(world.bounds_body(false), world::INIT_BOUNDS_1);
        assert_eq!(world.bounds_body(true), world::INIT_BOUNDS_2);
    }

    /// The world-data defaults for `0x0007`'s eye/vision block that this
    /// encoder does not source from the VM yet: the minimal-world capture's
    /// values. `NETWORK-TODO.md` records what stock TG sends instead.
    fn capture_defaults() -> WireWorld {
        WireWorld {
            width: 0,
            height: 0,
            depth: 0,
            win_w: 0,
            win_h: 0,
            view_w: 0,
            view_h: 0,
            turf_ids: Vec::new(),
            turf_appids: Vec::new(),
            turf_area_index: Vec::new(),
            area_appids: Vec::new(),
            objects: Vec::new(),
            player: WireObject {
                object_id: 0, reference: 0, appid: 0,
                x: 0, y: 0, z: 0, dir: DIR_SOUTH, kind: 0x08,
            },
            base_appid: 0,
            player_apps: HashMap::new(),
            client_appid: 0,
            appearances: Vec::new(),
            view_mode: 48,
            glide_size: 0.0,
            sight: 0,
            eye_flags: 0x86,
            moving_flags: 0x286,
            see_in_dark: 2,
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
            // The stock 0x0020 capture carries an all-0xffff area-index run.
            turf_area_index: vec![0xffff; 144],
            area_appids: vec![1],
            objects: vec![WireObject {
                object_id: 1,
                reference: 0,
                appid: 3,
                x: 8,
                y: 5,
                z: 0,
                dir: DIR_SOUTH,
                kind: 0x09,
            }],
            player: WireObject { object_id: 0, reference: 0, appid: 8, x: 4, y: 5, z: 0, dir: DIR_SOUTH, kind: 0x08 },
            base_appid: 7,
            player_apps: HashMap::from([
                (DIR_NORTH, 10),
                (DIR_SOUTH, 8),
                (DIR_EAST, 6),
                (DIR_WEST, 9),
            ]),
            client_appid: 4,
            appearances: Vec::new(),
            view_mode: 48,
            glide_size: 0.0,
            sight: 0,
            eye_flags: 0x86,
            moving_flags: 0x286,
            see_in_dark: 2,
        }
    }

    #[test]
    fn worldstate_initial_frame_matches_tg_capture() {
        // The stock TG login 0x0007 (132 bytes), 255x255 world, view 15, eye at
        // wire (238, 238). Four fields are world data this encoder does not yet
        // source from the VM (`viewMode`, the eye flags word, `glide_size`,
        // `sight`); `NETWORK-TODO.md` records their stock values. Everything
        // that *is* derived is asserted here, including the view origin.
        let world = WireWorld {
            width: 255,
            height: 255,
            depth: 1,
            win_w: 25,
            win_h: 25,
            view_w: 17,
            view_h: 17,
            turf_ids: vec![0; 255 * 255],
            turf_appids: vec![0xffff; 255 * 255],
            turf_area_index: vec![0xffff; 255 * 255],
            area_appids: vec![1],
            objects: Vec::new(),
            player: WireObject { object_id: 0, reference: 0, appid: 17817, x: 238, y: 238, z: 0, dir: 2, kind: 8 },
            base_appid: 17817,
            player_apps: HashMap::from([(DIR_SOUTH, 17817)]),
            client_appid: 4,
            eye_flags: 0x6030_4880,
            moving_flags: 0x6030_4a80,
            see_in_dark: 0x40,
            ..capture_defaults()
        };
        let body = world.worldstate_body(238, 238, 0, DIR_SOUTH, true);
        assert_eq!(body.len(), 132);
        // Flags: the full 0xff, because this world can scroll.
        assert_eq!(body[0], 0xff);
        // Map and eye axes are all the eye tile in a scrollable world.
        assert_eq!(&body[1..9], &[238, 0, 238, 0, 238, 0, 238, 0]);
        // Eye block trailing pair is the player's tile, not the screen position.
        assert_eq!(&body[27..31], &[238, 0, 238, 0]);
        // The view's top-left tile: 238 - (19 - 1) / 2 == 229.
        assert_eq!(&body[31..35], &[229, 0, 229, 0]);
        // The DM value and vision blocks the capture carries.
        assert_eq!(body[36], 0x04);
        assert_eq!(&body[45..47], &[0x73, 0x40]);
        assert_eq!(&body[64..68], &[0xfe, 0x00, 0xfe, 0x00]);
        // The single player record: empty `new`, then a one-record `pos`. The id
        // is a per-session wire id, so only the shape is comparable.
        assert_eq!(&body[68..70], &[0x00, 0x01]);
    }

    #[test]
    fn worldstate_initial_frame_matches_stock_capture() {
        // The initial frame is the full eye/vision shape at the player's start
        // tile. The captured player is the obstacle record at (8,5) with appid 7.
        let world = capture_world();
        assert_eq!(
            world.worldstate_body(4, 5, 0, DIR_SOUTH, true),
            world::WORLDSTATE_INIT,
        );
    }

    #[test]
    fn worldstate_move_frames_match_stock_capture() {
        // The captured move frames were taken at (5,4), (5,5), (4,5), (4,4)
        // with the player's south/east/north/west appearances.
        let world = capture_world();
        for (dir, x, y, template) in [
            (DIR_SOUTH, 5u16, 4u16, world::WORLDSTATE_SOUTH),
            (DIR_EAST, 5, 5, world::WORLDSTATE_EAST),
            (DIR_NORTH, 4, 5, world::WORLDSTATE_NORTH),
            (DIR_WEST, 4, 4, world::WORLDSTATE_WEST),
        ] {
            assert_eq!(
                world.worldstate_body(x, y, 0, dir, false),
                template,
                "dir {dir} at ({x},{y})"
            );
        }
    }

    fn parse_inview(body: &[u8]) -> Vec<(u32, u16, (u16, u16, u16), u32)> {
        let mut p = 0usize;
        let u8at = |p: &mut usize| { let v = body[*p]; *p += 1; v };
        let u16at = |p: &mut usize| { let v = u16::from_le_bytes([body[*p], body[*p + 1]]); *p += 2; v };
        let u32at = |p: &mut usize| {
            let v = u32::from_le_bytes([body[*p], body[*p + 1], body[*p + 2], body[*p + 3]]);
            *p += 4;
            v
        };
        assert_eq!(u8at(&mut p), 1, "flags");
        assert_eq!(u8at(&mut p), 0, "new");
        let n = u8at(&mut p) as usize;
        let mut ids = Vec::new();
        for _ in 0..n {
            let id = u32at(&mut p);
            let key = u16at(&mut p);
            let xyz = (u16at(&mut p), u16at(&mut p), u16at(&mut p));
            ids.push((id, key, xyz, 0));
        }
        assert_eq!(u8at(&mut p) as usize, n, "bind count");
        for _ in 0..n { u32at(&mut p); u16at(&mut p); u32at(&mut p); }
        assert_eq!(u8at(&mut p) as usize, n, "dir count");
        for _ in 0..n { u32at(&mut p); u16at(&mut p); u8at(&mut p); }
        assert_eq!(u8at(&mut p) as usize, n, "appearance count");
        for _ in 0..n {
            let id = u32at(&mut p);
            u16at(&mut p);
            let appid = u32at(&mut p);
            if let Some(rec) = ids.iter_mut().find(|r| r.0 == id) {
                rec.3 = appid;
            }
        }
        assert_eq!(u8at(&mut p) as usize, n, "pixel count");
        for _ in 0..n { u32at(&mut p); u16at(&mut p); u16at(&mut p); u16at(&mut p); u16at(&mut p); u16at(&mut p); }
        assert_eq!(&body[p..], &[0, 0, 0, 0, 0], "four empty arrays plus tail");
        ids
    }

    fn world_with_objects(n: usize) -> WireWorld {
        let mut world = capture_world();
        world.objects = (0..n).map(|i| WireObject {
            object_id: 100 + i as u32,
            reference: i as u32,
            appid: 3,
            x: (i % 20) as u16,
            y: (i / 20) as u16,
            z: 0,
            dir: DIR_SOUTH,
            kind: 0x09,
        }).collect();
        world
    }

    #[test]
    fn inview_keeps_one_record_per_object() {
        // 1, 2, 255 and 256 objects: the first three fit one frame, 256 splits
        // into two. Every record must keep its own stable id and position.
        for n in [1usize, 2, 255, 256] {
            let world = world_with_objects(n);
            let items: Vec<&WireObject> = world.objects.iter().collect();
            let frames = world.inview_frames(&items);
            assert_eq!(frames.len(), n.div_ceil(255), "{n} objects need ceil(n/255) frames");
            let mut seen = 0usize;
            for frame in &frames {
                let parsed = parse_inview(frame);
                assert!(parsed.len() <= 255);
                for (id, key, xyz, appid) in parsed {
                    let expected = &world.objects[seen];
                    assert_eq!(id, expected.reference, "record id is stable, not a frame-local index");
                    assert_eq!(key, 1);
                    assert_eq!(xyz, (expected.x, expected.y, expected.z));
                    assert_eq!(appid, 3);
                    seen += 1;
                }
            }
            assert_eq!(seen, n);
        }
    }

    #[test]
    fn generated_world_bodies_match_stock_capture() {
        let world = capture_world();
        assert_eq!(world.map_grid_body(4, 5, 0), world::MAP_GRID);
        assert_eq!(world.turf_grid_body(4, 5, 0), world::TURF_GRID);
        assert_eq!(world.inview_body(4, 5, 0), world::INVIEW_OBSTACLE);
    }
}

