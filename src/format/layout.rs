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
    /// String ids of the class's `desc`, `text` and `suffix` (0xFFFF: none).
    pub(crate) desc: u32,
    pub(crate) text: u32,
    pub(crate) suffix: u32,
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
    /// Narrow files: the var-overrides list, the record's last id. It holds
    /// built-in values such as `glide_size` that DD sends on the wire but that are
    /// not part of the runtime override table. Only the net layer may consult it;
    /// applying it to object initialization changes map/boot state.
    pub(crate) wire_defaults: u32,
    pub(crate) entry_off: usize,
}

/// One class record in DD's field order (ProtoObjLoad), for every file version.
/// Fields are gated on the file version (GEN) and on `class_compat`:
///
/// | field | present when |
/// |---|---|
/// | special-type byte (0x0F escape: u32) | GEN >= 307, else 1 |
/// | maptext id, two u16 | compat >= 494 |
/// | two more u16 | compat >= 508 |
/// | u32 flags (else one byte) | GEN >= 306 |
/// | high flags u32, extra id after the var table | compat >= 514 |
/// | layer f32 (else -1) | GEN >= 267 |
/// | transform flag + 6 f32 | compat >= 500 |
/// | colour-matrix flag + 20 f32 | compat >= 509 |
/// | var-overrides id (else none) | GEN >= 306 |
///
/// A narrow GEN 516 world with compatibility 514 gets the 56-byte record (plus 4, 24
/// and 80 for the escape, transform and colour), a large one the 88-byte record.
fn parse_class_generic(data: &[u8], h: &Header, r: &mut Reader) -> Option<ClassInfo> {
    let large = h.large;
    let compat = class_compat(h);
    let entry_off = r.p;
    let name = r.id(large);
    let parent = r.id(large);
    let obj_name = r.id(large);
    let desc = r.id(large);
    let icon = r.id(large);
    let icon_state = r.id(large);
    let dir = r.u8();
    if h.vgen >= 307 && r.u8() == 0x0F {
        r.u32();
    }
    let text = r.id(large);
    if compat >= 494 {
        r.id(large); // maptext
        r.u16();
        r.u16();
        if compat >= 508 {
            r.u16();
            r.u16();
        }
    }
    let suffix = r.id(large);
    let mut flags = if h.vgen >= 306 {
        let low = r.u32();
        if compat >= 514 {
            r.u32(); // high flags word
        }
        low
    } else {
        r.u8() as u32
    };
    // Files before GEN 318 had one bit where later ones have 0xC000.
    if h.vgen < 318 && flags & 0x400 != 0 {
        flags |= 0xC000;
    }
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
    // Large files keep the var-overrides list as `var_table` (string-id names),
    // narrow ones as `wire_defaults` (var-index names), as the net layer reads them.
    let (var_table, wire_defaults) = if large { (var_overrides, 0xFFFF) } else { (0xFFFF, var_overrides) };
    Some(ClassInfo {
        name,
        parent,
        obj_name,
        desc,
        text,
        suffix,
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
    /// Offset of the cache-file table that ends the file (after the world block).
    /// The corpus test checks it lands exactly on the table.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) cache_table: usize,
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
    for _ in 0..class_count {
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
        cache_table: world.end,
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
        cache_table: world.end,
    })
}

#[cfg(test)]
mod tests {
    use super::{class_compat, parse_classes, read_world_settings};
    use crate::binary::Header;

    /// One class record laid out for `h`, with the optional fields DD's gates admit.
    /// Ids count up from 1 in record order so every read can be traced to its slot.
    fn class_record(h: &Header, transform: bool, colour: bool) -> Vec<u8> {
        let compat = class_compat(h);
        let mut b = Block(Vec::new(), h.large);
        let mut next = 0u32;
        let mut id = |b: &mut Block| {
            next += 1;
            b.id(next);
        };
        for _ in 0..6 {
            id(&mut b); // name parent obj_name desc icon icon_state
        }
        b.u8(4).u8(0x0F).u32(0x10); // dir, special type escape
        id(&mut b); // text
        if compat >= 494 {
            id(&mut b); // maptext
            b.u16(32).u16(32);
            if compat >= 508 {
                b.u16(0).u16(0);
            }
        }
        id(&mut b); // suffix
        b.u32(0x0402);
        if compat >= 514 {
            b.u32(0x8000_0000);
        }
        for _ in 0..5 {
            id(&mut b); // verbs procs initializer init_vars var_table
        }
        if compat >= 514 {
            b.id(0xFFFF);
        }
        b.u32(3.5f32.to_bits());
        if compat >= 500 {
            b.u8(transform as u8);
            if transform {
                for _ in 0..6 {
                    b.u32(1.0f32.to_bits());
                }
            }
        }
        if compat >= 509 {
            b.u8(colour as u8);
            if colour {
                for _ in 0..20 {
                    b.u32(0);
                }
            }
        }
        b.id(77); // var overrides
        b.0
    }

    #[test]
    fn class_records_for_every_compat_gate() {
        // (GEN, LHS, RHS): class compat is RHS for GEN 494..=514, else LHS.
        for (vgen, lhs, rhs, compat) in [
            (516, 514, 468, 514),
            (516, 516, 516, 516),
            (515, 514, 468, 514),
            (514, 514, 468, 468),
            (514, 514, 499, 499),
            (514, 514, 507, 507),
            (514, 514, 508, 508),
            (513, 513, 513, 513),
            (495, 468, 468, 468),
            (493, 514, 468, 514),
        ] {
            for large in [false, true] {
                let h = Header { vgen, lhs, rhs, large, ..Header::default() };
                assert_eq!(class_compat(&h), compat);
                let mut data = Block(Vec::new(), large);
                data.id(2);
                data.0.extend(class_record(&h, true, true));
                data.0.extend(class_record(&h, false, false));
                let end = data.0.len();
                data.0.extend([0xAA; 8]);
                let (classes, at) = parse_classes(&data.0, &h, 0).unwrap();
                assert_eq!(at, end, "GEN {vgen} {lhs} {rhs} large={large}");
                for c in &classes {
                    let k = if compat >= 494 { 1 } else { 0 };
                    assert_eq!((c.name, c.parent, c.obj_name, c.desc, c.icon, c.icon_state), (1, 2, 3, 4, 5, 6));
                    assert_eq!((c.text, c.suffix), (7, 8 + k));
                    assert_eq!((c.dir, c.flags, c.atom_flags), (4, 0x0402, 2));
                    assert_eq!((c.initializer, c.overrides, c.var_list), (11 + k, 12 + k, 13 + k));
                    assert_eq!(c.layer, 3.5);
                    let overrides = if large { c.var_table } else { c.wire_defaults };
                    assert_eq!(overrides, 77);
                }
            }
        }
    }

    #[test]
    fn old_class_records_widen_the_flag_bit() {
        // GEN 306..=317 files have one bit (0x400) for what later files store as 0xC000.
        let h = Header { vgen: 310, lhs: 300, rhs: 300, ..Header::default() };
        let mut b = Block(Vec::new(), false);
        b.u16(1);
        for _ in 0..6 {
            b.u16(1);
        }
        b.u8(0).u8(1).u16(1).u16(1).u32(0x400);
        for _ in 0..5 {
            b.u16(1);
        }
        b.u32(0).u16(0xFFFF);
        let (classes, at) = parse_classes(&b.0, &h, 0).unwrap();
        assert_eq!(at, b.0.len());
        assert_eq!(classes[0].flags, 0xC400);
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
