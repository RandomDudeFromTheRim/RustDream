//! Class, instance, and complete DMB layout parsing.

use crate::binary::{parse_grid, Header, Reader};

/// The compatibility version DD gates class-record fields on: the second number of
/// `min compatibility` for worlds built by GEN 494..=514 compilers, otherwise the first.
fn class_compat(h: &Header) -> u32 {
    if (494..=514).contains(&h.vgen) { h.rhs } else { h.lhs }
}

/// The world-settings block that follows the map-additional data. DD reads it in a
/// fixed order, with ids two or four bytes wide by the header's large-id flag and
/// fields gated on the file version (GEN) and the first compatibility number (LHS).
pub(crate) struct WorldSettings {
    pub(crate) mob: u32,
    pub(crate) turf: u32,
    pub(crate) area: u32,
    pub(crate) global_initializer: u32,
    pub(crate) name: u32,
    pub(crate) tick_millis: u32,
    /// String id of the compiled `/client/script`, if any.
    pub(crate) client_script: Option<u32>,
    /// `world.view` as `(width, height)` in tiles.
    pub(crate) view_size: (i32, i32),
    pub(crate) tile_w: u16,
    pub(crate) tile_h: u16,
    /// Raw `world.map_format`; bit 15 means icons are not drawn natively (tiled).
    pub(crate) map_format: u16,
    /// Offset of the cache-file table that follows the block.
    pub(crate) end: usize,
}

/// Read the world-settings block at `at`. `map_w` and `map_h` are the grid size:
/// with header flag 0x200 and a map smaller than 22x22 on both axes DD shrinks the
/// view to the map.
pub(crate) fn read_world_settings(data: &[u8], h: &Header, at: usize, map_w: u16, map_h: u16) -> WorldSettings {
    let ver = h.vgen;
    let large = h.large;
    let mut r = Reader::new(data, at);
    let mob = r.id(large);
    let turf = r.id(large);
    let area = r.id(large);
    r.id(large); // world procs
    let global_initializer = r.id(large);
    r.id(large); // world.domain
    let name = r.id(large);
    if !large && ver < 0x170 {
        r.id(large);
    }
    let tick_millis = r.u32();
    r.id(large); // client type
    if large || ver >= 0x134 {
        r.id(large); // image type
    }
    if h.lhs >= 0x203 {
        r.u16();
        r.u16();
    }
    r.u8();
    r.u8();
    if large || ver > 0x19E {
        r.u16();
    }
    r.u8();
    let mut client_script = None;
    if large || ver > 0xE5 {
        let id = r.id(large);
        if id != 0xFFFF && id != u32::MAX {
            client_script = Some(id);
        }
        if ver < 0x1FB {
            r.id(large);
        } else {
            let n = r.u16();
            for _ in 0..n {
                r.id(large);
            }
        }
    }
    // WorldSettings defaults to a radius-5 (11x11) view when the block has none.
    let mut view_size = (11, 11);
    if ver > 0xE7 {
        let raw = r.u16() as i16;
        view_size = if raw < 0x100 {
            // A radius: the view is a (2r+1) square.
            let side = i32::from(raw) * 2 + 1;
            (side, side)
        } else {
            (i32::from(raw >> 8), i32::from(raw & 0xFF))
        };
    }
    if large {
        for _ in 0..4 {
            r.u32();
        }
        r.u16();
        for _ in 0..5 {
            r.u32();
        }
    } else {
        if (0xEB..0x170).contains(&ver) {
            r.u16();
        }
        if (0xEC..0x170).contains(&ver) {
            r.u16();
        }
        if ver > 0x154 {
            r.u16();
        }
        if ver > 0x109 {
            r.u16();
            r.u32();
            r.u32();
        }
        if ver > 0x10F {
            r.u16();
            r.u16();
            r.u16();
        }
        if ver > 0x113 {
            r.u16();
        }
        if ver >= 0x131 {
            r.u16();
        }
        if ver >= 0x168 {
            r.u16();
        }
    }
    let (tile_w, tile_h, map_format) = if h.lhs >= 0x1C7 {
        (r.u16(), r.u16(), r.u16())
    } else {
        // Worlds built for older servers have no icon_size and use tiled icons.
        (32, 32, 0x8000)
    };
    if h.flags & 0x200 != 0 && map_w < 22 && map_h < 22 {
        view_size = (i32::from(map_w), i32::from(map_h));
    }
    WorldSettings {
        mob,
        turf,
        area,
        global_initializer,
        name,
        tick_millis,
        client_script,
        view_size,
        tile_w,
        tile_h,
        map_format,
        end: r.p,
    }
}

/// Eye/vision metadata from DMB sub-block 2 (the mob type table). BYOND stores
/// these built-in vars here rather than in any class var list, so a VM that only
/// reads class defaults sees an unmaterialised `sight = 0`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MobVision {
    pub(crate) sight: u32,
    pub(crate) see_in_dark: u8,
    pub(crate) see_invisible: u8,
    /// Bit 16 of the extended word (probe `visibility` T37).
    pub(crate) see_infrared: bool,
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
/// `dmSpecialType` byte is 0x0f, 24 with a transform and 80 with a colour matrix. The older Eden-shaped parser does not apply to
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
    // A non-zero byte at +0x34 is followed by a 6-float transform, and the
    // colour-matrix byte after it by 20 floats; the var-overrides id comes last.
    let transform = 0x34 + shift;
    let colour = transform + 1 + if *data.get(start + transform)? != 0 { 24 } else { 0 };
    let tail = colour + 1 + if *data.get(start + colour)? != 0 { 80 } else { 0 };
    let wire_defaults = u16at(tail)?;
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
        start + tail + 2,
    ))
}

fn small_516_profile(h: &Header) -> bool {
    h.vgen >= 516 && !h.large && class_compat(h) >= 514
}

/// One class record in DD's field order, for files outside the two fixed 516
/// profiles. Fields are gated on the file version and on `class_compat`.
fn parse_class_generic(data: &[u8], h: &Header, r: &mut Reader) -> Option<ClassInfo> {
    let large = h.large;
    let compat = class_compat(h);
    let entry_off = r.p;
    let name = r.id(large);
    let parent = r.id(large);
    let obj_name = r.id(large);
    r.id(large); // desc
    let icon = r.id(large);
    let icon_state = r.id(large);
    let dir = r.u8();
    if h.vgen >= 307 && r.u8() == 0x0F {
        r.u32();
    }
    r.id(large); // text
    if compat >= 494 {
        r.id(large); // maptext
        r.u16();
        r.u16();
        if compat >= 508 {
            r.u16();
            r.u16();
        }
    }
    r.id(large); // suffix
    let flags = if h.vgen >= 306 {
        let low = r.u32();
        if compat >= 514 {
            r.u32(); // high flags word
        }
        low
    } else {
        r.u8() as u32
    };
    r.id(large); // verbs
    r.id(large); // procs
    let initializer = r.id(large);
    let initialized_vars = r.id(large);
    let var_list = r.id(large);
    if compat >= 514 {
        r.id(large);
    }
    let layer = if h.vgen >= 267 { r.f32() } else { -1.0 };
    if compat >= 500 && r.u8() != 0 {
        for _ in 0..6 {
            r.f32();
        }
    }
    if compat >= 509 && r.u8() != 0 {
        for _ in 0..20 {
            r.f32();
        }
    }
    let var_overrides = if h.vgen >= 306 { r.id(large) } else { 0xFFFF };
    if r.p > data.len() {
        return None;
    }
    // Field roles follow the two 516 profiles: large files keep the
    // var-overrides list as `var_table`, narrow ones as `wire_defaults`.
    let (var_table, wire_defaults) = if large { (var_overrides, 0xFFFF) } else { (0xFFFF, var_overrides) };
    Some(ClassInfo {
        name,
        parent,
        obj_name,
        flags,
        atom_flags: flags as u8,
        dir,
        icon,
        icon_state,
        layer,
        var_table,
        initialized_vars,
        initializer,
        var_list,
        overrides: initialized_vars,
        wire_defaults,
        entry_off,
    })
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
        out.push(parse_class_generic(data, h, &mut r)?);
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
    let (map_w, map_h, _, _, post_str) = parse_grid(data, h);
    if debug { eprintln!("[layout] post_str=0x{:x}", post_str); }
    let mut r = Reader::new(data, post_str);

    // classes
    let classes = r.p;
    let class_count = r.id(h.large) as usize;
    if class_count == 0 || class_count > 1_000_000 {
        return None;
    }
    let mut class_list: Vec<ClassInfo> = Vec::with_capacity(class_count.min(65536));
    let profile516 = h.large && h.vgen >= 516 && class_compat(h) >= 514;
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
            // A non-zero transform byte at +0x52 is followed by six floats, and the
            // colour-matrix byte after it by twenty; the var-overrides id comes last.
            let tpos = entry_start + 0x52 + sh;
            let cpos = tpos + 1 + if *data.get(tpos)? != 0 { 24 } else { 0 };
            let var_overrides_at = cpos + 1 + if *data.get(cpos)? != 0 { 80 } else { 0 };
            r.p = var_overrides_at + 4;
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
                var_table: read_u32(var_overrides_at),
                initialized_vars,
                initializer,
                var_list,
                overrides,
                wire_defaults: 0xFFFF,
                entry_off: entry_start,
            });
            continue;
        }
        class_list.push(parse_class_generic(data, h, &mut r)?);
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
            let sight_flags = r.u32();
            let see_in_dark = r.u8();
            let see_invisible = r.u8();
            if let Some(entry) = mob_vision.get_mut(clazz as usize) {
                *entry = Some(MobVision {
                    // The u32 repeats the marker byte and carries the bits above
                    // it (SEE_PIXELS, SEE_THRU, SEE_BLACKNESS). Bit 7 is the
                    // presence marker, not part of sight: 0xbc is a sight of 0x3c.
                    // Bit 16 is see_infrared.
                    sight: sight_flags & !0x80 & !0x1_0000,
                    see_in_dark,
                    see_invisible,
                    see_infrared: sight_flags & 0x1_0000 != 0,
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
    if debug { eprintln!("[layout] map_add_end=0x{:x}", map_add_end); }
    let world = read_world_settings(data, h, map_add_end, map_w, map_h);
    if debug {
        eprintln!(
            "[layout] view_size=({},{}) icon_size={}x{} map_format={} cache_table=0x{:x}",
            world.view_size.0, world.view_size.1, world.tile_w, world.tile_h, world.map_format, world.end
        );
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
        world_mob: world.mob,
        view_size: world.view_size,
        world_name: world.name,
        world_turf: world.turf,
        world_area: world.area,
        global_initializer: world.global_initializer,
        tick_millis: world.tick_millis,
        client_script: world.client_script,
        tile_w: world.tile_w,
        tile_h: world.tile_h,
        map_format: world.map_format,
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

    if debug { eprintln!("[layout] map_add_end=0x{:x}", map_add_end); }
    let id_bytes = if h.large { 4 } else { 2 };
    let (map_w, map_h, _, _, _) = parse_grid(data, h);
    let world = read_world_settings(data, h, map_add_end, map_w, map_h);
    if debug {
        eprintln!(
            "[layout] view_size=({},{}) icon_size={}x{} map_format={} cache_table=0x{:x}",
            world.view_size.0, world.view_size.1, world.tile_w, world.tile_h, world.map_format, world.end
        );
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
        world_mob: world.mob,
        view_size: world.view_size,
        world_name: world.name,
        world_turf: world.turf,
        world_area: world.area,
        global_initializer: world.global_initializer,
        tick_millis: world.tick_millis,
        client_script: world.client_script,
        tile_w: world.tile_w,
        tile_h: world.tile_h,
        map_format: world.map_format,
    })
}

#[cfg(test)]
mod tests {
    use super::{read_world_settings, small_516_profile};
    use crate::binary::Header;

    #[test]
    fn small_516_profile_covers_minimal_516_dmbs() {
        let h = Header { vgen: 516, lhs: 514, rhs: 468, large: false, ..Header::default() };
        assert!(small_516_profile(&h));
        assert!(!small_516_profile(&Header { large: true, ..h }));
        assert!(!small_516_profile(&Header { vgen: 515, ..Header::default() }));
        // Without the GEN 514 class fields the fixed 56-byte record does not apply.
        assert!(!small_516_profile(&Header { lhs: 512, ..h }));
    }

    /// Little-endian writer for synthetic world blocks.
    struct Block(Vec<u8>, bool);
    impl Block {
        fn u8(&mut self, v: u8) -> &mut Self { self.0.push(v); self }
        fn u16(&mut self, v: u16) -> &mut Self { self.0.extend_from_slice(&v.to_le_bytes()); self }
        fn u32(&mut self, v: u32) -> &mut Self { self.0.extend_from_slice(&v.to_le_bytes()); self }
        fn id(&mut self, v: u32) -> &mut Self { if self.1 { self.u32(v) } else { self.u16(v as u16) } }
    }

    /// The block in DD's field order for a GEN 516 file, up to and including the view.
    fn block_516(large: bool, lhs: u32, script: u32, view: u16) -> Block {
        let mut b = Block(Vec::new(), large);
        for id in [678, 21746, 22631, 31683, 80024, 0xFFFF, 707] {
            b.id(id);
        }
        b.u32(50).id(21966).id(23180);
        if lhs >= 0x203 {
            b.u16(516).u16(0);
        }
        b.u8(0).u8(1).u16(1).u8(0).id(script).u16(0).u16(view);
        b
    }

    #[test]
    fn world_settings_large_block_like_tgstation() {
        let h = Header { vgen: 516, lhs: 516, rhs: 516, large: true, flags: 0x61E6_050D, ..Header::default() };
        let mut b = block_516(true, 516, 87808, 0x0F0F);
        b.u32(321705).u32(0xFFFF).u32(0).u32(0).u16(0).u32(0xFFFF).u32(0xFFFF).u32(706).u32(142).u32(1);
        b.u16(32).u16(32).u16(2);
        let end = b.0.len();
        b.u32(0);
        let w = read_world_settings(&b.0, &h, 0, 255, 255);
        assert_eq!((w.mob, w.turf, w.area, w.global_initializer, w.name), (678, 21746, 22631, 80024, 707));
        assert_eq!(w.tick_millis, 50);
        assert_eq!(w.client_script, Some(87808));
        assert_eq!(w.view_size, (15, 15));
        assert_eq!((w.tile_w, w.tile_h, w.map_format), (32, 32, 2));
        assert_eq!(w.end, end);
    }

    #[test]
    fn world_settings_narrow_block() {
        let h = Header { vgen: 516, lhs: 514, rhs: 468, ..Header::default() };
        // "19x13" is packed as width << 8 | height.
        let mut b = block_516(false, 514, 437, 0x130D);
        b.u16(0xFFFF).u16(0xFFFF).u32(0).u32(0).u16(30).u16(0xFFFF).u16(0xFFFF).u16(0xFFFF).u16(142).u16(0xFFFF);
        b.u16(48).u16(24).u16(2);
        let end = b.0.len();
        let w = read_world_settings(&b.0, &h, 0, 30, 30);
        assert_eq!(w.client_script, Some(437));
        assert_eq!(w.view_size, (19, 13));
        assert_eq!((w.tile_w, w.tile_h, w.map_format), (48, 24, 2));
        assert_eq!(w.end, end);

        let none = block_516(false, 514, 0xFFFF, 0x0B0B);
        assert_eq!(read_world_settings(&none.0, &h, 0, 30, 30).client_script, None);
    }

    #[test]
    fn world_settings_view_forms() {
        let h = Header { vgen: 516, lhs: 514, rhs: 468, ..Header::default() };
        // Below 0x100 the view is a radius.
        let radius = block_516(false, 514, 0xFFFF, 7);
        assert_eq!(read_world_settings(&radius.0, &h, 0, 30, 30).view_size, (15, 15));
        // Header flag 0x200 shrinks the view to a map smaller than 22x22.
        let shrink = Header { flags: 0x200, ..h };
        assert_eq!(read_world_settings(&radius.0, &shrink, 0, 10, 21).view_size, (10, 21));
        assert_eq!(read_world_settings(&radius.0, &shrink, 0, 10, 22).view_size, (15, 15));
    }

    #[test]
    fn world_settings_old_compatibility_defaults() {
        // LHS below 0x1C7 has no icon_size: 32x32 with tiled icons.
        let h = Header { vgen: 516, lhs: 454, rhs: 454, ..Header::default() };
        let b = block_516(false, 454, 0xFFFF, 0x0F0F);
        let w = read_world_settings(&b.0, &h, 0, 30, 30);
        assert_eq!((w.tile_w, w.tile_h, w.map_format), (32, 32, 0x8000));
        assert_eq!(w.view_size, (15, 15));
    }
}
