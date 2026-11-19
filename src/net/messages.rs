//! Encoders for the s2c messages the server emits, and parsers for the c2s
//! messages it handles. Formats follow Fugue's `proto/dec_s2c_*` decoders and
//! `net/session.cpp` handlers.

use super::bytes::{le32, Reader, Writer};

pub const S2C_SESSION_END: u16 = 0x0000;
pub const S2C_HANDSHAKE: u16 = 0x0001;
pub const S2C_WORLDSTATE: u16 = 0x0007;
pub const S2C_INVIEW: u16 = 0x0008;
pub const S2C_REFBIND: u16 = 0x0009;
pub const S2C_RESLIST: u16 = 0x000e;
pub const S2C_CONFIG: u16 = 0x003b;
pub const S2C_APPEARANCE: u16 = 0x0026;
pub const S2C_TURFGRID: u16 = 0x0020;
pub const S2C_CLIENTBIND: u16 = 0x0038;
pub const S2C_MAPGRID: u16 = 0x0061;
pub const S2C_DISCONNECT: u16 = 0x001e;
pub const S2C_HUB_CHALLENGE: u16 = 0x001c;
pub const S2C_INPUT_PROMPT: u16 = 0x0062;
pub const S2C_STAT_PANEL: u16 = 0x006a;
pub const S2C_SELFREF: u16 = 0x0071;
pub const S2C_BROWSE: u16 = 0x0084;
pub const S2C_IDLE_PROBE: u16 = 0x008f;
pub const S2C_ALERT: u16 = 0x0092;
pub const S2C_RESOURCE: u16 = 0x009f;
pub const S2C_OUTPUT: u16 = 0x00a7;
pub const S2C_WINSET: u16 = 0x00a8;
pub const S2C_WINGET: u16 = 0x00a9;
pub const S2C_SKIN_TEXT: u16 = 0x00af;
pub const S2C_SKIN_RES: u16 = 0x00ef;
pub const S2C_CLIENT_READY: u16 = 0x00cd;
pub const S2C_MEASURE_TEXT: u16 = 0x00fc;
pub const S2C_BROWSE_RSC: u16 = 0x00fe;

pub const C2S_HANDSHAKE: u16 = 0x0001;
pub const C2S_INPUT: u16 = 0x0002;
pub const C2S_KEEPALIVE: u16 = 0x0016;
pub const C2S_LOGIN: u16 = 0x001a;
pub const C2S_CERT_ANSWER: u16 = 0x0036;
pub const C2S_RESDECLARE: u16 = 0x003c;
pub const C2S_RESOURCE: u16 = 0x009f;
pub const C2S_TOPIC: u16 = 0x0081;
pub const C2S_IDLE_REPLY: u16 = 0x0090;
pub const C2S_PRODUCED: u16 = 0x00b7;

// ---------------------------------------------------------------------------
// s2c builders
// ---------------------------------------------------------------------------

/// 0x0000: [reason u16][requiredVersion u32].
pub fn session_end(reason: u16, required_version: u32) -> Vec<u8> {
    let mut w = Writer::with_capacity(6);
    w.u16le(reason).u32le(required_version);
    w.finish()
}

/// 0x000e: concatenated [id u32 LE][kind u8], no header.
pub fn res_list(entries: &[(u32, u8)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(entries.len() * 5);
    for &(id, kind) in entries {
        w.u32le(id).u8(kind);
    }
    w.finish()
}

/// 0x0071: bare u32, the client's own mob ref.
pub fn self_ref(value: u32) -> Vec<u8> {
    value.to_le_bytes().to_vec()
}

/// 0x003b: global config. The 42-byte body below is the one a stock 516.1667
/// DreamDaemon emits for a minimal world; Fugue reads FormatFlags at [12:16].
pub fn world_config(flags: u32) -> Vec<u8> {
    let mut body = vec![
        0x00, 0x00, 0x01, 0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00,
        0x00, 0x21, 0x00, 0x00,
        0x04, 0x02, 0xea, 0x01, 0x00, 0x00, 0x00,
        b'C', b'o', b'm', b'm', b'a', b'n', b'd', b's', 0,
        0xff, 0x83, 0x06, 0x00, 0x00,
        0x04, 0x02, 0x00, 0x00,
    ];
    body[12..16].copy_from_slice(&flags.to_le_bytes());
    body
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

/// 0x00a7: [value\n\0][control\0]. DM url-encodes `value` before it reaches the wire.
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

/// 0x0062: [title\0][default\0][message\0][mask u32][filter u8][kind u8][id u32].
pub fn input_prompt(title: &str, default: &str, message: &str, mask: u32, filter: u8, kind: u8, id: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(title).cstr(default).cstr(message);
    w.u32le(mask).u8(filter).u8(kind).u32le(id);
    w.finish()
}

/// 0x00a9: [control\0][prop\0][reqid u32][flag u8].
pub fn winget_query(control: &str, prop: &str, reqid: u32, flag: u8) -> Vec<u8> {
    let mut w = Writer::new();
    w.cstr(control).cstr(prop).u32le(reqid).u8(flag);
    w.finish()
}

/// Reply to a c2s 0x00a9: [value\0][reqid u32 LE], backslashes doubled.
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

/// Minimal 0x0092 alert request: [id u32][title\0][message\0].
pub fn alert_request(id: u32, title: &str, message: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.u32le(id).cstr(title).cstr(message);
    w.finish()
}

/// Reply to a c2s measure-text request: [w u16][h u16][id u32].
pub fn measure_text_reply(w: u16, h: u16, id: u32) -> Vec<u8> {
    let mut w2 = Writer::with_capacity(8);
    w2.u16le(w).u16le(h).u32le(id);
    w2.finish()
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
pub struct MeasureTextRequest {
    pub text: String,
    pub style: String,
    pub width: u16,
    pub id: u32,
}

pub fn parse_measure_text(body: &[u8]) -> Option<MeasureTextRequest> {
    let mut r = Reader::new(body);
    let text = r.cstr_lossy()?;
    let style = r.cstr_lossy()?;
    let width = r.u16le()?;
    let id = r.u32le()?;
    Some(MeasureTextRequest { text, style, width, id })
}

#[derive(Clone, Debug)]
pub struct WingetRequest {
    pub control: String,
    pub prop: String,
    pub req_id: u32,
    pub flag: u8,
}

pub fn parse_winget(body: &[u8]) -> Option<WingetRequest> {
    let mut r = Reader::new(body);
    let control = r.cstr_lossy()?;
    let prop = r.cstr_lossy()?;
    let req_id = r.u32le()?;
    let flag = r.u8().unwrap_or(0);
    Some(WingetRequest { control, prop, req_id, flag })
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
#[derive(Clone, Debug)]
pub enum InputCommand {
    Move { dir: u8 },
    Verb { id: u16, src_kind: u8, src_ref: u32, args: Vec<VerbArg> },
    Mouse { sub: u8 },
    Topic { href: String },
    Other { sub: u8 },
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
        3..=8 => Some(InputCommand::Mouse { sub }),
        _ => Some(InputCommand::Other { sub }),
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
}
