//! Stock TG login-session fixture.
//!
//! This is a decrypted capture of stock DreamDaemon 516.1667 bringing the real
//! `tgstation.dmb` up to the new-player lobby. It is used only for the server
//! messages that the modular VM does not currently produce: skin/macros, browse
//! windows, winset, verbs, output, client-bound UI appearances and their binds.
//! The incremental `0x000e` resource declarations are part of the same capture;
//! resource payloads are served from the real DMB cache instead. The map, atoms
//! and movement still come from `wire::WireWorld`.

/// First half of the login sequence, sent after the client's `0x00b7`.
pub const LOGIN_A: &[u8] = include_bytes!("tg_login_a.bin");

/// Second half, sent after the client's `0x0019` refresh acknowledgement.
pub const LOGIN_B: &[u8] = include_bytes!("tg_login_b.bin");

/// Exact stock `0x003b` and `0x00ef` bodies. These carry TG's format flags and
/// the .dmf skin resource id, so substituting generic minimal-world values
/// makes the client skip its resource download and read invalid icon ordinals.
pub const INIT_CONFIG: &[u8] = include_bytes!("tg_init_config.bin");
pub const INIT_SKIN_RES: &[u8] = include_bytes!("tg_init_skin.bin");

/// Initial `0x00a7` / `0x00a8` burst sent by stock DD after the tgui browsers
/// report `ready`. It seeds the chat log, asset mappings, chat props, verb list
/// and status panel; without it the browsers stay blank even though the skin
/// itself renders correctly.
pub const TOPIC_INIT: &[u8] = include_bytes!("tg_topic_init.bin");

/// Ordered `(resource id u32 LE, kind u8)` manifest captured from every stock
/// `0x000e` frame. DreamSeeker assigns appearance icon ordinals from this
/// order, so it is the authority whenever every entry is available locally.
pub const RES_MANIFEST: &[u8] = include_bytes!("tg_manifest.bin");

/// The first two stock declarations are sent before `0x00cd`; everything after
/// this count is appended incrementally while the lobby loads.
pub const RES_INITIAL: usize = 7324;

/// Exact sizes of those first two `0x000e` frames.
pub const RES_INITIAL_CHUNKS: &[usize] = &[6400, 924];

/// Visit each captured manifest entry in stock ordinal order.
pub fn for_each_manifest_entry(mut f: impl FnMut(u32, u8)) {
    let mut blob = RES_MANIFEST;
    while blob.len() >= 5 {
        let id = u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]);
        let kind = blob[4];
        f(id, kind);
        blob = &blob[5..];
    }
}

/// Stock DD places the new-player client's eye at this tile while the lobby is
/// showing. The captured empty viewport grids are centred on it.
pub const LOBBY_X: u16 = 238;
pub const LOBBY_Y: u16 = 238;

fn read_cstr<'a>(data: &'a [u8], at: &mut usize) -> &'a [u8] {
    let end = data.get(*at..)
        .and_then(|rest| rest.iter().position(|&b| b == 0))
        .map(|n| *at + n)
        .unwrap_or(data.len());
    let value = data.get(*at..end).unwrap_or(&[]);
    *at = (end + 1).min(data.len());
    value
}

/// Visit each captured `0x0011` verb frame: `(proc id, name, category, tail)`.
/// `tail` is the stock argument descriptor after the three cstrings. The id is
/// from the capture's DMB, so a different DMB must remap it before dispatching
/// a client's verb invocation.
pub fn for_each_verb_frame(mut f: impl FnMut(u16, &str, &str, &[u8])) {
    for_each_frame(LOGIN_A, |typ, body| {
        if typ != 0x0011 || body.len() < 4 {
            return;
        }
        let id = u16::from_le_bytes([body[0], body[1]]);
        let mut at = 4;
        let name = read_cstr(body, &mut at);
        let _desc = read_cstr(body, &mut at);
        let category = read_cstr(body, &mut at);
        f(
            id,
            std::str::from_utf8(name).unwrap_or(""),
            std::str::from_utf8(category).unwrap_or(""),
            body.get(at..).unwrap_or(&[]),
        );
    });
}

/// Each record is `[type u16 LE][body length u16 LE][body]`.
pub fn for_each_frame(mut blob: &[u8], mut f: impl FnMut(u16, &[u8])) {
    while blob.len() >= 4 {
        let typ = u16::from_le_bytes([blob[0], blob[1]]);
        let len = u16::from_le_bytes([blob[2], blob[3]]) as usize;
        blob = &blob[4..];
        if blob.len() < len {
            break;
        }
        f(typ, &blob[..len]);
        blob = &blob[len..];
    }
}

#[cfg(test)]
mod tests {
    use super::for_each_verb_frame;

    #[test]
    fn captured_ooc_verb_has_text_argument() {
        let mut found = false;
        for_each_verb_frame(|_id, name, category, tail| {
            if name == "OOC" && category == "OOC" {
                assert_eq!(tail, &[0xff, 0x00, 0x04, 0x01, 0x04, 0x00, 0x00, 0x00, 0x7d, 0x01]);
                found = true;
            }
        });
        assert!(found, "LOGIN_A should contain the OOC verb frame");
    }
}
