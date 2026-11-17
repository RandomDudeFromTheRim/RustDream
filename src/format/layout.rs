//! Class, instance, and complete DMB layout parsing.

use crate::binary::{parse_grid, Header, Reader};

pub(crate) struct ClassInfo {
    pub(crate) name: u32,
    pub(crate) parent: u32,
    pub(crate) obj_name: u32,
    pub(crate) flags: u32,
    pub(crate) atom_flags: u8,
    pub(crate) var_table: u32,
    pub(crate) initialized_vars: u32,
    pub(crate) initializer: u32,
    pub(crate) var_list: u32,
    pub(crate) overrides: u32,
    pub(crate) entry_off: usize,
}

pub(crate) fn parse_classes(data: &[u8], h: &Header, off: usize) -> Option<(Vec<ClassInfo>, usize)> {
    let mut r = Reader::new(data, off);
    let n = r.id(h.large) as usize;
    if n == 0 || n > 1_000_000 {
        return None;
    }
    let mut out = Vec::with_capacity(n.min(65536));
    for _ in 0..n {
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
        out.push(ClassInfo { name, parent, obj_name, flags, atom_flags: 0, var_table, initialized_vars: 0, initializer: 0, var_list: 0xFFFF, overrides: 0xFFFF, entry_off: 0 });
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
    pub(crate) view_size: (i32, i32),
    pub(crate) world_name: u32,
    pub(crate) world_turf: u32,
    pub(crate) world_area: u32,
    pub(crate) global_initializer: u32,
    pub(crate) tick_millis: u32,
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
    let (_, _, _, _, post_str) = parse_grid(data, h);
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
        if profile516 {
            let entry_start = r.p;
            let cname = r.u32();
            let cparent = r.u32();
            let cobj = r.u32();
            let _desc = r.u32();
            let _icon = r.u32();
            let _icon_state = r.u32();
            let _dir = r.u8();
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
            class_list.push(ClassInfo {
                name: cname,
                parent: cparent,
                obj_name: cobj,
                flags: 0,
                atom_flags: data[entry_start + 0x24 + sh],
                var_table: 0,
                initialized_vars,
                initializer,
                var_list,
                overrides,
                entry_off: entry_start,
            });
            continue;
        }
        let cname = r.id(h.large);
        let cparent = r.id(h.large);
        let cobj = r.id(h.large);
        r.id(h.large); // desc
        r.id(h.large); // icon
        r.id(h.large); // iconState
        r.u8(); // direction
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
            r.f32(); // layer
            r.u16();
            r.u16();
        } else {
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
            var_table,
            initialized_vars,
            initializer,
            var_list,
            overrides,
            entry_off: 0,
        });
    }

    // mobtypes
    let mobtypes = r.p;
    let mobtype_count = r.id(h.large) as usize;
    if mobtype_count > 1_000_000 {
        return None;
    }
    let mut mob_classes = Vec::with_capacity(mobtype_count);
    for _ in 0..mobtype_count {
        mob_classes.push(r.id(h.large));
        r.id(h.large);
        let sf = r.u8();
        if sf >= 0x80 {
            r.u32();
            r.u8();
            r.u8();
        }
        if r.p > data.len() {
            return None;
        }
    }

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
    // string table hash
    if h.vgen >= 468 && sp + 4 <= data.len() {
        sp += 4;
    }

    // lists
    let lists = sp;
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
    let mut world = Reader::new(data, map_add_end + id_bytes);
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
    let view_offset = map_add_end + 9 * id_bytes + 17;
    let view_size = data
        .get(view_offset..view_offset + 2)
        .filter(|_| h.vgen >= 516)
        .map(|dims| (i32::from(dims[1]), i32::from(dims[0])))
        .unwrap_or((15, 15));
    Some(Layout {
        class_list,
        inst_list,
        classes,
        class_count,
        mobtypes,
        mobtype_count,
        mob_classes,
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
        view_size,
        world_name,
        world_turf,
        world_area,
        global_initializer,
        tick_millis,
    })
}

