//! Class, instance, and complete DMB layout parsing.

use crate::binary::{parse_grid, Header, Reader};

/// Locate the view size stored just after the world header, as `(width, height)`.
/// The number of fields between `tick_millis` and `view_size` varies with the
/// DMB profile (small-ID and large-ID 516 builds differ by eleven bytes), so scan
/// a short window instead of using a fixed offset.
///
/// The view is two bytes, height then width, between a zero word and a 0xffff
/// sentinel (`00 00 H W ff ff`); a `"19x13"` view is stored as `0d 13`. Older
/// DMBs that don't show that frame fall back to the duplicated odd byte pair of
/// a square view. Values of 0/1 and `0xff` are header sentinels, not sizes.
fn discover_view_size(data: &[u8], start: usize, debug: bool) -> (Option<usize>, (i32, i32)) {
    let end = start.saturating_add(64).min(data.len());
    for at in start..end.saturating_sub(5) {
        if let [0x00, 0x00, height, width, 0xff, 0xff] = data[at..at + 6]
            && (1..0xff).contains(&height)
            && (1..0xff).contains(&width)
        {
            if debug {
                eprintln!("[layout] view_offset=0x{:x} view_size=({width},{height})", at + 2);
            }
            return (Some(at + 2), (i32::from(width), i32::from(height)));
        }
    }
    for at in start..end.saturating_sub(1) {
        let diameter = data[at];
        if (3..=101).contains(&diameter)
            && diameter % 2 == 1
            && data[at + 1] == diameter
        {
            if debug {
                eprintln!("[layout] view_offset=0x{at:x} view_size=({diameter},{diameter})");
            }
            return (Some(at), (i32::from(diameter), i32::from(diameter)));
        }
    }
    if debug {
        eprintln!("[layout] view_size not found after 0x{start:x}; using (15,15)");
    }
    (None, (15, 15))
}

/// Eye/vision metadata from DMB sub-block 2 (the mob type table). BYOND stores
/// these built-in vars here rather than in any class var list, so a VM that only
/// reads class defaults sees an unmaterialised `sight = 0`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MobVision {
    pub(crate) sight: u8,
    pub(crate) see_in_dark: u8,
    pub(crate) see_invisible: u8,
}

pub(crate) struct ClassInfo {
    pub(crate) name: u32,
    pub(crate) parent: u32,
    pub(crate) obj_name: u32,
    /// The class's compiled appearance word. BYOND stores the high
    /// `appearance_flags` bits and the low animation/mouse bits together here;
    /// the net layer needs it for HUD appearances when the runtime never got
    /// around to materialising those vars on the instance.
    pub(crate) flags: u32,
    /// Low byte of the class's atom flags word: 0x01 opacity, 0x02 density.
    pub(crate) atom_flags: u8,
    /// The class's `dir` (0 when the entry shape carries none).
    pub(crate) dir: u8,
    pub(crate) icon: u32,
    pub(crate) icon_state: u32,
    pub(crate) layer: f32,
    pub(crate) var_table: u32,
    pub(crate) initialized_vars: u32,
    pub(crate) initializer: u32,
    pub(crate) var_list: u32,
    pub(crate) overrides: u32,
    /// Small-ID 516 class records carry a second defaults list at `+0x36`. It
    /// holds built-in values such as `glide_size` that DD sends on the wire but
    /// that are not part of the runtime override table. Only the net layer may
    /// consult it; applying it to object initialization changes map/boot state.
    pub(crate) wire_defaults: u32,
    pub(crate) entry_off: usize,
}

/// Small-ID GEN 516 class entries are 56 bytes, plus four bytes when the
/// `dmSpecialType` byte is 0x0f. The older Eden-shaped parser does not apply to
/// this profile: it consumes optional transform/colour blocks that are not
/// present here and desynchronises after the first class.
fn parse_class_small_516(data: &[u8], start: usize) -> Option<(ClassInfo, usize)> {
    let u16at = |off: usize| -> Option<u32> {
        Some(u16::from_le_bytes(data.get(start + off..start + off + 2)?.try_into().ok()?) as u32)
    };
    let u32at = |off: usize| -> Option<u32> {
        Some(u32::from_le_bytes(data.get(start + off..start + off + 4)?.try_into().ok()?))
    };
    let name = u16at(0x00)?;
    let parent = u16at(0x02)?;
    let obj_name = u16at(0x04)?;
    let icon = u16at(0x08)?;
    let icon_state = u16at(0x0A)?;
    // 0x0C is the class's dir byte; the atom flags word is at 0x1C. Found by diffing
    // dmbs that differ only in `dir = 4`, `density = 1` or `opacity = 1`.
    let dir = *data.get(start + 0x0C)?;
    let special = *data.get(start + 0x0D)?;
    let shift = if special == 0x0F { 4usize } else { 0usize };
    let flags = u32at(0x1C + shift)?;
    let atom_flags = flags as u8;
    // Narrow 516 tail ids, starting at +0x24:
    // var_table, initialized_vars, initializer, overrides, var_list, unused.
    // The generated initializer proc id is one slot later than the
    // Eden-shaped parser's `varTable`; reading the bytecode list as direct-name
    // var defaults makes `dmb_defaults` decode opcodes as field names.
    let var_table = u16at(0x24 + shift)?;
    let initialized_vars = u16at(0x26 + shift)?;
    let initializer = u16at(0x28 + shift)?;
    let layer = f32::from_bits(u32at(0x30 + shift)?);
    // +0x2A is the per-type override list (var index followed by DM value
    // words). The trailing +0x36 word is a different table; reading overrides
    // there loses subclass assignments such as `x = 7`.
    let overrides = u16at(0x2A + shift)?;
    let wire_defaults = u16at(0x36 + shift)?;
    Some((
        ClassInfo {
            name,
            parent,
            obj_name,
            flags,
            atom_flags,
            dir,
            icon,
            icon_state,
            layer,
            var_table,
            initialized_vars,
            initializer,
            // +0x2C is the class-local own-variable defaults list: pairs of
            // vars-table indices. The +0x28 list is bytecode-like getter data,
            // not the var list, even though the Eden-shaped parser calls it
            // `varTable`.
            var_list: u16at(0x2C + shift)?,
            overrides,
            wire_defaults,
            entry_off: start,
        },
        start + 0x38 + shift,
    ))
}

fn small_516_profile(h: &Header) -> bool {
    h.vgen >= 516 && !h.large
}

pub(crate) fn parse_classes(data: &[u8], h: &Header, off: usize) -> Option<(Vec<ClassInfo>, usize)> {
    let mut r = Reader::new(data, off);
    let n = r.id(h.large) as usize;
    if n == 0 || n > 1_000_000 {
        return None;
    }
    let mut out = Vec::with_capacity(n.min(65536));
    for _ in 0..n {
        if small_516_profile(h) {
            let (entry, next) = parse_class_small_516(data, r.p)?;
            r.p = next;
            out.push(entry);
            continue;
        }
        let name = r.id(h.large);
        let parent = r.id(h.large);
        let obj_name = r.id(h.large);
        let _description = r.id(h.large);
        let _icon = r.id(h.large);
        let _icon_state = r.id(h.large);
        let _direction = r.u8();
        if h.vgen >= 307 {
            let st = r.u8();
            if st == 0x0F {
                r.u32();
            }
        }
        let _text = r.id(h.large);
        if h.rhs >= 494 {
            let _maptext = r.id(h.large);
            r.u16();
            r.u16();
        }
        if h.rhs >= 508 {
            r.u16();
            r.u16();
        }
        let _suffix = r.id(h.large);
        let flags = if h.vgen >= 306 { r.u32() } else { r.u8() as u32 };
        let _verb_table = r.id(h.large);
        let _proc_table = r.id(h.large);
        let _initializer = r.id(h.large);
        let _initialized_vars = r.id(h.large);
        let var_table = r.id(h.large);
        if h.vgen >= 267 {
            r.f32();
        }
        if h.rhs >= 500 {
            let has = r.u8();
            if has != 0 {
                for _ in 0..6 {
                    r.f32();
                }
            }
        }
        if h.rhs >= 509 {
            let has = r.u8();
            if has != 0 {
                for _ in 0..20 {
                    r.f32();
                }
            }
        }
        if h.vgen >= 306 {
            let _overriding = r.id(h.large);
        }
        if r.p > data.len() {
            return None;
        }
        out.push(ClassInfo { name, parent, obj_name, flags, atom_flags: 0, dir: 0, icon: 0xFFFF, icon_state: 0xFFFF, layer: 0.0, var_table, initialized_vars: 0, initializer: 0, var_list: 0xFFFF, overrides: 0xFFFF, wire_defaults: 0xFFFF, entry_off: 0 });
    }
    Some((out, r.p))
}

pub(crate) struct Layout {
    pub(crate) class_list: Vec<ClassInfo>,
    pub(crate) inst_list: Vec<(u8, u32)>,
    pub(crate) classes: usize,
    pub(crate) class_count: usize,
    pub(crate) mobtypes: usize,
    pub(crate) mobtype_count: usize,
    pub(crate) mob_classes: Vec<u32>,
    /// Extended sight/see_in_dark/see_invisible values, indexed by class id.
    /// Only classes with DMB mob-type entries are present.
    pub(crate) mob_vision: Vec<Option<MobVision>>,
    pub(crate) strings: usize,
    pub(crate) string_count: usize,
    pub(crate) lists: usize,
    pub(crate) procs: usize,
    pub(crate) vars: usize,
    pub(crate) sb7: usize,
    pub(crate) instances: usize,
    pub(crate) instances_end: usize,
    pub(crate) map_add: Vec<(u16, u32)>,
    pub(crate) map_add_end: usize,
    /// Index into `mob_classes` holding the DMB's `world.mob` default.
    pub(crate) world_mob: u32,
    pub(crate) view_size: (i32, i32),
    pub(crate) world_name: u32,
    pub(crate) world_turf: u32,
    pub(crate) world_area: u32,
    pub(crate) global_initializer: u32,
    pub(crate) tick_millis: u32,
    /// String id of the `/client/script` text stored in the world-defaults tail.
    pub(crate) client_script: Option<u32>,
    /// Raw `world.icon_size` components from the world-defaults tail.
    pub(crate) tile_w: u16,
    pub(crate) tile_h: u16,
    /// Raw `world.map_format` from the world-defaults tail. `TILED_ICON_MAP`
    /// appears here as `0x8000`.
    pub(crate) map_format: u16,
}

/// The world-defaults tail keeps `client.script` as a string id after the
/// world header: seven ids, `tick_millis`, four ids, one byte. `0xffff` (or
/// `0xffffffff` in wide files) means no script was compiled in.
fn world_script_id(data: &[u8], h: &Header, map_add_end: usize) -> Option<u32> {
    let id_bytes = if h.large { 4 } else { 2 };
    let mut p = map_add_end + 7 * id_bytes;
    if h.vgen < 368 {
        p += id_bytes;
    }
    p += 4 + 4 * id_bytes + 1;
    let bytes = data.get(p..p + 4)?;
    let id = u32::from_le_bytes(bytes.try_into().ok()?);
    if id == 0xffff || id == u32::MAX {
        None
    } else {
        Some(id)
    }
}

/// `icon_size` width and height and `map_format` (little-endian u16 each) sit a
/// few fields after the view size in the GEN 516 world block, followed by a
/// count (an id-width integer) of five-byte entries. The fields in between are
/// ids whose width varies with the DMB profile, so scan forward from the view
/// for the first `W H F N` whose sizes are sane, whose format is a real
/// `map_format`, and whose trailing entries fit in the file. Without a view
/// offset, or when nothing matches, BYOND's defaults apply (32x32, TOPDOWN_MAP).
fn world_defaults(data: &[u8], view_at: Option<usize>, large: bool) -> (u16, u16, u16) {
    let Some(view_at) = view_at else {
        return (32, 32, 0);
    };
    let u16_at = |p: usize| data.get(p..p + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let count_at = |p: usize| -> Option<usize> {
        if large {
            data.get(p..p + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        } else {
            u16_at(p).map(usize::from)
        }
    };
    let count_width = if large { 4 } else { 2 };
    let plausible = |value: u16| (1..=1024).contains(&value);
    let start = view_at + 2;
    let end = start.saturating_add(64).min(data.len());
    for p in start..end {
        let (Some(tile_w), Some(tile_h), Some(map_format), Some(count)) =
            (u16_at(p), u16_at(p + 2), u16_at(p + 4), count_at(p + 6))
        else {
            break;
        };
        // map_format is TOPDOWN (0), ISOMETRIC (1), SIDE (2) or TILED_ICON (3),
        // optionally with the 0x8000 bit some builds set.
        let entries_end = count
            .checked_mul(5)
            .and_then(|n| n.checked_add(p + 6 + count_width));
        if plausible(tile_w)
            && plausible(tile_h)
            && (map_format & 0x7fff) <= 3
            && entries_end.is_some_and(|end| end <= data.len())
        {
            return (tile_w, tile_h, map_format);
        }
    }
    (32, 32, 0)
}

pub(crate) fn skip_string_entry(data: &[u8], base: usize, p: &mut usize) -> Option<()> {
    let mut total = 0usize;
    loop {
        if *p + 2 > data.len() {
            return None;
        }
        let lp = *p;
        let raw = u16::from_le_bytes([data[*p], data[*p + 1]]);
        *p += 2;
        let len = (raw ^ (((lp - base) & 0xFFFF) as u16)) as usize;
        if len == 0xFFFF {
            total += 0xFFFF;
            if total > 1 << 22 {
                return None;
            }
            continue;
        }
        total += len;
        break;
    }
    if *p + total > data.len() {
        return None;
    }
    *p += total;
    Some(())
}

pub(crate) fn compute_layout(data: &[u8], h: &Header) -> Option<Layout> {
    let debug = std::env::var_os("DM_DEBUG_LAYOUT").is_some();
    let (_, _, _, _, post_str) = parse_grid(data, h);
    if debug { eprintln!("[layout] post_str=0x{:x}", post_str); }
    let mut r = Reader::new(data, post_str);

    // classes
    let classes = r.p;
    let class_count = r.id(h.large) as usize;
    if class_count == 0 || class_count > 1_000_000 {
        return None;
    }
    let mut class_list: Vec<ClassInfo> = Vec::with_capacity(class_count.min(65536));
    let profile516 = h.large && h.vgen >= 516 && h.rhs >= 516;
    for _ in 0..class_count {
        if small_516_profile(h) {
            let (entry, next) = parse_class_small_516(data, r.p)?;
            r.p = next;
            class_list.push(entry);
            continue;
        }
        if profile516 {
            let entry_start = r.p;
            let cname = r.u32();
            let cparent = r.u32();
            let cobj = r.u32();
            let _desc = r.u32();
            let icon = r.u32();
            let icon_state = r.u32();
            let dir = r.u8();
            let special = r.u8();
            let sh = if special == 0x0F { 4usize } else { 0usize };
            let tpos = entry_start + 0x52 + sh;
            let cpos = entry_start + 0x53 + sh;
            if tpos >= data.len() || cpos >= data.len() {
                return None;
            }
            let mut size = 88usize + sh;
            if data[tpos] != 0 {
                size += 24;
            }
            if data[cpos] != 0 {
                size += 80;
            }
            r.p = entry_start + size;
            if r.p > data.len() {
                return None;
            }
            if std::env::var("DM_DEBUG_CLS").is_ok() && entry_start < 0x7e00 {
                let mut vals = String::new();
                let mut off = 0usize;
                while off + 4 <= 0x58 {
                    let o = entry_start + off + sh;
                    if o + 4 <= data.len() {
                        let v = u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
                        vals.push_str(&format!("{:x}:{:x} ", off, v));
                    }
                    off += 4;
                }
                eprintln!("[cand] class_start=0x{:x} sh={} {}", entry_start, sh, vals);
            }
            // 0x42 is the class override list consumed by runtime object
            // initialisation. Reading 0x4A here loses most TG class defaults,
            // including the subsystem names seen at boot.
            let ov_off = entry_start + 0x42 + sh;
            let overrides = if ov_off + 4 <= data.len() {
                u32::from_le_bytes([data[ov_off], data[ov_off + 1], data[ov_off + 2], data[ov_off + 3]])
            } else {
                0xFFFF
            };
            let read_u32 = |off: usize| -> u32 {
                if off + 4 <= data.len() {
                    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
                } else {
                    0xFFFF
                }
            };
            let initializer = read_u32(entry_start + 0x3E + sh);
            let initialized_vars = read_u32(entry_start + 0x42 + sh);
            let vl_off = entry_start + 0x46 + sh;
            let var_list = if vl_off + 4 <= data.len() {
                u32::from_le_bytes([data[vl_off], data[vl_off + 1], data[vl_off + 2], data[vl_off + 3]])
            } else {
                0xFFFF
            };
            // The cached atom layer is an unaligned f32 after the optional
            // special-type block. Like the table offsets below, its position
            // shifts by four bytes when `dmSpecialType` is 0x0f.
            let layer = f32::from_bits(read_u32(entry_start + 0x4E + sh));
            class_list.push(ClassInfo {
                name: cname,
                parent: cparent,
                obj_name: cobj,
                // The compiled appearance word is unaligned at 0x2E in the
                // large-ID table. Reading the aligned 0x2C word hides the high
                // `appearance_flags` bits and the low animation/mouse bits.
                flags: read_u32(entry_start + 0x2E + sh),
                // The atom flags word sits at 0x2E (0x24 is the bound height). Checked
                // on /tg/station entries: /obj/structure/window 0x06, /obj 0x04.
                atom_flags: data[entry_start + 0x2E + sh],
                dir,
                icon,
                icon_state,
                layer,
                // The class-local var table (string ids paired with DMB values)
                // sits after the optional transform/colour blocks. TG keeps
                // screen_loc/plane/glide_size here even when its initialized-vars
                // and override tables are empty.
                var_table: read_u32(entry_start + 0x54 + sh),
                initialized_vars,
                initializer,
                var_list,
                overrides,
                wire_defaults: 0xFFFF,
                entry_off: entry_start,
            });
            continue;
        }
        let cname = r.id(h.large);
        let cparent = r.id(h.large);
        let cobj = r.id(h.large);
        r.id(h.large); // desc
        let icon = r.id(h.large);
        let icon_state = r.id(h.large);
        let dir = r.u8();
        if h.vgen >= 307 {
            let st = r.u8();
            if st == 0x0F {
                r.u32();
            }
        }
        r.id(h.large); // text
        if h.rhs >= 494 {
            r.id(h.large);
            r.u16();
            r.u16();
        }
        if h.rhs >= 508 {
            r.u16();
            r.u16();
        }
        r.id(h.large); // suffix
        if h.vgen >= 306 {
            r.u32();
        } else {
            r.u8();
        }
        let _verb_table = r.id(h.large);
        let _proc_table = r.id(h.large);
        let mut initializer = r.id(h.large);
        let initialized_vars = r.id(h.large);
        let var_table = r.id(h.large);
        let mut atom_flags = 0;
        let mut var_list = 0xFFFFu32;
        let mut overrides = 0xFFFFu32;
        let mut layer = 0.0f32;
        // Every GEN 516 class entry that reaches this generic path (small-ID builds
        // outside small_516_profile, e.g. rhs=468 probe worlds) carries the 516 tail.
        // The large-ID 516 profile has already been handled above and `continue`d, so
        // testing `profile516` here would always be false and desync every class.
        if h.vgen >= 516 {
            atom_flags = data.get(r.p - 4).copied().unwrap_or(0);
            r.u32(); // +0x20 unknown
            let mut tail_ids = [0u32; 6];
            for slot in tail_ids.iter_mut() {
                *slot = r.id(h.large);
            }
            initializer = tail_ids[2];
            overrides = tail_ids[3];
            var_list = tail_ids[4];
            layer = r.f32();
            r.u16();
            r.u16();
        } else {
            if h.vgen >= 267 {
                layer = r.f32();
            }
            if h.rhs >= 500 {
                let has = r.u8();
                if has != 0 {
                    for _ in 0..6 {
                        r.f32();
                    }
                }
            }
            if h.rhs >= 509 {
                let has = r.u8();
                if has != 0 {
                    for _ in 0..20 {
                        r.f32();
                    }
                }
            }
            if h.vgen >= 306 {
                r.id(h.large);
            }
        }
        if r.p > data.len() {
            return None;
        }
        class_list.push(ClassInfo {
            name: cname,
            parent: cparent,
            obj_name: cobj,
            flags: 0,
            atom_flags,
            dir,
            icon,
            icon_state,
            layer,
            var_table,
            initialized_vars,
            initializer,
            var_list,
            overrides,
            wire_defaults: 0xFFFF,
            entry_off: 0,
        });
    }

    if debug { eprintln!("[layout] classes_end=0x{:x}", r.p); }

    // mobtypes
    let mobtypes = r.p;
    let mobtype_count = r.id(h.large) as usize;
    if mobtype_count > 1_000_000 {
        return None;
    }
    let mut mob_classes = Vec::with_capacity(mobtype_count);
    let mut mob_vision = vec![None; class_list.len()];
    for _ in 0..mobtype_count {
        let clazz = r.id(h.large);
        mob_classes.push(clazz);
        r.id(h.large); // key
        let sf = r.u8();
        if sf & 0x80 != 0 {
            let _sight_flags_ex = r.u32();
            let see_in_dark = r.u8();
            let see_invisible = r.u8();
            if let Some(entry) = mob_vision.get_mut(clazz as usize) {
                *entry = Some(MobVision {
                    // The extended bit is a presence marker, not part of sight.
                    // 0xbc in the DMB is stock's sight mask 0x3c (60).
                    sight: sf & 0x7f,
                    see_in_dark,
                    see_invisible,
                });
            }
        }
        if r.p > data.len() {
            return None;
        }
    }

    if debug { eprintln!("[layout] mobtypes_end=0x{:x} count={}", r.p, mobtype_count); }

    // strings
    let strings = r.p;
    let string_count = r.id(h.large) as usize;
    if string_count > 4_000_000 {
        return None;
    }
    let mut sp = r.p;
    for _ in 0..string_count {
        skip_string_entry(data, h.base, &mut sp)?;
    }
    if debug { eprintln!("[layout] strings_end=0x{:x} count={}", sp, string_count); }

    // string table hash
    if h.vgen >= 468 && sp + 4 <= data.len() {
        sp += 4;
    }

    // lists
    let lists = sp;
    if debug { eprintln!("[layout] lists=0x{:x}", lists); }
    let mut lr = Reader::new(data, lists);
    let list_count = lr.id(h.large) as usize;
    if list_count == 0 || list_count > 4_000_000 {
        return None;
    }
    for _ in 0..list_count {
        let n = lr.u16() as usize;
        for _ in 0..n {
            lr.id(h.large);
        }
        if lr.p > data.len() {
            return None;
        }
    }

    // procs
    let procs = lr.p;
    let mut pr = Reader::new(data, procs);
    let proc_count = pr.id(h.large) as usize;
    if proc_count == 0 || proc_count > 1_000_000 {
        return None;
    }
    for _ in 0..proc_count {
        if h.vgen >= 224 || h.large {
            pr.id(h.large);
        }
        pr.id(h.large);
        pr.id(h.large);
        pr.id(h.large);
        pr.u8();
        pr.u8();
        let flags = pr.u8();
        if flags >= 0x80 {
            pr.u32();
            pr.u8();
        }
        pr.id(h.large);
        pr.id(h.large);
        pr.id(h.large);
        if pr.p > data.len() {
            return None;
        }
    }

    // vars
    let vars = pr.p;
    let mut vr = Reader::new(data, vars);
    let var_count = vr.id(h.large) as usize;
    if var_count > 1_000_000 {
        return None;
    }
    for _ in 0..var_count {
        vr.u8();
        vr.u32();
        vr.id(h.large);
    }
    if h.vgen >= 512 && h.lhs >= 512 {
        vr.u32();
    }

    // sb7
    let sb7 = vr.p;
    let mut sr = Reader::new(data, sb7);
    let sb7_count = sr.id(h.large) as usize;
    if sb7_count > 1_000_000 {
        return None;
    }
    for _ in 0..sb7_count {
        sr.id(h.large);
    }

    // instances
    let instances = sr.p;
    let mut ir = Reader::new(data, instances);
    let inst_count = ir.id(h.large) as usize;
    if inst_count > 1_000_000 {
        return None;
    }
    let mut inst_list: Vec<(u8, u32)> = Vec::with_capacity(inst_count.min(65536));
    for _ in 0..inst_count {
        let tag = ir.u8();
        let val = ir.u32();
        ir.id(h.large);
        if ir.p > data.len() {
            return None;
        }
        let class_id = if tag == 0x08 {
            *mob_classes.get(val as usize)?
        } else {
            val
        };
        inst_list.push((tag, class_id));
    }

    let mut map_add: Vec<(u16, u32)> = Vec::new();
    let map_add_start = ir.p;
    let mut map_add_end = map_add_start;
    if map_add_start + 4 <= data.len() {
        let mut mr = Reader::new(data, map_add_start);
        let mac = mr.u32() as usize;
        if mac <= 4_000_000 {
            for _ in 0..mac {
                let off = mr.u16();
                let inst = mr.id(h.large);
                map_add.push((off, inst));
                if mr.p > data.len() {
                    map_add.clear();
                    break;
                }
            }
            map_add_end = mr.p;
        }
    }
    // 516 stores world.view as unsigned height and width, including the center.
    // The standard-object header before them contains nine ids and 17 bytes.
    let id_bytes = if h.large { 4 } else { 2 };
    let mut world = Reader::new(data, map_add_end);
    let world_mob = world.id(h.large);
    let world_turf = world.id(h.large);
    let world_area = world.id(h.large);
    world.id(h.large); // world proc list
    let global_initializer = world.id(h.large);
    world.id(h.large); // world.domain
    let world_name = world.id(h.large);
    if h.vgen < 368 {
        world.id(h.large);
    }
    let tick_millis = world.u32();
    if debug { eprintln!("[layout] map_add_end=0x{:x}", map_add_end); }
    let (view_at, view_size) = if h.vgen >= 516 {
        discover_view_size(data, map_add_end + 9 * id_bytes, debug)
    } else {
        (None, (15, 15))
    };
    let (tile_w, tile_h, map_format) = world_defaults(data, view_at, h.large);
    if debug {
        eprintln!("[layout] icon_size={tile_w}x{tile_h} map_format={map_format}");
    }
    Some(Layout {
        class_list,
        inst_list,
        classes,
        class_count,
        mobtypes,
        mobtype_count,
        mob_classes,
        mob_vision,
        strings,
        string_count,
        lists,
        procs,
        vars,
        sb7,
        instances,
        instances_end: ir.p,
        map_add,
        map_add_end,
        world_mob,
        view_size,
        world_name,
        world_turf,
        world_area,
        global_initializer,
        tick_millis,
        client_script: world_script_id(data, h, map_add_end),
        tile_w,
        tile_h,
        map_format,
    })
}

/// Build a usable layout when the pre-string tables cannot be walked (GEN 516
/// small-ID worlds have an undocumented mobtype layout), but the string and
/// table boundaries were found by `--auto`. Only the tail after the list table
/// is parsed here; class records come from `parse_classes`.
pub(crate) fn compute_layout_from_offsets(
    data: &[u8],
    h: &Header,
    class_list: Vec<ClassInfo>,
    classes: usize,
    string_start: usize,
    string_count: usize,
    lists: usize,
    procs: usize,
) -> Option<Layout> {
    let debug = std::env::var_os("DM_DEBUG_LAYOUT").is_some();
    let mut lr = Reader::new(data, lists);
    let list_count = lr.id(h.large) as usize;
    if list_count == 0 || list_count > 4_000_000 {
        return None;
    }
    for _ in 0..list_count {
        let n = lr.u16() as usize;
        for _ in 0..n {
            lr.id(h.large);
        }
        if lr.p > data.len() {
            return None;
        }
    }

    let mut pr = Reader::new(data, procs);
    let proc_count = pr.id(h.large) as usize;
    if proc_count == 0 || proc_count > 1_000_000 {
        return None;
    }
    for _ in 0..proc_count {
        if h.vgen >= 224 || h.large {
            pr.id(h.large);
        }
        pr.id(h.large);
        pr.id(h.large);
        pr.id(h.large);
        pr.u8();
        pr.u8();
        let flags = pr.u8();
        if flags >= 0x80 {
            pr.u32();
            pr.u8();
        }
        pr.id(h.large);
        pr.id(h.large);
        pr.id(h.large);
        if pr.p > data.len() {
            return None;
        }
    }

    let vars = pr.p;
    let mut vr = Reader::new(data, vars);
    let var_count = vr.id(h.large) as usize;
    if var_count > 1_000_000 {
        return None;
    }
    for _ in 0..var_count {
        vr.u8();
        vr.u32();
        vr.id(h.large);
    }
    if h.vgen >= 512 && h.lhs >= 512 {
        vr.u32();
    }

    let sb7 = vr.p;
    let mut sr = Reader::new(data, sb7);
    let sb7_count = sr.id(h.large) as usize;
    if sb7_count > 1_000_000 {
        return None;
    }
    for _ in 0..sb7_count {
        sr.id(h.large);
    }

    let instances = sr.p;
    let mut ir = Reader::new(data, instances);
    let inst_count = ir.id(h.large) as usize;
    if inst_count > 1_000_000 {
        return None;
    }
    let mut inst_list = Vec::with_capacity(inst_count.min(65536));
    for _ in 0..inst_count {
        let tag = ir.u8();
        let val = ir.u32();
        ir.id(h.large);
        if ir.p > data.len() {
            return None;
        }
        // Without a mobtype table, a mob instance's `val` is already the class
        // id in the small-ID profile.
        inst_list.push((tag, val));
    }

    let mut map_add = Vec::new();
    let map_add_start = ir.p;
    let mut map_add_end = map_add_start;
    if map_add_start + 4 <= data.len() {
        let mut mr = Reader::new(data, map_add_start);
        let mac = mr.u32() as usize;
        if mac <= 4_000_000 {
            for _ in 0..mac {
                let off = mr.u16();
                let inst = mr.id(h.large);
                map_add.push((off, inst));
                if mr.p > data.len() {
                    map_add.clear();
                    break;
                }
            }
            map_add_end = mr.p;
        }
    }

    let id_bytes = if h.large { 4 } else { 2 };
    let mut world = Reader::new(data, map_add_end);
    let world_mob = world.id(h.large);
    let world_turf = world.id(h.large);
    let world_area = world.id(h.large);
    world.id(h.large);
    let global_initializer = world.id(h.large);
    world.id(h.large);
    let world_name = world.id(h.large);
    if h.vgen < 368 {
        world.id(h.large);
    }
    let tick_millis = world.u32();
    if debug { eprintln!("[layout] map_add_end=0x{:x}", map_add_end); }
    let (view_at, view_size) = if h.vgen >= 516 {
        discover_view_size(data, map_add_end + 9 * id_bytes, debug)
    } else {
        (None, (15, 15))
    };
    let (tile_w, tile_h, map_format) = world_defaults(data, view_at, h.large);
    if debug {
        eprintln!("[layout] icon_size={tile_w}x{tile_h} map_format={map_format}");
    }

    let class_count = class_list.len();
    Some(Layout {
        class_list,
        inst_list,
        classes,
        class_count,
        mobtypes: 0,
        mobtype_count: 0,
        mob_classes: Vec::new(),
        mob_vision: Vec::new(),
        strings: string_start.saturating_sub(id_bytes),
        string_count,
        lists,
        procs,
        vars,
        sb7,
        instances,
        instances_end: ir.p,
        map_add,
        map_add_end,
        world_mob,
        view_size,
        world_name,
        world_turf,
        world_area,
        global_initializer,
        tick_millis,
        client_script: world_script_id(data, h, map_add_end),
        tile_w,
        tile_h,
        map_format,
    })
}

#[cfg(test)]
mod tests {
    use super::{small_516_profile, world_defaults, world_script_id};
    use crate::binary::Header;

    #[test]
    fn small_516_profile_covers_minimal_516_dmbs() {
        let h = Header { vgen: 516, lhs: 514, rhs: 468, large: false, ..Header::default() };
        assert!(small_516_profile(&h));
        assert!(!small_516_profile(&Header { large: true, ..h }));
        assert!(!small_516_profile(&Header { vgen: 515, ..Header::default() }));
    }

    #[test]
    fn world_defaults_follow_the_view() {
        // Shape of a small 516 DMB's world block after the view (`0b 0b`).
        let mut data = vec![0x00, 0x00, 0x0b, 0x0b];
        data.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0x1e, 0x00]);
        data.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x8e, 0x00]);
        data.extend_from_slice(&[0xff, 0xff, 0x30, 0x00, 0x18, 0x00, 0x02, 0x00, 0x00, 0x00]);
        assert_eq!(world_defaults(&data, Some(2), false), (48, 24, 2));
        // A trailing entry after the count, as some builds write.
        let mut with_entry = data.clone();
        let n = with_entry.len();
        with_entry[n - 2] = 1;
        with_entry.extend_from_slice(&[0x3e, 0x60, 0xa6, 0xb9, 0x03]);
        assert_eq!(world_defaults(&with_entry, Some(2), false), (48, 24, 2));
        assert_eq!(world_defaults(&data, None, false), (32, 32, 0));
        assert_eq!(world_defaults(&[0u8; 20], Some(0), false), (32, 32, 0));
        // Large-id shape (/tg/station): four-byte ids and a u32 entry count.
        let mut large = vec![0x0f, 0x0f, 0xa9, 0xe8, 0x04, 0x00, 0xff, 0xff, 0, 0, 0, 0, 0, 0];
        large.extend_from_slice(&[0xc2, 0x02, 0, 0, 0x8e, 0, 0, 0, 0x01, 0, 0, 0]);
        large.extend_from_slice(&[0x20, 0x00, 0x20, 0x00, 0x02, 0x00, 0x02, 0, 0, 0]);
        large.extend_from_slice(&[0xe0, 0x28, 0xe2, 0xb3, 0x06, 0xf8, 0xe2, 0xe8, 0x7e, 0x00]);
        assert_eq!(world_defaults(&large, Some(0), true), (32, 32, 2));
    }

    #[test]
    fn world_script_id_matches_header_width() {
        let wide = Header { vgen: 516, large: true, ..Header::default() };
        let mut data = vec![0u8; 53];
        data[49..53].copy_from_slice(&85804u32.to_le_bytes());
        assert_eq!(world_script_id(&data, &wide, 0), Some(85804));

        let narrow = Header { vgen: 516, large: false, ..Header::default() };
        let mut data = vec![0u8; 31];
        data[27..31].copy_from_slice(&437u32.to_le_bytes());
        assert_eq!(world_script_id(&data, &narrow, 0), Some(437));
        data[27..31].copy_from_slice(&0xffffu32.to_le_bytes());
        assert_eq!(world_script_id(&data, &narrow, 0), None);
    }
}

