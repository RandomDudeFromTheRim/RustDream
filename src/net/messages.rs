//! Encoders for the s2c messages the server emits, and parsers for the c2s
//! messages it handles. Formats follow Fugue's `proto/dec_s2c_*` decoders and
//! `net/session.cpp` handlers.

use super::bytes::{le32, Reader, Writer};

pub const S2C_HANDSHAKE: u16 = 0x0001;
pub const S2C_WORLDSTATE: u16 = 0x0007;
pub const S2C_INVIEW: u16 = 0x0008;
pub const S2C_REFBIND: u16 = 0x0009;
/// Obj-table appearance bind, the `0x0009` shape for the obj table.
pub const S2C_OBJBIND: u16 = 0x0024;
/// "Gone" answers to the atom-table poll: free these mob / obj ids.
pub const S2C_MOB_GONE: u16 = 0x006e;
pub const S2C_OBJ_GONE: u16 = 0x006f;
pub const S2C_RESLIST: u16 = 0x000e;
pub const S2C_CONFIG: u16 = 0x003b;
pub const S2C_APPEARANCE: u16 = 0x0026;
/// Plain `target << text` output: [value\n\0], with no skin control.
pub const S2C_TEXT_OUTPUT: u16 = 0x0027;
pub const S2C_TURFGRID: u16 = 0x0020;
/// Targeted turf/area cell refresh: `[count][cells][looks RLE][regs RLE]`.
pub const S2C_CELL_REFRESH: u16 = 0x00f1;
/// vis_contents of turfs, objs and mobs (`super::vis`).
pub const S2C_VIS_REFRESH: u16 = 0x00d8;
pub const S2C_CLIENTBIND: u16 = 0x0038;
pub const S2C_MAPGRID: u16 = 0x0061;
pub const S2C_FLICK_STATE: u16 = 0x006c;
// s2c 0x001e is the world-reboot frame (DreamSeeker reconnects on it); a kick
// is a plain socket shutdown.
/// `[reason u16]` (+ `[version u32]` for reasons 4 and 5), then DD ends the link.
pub const S2C_QUIT: u16 = 0x0000;
pub const S2C_KEEPALIVE: u16 = 0x0016;
/// `[u32 per member of the client mob's group]`, answering c2s 0x0019.
pub const S2C_GROUP: u16 = 0x0018;
/// `[area u32][appid u32]` / `[area u32]`, answering c2s 0x0085.
pub const S2C_AREA_APPEARANCE: u16 = 0x0086;
pub const S2C_AREA_GONE: u16 = 0x0087;
pub const S2C_SYNC_MARKER: u16 = 0x0090;
pub const S2C_CONNECTION_TEST: u16 = 0x00bf;
pub const S2C_INPUT_RESOLVED: u16 = 0x0039;
pub const S2C_INPUT_CHOICES: u16 = 0x003f;
pub const S2C_INPUT_PROMPT: u16 = 0x0062;
pub const S2C_STAT_PANEL: u16 = 0x006a;
/// `target << sound(...)`: play/update a sound on a client channel.
pub const S2C_SOUND: u16 = 0x006d;
pub const S2C_SELFREF: u16 = 0x0071;
pub const S2C_BROWSE: u16 = 0x0084;
pub const S2C_ALERT: u16 = 0x0092;
pub const S2C_RESOURCE: u16 = 0x009f;
pub const S2C_OUTPUT: u16 = 0x00a7;
pub const S2C_WINSET: u16 = 0x00a8;
pub const S2C_WINGET: u16 = 0x00a9;
pub const S2C_SKIN_TEXT: u16 = 0x00af;
pub const S2C_SKIN_RES: u16 = 0x00ef;
pub const S2C_CLIENT_READY: u16 = 0x00cd;
pub const S2C_FLICK_TARGET: u16 = 0x00c7;
pub const S2C_HUD: u16 = 0x0076;
pub const S2C_BROWSE_RSC: u16 = 0x00fe;

pub const C2S_HANDSHAKE: u16 = 0x0001;
pub const C2S_INPUT: u16 = 0x0002;
/// Atom-table poll: `[id u32]...` of mob ids / obj ids the client wants
/// re-bound (Fugue `model/resync.h`).
pub const C2S_POLL_MOBS: u16 = 0x000b;
pub const C2S_POLL_OBJS: u16 = 0x003d;
/// Client request for verb definitions it saw in an appearance but has not
/// received yet. The body is a list of little-endian u32 proc ids.
pub const C2S_VERB_REQUEST: u16 = 0x0010;
pub const C2S_KEEPALIVE: u16 = 0x0016;
pub const C2S_LOGIN: u16 = 0x001a;
pub const C2S_CERT_ANSWER: u16 = 0x0036;
pub const C2S_INPUT_RESOLVE: u16 = 0x0063;
pub const C2S_INPUT_EXPAND: u16 = 0x0064;
pub const C2S_RESDECLARE: u16 = 0x003c;
pub const C2S_RESOURCE: u16 = 0x009f;
pub const C2S_TOPIC: u16 = 0x0081;
pub const C2S_IDLE_REPLY: u16 = 0x0090;
pub const C2S_PRODUCED: u16 = 0x00b7;
/// Single mob / obj resync: one u32 id, answered like the 0x000b/0x003d poll.
pub const C2S_RESYNC_MOB: u16 = 0x0004;
pub const C2S_RESYNC_OBJ: u16 = 0x0005;
/// Bare u32 appearance ids the client lacks (0x000c), or one id (0x0023).
pub const C2S_APPEARANCE_REQUEST: u16 = 0x000c;
pub const C2S_APPEARANCE_REQUEST_ONE: u16 = 0x0023;
/// Bare u32 appearance ids the client dropped from its cache.
pub const C2S_APPEARANCE_DROPPED: u16 = 0x0073;
pub const C2S_CLIENT_RATE: u16 = 0x0017;
pub const C2S_GROUP_REQUEST: u16 = 0x0019;
pub const C2S_AREA_QUERY: u16 = 0x0085;
/// Prompt sync marker, echoed back as s2c 0x0090.
pub const C2S_SYNC_MARKER: u16 = 0x008f;
pub const C2S_CONNECTION_TEST: u16 = 0x00bf;

/// Server protocol version and minimum client version DD 516 reports (the
/// `0x0204` / `0x01ea` words of `0x003b`); a client below the minimum is
/// refused at its `0x0001`.
pub const SERVER_PROTOCOL_VERSION: u16 = 516;
pub const MIN_CLIENT_VERSION: u32 = 490;

/// DD's `0x0000` quit reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum QuitReason {
    Unexpected = 2,
    VersionTooNew = 4,
    VersionTooOld = 5,
}

/// Whether DD 516 has a handler for this c2s id on a logged-in link (its
/// in-game dispatcher plus the link-level ids). Any other id ends the link
/// with reason 2.
pub fn dd_handles_c2s(typ: u16) -> bool {
    matches!(
        typ,
        // In-game dispatcher.
        0x02 | 0x03 | 0x04 | 0x05 | 0x0b | 0x0c | 0x0d | 0x10 | 0x16 | 0x17 | 0x19 | 0x1d | 0x1e
            | 0x23 | 0x2a | 0x2d | 0x39 | 0x3a | 0x3c | 0x3d | 0x3f | 0x5f | 0x62 | 0x63 | 0x64
            | 0x67 | 0x69 | 0x6a | 0x6b | 0x73 | 0x77 | 0x78 | 0x7c | 0x81 | 0x85 | 0x8f | 0x90
            | 0x92 | 0x9b | 0xa9 | 0xb5 | 0xb7 | 0xfc | 0xfd | 0x100 | 0x101
            // (0xd1, 0xd7 and 0xf5 are accepted only on web-client links.)
            // Link level, any login state.
            | 0x00 | 0x01 | 0x15 | 0x36 | 0x42 | 0x82 | 0x1f | 0x28 | 0x9e | 0x9f | 0xbf | 0xc2
    )
}

/// c2s `0x006b`: the player picked a stat tab.
pub const C2S_STAT_TAB: u16 = 0x006b;

/// `0x006b` body `[u16 index][u8 token][name\0]`. DD reads the token and the
/// name only while bytes remain, so a short body still selects by index.
pub fn parse_stat_tab(body: &[u8]) -> Option<(u16, u8, Option<String>)> {
    let index = u16::from_le_bytes([*body.first()?, *body.get(1)?]);
    let token = body.get(2).copied().unwrap_or(0);
    let name = body.get(3..).filter(|rest| !rest.is_empty()).map(|rest| {
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        String::from_utf8_lossy(&rest[..end]).into_owned()
    });
    Some((index, token, name))
}

// ---------------------------------------------------------------------------
// s2c builders
// ---------------------------------------------------------------------------

/// 0x000e: concatenated [id u32 LE][kind u8], no header.
pub fn res_list(entries: &[(u32, u8)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(entries.len() * 5);
    for &(id, kind) in entries {
        w.u32le(id).u8(kind);
    }
    w.finish()
}

/// 0x00c7: the atom a `flick()` plays on. `aux` is the placement's key/version
/// and `appid` its current appearance id, matching the atom's live `0x0076` or
/// `0x0008` record.
pub fn flick_target(kind: u8, ref_id: u32, aux: u16, appid: u32) -> Vec<u8> {
    let mut w = Writer::with_capacity(11);
    w.u8(kind).u32le(ref_id).u16le(aux).u32le(appid);
    w.finish()
}

/// 0x006c: the icon state a `flick()` temporarily substitutes. The tail names
/// the same atom record as the preceding `0x00c7`, plus the icon resource
/// ordinal already bound to that appearance.
pub fn flick_state(state: &str, kind: u8, ref_id: u32, icon: u32, aux: u16) -> Vec<u8> {
    let mut w = Writer::with_capacity(state.len() + 12);
    w.u8(0).cstr(state).u8(kind).u32le(ref_id).u32le(icon).u16le(aux);
    w.finish()
}

/// BYOND build number carried by the 0x003b body (516.1667).
pub const BYOND_BUILD: u32 = 1667;

/// 0x003b: global config.
///
/// Layout (DD's `ServerSendClientFlags`): `[0:8]` per-flag bytes, `[8:12]`
/// resource count, `[12:16]` FormatFlags (the DMB header flags), `[16:20]` the
/// server protocol version (516) and minimum client version (490) as u16s,
/// then the link's local/listed byte, that byte and FormatFlags `0x20000`,
/// the `client.command_text` cstring, the `/client` `default_verb_category`
/// cstring, an optional is-null byte (only when that cstring is empty), the
/// marker `0xff`, the BYOND build and the DMB compile version.
///
/// Flag bytes 3, 6 and 7 are `!(flags bit 6)`, `flags bit 11` and `flags bit
/// 12`; byte 5 carries `client.show_verb_panel` (DMB flag `0x0400` clears it).
/// Not derived yet: bytes 0-1 (set by flag bits 2/3, else whether `/client`
/// overrides two built-in procs), bytes 2 and 4 (unnamed link fields), the
/// extra flags word DD writes when bit 31 is set, the live command text and
/// the DMB version, which is written as 516.
///
/// The local byte is written as 1; `set_link_local` patches it per connection.
///
/// `None` means the DM value is `null`; `Some("")` means an empty string. Stock
/// DD distinguishes them with the extra byte before `0xff`. Fugue only decodes
/// FormatFlags; the rest of the layout comes from `ServerSendClientFlags`.
pub fn world_config(
    flags: u32,
    resource_count: u32,
    build: u32,
    default_verb_category: Option<&str>,
) -> Vec<u8> {
    let mut w = Writer::with_capacity(48);
    // DMB FormatFlags bit 0x0400 is `client.show_verb_panel = 0`; stock sends
    // byte 5 as 0 in that case and 1 when the panel is shown.
    let show_verb_panel = flags & 0x0400 == 0;
    let bit = |n: u32| ((flags >> n) & 1) as u8;
    w.raw(&[
        0x01, 0x01, 0x01,
        bit(6) ^ 1,
        0x00,
        if show_verb_panel { 1 } else { 0 },
        bit(11),
        bit(12),
    ])
        .u32le(resource_count)
        .u32le(flags)
        .u16le(SERVER_PROTOCOL_VERSION)
        .u16le(MIN_CLIENT_VERSION as u16)
        .u8(1)
        .u8(bit(17))
        .cstr("");
    let category = default_verb_category.unwrap_or("");
    w.cstr(category);
    if category.is_empty() {
        w.u8(if default_verb_category.is_none() { 1 } else { 0 });
    }
    w.u8(0xff)
        .u32le(build)
        .raw(&[0x04, 0x02, 0x00, 0x00]);
    w.into_vec()
}

/// Patch a `world_config` body for one link. DD's local byte is 1 for a
/// local host link (or an address listed in its config) and 0 otherwise; the
/// byte after it repeats it when FormatFlags `0x20000` is set.
pub fn set_link_local(body: &mut [u8], local: bool) {
    let Some(flags) = body.get(12..16).and_then(le32) else { return };
    if body.len() < 22 {
        return;
    }
    body[20] = u8::from(local);
    body[21] = u8::from(local && flags & 0x20000 != 0);
}

/// 0x00c8: `[icon_w u16][icon_h u16][map_format u16]`. The map format is the
/// raw DM constant, so `TILED_ICON_MAP` is `0x8000`.
pub fn tile_size(tile_w: u16, tile_h: u16, map_format: u16) -> Vec<u8> {
    let mut w = Writer::with_capacity(6);
    w.u16le(tile_w).u16le(tile_h).u16le(map_format);
    w.finish()
}

/// 32-character digest stock DD sends after `default` in `0x0072`. Captured
/// from a stock session and replayed: what it hashes is unknown (Fugue reads
/// only the leading world name), so it is not derived from the world.
const WORLD_INFO_DIGEST: &[u8; 32] =
    b"2f31c93010025e78848bc03c067da24f";

/// 0x0072: world info. The leading cstring is the live `world.name`; the four
/// bytes after the `SR` block are process-specific in stock DD and DreamSeeker
/// ignores them, so a fixed value is sufficient.
pub fn world_info(name: &str) -> Vec<u8> {
    let mut w = Writer::with_capacity(name.len() + 77);
    w.cstr(name);
    w.cstr("SR");
    w.raw(&[0; 9]);
    // Process-specific word from a stock capture; replayed as is.
    w.u32le(0x13d4_f712);
    w.raw(&[0x01, 0x00, 0x00]);
    w.cstr("default");
    w.raw(&[0x04, 0x02, 0x00, 0x00]);
    w.u32le(2);
    w.u32le(1);
    w.raw(WORLD_INFO_DIGEST);
    w.u8(0);
    w.raw(&[0x04, 0x02, 0x00, 0x00]);
    w.into_vec()
}

/// Stock DD sends a zero skin/hub flag word when the world has no hub and 1
/// when it does. The same rule applies to both 0x00ef and 0x00af.
pub fn skin_hub_flags(hub: &str) -> u16 {
    if hub.is_empty() { 0 } else { 1 }
}

/// 0x00ef: the world skin by resource id. 0xffffffff means no .dmf skin.
/// Layout: [resid u32][hub cstring][flags u16].
pub fn skin_resource(res_id: u32, hub: &str, flags: u16) -> Vec<u8> {
    let mut w = Writer::with_capacity(8 + hub.len());
    w.u32le(res_id).cstr(hub).u16le(flags);
    w.finish()
}

/// 0x00af: [skin cstring][hub cstring]? [flags u16]?.
pub fn skin_text(dmf: &str, hub: &str, flags: Option<u16>) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(dmf).cstr(hub);
    if let Some(f) = flags {
        w.u16le(f);
    }
    w.finish()
}

/// 0x0027: [value\n\0]. Direct `target << text` has no control string at all.
pub fn output_text(value: &str) -> Vec<u8> {
    let mut w = Writer::with_capacity(value.len() + 2);
    w.raw(value.as_bytes()).u8(b'\n').u8(0);
    w.finish()
}

/// 0x00a7: [value\n\0][control\0]. DM url-encodes `value` before it reaches the
/// wire. This is the `output(msg, control)` / `target << output(...)` form.
pub fn output(value: &str, control: &str) -> Vec<u8> {
    let mut w = Writer::with_capacity(value.len() + control.len() + 3);
    w.raw(value.as_bytes()).u8(b'\n').u8(0);
    w.cstr(control);
    w.finish()
}

/// 0x00a8: [control\0][props\0].
pub fn winset(control: &str, props: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(control).cstr(props);
    w.finish()
}

/// 0x0084: [html\0][params\0][flag u8] (flag 1 closes the window).
pub fn browse(html: &str, params: &str, close: bool) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(html).cstr(params).u8(if close { 1 } else { 0 });
    w.finish()
}

/// 0x00fe: repeating [ordinal u32][name cstring].
pub fn browse_rsc(records: &[(u32, &str)]) -> Vec<u8> {
    let mut w = Writer::new();
    for &(id, name) in records {
        w.u32le(id).cstr(name);
    }
    w.finish()
}

/// 0x0062: [title\0][default\0][message\0][mask u32][filter u8][filterKind u8][id u32].
pub fn input_prompt(title: &str, default: &str, message: &str, mask: u32, filter: u8, kind: u8, id: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(title).cstr(default).cstr(message);
    w.u32le(mask).u8(filter).u8(kind).u32le(id);
    w.finish()
}

/// 0x003f answer to a c2s 0x0064: [count u16][choice\0]*.
pub fn input_choices(choices: &[String]) -> Vec<u8> {
    let mut w = Writer::new();
    w.u16le(choices.len().min(u16::MAX as usize) as u16);
    for choice in choices.iter().take(u16::MAX as usize) {
        w.cstr(choice);
    }
    w.finish()
}

/// 0x0039 answer to a c2s 0x0063: [kind u8][value u32][u32 0].
/// `kind = 0, value = 0xffff` is the null value for a name that is not in the list.
pub fn input_resolved(kind: u8, value: u32) -> Vec<u8> {
    let mut w = Writer::with_capacity(9);
    w.u8(kind).u32le(value).u32le(0);
    w.finish()
}

/// 0x00a9: [control\0][prop\0][reqid u32][flag u8].
pub fn winget_query(control: &str, prop: &str, reqid: u32, flag: u8) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(control).cstr(prop).u32le(reqid).u8(flag);
    w.finish()
}

/// Reply to a c2s 0x00a9: [value\0][reqid u32 LE], backslashes doubled.
#[cfg(test)]
pub fn winget_reply(value: &str, reqid: u32) -> Vec<u8> {
    let mut w = Writer::new();
    for c in value.chars() {
        if c == '\\' {
            w.u8(b'\\');
        }
        let mut buf = [0u8; 4];
        w.raw(c.encode_utf8(&mut buf).as_bytes());
    }
    w.u8(0).u32le(reqid);
    w.finish()
}

/// 0x0092: [id u32][message\0][title\0][count u16][button\0]*count.
/// DreamDaemon always writes three slots, padding unused buttons with empty strings.
pub fn alert_request(id: u32, message: &str, title: &str, buttons: &[String]) -> Vec<u8> {
    let mut w = Writer::new();
    w.u32le(id).cstr(message).cstr(title);
    let mut slots: Vec<&str> = buttons.iter().map(String::as_str).collect();
    slots.truncate(3);
    while slots.len() < 3 {
        slots.push("");
    }
    w.u16le(3);
    for button in slots {
        w.cstr(button);
    }
    w.finish()
}

/// The fields of one sound play, before encoding.
#[derive(Clone, Copy, Debug)]
pub struct SoundFields {
    pub resource_id: u32,
    pub repeat: u8,
    pub wait: u8,
    pub channel: u8,
    /// `Some` when the caller used a wide (1..1024) channel.
    pub channel_wide: Option<u16>,
    pub volume: u16,
    pub pan: i16,
    pub frequency: f32,
    pub priority: u8,
    pub status: u8,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub falloff: f32,
}

/// s2c 0x006d. Layout per Fugue's `dec_s2c_006d_sound.cpp`:
/// `[resID u32][repeat u8][wait u8][channel u8][volume u16]`, then a marker byte:
/// `0x01` → pan u16, frequency f32, priority u8, status u8, environment i8;
/// `0x02` → x/y/z/falloff f32; `0x10` → wide channel u16. Markers combine.
pub fn sound_play(s: &SoundFields) -> Vec<u8> {
    let mut marker = 0u8;
    if s.pan != 0 || s.frequency != 0.0 || s.priority != 0 || s.status != 0 {
        marker |= 0x01;
    }
    if s.x != 0.0 || s.y != 0.0 || s.z != 0.0 || s.falloff != 0.0 {
        marker |= 0x02;
    }
    if s.channel_wide.is_some() {
        marker |= 0x10;
    }
    let mut w = Writer::with_capacity(32);
    w.u32le(s.resource_id)
        .u8(s.repeat)
        .u8(s.wait)
        .u8(s.channel)
        .u16le(s.volume)
        .u8(marker);
    if marker & 0x01 != 0 {
        w.u16le(s.pan as u16)
            .f32le(s.frequency)
            .u8(s.priority)
            .u8(s.status)
            .u8(0); // environment: spatial, not reverb-only
    }
    if marker & 0x02 != 0 {
        w.f32le(s.x).f32le(s.y).f32le(s.z).f32le(s.falloff);
    }
    if let Some(channel) = s.channel_wide {
        w.u16le(channel);
    }
    w.into_vec()
}

/// A choice as stock DreamSeeker names it to the server in c2s 0x0063:
/// DM-escape the text, write spaces as `-`, and append one trailing space.
pub fn input_choice_text(choice: &str) -> String {
    let escaped: String = choice.chars().filter(|&c| c != '\r').flat_map(|c| {
        if c == '\t' {
            "\\t".chars().collect::<Vec<_>>()
        } else if c == '\n' {
            "\\n".chars().collect::<Vec<_>>()
        } else if c == '\\' || c == '"' || c == '\'' {
            vec!['\\', c]
        } else {
            vec![c]
        }
    }).collect();
    let mut named = escaped.replace(' ', "-");
    named.push(' ');
    named
}

// ---------------------------------------------------------------------------
// c2s parsers
// ---------------------------------------------------------------------------

/// c2s 0x003c: concatenated declaration ordinals (u32 LE).
pub fn parse_res_declare(body: &[u8]) -> Vec<u32> {
    body.chunks_exact(4).filter_map(le32).collect()
}

#[derive(Clone, Debug)]
pub struct ResourcePull {
    pub rid: u32,
    pub next_pkt: u32,
}

/// c2s 0x009f pull. Two forms occur in stock captures:
///
/// * `load_rsc` bundles: `[rid u32][ffffffff u32][00 u8][next_pkt u32]`
/// * single-file pushes: `[rid u32][ffffffff u32][next_pkt u8]`
///
/// Accept both; the offer's `##action=load_rsc` params decide which one the
/// desktop client sends, but the parser should not have to guess.
pub fn parse_resource_pull(body: &[u8]) -> Option<ResourcePull> {
    if body.len() < 9 {
        return None;
    }
    let mut r = Reader::new(body);
    let rid = r.u32le()?;
    if r.u32le()? != 0xffff_ffff {
        return None;
    }
    if body.len() >= 13 && body[8] == 0 {
        let _marker = r.u8()?;
        let next_pkt = r.u32le()?;
        Some(ResourcePull { rid, next_pkt })
    } else {
        Some(ResourcePull { rid, next_pkt: r.u8()? as u32 })
    }
}

#[derive(Clone, Debug)]
#[cfg(test)]
pub struct WingetRequest {
    pub control: String,
    pub prop: String,
    pub req_id: u32,
    pub flag: u8,
}

#[cfg(test)]
pub fn parse_winget(body: &[u8]) -> Option<WingetRequest> {
    let mut r = Reader::new(body);
    let control = r.cstr_lossy()?;
    let prop = r.cstr_lossy()?;
    let req_id = r.u32le()?;
    let flag = r.u8().unwrap_or(0);
    Some(WingetRequest { control, prop, req_id, flag })
}

/// A decoded `input()`/`alert()` answer. `Choice` is the `(kind, value)` pair
/// the server handed back in `0x0039` for an `in <list>` pick.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptAnswer {
    Text(String),
    Num(f32),
    Null,
    /// An in-list choice resolved to the index the VM registered in wire order.
    Index(usize),
    /// Raw server value, kept for parsers/tests; the net loop maps it to `Index`.
    Choice { kind: u8, value: u32 },
}

#[derive(Clone, Debug)]
pub struct PromptReply {
    pub id: u32,
    pub answer: PromptAnswer,
}

/// c2s 0x0092: [id u32][answer\0].
pub fn parse_alert_reply(body: &[u8]) -> Option<PromptReply> {
    let mut r = Reader::new(body);
    let id = r.u32le()?;
    let answer = r.cstr_lossy()?;
    Some(PromptReply { id, answer: PromptAnswer::Text(answer) })
}

/// c2s 0x0062: [kind u8][value][id u32]. Text (kind 2) is DM-escaped, num
/// (kind 1) is an f32, and kind 0 carries either the null ref or a server
/// value from an in-list resolution.
pub fn parse_input_reply(body: &[u8]) -> Option<PromptReply> {
    let mut r = Reader::new(body);
    let kind = r.u8()?;
    let answer = match kind {
        0x02 => {
            let raw = r.cstr_lossy()?;
            PromptAnswer::Text(unescape_input_text(&raw))
        }
        0x01 => PromptAnswer::Num(f32::from_bits(r.u32le()?)),
        0x00 => {
            let value_kind = r.u8()?;
            let value = r.u32le()?;
            if value_kind == 0 && value == 0x0000_ffff {
                PromptAnswer::Null
            } else {
                PromptAnswer::Choice { kind: value_kind, value }
            }
        }
        _ => return None,
    };
    let id = r.u32le()?;
    Some(PromptReply { id, answer })
}

/// c2s 0x0064: [00][id u32][u32 0], asking for an in-list prompt's choices.
pub fn parse_input_expand(body: &[u8]) -> Option<u32> {
    if body.first() != Some(&0) {
        return None;
    }
    if body.get(5..9).is_some_and(|tail| tail != [0, 0, 0, 0]) {
        return None;
    }
    le32(body.get(1..5)?)
}

#[derive(Clone, Debug)]
pub struct InputResolveRequest {
    pub choice: String,
    pub id: u32,
}

/// c2s 0x0063: [choice\0][id u32][u32 0].
pub fn parse_input_resolve(body: &[u8]) -> Option<InputResolveRequest> {
    let mut r = Reader::new(body);
    let choice = r.cstr_lossy()?;
    let id = r.u32le()?;
    if r.u32le()? != 0 {
        return None;
    }
    Some(InputResolveRequest { choice, id })
}

/// Reverse of `encodeInputText`: stock DreamSeeker escapes backslash, quotes,
/// tab and newline; any other backslash pair drops the backslash.
fn unescape_input_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => {}
            Some(other) => out.push(other),
            None => break,
        }
    }
    out
}

/// One argument of a c2s `0x0002` verb frame. The tags match stock
/// DreamSeeker/Fugue `encodeVerb`: text, number, or an atom reference.
#[derive(Clone, Debug)]
pub enum VerbArg {
    Text(String),
    Number(f32),
    Atom { kind: u8, ref_id: u32, x: u16, y: u16 },
}

/// c2s 0x0002 unified input. The verb shape sent by stock DreamSeeker 516 is
/// `[02 00][id u16][reserved u16][src kind u8][src ref u32][argc u8][args...]`;
/// `id` is the DMB proc index advertised by the `0x0011` verb frames.
/// One value in a c2s mouse command. Stock DreamSeeker encodes `location` as
/// either an atom reference (tag 0) or a text string (tag 2, for secondary map
/// controls and `screen_loc` names).
#[derive(Clone, Debug)]
pub enum MouseValue {
    Atom { kind: u8, ref_id: u32, x: u16, y: u16 },
    Number(f32),
    Text(String),
}

/// A decoded c2s `0x0002` mouse command. Fugue's `proto/enc_c2s_0002_input.cpp`
/// documents the core shape: `[sub][00 ff ff][over ref][argc][location][control]
/// [params]`. DreamSeeker 516.1667 inserts two extra `00` bytes after the
/// `ff ff` prefix (516.1684 captures do not); the padding variants are all
/// accepted and must consume the whole body. Subtypes 3/4/5/6 are
/// Click/DblClick/MouseUp/MouseDown and 8 is hover; subtype 7
/// (drag/drop/wheel) has a different tail.
#[derive(Clone, Debug)]
pub struct MouseCommand {
    pub sub: u8,
    pub over: MouseValue,
    pub location: MouseValue,
    pub control: String,
    pub params: String,
}

#[derive(Clone, Debug)]
pub enum InputCommand {
    Move { dir: u8 },
    Verb { id: u16, src_kind: u8, src_ref: u32, args: Vec<VerbArg> },
    Mouse(MouseCommand),
    Other,
}

fn read_atom_ref(r: &mut Reader<'_>) -> Option<MouseValue> {
    let kind = r.u8()?;
    if kind == 3 {
        Some(MouseValue::Atom { kind, ref_id: 0, x: r.u16le()?, y: r.u16le()? })
    } else {
        Some(MouseValue::Atom { kind, ref_id: r.u32le()?, x: 0, y: 0 })
    }
}

fn read_mouse_value(r: &mut Reader<'_>) -> Option<MouseValue> {
    match r.u8()? {
        0 => read_atom_ref(r),
        1 => Some(MouseValue::Number(f32::from_bits(r.u32le()?))),
        2 => Some(MouseValue::Text(r.cstr_lossy()?)),
        _ => None,
    }
}

fn mouse_text(value: MouseValue) -> Option<String> {
    match value {
        MouseValue::Text(text) => Some(text),
        // A null atom is how stock encodes an absent control/location.
        MouseValue::Atom { kind: 0, .. } => Some(String::new()),
        _ => None,
    }
}

fn parse_mouse_at(body: &[u8], sub: u8, padding: usize) -> Option<MouseCommand> {
    let mut r = Reader::new(body);
    if r.u8()? != sub || r.take(3)? != [0x00, 0xff, 0xff] {
        return None;
    }
    // 516.1667 pads the prefix with two zero bytes before the `over` atom ref;
    // 516.1684 (Fugue's captures) goes straight from `ff ff` to the ref.
    for _ in 0..padding {
        if r.u8()? != 0x00 {
            return None;
        }
    }
    let over = read_atom_ref(&mut r)?;
    if r.u8()? != 3 {
        return None;
    }
    let location = read_mouse_value(&mut r)?;
    let control = mouse_text(read_mouse_value(&mut r)?)?;
    let params = mouse_text(read_mouse_value(&mut r)?)?;
    if !r.is_empty() {
        return None;
    }
    Some(MouseCommand { sub, over, location, control, params })
}

fn parse_mouse(body: &[u8], sub: u8) -> Option<MouseCommand> {
    for padding in [2, 1, 0] {
        if let Some(command) = parse_mouse_at(body, sub, padding) {
            return Some(command);
        }
    }
    None
}

pub fn parse_input(body: &[u8]) -> Option<InputCommand> {
    let sub = *body.first()?;
    match sub {
        0 => Some(InputCommand::Move { dir: *body.get(2).unwrap_or(&0) }),
        2 => {
            let mut r = Reader::new(body);
            if r.u8()? != 0x02 || r.u8()? != 0x00 {
                return None;
            }
            let id = r.u16le()?;
            let _reserved = r.u16le()?;
            let src_kind = r.u8()?;
            let src_ref = r.u32le()?;
            let argc = r.u8()? as usize;
            let mut args = Vec::with_capacity(argc);
            for _ in 0..argc {
                let tag = r.u8()?;
                args.push(match tag {
                    0x02 => VerbArg::Text(r.cstr_lossy()?),
                    0x01 => VerbArg::Number(f32::from_bits(r.u32le()?)),
                    0x03 => VerbArg::Atom { kind: tag, ref_id: 0, x: r.u16le()?, y: r.u16le()? },
                    kind => VerbArg::Atom { kind, ref_id: r.u32le()?, x: 0, y: 0 },
                });
            }
            Some(InputCommand::Verb { id, src_kind, src_ref, args })
        }
        3..=6 | 8 => parse_mouse(body, sub).map(InputCommand::Mouse),
        _ => Some(InputCommand::Other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_layout() {
        let b = output("hello", "mapwindow.map");
        assert_eq!(b, b"hello\n\0mapwindow.map\0");
    }

    #[test]
    fn plain_output_layout() {
        // Stock DD uses 0x0027 for direct `world << text`: no control cstring.
        assert_eq!(output_text("hello"), b"hello\n\0");
    }

    #[test]
    fn skin_frames_carry_hub_flags() {
        // keymove: skin but no hub, stock ends both skin frames with flags 0.
        assert_eq!(skin_hub_flags(""), 0);
        assert_eq!(skin_resource(0xb5b7_a680, "", skin_hub_flags("")),
                   vec![0x80, 0xa6, 0xb7, 0xb5, 0, 0, 0]);
        assert_eq!(skin_text("abc", "", Some(skin_hub_flags(""))), b"abc\0\0\0\0");

        // TG: hub present, stock ends both skin frames with flags 1.
        assert_eq!(skin_hub_flags("Exadv1.spacestation13"), 1);
        assert_eq!(skin_resource(0x5d600bed, "Exadv1.spacestation13", 1),
                   [&[0xed, 0x0b, 0x60, 0x5d][..], b"Exadv1.spacestation13\0", &[1, 0][..]].concat());
        assert_eq!(skin_text("abc", "hub", Some(1)), b"abc\0hub\0\x01\x00");
    }

    #[test]
    fn flick_frames_match_captures() {
        // Stock TG lobby button (FlickTarget then FlickState).
        assert_eq!(
            flick_target(2, 0x0eb3, 0x18c7, 0x1126),
            vec![0x02, 0xb3, 0x0e, 0x00, 0x00, 0xc7, 0x18, 0x26, 0x11, 0x00, 0x00]
        );
        assert_eq!(
            flick_state("character_setup_enabled", 2, 0x0eb3, 0x0e12, 0x18c7),
            [
                0x00, 0x63, 0x68, 0x61, 0x72, 0x61, 0x63, 0x74, 0x65, 0x72, 0x5f, 0x73, 0x65,
                0x74, 0x75, 0x70, 0x5f, 0x65, 0x6e, 0x61, 0x62, 0x6c, 0x65, 0x64, 0x00, 0x02,
                0xb3, 0x0e, 0x00, 0x00, 0x12, 0x0e, 0x00, 0x00, 0xc7, 0x18,
            ]
        );
        // Fugue's flickz-world obj capture (appid 3, aux 1, icon 0).
        assert_eq!(
            flick_target(2, 0, 1, 3),
            vec![0x02, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            flick_state("f_oz1", 2, 0, 0, 1),
            vec![0x00, 0x66, 0x5f, 0x6f, 0x7a, 0x31, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0]
        );
    }

    #[test]
    fn world_config_layout() {
        let b = world_config(0x61e6_050d, 5203, BYOND_BUILD, Some("Commands"));
        assert_eq!(b.len(), 41);
        assert_eq!(&b[0..8], &[1, 1, 1, 1, 0, 0, 0, 0]);
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), 5203);
        assert_eq!(u32::from_le_bytes(b[12..16].try_into().unwrap()), 0x61e6_050d);
        assert_eq!(&b[16..20], &[0x04, 0x02, 0xea, 0x01]);
        assert_eq!(&b[20..23], &[0x01, 0x01, 0x00]);
        assert_eq!(&b[23..32], b"Commands\0");
        assert_eq!(b[32], 0xff);
        assert_eq!(u32::from_le_bytes(b[33..37].try_into().unwrap()), 1667);
        assert_eq!(&b[37..41], &[0x04, 0x02, 0x00, 0x00]);
    }

    #[test]
    fn world_config_carries_show_verb_panel() {
        // Stock DMBs with the panel enabled use FormatFlags without 0x0400 and
        // send byte 5 = 1. Setting `client.show_verb_panel = 0` adds 0x0400 and
        // clears that byte.
        let shown = world_config(0x0300, 0, BYOND_BUILD, Some("Commands"));
        assert_eq!(shown[5], 1);
        let hidden = world_config(0x0700, 0, BYOND_BUILD, Some("Commands"));
        assert_eq!(hidden[5], 0);
    }

    #[test]
    fn world_config_derives_flag_bytes_and_local() {
        // Bytes 3, 6, 7: !bit6, bit11, bit12. The second local byte needs 0x20000.
        let b = world_config(0x0040 | 0x0800 | 0x1000, 0, BYOND_BUILD, Some(""));
        assert_eq!((b[3], b[6], b[7]), (0, 1, 1));
        assert_eq!(&b[16..22], &[0x04, 0x02, 0xea, 0x01, 1, 0]);
        let mut tg = world_config(0x61e7_252d, 0, BYOND_BUILD, Some("Commands"));
        assert_eq!(&tg[20..23], &[1, 1, 0]);
        set_link_local(&mut tg, false);
        assert_eq!(&tg[20..23], &[0, 0, 0]);
        set_link_local(&mut tg, true);
        assert_eq!(&tg[20..23], &[1, 1, 0]);
    }

    #[test]
    fn unexpected_c2s_ids() {
        assert!(dd_handles_c2s(0x0016));
        assert!(dd_handles_c2s(0x0101));
        assert!(!dd_handles_c2s(0x001a)); // login is only valid before login
        assert!(!dd_handles_c2s(0x00d1)); // web-client links only
        assert!(!dd_handles_c2s(0x0007));
    }

    #[test]
    fn world_config_carries_default_verb_category() {
        let b = world_config(0, 0, BYOND_BUILD, Some("Verbs"));
        assert_eq!(&b[23..29], b"Verbs\0");
        assert_eq!(b[29], 0xff);
        assert_eq!(u32::from_le_bytes(b[30..34].try_into().unwrap()), 1667);

        // Stock emits an extra 0 when the category is the empty string and 1
        // when it is null, so DreamSeeker can hide the verb panel.
        let empty = world_config(0, 0, BYOND_BUILD, Some(""));
        assert_eq!(&empty[23..26], &[0, 0, 0xff]);
        assert_eq!(empty.len(), 34);

        let null = world_config(0, 0, BYOND_BUILD, None);
        assert_eq!(&null[23..26], &[0, 1, 0xff]);
        assert_eq!(null.len(), 34);
    }

    #[test]
    fn tile_size_layout() {
        assert_eq!(tile_size(32, 32, 0), vec![0x20, 0x00, 0x20, 0x00, 0x00, 0x00]);
        assert_eq!(tile_size(64, 48, 0x8000), vec![0x40, 0x00, 0x30, 0x00, 0x00, 0x80]);
    }

    #[test]
    fn world_info_uses_live_name() {
        let b = world_info("Field Base");
        assert_eq!(b.len(), 87);
        assert_eq!(&b[..11], b"Field Base\0");
        let tail = &b[11..];
        assert_eq!(tail.len(), 76);
        assert_eq!(&tail[..12], b"SR\0\0\0\0\0\0\0\0\0\0");
        assert_eq!(u32::from_le_bytes(tail[12..16].try_into().unwrap()), 0x13d4_f712);
        assert_eq!(&tail[19..27], b"default\0");
        assert_eq!(&tail[27..31], &[0x04, 0x02, 0x00, 0x00]);
        assert_eq!(u32::from_le_bytes(tail[31..35].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(tail[35..39].try_into().unwrap()), 1);
        assert_eq!(&tail[39..71], WORLD_INFO_DIGEST);
        assert_eq!(&tail[71..], &[0x00, 0x04, 0x02, 0x00, 0x00]);
    }

    #[test]
    fn world_config_matches_stock_tg_capture() {
        // The 41-byte 0x003b body a stock 516.1667 DreamDaemon sent for TG:
        // 5303 resources, FormatFlags 0x61e7252d, build 1667.
        let b = world_config(0x61e7_252d, 5303, BYOND_BUILD, Some("Commands"));
        assert_eq!(
            b,
            vec![
                0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
                0xb7, 0x14, 0x00, 0x00,
                0x2d, 0x25, 0xe7, 0x61,
                0x04, 0x02, 0xea, 0x01, 0x01, 0x01, 0x00,
                b'C', b'o', b'm', b'm', b'a', b'n', b'd', b's', 0,
                0xff,
                0x83, 0x06, 0x00, 0x00,
                0x04, 0x02, 0x00, 0x00,
            ]
        );
    }

    #[test]
    fn winget_roundtrip() {
        let q = winget_query("mapwindow.map", "style", 7, 1);
        let p = parse_winget(&q).unwrap();
        assert_eq!(p.control, "mapwindow.map");
        assert_eq!(p.prop, "style");
        assert_eq!(p.req_id, 7);
        assert_eq!(p.flag, 1);
        let r = winget_reply(r"a\b", 7);
        assert_eq!(r, b"a\\\\b\0\x07\0\0\0");
    }

    #[test]
    fn resource_pull_parse() {
        let b = super::super::resource::make_pull(0x11223344, 3);
        let p = parse_resource_pull(&b).unwrap();
        assert_eq!(p.rid, 0x11223344);
        assert_eq!(p.next_pkt, 3);
    }

    #[test]
    fn verb_input_layout() {
        // Toggle Status Bar: id 34724, client src, no args.
        let frame = [0x02, 0x00, 0xa4, 0x87, 0, 0, 0x08, 0, 0, 0, 0, 0x00];
        match parse_input(&frame).unwrap() {
            InputCommand::Verb { id, src_kind, src_ref, args } => {
                assert_eq!(id, 34724);
                assert_eq!(src_kind, 8);
                assert_eq!(src_ref, 0);
                assert!(args.is_empty());
            }
            other => panic!("expected verb, got {other:?}"),
        }

        // Say: id 43662, own mob src, one text argument.
        let mut frame = vec![0x02, 0x00, 0x8e, 0xaa, 0, 0, 0x02, 0x4c, 0x0a, 0x00, 0x00, 0x01, 0x02];
        frame.extend_from_slice(b"hello\0");
        match parse_input(&frame).unwrap() {
            InputCommand::Verb { id, src_kind, src_ref, args } => {
                assert_eq!(id, 43662);
                assert_eq!(src_kind, 2);
                assert_eq!(src_ref, 0x0a4c);
                match &args[0] {
                    VerbArg::Text(s) => assert_eq!(s, "hello"),
                    other => panic!("expected text, got {other:?}"),
                }
            }
            other => panic!("expected verb, got {other:?}"),
        }
    }

    #[test]
    fn mouse_input_layout() {
        // Stock 516 click on turf (14,25) from Fugue's secmapmouse capture.
        let mut body = vec![0x03, 0x00, 0xff, 0xff, 0x03, 0x0d, 0x00, 0x18, 0x00, 0x03];
        body.extend_from_slice(&[0x00, 0x03, 0x0d, 0x00, 0x18, 0x00]);
        body.extend_from_slice(b"\x02main.map\0");
        body.extend_from_slice(b"\x02icon-x=16;icon-y=16;left=1;button=left;screen-loc=9:16,7:16\0");
        match parse_input(&body).unwrap() {
            InputCommand::Mouse(mouse) => {
                assert_eq!(mouse.sub, 3);
                assert!(matches!(mouse.over, MouseValue::Atom { kind: 3, x: 13, y: 24, .. }));
                assert!(matches!(mouse.location, MouseValue::Atom { kind: 3, x: 13, y: 24, .. }));
                assert_eq!(mouse.control, "main.map");
                assert_eq!(mouse.params, "icon-x=16;icon-y=16;left=1;button=left;screen-loc=9:16,7:16");
            }
            other => panic!("expected mouse, got {other:?}"),
        }
    }

    #[test]
    fn hover_input_layout() {
        // Fugue's mousehover-world capture: entering obj ref 0 over turf (22,20).
        let mut body = vec![
            0x08, 0x00, 0xff, 0xff, 0x01, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x03, 0x15, 0x00,
            0x13, 0x00,
        ];
        body.extend_from_slice(b"\x02main.map\0");
        body.extend_from_slice(
            b"\x02icon-x=16;icon-y=16;screen-loc=9:16,7:16\0",
        );
        match parse_input(&body).unwrap() {
            InputCommand::Mouse(mouse) => {
                assert_eq!(mouse.sub, 8);
                assert!(matches!(mouse.over, MouseValue::Atom { kind: 1, ref_id: 0, .. }));
                assert!(matches!(mouse.location, MouseValue::Atom { kind: 3, x: 21, y: 19, .. }));
                assert_eq!(mouse.control, "main.map");
                assert_eq!(mouse.params, "icon-x=16;icon-y=16;screen-loc=9:16,7:16");
            }
            other => panic!("expected mouse, got {other:?}"),
        }

        // Pointer leaving the map: over, location and control are null atoms.
        let leave = [
            0x08, 0x00, 0xff, 0xff, 0x00, 0xff, 0xff, 0x00, 0x00, 0x03, 0x00, 0x00, 0xff, 0xff,
            0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00, 0x02, 0x00,
        ];
        match parse_input(&leave).unwrap() {
            InputCommand::Mouse(mouse) => {
                assert_eq!(mouse.sub, 8);
                assert!(matches!(mouse.over, MouseValue::Atom { kind: 0, .. }));
                assert_eq!(mouse.control, "");
                assert_eq!(mouse.params, "");
            }
            other => panic!("expected mouse, got {other:?}"),
        }
    }

    #[test]
    fn mouse_input_layout_516_1667() {
        // Real stock TG click on HUD object 10709 ("View Changelog"), captured
        // from DreamSeeker 516.1667. Its mouse bodies have two extra 00 bytes
        // after the `00 ff ff` prefix compared with Fugue's 516.1684 captures.
        let mut body = vec![
            0x03, 0x00, 0xff, 0xff, 0x00, 0x00, 0x01, 0xd5, 0x29, 0x00, 0x00, 0x03,
            0x00, 0x00, 0xff, 0xff, 0x00, 0x00,
        ];
        body.extend_from_slice(b"\x02mapwindow.map\0");
        body.extend_from_slice(
            b"\x02icon-x=16;icon-y=14;left=1;button=left;screen-loc=10:9,11:28\0",
        );
        match parse_input(&body).unwrap() {
            InputCommand::Mouse(mouse) => {
                assert_eq!(mouse.sub, 3);
                assert!(matches!(
                    mouse.over,
                    MouseValue::Atom { kind: 1, ref_id: 0x29d5, .. }
                ));
                assert!(matches!(mouse.location, MouseValue::Atom { kind: 0, .. }));
                assert_eq!(mouse.control, "mapwindow.map");
                assert_eq!(
                    mouse.params,
                    "icon-x=16;icon-y=14;left=1;button=left;screen-loc=10:9,11:28"
                );
            }
            other => panic!("expected mouse, got {other:?}"),
        }
    }

    #[test]
    fn alert_request_layout() {
        let buttons = vec!["Yes".to_owned(), "No".to_owned()];
        let b = alert_request(7, "msg", "title", &buttons);
        let mut expected = vec![7, 0, 0, 0];
        expected.extend_from_slice(b"msg\0title\0");
        expected.extend_from_slice(&[3, 0]);
        expected.extend_from_slice(b"Yes\0No\0\0");
        assert_eq!(b, expected);
    }

    #[test]
    fn input_frame_layouts() {
        let prompt = input_prompt("T", "D", "M", 0x1080, 0, 0x40, 9);
        let mut expected = b"T\0D\0M\0".to_vec();
        expected.extend_from_slice(&[0x80, 0x10, 0, 0, 0, 0x40, 9, 0, 0, 0]);
        assert_eq!(prompt, expected);

        let choices = input_choices(&["Plain Room".to_owned(), "Twin".to_owned()]);
        let mut expected = vec![2, 0];
        expected.extend_from_slice(b"Plain Room\0Twin\0");
        assert_eq!(choices, expected);

        assert_eq!(input_resolved(0x04, 1), [4, 1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(input_resolved(0, 0xffff), [0, 0xff, 0xff, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn input_choice_text_matches_stock() {
        assert_eq!(input_choice_text("Plain Room"), "Plain-Room ");
        assert_eq!(input_choice_text("Captain's Office"), "Captain\\'s-Office ");
        assert_eq!(input_choice_text("Odd [x] a\\b"), "Odd-[x]-a\\\\b ");
    }

    #[test]
    fn resolve_matches_already_escaped_choice() {
        // DreamSeeker sends listPickText(shown); the server must compare it
        // directly with input_choice_text(shown), not escape the request twice.
        let shown = "Regular Restart";
        let sent = input_choice_text(shown);
        let mut resolve = sent.clone().into_bytes();
        resolve.push(0);
        resolve.extend_from_slice(&41u32.to_le_bytes());
        resolve.extend_from_slice(&[0, 0, 0, 0]);
        let req = parse_input_resolve(&resolve).unwrap();
        assert_eq!(req.choice, "Regular-Restart ");
        assert_eq!(req.choice, input_choice_text(shown));
        assert_ne!(input_choice_text(&req.choice), req.choice);
    }

    #[test]
    fn prompt_reply_parsing() {
        let mut text = vec![2];
        text.extend_from_slice(b"a\\nb\\tc\\\\d\0");
        text.extend_from_slice(&9u32.to_le_bytes());
        let reply = parse_input_reply(&text).unwrap();
        assert_eq!(reply.id, 9);
        assert_eq!(reply.answer, PromptAnswer::Text("a\nb\tc\\d".into()));

        let mut num = vec![1];
        num.extend_from_slice(&42.5f32.to_bits().to_le_bytes());
        num.extend_from_slice(&7u32.to_le_bytes());
        assert_eq!(parse_input_reply(&num).unwrap().answer, PromptAnswer::Num(42.5));

        let mut null = vec![0, 0];
        null.extend_from_slice(&0x0000_ffffu32.to_le_bytes());
        null.extend_from_slice(&3u32.to_le_bytes());
        assert_eq!(parse_input_reply(&null).unwrap().answer, PromptAnswer::Null);

        let mut value = vec![0, 0x06];
        value.extend_from_slice(&0x1b7u32.to_le_bytes());
        value.extend_from_slice(&3u32.to_le_bytes());
        assert_eq!(
            parse_input_reply(&value).unwrap().answer,
            PromptAnswer::Choice { kind: 0x06, value: 0x1b7 }
        );

        let mut alert = 4u32.to_le_bytes().to_vec();
        alert.extend_from_slice(b"Yes\0");
        let reply = parse_alert_reply(&alert).unwrap();
        assert_eq!(reply.id, 4);
        assert_eq!(reply.answer, PromptAnswer::Text("Yes".into()));
    }

    #[test]
    fn prompt_request_parsing() {
        let mut expand = vec![0];
        expand.extend_from_slice(&11u32.to_le_bytes());
        expand.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(parse_input_expand(&expand), Some(11));

        let mut resolve = b"Plain-Room \0".to_vec();
        resolve.extend_from_slice(&11u32.to_le_bytes());
        resolve.extend_from_slice(&[0, 0, 0, 0]);
        let req = parse_input_resolve(&resolve).unwrap();
        assert_eq!(req.id, 11);
        assert_eq!(req.choice, "Plain-Room ");
    }
}
