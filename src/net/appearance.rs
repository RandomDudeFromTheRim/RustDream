//! Generic desktop 0x0026 appearance builder.
//!
//! The stock desktop frame layout is not documented, but the captured
//! minimal-world records in `world.rs` give us one authoritative template per
//! atom kind. A record consists of a variable head (id, name, suffix, icon
//! resource ordinal, icon state, `text`) followed by a fixed tail
//! that contains atom type flags, direction and layer. Rebuilding the head and
//! copying/patching the tail reproduces stock records byte-for-byte and lets
//! VM-derived atoms emit their own appearances.

use super::bytes::{Reader, Writer};

#[derive(Clone, Debug, Default)]
pub struct AppearanceParams<'a> {
    pub template: &'a [u8],
    pub id: u32,
    pub name: &'a str,
    /// The atom's `suffix`, the cstring DD writes right after `name`.
    pub suffix: &'a str,
    pub icon: u32,
    pub icon_state: &'a str,
    pub short: &'a str,
    pub dir: u8,
    pub layer: Option<f32>,
    /// Verb proc ids advertised in the appearance's narrow verb list.
    pub verbs: &'a [u16],
    /// Override the template's atom-type flags, used by HUD appearances.
    pub aflags: Option<u32>,
    /// `opacity`: bit 0 of the flags word (DS computes line of sight from it).
    pub opaque: bool,
    /// Override the template's empty `screen_loc` for HUD appearances.
    pub screen_loc: Option<&'a str>,
    /// Non-default appearance vars encoded after `screen_loc`.
    pub vars: Option<&'a AppearanceVars<'a>>,
}

/// The variable-tail payload of a `0x0026` appearance. Fugue's decoder names
/// the widths, and DD's appearance serializer the meaning of the bits we emit
/// here. Payloads follow the mask in ascending bit order.
#[derive(Clone, Debug, Default)]
pub struct AppearanceVars<'a> {
    /// Mask 0x2: `luminosity`, one byte, when nonzero.
    pub luminosity: Option<u8>,
    pub invisibility: Option<u8>,
    /// `pixel_x`, `pixel_y`, `pixel_w`, `pixel_z`.
    pub pixel: Option<[i16; 4]>,
    pub glide_size: Option<f32>,
    /// The six DM matrix components, in wire order.
    pub transform: Option<[f32; 6]>,
    /// RGBA bytes, r first. `alpha` is the colour word's top byte, so it
    /// travels here (mask 0x40, sent when the word is not all ones).
    pub color: Option<[u8; 4]>,
    pub blend_mode: Option<u8>,
    pub plane: Option<i16>,
    /// `TILE_MOVER` (appearance_flags bit 11) is bit 0 of the high flags word,
    /// mask 0x4000, not part of `aflags`.
    pub tile_mover: bool,
    pub render_source: &'a str,
    pub render_target: &'a str,
    /// Mask 0x8000, written last: `icon_w`, `icon_z` as two s16 when either
    /// is nonzero.
    pub icon_wz: Option<[i16; 2]>,
}

impl AppearanceVars<'_> {
    /// Whether any payload is present, so the builder writes the tail.
    pub fn any(&self) -> bool {
        self.mask() != 0
    }

    fn mask(&self) -> u32 {
        let mut mask = 0u32;
        if self.luminosity.is_some() { mask |= 0x0002 }
        if self.invisibility.is_some() { mask |= 0x0004 }
        if self.pixel.is_some() { mask |= 0x0008 }
        if self.glide_size.is_some() { mask |= 0x0010 }
        if self.transform.is_some() { mask |= 0x0020 }
        if self.color.is_some() { mask |= 0x0040 }
        if self.blend_mode.is_some() { mask |= 0x0100 }
        if self.plane.is_some() { mask |= 0x0200 }
        if self.tile_mover { mask |= 0x4000 }
        if !self.render_source.is_empty() || !self.render_target.is_empty() { mask |= 0x1000 }
        if self.icon_wz.is_some() { mask |= 0x8000 }
        mask
    }

    fn write(&self, w: &mut Writer) {
        let mask = self.mask();
        // The first mask byte doubles as the width marker: any mask above 0x7f
        // is written as a u32 with 0x80 set, which the client reads back in
        // place. Bit 0x80 is only that marker, not a payload of its own.
        if mask > 0x7f {
            w.u32le(mask | 0x80);
        } else {
            w.u8(mask as u8);
        }
        if let Some(luminosity) = self.luminosity { w.u8(luminosity); }
        if let Some(invisibility) = self.invisibility { w.u8(invisibility); }
        if let Some(pixel) = self.pixel {
            for value in pixel { w.u16le(value as u16); }
        }
        if let Some(glide) = self.glide_size { w.u32le(glide.to_bits()); }
        if let Some(transform) = self.transform {
            for value in transform { w.u32le(value.to_bits()); }
        }
        if let Some(color) = self.color { w.raw(&color); }
        if let Some(blend) = self.blend_mode { w.u8(blend); }
        if let Some(plane) = self.plane { w.u16le(plane as u16); }
        if mask & 0x1000 != 0 {
            w.cstr(self.render_source).cstr(self.render_target);
        }
        // The high flags word; TILE_MOVER is its bit 0.
        if self.tile_mover { w.u32le(1); }
        if let Some([icon_w, icon_z]) = self.icon_wz {
            w.u16le(icon_w as u16).u16le(icon_z as u16);
        }
    }
}

/// Skip a template's head: `[id u32][name\0][suffix\0][icon u32][icon_state\0]
/// [text\0]`.
fn template_tail(template: &[u8]) -> Option<&[u8]> {
    let mut r = Reader::new(template);
    r.u32le()?; // template appearance id
    let _name = r.cstr()?;
    let _suffix = r.cstr()?;
    let _icon = r.u32le()?;
    let _state = r.cstr()?;
    let _text = r.cstr()?;
    Some(&template[r.p..])
}

/// OR `bits` into the 32-bit appearance word of a built `0x0026` body (the
/// word is tail bytes 10..14 after the head: id, name, suffix, icon,
/// icon_state, text). None when the body is too short.
pub fn or_appearance_word(body: &mut [u8], bits: u32) -> Option<()> {
    let mut r = Reader::new(body);
    r.u32le()?;
    r.cstr()?;
    r.cstr()?;
    r.u32le()?;
    r.cstr()?;
    r.cstr()?;
    let at = r.p + 10;
    let word = u32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?);
    body[at..at + 4].copy_from_slice(&(word | bits).to_le_bytes());
    Some(())
}

/// Build one 0x0026 body from a captured stock template plus VM-derived fields.
pub fn appearance(p: &AppearanceParams<'_>) -> Option<Vec<u8>> {
    let template_tail = template_tail(p.template)?;
    if template_tail.len() < 16 {
        return None;
    }
    let mut tail = template_tail.to_vec();
    // `tail[9]` is the direction. `tail[10]` is the atom-kind flag byte, and
    // `tail[11]` marks whether the icon has directional states; keep both from
    // the template so the stock renderer treats the atom the same way.
    tail[9] = p.dir;

    // Tail offsets: 9 is the direction, 10..14 the atom-type flags, 21..23 the
    // verb count. The layer is the last f32 before `screen_loc` and the var mask.
    if let Some(aflags) = p.aflags {
        tail[10..14].copy_from_slice(&aflags.to_le_bytes());
    }
    if p.opaque {
        tail[10] |= 0x01;
    }
    let trailer = if tail.ends_with(&[0x00, 0x02, 0x01]) { 3 } else { 2 };
    let layer_at = tail.len().checked_sub(4 + trailer)?;
    if let Some(layer) = p.layer {
        // DD writes any negative layer (FLOAT_LAYER and below) as -1.
        let layer = if layer < 0.0 { -1.0f32 } else { layer };
        tail[layer_at..layer_at + 4].copy_from_slice(&layer.to_le_bytes());
    }

    // In every captured 0x0026 template the verb count sits at tail offset 21,
    // immediately after the three atom slots and icon reference. The count is
    // u16, but each following verb id occupies a full u32 (the high half is
    // zero in every stock capture). Stock DD fills this list with the proc ids
    // available on that atom; an empty list makes DreamSeeker ignore
    // Byond.command("Who") from the stat panel.
    if tail.len() < 23 || p.verbs.len() > usize::from(u16::MAX) {
        return None;
    }
    let mut w = Writer::with_capacity(
        p.name.len() + p.suffix.len() + p.icon_state.len() + p.short.len() + tail.len() + p.verbs.len() * 4 + 2,
    );
    w.u32le(p.id).cstr(p.name).cstr(p.suffix).u32le(p.icon)
        .cstr(p.icon_state).cstr(p.short)
        .raw(&tail[..21])
        .u16le(p.verbs.len() as u16);
    for &verb in p.verbs {
        w.u32le(u32::from(verb));
    }
    if p.screen_loc.is_some() || p.vars.is_some() {
        let empty = AppearanceVars::default();
        let vars = p.vars.unwrap_or(&empty);
        w.raw(&tail[23..layer_at + 4]);
        w.cstr(p.screen_loc.unwrap_or(""));
        vars.write(&mut w);
    } else {
        w.raw(&tail[23..]);
    }
    Some(w.into_vec())
}

/// Short label stock DS puts after `icon_state`.
///
/// Mob records use the icon state when it exists; turf, area and obj records
/// use the atom's name. This is why a turf named `alpha` with `icon_state =
/// "floor"` is labelled `a`, while a mob named `Astelyth` with `icon_state =
/// "player"` is labelled `p`.
pub fn short_label(kind: u8, icon_state: &str, name: &str) -> String {
    let source = if kind == 0x08 && !icon_state.is_empty() {
        icon_state
    } else if !name.is_empty() {
        name
    } else {
        icon_state
    };
    source.chars().next().map(|c| c.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::world;

    fn check(template: &[u8], id: u32, name: &str, icon: u32, state: &str, short: &str, dir: u8, layer: f32) {
        let got = appearance(&AppearanceParams {
            template, id, name, icon, icon_state: state, short, dir, layer: Some(layer), verbs: &[],
            ..Default::default()
        }).unwrap();
        assert_eq!(got.as_slice(), template, "id {id} name {name:?}");
    }

    #[test]
    fn rebuilds_captured_appearances() {
        check(world::APP_MOB, 7, "Astelyth", 1, "player", "p", 2, 4.0);
        check(world::APP_CLIENT, 4, "client", 0xffff, "", "c", 2, 0.0);
        check(world::APP_FLOOR, 2, "floor", 0, "floor", "f", 2, 2.0);
        check(world::APP_AREA, 1, "area", 0xffff, "", "a", 2, 1.0);
        check(world::APP_OBSTACLE, 3, "player", 1, "player", "p", 2, 3.0);
    }

    #[test]
    fn direction_frames_only_change_direction() {
        check(world::APP_DIR_EAST, 6, "Astelyth", 1, "player", "p", 4, 4.0);
        check(world::APP_DIR_SOUTH, 8, "Astelyth", 1, "player", "p", 2, 4.0);
        check(world::APP_DIR_WEST, 9, "Astelyth", 1, "player", "p", 8, 4.0);
        check(world::APP_DIR_NORTH, 10, "Astelyth", 1, "player", "p", 1, 4.0);
    }

    #[test]
    fn hud_appearance_carries_screen_loc() {
        let got = appearance(&AppearanceParams {
            template: world::APP_OBSTACLE,
            id: 8,
            name: "test",
            icon: 0,
            icon_state: "floor",
            short: "f",
            dir: 2,
            layer: Some(20.0),
            aflags: Some(0x204),
            screen_loc: Some("1,1"),
            ..Default::default()
        }).unwrap();
        assert!(got.ends_with(&[0x00, 0x00, 0xa0, 0x41, b'1', b',', b'1', 0x00, 0x00]));
    }

    #[test]
    fn var_tail_widths_and_order() {
        let vars = AppearanceVars {
            luminosity: Some(3),
            color: Some([255, 255, 255, 0x80]),
            tile_mover: true,
            icon_wz: Some([-2, 5]),
            ..Default::default()
        };
        let got = appearance(&AppearanceParams {
            template: world::APP_OBSTACLE,
            id: 3,
            name: "rock",
            suffix: "x",
            icon: 1,
            icon_state: "",
            short: "r",
            dir: 2,
            layer: Some(-5.0),
            opaque: true,
            vars: Some(&vars),
            ..Default::default()
        }).unwrap();
        // The suffix is a cstring right after the name.
        assert_eq!(&got[4..11], b"rock\0x\0");
        // Mask 0x2 | 0x40 | 0x4000 | 0x8000 (u32 form with 0x80), then the
        // payloads in bit order: luminosity byte, RGBA, high flags word, icon_w/z.
        let mask = 0x0002u32 | 0x0040 | 0x4000 | 0x8000 | 0x80;
        let mut tail = mask.to_le_bytes().to_vec();
        tail.push(3);
        tail.extend_from_slice(&[255, 255, 255, 0x80]);
        tail.extend_from_slice(&1u32.to_le_bytes());
        tail.extend_from_slice(&(-2i16).to_le_bytes());
        tail.extend_from_slice(&5i16.to_le_bytes());
        assert!(got.ends_with(&tail));
        // A negative layer goes out as -1, just before the empty screen_loc.
        let at = got.len() - tail.len() - 1 - 4;
        assert_eq!(&got[at..at + 4], &(-1.0f32).to_le_bytes());
        // Opacity is bit 0 of the flags word (obstacle template word 0x06).
        let text_end = 4 + 5 + 2 + 4 + 1 + 2;
        assert_eq!(got[text_end + 10], 0x07);
    }

    #[test]
    fn appearance_word_bits_land_in_the_word() {
        let build = |aflags| appearance(&AppearanceParams {
            template: world::APP_OBSTACLE,
            id: 8,
            name: "image",
            suffix: "sfx",
            icon: 0,
            icon_state: "state",
            short: "i",
            dir: 2,
            layer: Some(-1.0),
            aflags: Some(aflags),
            ..Default::default()
        }).unwrap();
        let mut plain = build(0x204);
        or_appearance_word(&mut plain, 0x40000).unwrap();
        assert_eq!(plain, build(0x40204));
    }

    #[test]
    fn short_label_matches_stock() {
        assert_eq!(short_label(0x08, "player", "Astelyth"), "p");
        assert_eq!(short_label(0x08, "", "client"), "c");
        assert_eq!(short_label(0x0a, "floor", "alpha"), "a");
        assert_eq!(short_label(0x0b, "", "area"), "a");
    }

    #[test]
    fn verb_ids_are_stock_sized() {
        let got = appearance(&AppearanceParams {
            template: world::APP_CLIENT,
            id: 4,
            name: "client",
            icon: 0xffff,
            icon_state: "",
            short: "c",
            dir: 2,
            layer: Some(0.0),
            verbs: &[0x1234, 0x5678],
            ..Default::default()
        }).unwrap();
        // The tail starts at byte 19 in APP_CLIENT, so the verb count is at 40.
        assert_eq!(&got[40..42], &2u16.to_le_bytes());
        assert_eq!(&got[42..50], &[
            0x34, 0x12, 0x00, 0x00, 0x78, 0x56, 0x00, 0x00,
        ]);
        assert_eq!(got.len(), world::APP_CLIENT.len() + 8);
    }
}
