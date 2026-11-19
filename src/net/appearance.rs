//! Desktop `0x0026` appearance encoder.
//!
//! Layout (BYOND 516, wide appearance ids, narrow verb ids), as documented by
//! `toomykins/fugue`'s `proto/dec_s2c_0026_appearance.cpp` and verified against
//! the captured minimal-world frames in `net/world.rs`:
//!
//! ```text
//! [appid u32][name cstr][suffix cstr][icon_res u32][icon_state cstr]
//! [text cstr][maptext cstr]
//! [maptext_w u16][maptext_h u16][maptext_x s16][maptext_y s16]
//! [dir u8][appearance_flags u32]
//! 3 x [tag u8 (+ id u32 iff tag == 2)]
//! [icon_ref u32]
//! [nverbs u16][verb u16 x n]
//! [noverlays u16][u32 x n]
//! [nunderlays u16][u32 x n]
//! [layer f32][screen_loc cstr][vars_mask]
//! payloads for each set vars_mask bit, ascending
//! ```
//!
//! The captured fixtures stay in `world.rs` as byte-exact regression tests, not
//! as encoding templates: every field below is written from VM state.

use super::bytes::Writer;

/// Per-atom-kind defaults for the two fields the VM does not expose directly.
#[derive(Clone, Copy, Debug)]
pub struct KindDefaults {
    /// `appearance_flags` for this atom kind.
    pub flags: u32,
    /// `vars_mask` bits that carry a fixed payload.
    pub vars_mask: u8,
    /// The payload bytes for `vars_mask` (currently only areas use this).
    pub vars: &'static [u8],
}

pub const AREA_DEFAULTS: KindDefaults = KindDefaults { flags: 0x0c, vars_mask: 0x02, vars: &[0x01] };
pub const FLOOR_DEFAULTS: KindDefaults = KindDefaults { flags: 0x04, vars_mask: 0, vars: &[] };
pub const OBSTACLE_DEFAULTS: KindDefaults = KindDefaults { flags: 0x06, vars_mask: 0, vars: &[] };
pub const MOB_DEFAULTS: KindDefaults = KindDefaults { flags: 0x86, vars_mask: 0, vars: &[] };
/// Mobs in a directional frame set the extra `0x200` flag in the captures.
pub const MOB_MOVING_FLAGS: u32 = 0x286;
pub const CLIENT_DEFAULTS: KindDefaults = KindDefaults { flags: 0x00, vars_mask: 0, vars: &[] };

#[derive(Clone, Debug)]
pub struct AppearanceParams<'a> {
    pub id: u32,
    pub name: &'a str,
    /// The DM `suffix` var (empty for every captured atom).
    pub suffix: &'a str,
    pub icon: u32,
    pub icon_state: &'a str,
    /// Short label: the icon state's first character, else the name's.
    pub short: &'a str,
    pub dir: u8,
    pub layer: f32,
    /// Icon size in pixels; 32 in the default world.
    pub icon_size: u16,
    pub flags: u32,
    /// Verb proc ids advertised in this appearance.
    pub verbs: &'a [u16],
    pub overlays: &'a [u32],
    pub underlays: &'a [u32],
    /// Three type slots. `tag == 2` writes an object id, matching stock.
    pub tags: [u8; 3],
    /// `icon_ref`: 0xffff when no runtime icon override is in play.
    pub icon_ref: u32,
    pub vars_mask: u8,
    pub vars: &'a [u8],
}

impl<'a> AppearanceParams<'a> {
    /// Build with an empty short label; `with_short` fills it from the icon
    /// state (or name) when the caller has no own label.
    pub fn new(id: u32, name: &'a str, icon_state: &'a str, dir: u8, layer: f32) -> Self {
        Self {
            id,
            name,
            suffix: "",
            icon: 0xffff,
            icon_state,
            short: "",
            dir,
            layer,
            icon_size: 32,
            flags: 0,
            verbs: &[],
            overlays: &[],
            underlays: &[],
            tags: [0, 0, 1],
            icon_ref: 0xffff,
            vars_mask: 0,
            vars: &[],
        }
    }

    pub fn defaults(mut self, defaults: KindDefaults) -> Self {
        self.flags = defaults.flags;
        self.vars_mask = defaults.vars_mask;
        self.vars = defaults.vars;
        self
    }


}

/// Encode one `0x0026` body.
pub fn appearance(p: &AppearanceParams<'_>) -> Vec<u8> {
    let mut w = Writer::with_capacity(
        64 + p.name.len()
            + p.suffix.len()
            + p.icon_state.len()
            + p.short.len()
            + p.verbs.len() * 2
            + (p.overlays.len() + p.underlays.len()) * 4
            + p.vars.len(),
    );
    w.u32le(p.id)
        .cstr(p.name)
        .cstr(p.suffix)
        .u32le(p.icon)
        .cstr(p.icon_state)
        .cstr(p.short)
        .cstr("") // maptext
        .u16le(p.icon_size)
        .u16le(p.icon_size)
        .u16le(0) // maptext_x
        .u16le(0) // maptext_y
        .u8(p.dir)
        .u32le(p.flags);
    for tag in p.tags {
        w.u8(tag);
        if tag == 2 {
            w.u32le(0);
        }
    }
    w.u32le(p.icon_ref);
    w.u16le(p.verbs.len() as u16);
    for &verb in p.verbs {
        w.u16le(verb);
    }
    w.u16le(p.overlays.len() as u16);
    for &overlay in p.overlays {
        w.u32le(overlay);
    }
    w.u16le(p.underlays.len() as u16);
    for &underlay in p.underlays {
        w.u32le(underlay);
    }
    w.f32le(p.layer)
        .cstr("") // screen_loc
        .u8(p.vars_mask)
        .raw(p.vars);
    w.into_vec()
}

/// Short label stock DS puts after icon_state: the icon state's first character,
/// or the atom name's first character when the atom has no icon state.
pub fn short_label(icon_state: &str, name: &str) -> String {
    let source = if icon_state.is_empty() { name } else { icon_state };
    source.chars().next().map(|c| c.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::world;

    fn check(template: &[u8], p: AppearanceParams<'_>) {
        assert_eq!(appearance(&p).as_slice(), template, "id {} name {:?}", p.id, p.name);
    }

    fn base(id: u32, name: &'static str, icon: u32, state: &'static str, short: &'static str, dir: u8, layer: f32) -> AppearanceParams<'static> {
        let mut p = AppearanceParams::new(id, name, state, dir, layer);
        p.icon = icon;
        p.short = short;
        p
    }

    #[test]
    fn default_short_is_empty_until_set() {
        let p = AppearanceParams::new(1, "floor", "floor", 2, 2.0);
        assert_eq!(p.short, "");
        assert_eq!(short_label(p.icon_state, p.name), "f");
    }

    #[test]
    fn rebuilds_captured_appearances() {
        check(world::APP_MOB, base(7, "Astelyth", 1, "player", "p", 2, 4.0).defaults(MOB_DEFAULTS));
        check(world::APP_CLIENT, base(4, "client", 0xffff, "", "c", 2, 0.0).defaults(CLIENT_DEFAULTS));
        check(world::APP_FLOOR, base(2, "floor", 0, "floor", "f", 2, 2.0).defaults(FLOOR_DEFAULTS));
        check(world::APP_AREA, base(1, "area", 0xffff, "", "a", 2, 1.0).defaults(AREA_DEFAULTS));
        check(world::APP_OBSTACLE, base(3, "player", 1, "player", "p", 2, 3.0).defaults(OBSTACLE_DEFAULTS));
    }

    #[test]
    fn direction_frames_only_change_direction() {
        let moving = |dir| {
            let mut p = base(0, "Astelyth", 1, "player", "p", dir, 4.0).defaults(MOB_DEFAULTS);
            p.flags = MOB_MOVING_FLAGS;
            p
        };
        check(world::APP_DIR_EAST, { let mut p = moving(4); p.id = 6; p });
        check(world::APP_DIR_SOUTH, { let mut p = moving(2); p.id = 8; p });
        check(world::APP_DIR_WEST, { let mut p = moving(8); p.id = 9; p });
        check(world::APP_DIR_NORTH, { let mut p = moving(1); p.id = 10; p });
    }

    #[test]
    fn short_label_matches_stock() {
        assert_eq!(short_label("player", "Astelyth"), "p");
        assert_eq!(short_label("", "client"), "c");
    }

    #[test]
    fn verb_ids_are_stock_sized() {
        let mut p = base(4, "client", 0xffff, "", "c", 2, 0.0).defaults(CLIENT_DEFAULTS);
        p.verbs = &[0x1234, 0x5678];
        let got = appearance(&p);
        // The tail starts at byte 19 in APP_CLIENT, so the verb count is at 40.
        assert_eq!(&got[40..42], &2u16.to_le_bytes());
        assert_eq!(&got[42..46], &[0x34, 0x12, 0x78, 0x56]);
        assert_eq!(got.len(), world::APP_CLIENT.len() + 4);
    }
}
