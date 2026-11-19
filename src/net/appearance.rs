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

#[derive(Clone, Debug)]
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

    // The layer is the last f32 before a small type-specific trailer. Areas
    // carry three trailing bytes; every other captured kind carries two.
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
    w.raw(&tail[23..]);
    Some(w.into_vec())
}

/// Short label stock DS puts after icon_state: the icon state's first byte, or
/// the atom name's first byte when the atom has no icon state.
pub fn short_label(icon_state: &str, name: &str) -> String {
    let source = if icon_state.is_empty() { name } else { icon_state };
    source.chars().next().map(|c| c.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::world;

    fn check(template: &[u8], id: u32, name: &str, icon: u32, state: &str, short: &str, dir: u8, layer: f32) {
        let got = appearance(&AppearanceParams {
            template, id, name, icon, icon_state: state, short, dir, layer: Some(layer), verbs: &[],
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
    fn short_label_matches_stock() {
        assert_eq!(short_label("player", "Astelyth"), "p");
        assert_eq!(short_label("", "client"), "c");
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
        }).unwrap();
        // The tail starts at byte 19 in APP_CLIENT, so the verb count is at 40.
        assert_eq!(&got[40..42], &2u16.to_le_bytes());
        assert_eq!(&got[42..50], &[
            0x34, 0x12, 0x00, 0x00, 0x78, 0x56, 0x00, 0x00,
        ]);
        assert_eq!(got.len(), world::APP_CLIENT.len() + 8);
    }
}
