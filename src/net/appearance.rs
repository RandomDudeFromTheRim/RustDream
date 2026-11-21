//! Generic desktop 0x0026 appearance builder.
//!
//! The stock desktop frame layout is not documented, but the captured
//! minimal-world records in `world.rs` give us one authoritative template per
//! atom kind. A record consists of a variable head (id, name, mouse flags,
//! icon resource ordinal, icon state, short label) followed by a fixed tail
//! that contains atom type flags, direction and layer. Rebuilding the head and
//! copying/patching the tail reproduces stock records byte-for-byte and lets
//! VM-derived atoms emit their own appearances.

use super::bytes::{Reader, Writer};

#[derive(Clone, Debug, Default)]
pub struct AppearanceParams<'a> {
    pub template: &'a [u8],
    pub id: u32,
    pub name: &'a str,
    pub icon: u32,
    pub icon_state: &'a str,
    pub short: &'a str,
    pub dir: u8,
    pub layer: Option<f32>,
    /// Verb proc ids advertised in the appearance's narrow verb list.
    pub verbs: &'a [u16],
    /// Override the template's atom-type flags, used by HUD appearances.
    pub aflags: Option<u32>,
    /// Override the template's empty `screen_loc` for HUD appearances.
    pub screen_loc: Option<&'a str>,
    /// Non-default appearance vars encoded after `screen_loc`.
    pub vars: Option<&'a AppearanceVars<'a>>,
    /// `(appid, layer)` of each overlay, in the atom's list order. The record
    /// sorts them by layer itself; every one must reach the client first. A null
    /// entry is `(0xffff, NaN)`.
    pub overlays: &'a [(u32, f32)],
    /// `(appid, layer)` of each underlay, in the atom's list order.
    pub underlays: &'a [(u32, f32)],
}

/// One overlay or underlay id list as DD writes it: a u16 count, then a u32 per
/// appearance in ascending layer order. DD bubble-sorts a copy of the list,
/// swapping only on a strictly lower layer, so equal layers keep their order;
/// the underlay copy is taken back to front before sorting.
fn put_layered(w: &mut Writer, items: &[(u32, f32)], reversed: bool) {
    let mut ids: Vec<(u32, f32)> = items.to_vec();
    if reversed {
        ids.reverse();
    }
    // DD's pass runs from the end and swaps a pair only when both entries are
    // real appearances (a NaN layer marks a null entry) and the later one is on a
    // strictly lower layer, repeating until nothing moves.
    loop {
        let mut moved = false;
        for i in (1..ids.len()).rev() {
            if ids[i].1 < ids[i - 1].1 {
                ids.swap(i, i - 1);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    w.u16le(ids.len() as u16);
    for (id, _) in ids {
        w.u32le(id);
    }
}

/// The appearance ids a built `0x0026` body names in its overlay and underlay
/// lists. A client must have every one before the record itself.
pub fn referenced_appids(body: &[u8]) -> Vec<u32> {
    fn parse(body: &[u8]) -> Option<Vec<u32>> {
        let mut r = Reader::new(body);
        r.u32le()?; // appid
        r.cstr()?; // name
        r.cstr()?; // suffix
        r.u32le()?; // icon
        r.cstr()?; // icon_state
        r.cstr()?; // text
        r.cstr()?; // maptext
        r.take(8)?; // maptext width, height, x, y
        r.u8()?; // dir
        r.u32le()?; // appearance word
        for _ in 0..3 {
            if r.u8()? == 2 {
                r.u32le()?;
            }
        }
        r.u32le()?;
        let verbs = r.u16le()? as usize;
        r.take(verbs * 4)?;
        let mut out = Vec::new();
        for _ in 0..2 {
            let n = r.u16le()?;
            for _ in 0..n {
                out.push(r.u32le()?);
            }
        }
        Some(out)
    }
    parse(body).unwrap_or_default()
}

/// The variable-tail payload of a `0x0026` appearance. Fugue's decoder names
/// the widths, and stock captures pin the meaning of the bits we emit here.
#[derive(Clone, Debug, Default)]
pub struct AppearanceVars<'a> {
    pub alpha: Option<u8>,
    pub invisibility: Option<u8>,
    /// `pixel_x`, `pixel_y`, `pixel_w`, `pixel_z`.
    pub pixel: Option<[i16; 4]>,
    pub glide_size: Option<f32>,
    /// The six DM matrix components, in wire order.
    pub transform: Option<[f32; 6]>,
    /// RGBA bytes.
    pub color: Option<[u8; 4]>,
    pub blend_mode: Option<u8>,
    pub plane: Option<i16>,
    /// `TILE_MOVER` is carried as its own variable-tail bit, not in `aflags`.
    pub tile_mover: bool,
    pub render_source: &'a str,
    pub render_target: &'a str,
}

impl AppearanceVars<'_> {
    fn mask(&self) -> u32 {
        let mut mask = 0u32;
        if self.alpha.is_some() { mask |= 0x0001 }
        if self.invisibility.is_some() { mask |= 0x0004 }
        if self.pixel.is_some() { mask |= 0x0008 }
        if self.glide_size.is_some() { mask |= 0x0010 }
        if self.transform.is_some() { mask |= 0x0020 }
        if self.color.is_some() { mask |= 0x0040 }
        if self.blend_mode.is_some() { mask |= 0x0100 }
        if self.plane.is_some() { mask |= 0x0200 }
        if self.tile_mover { mask |= 0x4000 }
        if !self.render_source.is_empty() || !self.render_target.is_empty() { mask |= 0x1000 }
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
        if let Some(alpha) = self.alpha { w.u8(alpha); }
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
        if self.tile_mover { w.u8(1); }
    }
}

fn head_and_tail(template: &[u8]) -> Option<(&[u8], u8)> {
    let mut r = Reader::new(template);
    r.u32le()?; // template appearance id
    let _name = r.cstr()?;
    let mouse = r.u8()?;
    let _icon = r.u32le()?;
    let _state = r.cstr()?;
    let _short = r.cstr()?;
    Some((&template[r.p..], mouse))
}

/// Build one 0x0026 body from a captured stock template plus VM-derived fields.
pub fn appearance(p: &AppearanceParams<'_>) -> Option<Vec<u8>> {
    let (template_tail, mouse) = head_and_tail(p.template)?;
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
    let trailer = if tail.ends_with(&[0x00, 0x02, 0x01]) { 3 } else { 2 };
    let layer_at = tail.len().checked_sub(4 + trailer)?;
    if let Some(layer) = p.layer {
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
    // Every captured template has empty overlay and underlay lists (two zero
    // counts) between the verbs and the layer.
    let layered = !p.overlays.is_empty() || !p.underlays.is_empty();
    if layered && tail.get(23..layer_at) != Some(&[0u8; 4][..]) {
        return None;
    }
    let mut w = Writer::with_capacity(
        p.name.len() + p.icon_state.len() + p.short.len() + tail.len() + p.verbs.len() * 4 + 2,
    );
    w.u32le(p.id).cstr(p.name).u8(mouse).u32le(p.icon)
        .cstr(p.icon_state).cstr(p.short)
        .raw(&tail[..21])
        .u16le(p.verbs.len() as u16);
    for &verb in p.verbs {
        w.u32le(u32::from(verb));
    }
    let rest = if layered {
        put_layered(&mut w, p.overlays, false);
        put_layered(&mut w, p.underlays, true);
        layer_at
    } else {
        23
    };
    if p.screen_loc.is_some() || p.vars.is_some() {
        let empty = AppearanceVars::default();
        let vars = p.vars.unwrap_or(&empty);
        w.raw(&tail[rest..layer_at + 4]);
        w.cstr(p.screen_loc.unwrap_or(""));
        vars.write(&mut w);
    } else {
        w.raw(&tail[rest..]);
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

    #[test]
    fn overlays_are_layer_sorted_and_parsed_back() {
        let overlays = [(20, 5.0), (21, -1.0), (22, 5.0), (23, -2.0)];
        let underlays = [(30, 1.0), (31, 1.0), (32, 0.5)];
        let got = appearance(&AppearanceParams {
            template: world::APP_OBSTACLE,
            id: 9,
            name: "player",
            icon: 1,
            icon_state: "player",
            short: "p",
            dir: 2,
            layer: Some(3.0),
            verbs: &[7],
            overlays: &overlays,
            underlays: &underlays,
            ..Default::default()
        }).unwrap();
        // Stable by layer; underlays are taken back to front first.
        assert_eq!(referenced_appids(&got), vec![23, 21, 20, 22, 32, 31, 30]);
        let plain = appearance(&AppearanceParams {
            template: world::APP_OBSTACLE,
            id: 9,
            name: "player",
            icon: 1,
            icon_state: "player",
            short: "p",
            dir: 2,
            layer: Some(3.0),
            verbs: &[7],
            ..Default::default()
        }).unwrap();
        assert!(referenced_appids(&plain).is_empty());
        assert_eq!(got.len(), plain.len() + 7 * 4);
        // The layer, screen_loc and var mask follow the lists unchanged.
        assert!(got.ends_with(&plain[plain.len() - 6..]));
    }
}
