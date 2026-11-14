//! Command-line entry point and orchestration for the BYOND DMB runtime.

mod binary;
mod bytecode;
mod format;
mod opcodes;
mod runtime;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::rc::Rc;

use binary::*;
use bytecode::*;
use format::*;
use runtime::*;

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = &args[1];
    let mut lists_off: usize = args
        .iter()
        .position(|a| a == "--lists")
        .map(|i| usize::from_str_radix(args[i + 1].trim_start_matches("0x"), 16).unwrap())
        .unwrap_or(0);
    let mut procs_off: usize = args
        .iter()
        .position(|a| a == "--procs")
        .map(|i| usize::from_str_radix(args[i + 1].trim_start_matches("0x"), 16).unwrap())
        .unwrap_or(0);
    let arg_floats: Vec<f32> = args
        .iter()
        .position(|a| a == "--args")
        .map(|i| {
            args[i + 1]
                .split(',')
                .filter_map(|t| t.trim().parse::<f32>().ok())
                .collect()
        })
        .unwrap_or_default();
    let exec_seq: Vec<usize> = args
        .iter()
        .position(|a| a == "--exec-seq")
        .map(|i| {
            args[i + 1]
                .split(',')
                .filter_map(|t| t.trim().parse::<usize>().ok())
                .collect()
        })
        .unwrap_or_default();
    let quiet = args.iter().any(|a| a == "--quiet");
    let boot = args.iter().any(|a| a == "--boot");
    let serve_ticks: usize = args
        .iter()
        .position(|a| a == "--serve")
        .and_then(|i| args.get(i + 1).and_then(|s| s.parse().ok()))
        .unwrap_or(0);
    let lenient = args.iter().any(|a| a == "--lenient");
    let disasm_idx: Vec<usize> = args
        .iter()
        .position(|a| a == "--disasm")
        .map(|i| {
            args[i + 1]
                .split(',')
                .filter_map(|x| x.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let exec_idx: usize = args
        .iter()
        .position(|a| a == "--exec")
        .and_then(|i| args[i + 1].parse().ok())
        .unwrap_or(usize::MAX);

    let data = fs::read(path).expect("read dmb");
    let base_dir = std::path::Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    if args.iter().any(|a| a == "--entropy") {
        let block = 4096usize;
        let mut out: Vec<(usize, f64)> = Vec::new();
        let mut off = 0usize;
        while off + block <= data.len() {
            let mut counts = [0usize; 256];
            for &b in &data[off..off + block] {
                counts[b as usize] += 1;
            }
            let n = block as f64;
            let mut e = 0.0f64;
            for &c in counts.iter() {
                if c > 0 {
                    let p = c as f64 / n;
                    e -= p * p.log2();
                }
            }
            out.push((off, e));
            off += block;
        }
        out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        for (o, e) in out.iter().take(20) {
            eprintln!("entropy block 0x{:x} = {:.2}", o, e);
        }
        return;
    }    let h = parse_header(&data);
    println!(
        "gen={} lhs={} rhs={} flags=0x{:08x} large={} base={}",
        h.vgen, h.lhs, h.rhs, h.flags, h.large, h.base
    );
    let (w, hgt, z, total_str, post_str) = parse_grid(&data, &h);
    println!("grid={}x{}x{} total_str={}", w, hgt, z, total_str);
    if args.iter().any(|a| a == "--findstrings") {
        let total = total_str as usize;
        let mut found = 0;
        for s in 0x30..data.len().saturating_sub(4) {
            let mut p = s;
            let mut sum = 0usize;
            let mut n = 0usize;
            let mut ok = true;
            while p + 2 <= data.len() && n < 2_000_000 {
                let k = ((p - h.base) & 0xFFFF) as u16;
                let raw = u16::from_le_bytes([data[p], data[p + 1]]);
                let mut len = (raw ^ k) as usize;
                p += 2;
                while len == 0xFFFF {
                    if p + 2 > data.len() {
                        ok = false;
                        break;
                    }
                    let k2 = ((p - h.base) & 0xFFFF) as u16;
                    let raw2 = u16::from_le_bytes([data[p], data[p + 1]]);
                    p += 2;
                    len = (raw2 ^ k2) as usize;
                    sum += 0xFFFF;
                }
                if !ok || len > 8192 || p + len > data.len() {
                    ok = false;
                    break;
                }
                p += len;
                sum += len + 1;
                n += 1;
                if sum > total + 1024 {
                    ok = false;
                    break;
                }
            }
            if n > 200 && sum >= total * 8 / 10 && sum <= total * 105 / 100 {
                println!("STRTABLE start=0x{s:x} n={n} sum={sum} end=0x{p:x}");
                found += 1;
                if found > 10 {
                    break;
                }
            }
        }
        if found == 0 {
            println!("STRTABLE not found");
        }
        return;
    }

    if let Some((classes, cend)) = parse_classes(&data, &h, post_str) {
        println!("classes={} classes_end=0x{:x}", classes.len(), cend);
        for (i, c) in classes.iter().take(10).enumerate() {
            println!(
                "  class[{i}] name={} parent={} objName={} flags=0x{:x} varTable={}",
                c.name, c.parent, c.obj_name, c.flags, c.var_table
            );
        }
    }

    let layout = compute_layout(&data, &h);
    if let Some(l) = &layout {
        for (i, c) in l.class_list.iter().take(8).enumerate() {
            println!(
                "CLS[{i}] nameId={} varTable={} initVars={} initializer={}",
                c.name, c.var_table, c.initialized_vars, c.initializer
            );
        }
        println!(
            "LAYOUT classes@0x{:x}/{}\n  mobtypes@0x{:x}/{}\n  strings@0x{:x}/{}\n  lists@0x{:x}\n  procs@0x{:x}\n  vars@0x{:x}\n  sb7@0x{:x}\n  instances@0x{:x} end=0x{:x}",
            l.classes, l.class_count, l.mobtypes, l.mobtype_count, l.strings, l.string_count,
            l.lists, l.procs, l.vars, l.sb7, l.instances, l.instances_end
        );
    } else {
        println!("LAYOUT failed");
    }

    let opt = |name: &str| -> usize {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| usize::from_str_radix(args[i + 1].trim_start_matches("0x"), 16).ok())
            .unwrap_or(0)
    };
    let strings_off = opt("--strings");
    let str_count = opt("--str-count");
    let mut str_end = opt("--str-end");
    if str_end == 0 {
        str_end = data.len();
    }
    let mut strings: Vec<String> = Vec::new();
    let mut string_raw: Vec<Vec<u8>> = Vec::new();
    if strings_off > 0 && str_count > 0 {
        string_raw = parse_strings(&data, h.base, strings_off, str_count, str_end);
        strings = string_raw.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
        println!("strings={} (from 0x{:x}, end bound 0x{:x})", strings.len(), strings_off, str_end);
        for (i, s) in strings.iter().take(6).enumerate() {
            println!("  [{i}] {s:?}");
        }
    }

    if args.iter().any(|a| a == "--auto") {
        if let Some(l) = &layout {
            lists_off = l.lists;
            procs_off = l.procs;
        }
        let mut found = if lists_off != 0 { None } else { discover_by_strings(&data, &h) };
        if found.is_none() && lists_off == 0 && data.len() < (1 << 20) {
            found = discover(&data, &h);
        }
        if lists_off != 0 {
            println!(
                "AUTO layout lists@0x{:x} procs@0x{:x}",
                lists_off, procs_off
            );
        }
        match found {
            Some((off, ln, pn, vn, inn, iend)) => {
                println!(
                    "DISCOVER lists@0x{:x} lists={} procs={} vars={} instances={} end=0x{:x} rem={}",
                    off, ln, pn, vn, inn, iend, data.len() - iend
                );
                lists_off = off;
                procs_off = iend; // overwritten below by re-discovery of procs start
                // recompute procs offset as lists end
                if let Some((lend, _)) = parse_lists(&data, h.large, off) {
                    procs_off = lend;
                }
            }
            None => println!("DISCOVER failed"),
        }
    }
    if lists_off == 0 {
        println!("(pass --lists and --procs offsets to parse tables)");
        return;
    }
    if strings.is_empty() {
        if let Some(l) = &layout {
            let str_start = l.strings + if h.large { 4 } else { 2 };
            string_raw = parse_strings(&data, h.base, str_start, l.string_count, l.lists);
            strings = string_raw.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
            println!("AUTO strings start=0x{:x} n={}", str_start, strings.len());
        } else {
            let total_str = total_str as usize;
            if let Some((st, sn, se)) = find_string_table(&data, h.base, total_str) {
                string_raw = parse_strings(&data, h.base, st, sn, se + 1);
                strings = string_raw.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
                println!("AUTO strings start=0x{:x} n={}", st, strings.len());
            }
        }
    }

    let globals: Rc<RefCell<Vec<Val>>> = Rc::new(RefCell::new(Vec::new()));
    let mut var_names: Vec<u32> = Vec::new();
    let objects: Rc<RefCell<Vec<ObjSlot>>> = Rc::new(RefCell::new(Vec::new()));
    let lists_h: Rc<RefCell<Vec<Vec<Val>>>> = Rc::new(RefCell::new(Vec::new()));
    let assoc_h: Rc<RefCell<Vec<Assoc>>> = Rc::new(RefCell::new(Vec::new()));
    let class_paths: Vec<String> = layout
        .as_ref()
        .map(|l| {
            l.class_list
                .iter()
                .map(|c| strings.get(c.name as usize).cloned().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    let class_parents: Vec<u32> = layout
        .as_ref()
        .map(|l| l.class_list.iter().map(|c| c.parent).collect())
        .unwrap_or_default();
    if std::env::var("DM_DEBUG_CLS").is_ok() {
        if let Some(l) = layout.as_ref() {
            let mut n = 0;
            for (i, c) in l.class_list.iter().enumerate() {
                let path = class_paths.get(i).cloned().unwrap_or_default();
                if path.starts_with("/datum/foo") || (!path.is_empty() && path.starts_with("/datum/controller/subsystem") && n < 6) {
                    eprintln!(
                        "[cls] idx={} path={} init={} ivars={} vtable={} var_list={} ov={}",
                        i, path, c.initializer, c.initialized_vars, c.var_table, c.var_list, c.overrides
                    );
                    n += 1;
                }
            }
        }
    }
    let mut proc_infos: Vec<ProcInfo> = Vec::new();
    let mut proc_paths: Vec<String> = Vec::new();

    let mut lr = Reader::new(&data, lists_off);
    let list_count = lr.id(h.large);
    let mut lists: Vec<Vec<u32>> = Vec::with_capacity(list_count as usize);
    for _ in 0..list_count {
        let n = lr.u16();
        let mut v = Vec::with_capacity(n as usize);
        for _ in 0..n {
            v.push(lr.id(h.large));
        }
        lists.push(v);
    }
    println!("lists={} lists_end=0x{:x}", list_count, lr.p);

    if procs_off == 0 {
        return;
    }
    let mut pr = Reader::new(&data, procs_off);
    let proc_count = pr.id(h.large);
    println!("procs={}", proc_count);
    for i in 0..proc_count {
        let path_id = if h.vgen >= 224 || h.large { pr.id(h.large) } else { 0xFFFF };
        let name = pr.id(h.large);
        let desc = pr.id(h.large);
        let verb_cat = pr.id(h.large);
        let _src_param = pr.u8();
        let _src_kind = pr.u8();
        let flags = pr.u8();
        if flags >= 0x80 {
            let _ = pr.u32();
            let _ = pr.u8();
        }
        let code = pr.id(h.large);
        let locals = pr.id(h.large);
        let args_ = pr.id(h.large);
        let words = lists.get(code as usize).map(|v| v.as_slice()).unwrap_or(&[]);
        let head: Vec<String> = words.iter().take(16).map(|w| format!("{w:x}")).collect();
        let rp = strings.get(path_id as usize).cloned().unwrap_or_default();
        let rn = strings.get(name as usize).cloned().unwrap_or_default();
        if !quiet {
            println!(
                "proc[{i}] path={} name={:?} code={code} locals={locals} args={args_} len={}",
                if rp.is_empty() { format!("#{path_id}") } else { rp },
                if rn.is_empty() { format!("#{name}") } else { rn },
                words.len()
            );
        }
        if (i < 3 && !quiet) || disasm_idx.contains(&(i as usize)) {
            for line in disasm(words) {
                println!("      {line}");
            }
        }
        proc_paths.push(strings.get(path_id as usize).cloned().unwrap_or_default());
        proc_infos.push(ProcInfo {
            code: code as usize,
            locals: locals as usize,
            args: args_ as usize,
            waitfor: (flags & 0x04) != 0,
        });
    }
    println!("procs_end=0x{:x}", pr.p);


    if let Some((vend, vn)) = parse_vars(&data, h.vgen, h.lhs, h.large, pr.p) {
        let mut vr = Reader::new(&data, pr.p);
        let _ = vr.id(h.large);
        let _ = &h;
        println!("vars={vn} vars_end=0x{vend:x}");
        for k in 0..vn {
            let ty = vr.u8();
            let val = vr.u32();
            let nm = vr.id(h.large);
            globals.borrow_mut().push(Val { tag: ty, data: val });
            var_names.push(nm);
            if k < 12 {
                let resolved = strings.get(nm as usize).cloned().unwrap_or_default();
                println!("  var[{k}] type=0x{ty:02x} value={val} name={resolved:?}");
            }
        }
    }

    let mut defaults: Vec<Vec<(u32, Val)>> = Vec::new();
    if let Some(l) = &layout {
        for i in 0..l.class_list.len() {
            let mut chain: Vec<usize> = Vec::new();
            let mut ci = i;
            for _ in 0..64 {
                chain.push(ci);
                let p = l.class_list[ci].parent;
                if p != 0xFFFF && (p as usize) < l.class_list.len() {
                    ci = p as usize;
                } else {
                    break;
                }
            }
            chain.reverse();
            let mut map: HashMap<u32, Val> = HashMap::new();
            for ci in chain {
                let c = &l.class_list[ci];
                if c.var_list != 0xFFFF {
                    if let Some(pairs) = lists.get(c.var_list as usize) {
                        let mut k = 0usize;
                        while k + 1 < pairs.len() {
                            let vi = pairs[k] as usize;
                            if vi < var_names.len() {
                                let fid = var_names[vi];
                                let val = globals.borrow().get(vi).copied().unwrap_or(Val::null());
                                map.insert(fid, val);
                            }
                            k += 2;
                        }
                    }
                }
                if c.overrides != 0xFFFF {
                    if let Some(ov) = lists.get(c.overrides as usize) {
                        let mut k = 0usize;
                        while k < ov.len() {
                            let vid = ov[k] as usize;
                            k += 1;
                            let val = decode_value_val(ov, &mut k);
                            if vid < var_names.len() {
                                map.insert(var_names[vid], val);
                            }
                        }
                    }
                }
            }
            defaults.push(map.into_iter().collect());
        }
    }
    println!("DEFAULTS per class: {:?}", defaults.iter().take(6).map(|d| d.len()).collect::<Vec<_>>());
    for row in defaults.iter_mut() {
        for (_, v) in row.iter_mut() {
            if matches!(v.tag, 0x3E | 0x08 | 0x09 | 0x0A | 0x0B) {
                if let Some(p) = class_paths.get(v.data as usize) {
                    v.tag = class_type_tag(p);
                }
            }
        }
    }

    if std::env::var("DM_DEBUG_INIT").is_ok() {
        if let Some(l) = &layout {
            for i in 0..l.class_list.len().min(10) {
                let c = &l.class_list[i];
                if c.entry_off == 0 {
                    continue;
                }
                let path = class_paths.get(i).cloned().unwrap_or_default();
                let mut hits = String::new();
                let mut off = 0x14usize;
                while off + 4 <= 0x58 {
                    let o = c.entry_off + off;
                    if o + 4 <= data.len() {
                        let v = u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as usize;
                        if v < proc_infos.len() {
                            let code = proc_infos[v].code;
                            if let Some(words) = lists.get(code) {
                                let has_nl = words.contains(&0x1a);
                                let has_setvar = words.contains(&0x34);
                                let bad = words.iter().any(|w| {
                                    matches!(
                                        *w,
                                        0x29u32 | 0x2au32 | 0x30u32 | 0x0fu32 | 0x11u32 | 0xf8u32 | 0xfd | 0xff
                                    )
                                });
                                if has_nl && has_setvar && !bad && words.len() < 256 && words.len() >= 4 {
                                    hits.push_str(&format!(
                                        " off={:#x} proc={} len={} w={:?}",
                                        off, v, words.len(),
                                        &words[..words.len().min(10)]
                                    ));
                                }
                            }
                        }
                    }
                    off += 2;
                }
                eprintln!("[initdetect] i={} path={} {}", i, path, hits);
            }
        }
    }
    let parents_rc: Rc<Vec<u32>> = Rc::new(class_parents.clone());
    let class_tags_rc: Rc<Vec<u8>> = Rc::new(
        class_paths
            .iter()
            .map(|p| {
                if p.starts_with("/mob") {
                    0x08u8
                } else if p.starts_with("/obj") {
                    0x09
                } else if p.starts_with("/turf") {
                    0x0A
                } else if p.starts_with("/area") {
                    0x0B
                } else {
                    0x20
                }
            })
            .collect(),
    );
    let parent_type_id: u32 = strings
        .iter()
        .position(|s| s == "parent_type")
        .map(|i| i as u32)
        .unwrap_or(0xFFFF);
    let class_inits: Vec<u32> = layout
        .as_ref()
        .map(|l| l.class_list.iter().map(|c| c.initializer).collect())
        .unwrap_or_default();
    let defaults_rc: Rc<Vec<Vec<(u32, Val)>>> = Rc::new(defaults.clone());
    let mut grid_turfs: Vec<u32> = Vec::new();
    let mut turf_pos_map: std::collections::HashMap<u32, (i32, i32, i32)> =
        std::collections::HashMap::new();
    let mut world_dims: (i32, i32, i32) = (255, 255, 1);
    let x_id: u32 = strings
        .iter()
        .position(|s| s == "x")
        .map(|i| i as u32)
        .unwrap_or(0xFFFF);
    let y_id: u32 = strings
        .iter()
        .position(|s| s == "y")
        .map(|i| i as u32)
        .unwrap_or(0xFFFF);
    let z_id: u32 = strings
        .iter()
        .position(|s| s == "z")
        .map(|i| i as u32)
        .unwrap_or(0xFFFF);
    let loc_id_spatial: u32 = strings
        .iter()
        .position(|s| s == "loc")
        .map(|i| i as u32)
        .unwrap_or(0xFFFF);


    if let Some(l) = &layout {
        if let Some((mw, mh, mz, runs)) = parse_grid_runs(&data, &h) {
            let cells: u32 = runs.iter().map(|r| r.3).sum();
            let mut turfs = 0usize;
            let mut areas = 0usize;
            let mut extras = 0usize;
            let mut first_turf_class: Option<u32> = None;
            let mut first_area_class: Option<u32> = None;
            let loc_id = strings.iter().position(|s| s == "loc").map(|i| i as u32);
            let mut cell_turf: Vec<u32> = Vec::with_capacity(cells as usize);
            let mut turf_hist: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
            {
                let mut o = objects.borrow_mut();
                for (t, a, e, dup) in &runs {
                    for _ in 0..*dup {
                        let mut turf_id = u32::MAX;
                        if let Some(&(tag, val)) = l.inst_list.get(*t as usize) {
                            if tag == 0x0A || tag == 0x09 || tag == 0x08 {
                                if first_turf_class.is_none() {
                                    first_turf_class = Some(val);
                                }
                                turf_id = o.len() as u32;
                                let mut fields: HashMap<u32, Val> = HashMap::new();
                                if let Some(d) = defaults.get(val as usize) {
                                    for (k, v) in d {
                                        fields.insert(*k, *v);
                                    }
                                }
                                if let Some(lid) = loc_id {
                                    fields.insert(lid, Val { tag: 0x29, data: turf_id });
                                }
                                o.push(ObjSlot { class_id: val, fields });
                                *turf_hist.entry(val).or_insert(0) += 1;
                                turfs += 1;
                            }
                        }
                        cell_turf.push(turf_id);
                        if let Some(&(tag, val)) = l.inst_list.get(*a as usize) {
                            if tag == 0x0B || tag == 0x0A {
                                if first_area_class.is_none() {
                                    first_area_class = Some(val);
                                }
                                o.push(ObjSlot { class_id: val, fields: HashMap::new() });
                                areas += 1;
                            }
                        }
                        if *e != 0xFFFF {
                            if let Some(&(_, val)) = l.inst_list.get(*e as usize) {
                                o.push(ObjSlot { class_id: val, fields: HashMap::new() });
                                extras += 1;
                            }
                        }
                    }
                }
                grid_turfs = cell_turf.clone();
                world_dims = (mw as i32, mh as i32, mz as i32);
                let mwu = mw as usize;
                let mhu = mh as usize;
                for (idx, tid) in cell_turf.iter().enumerate() {
                    if *tid != u32::MAX {
                        let x0 = idx % mwu;
                        let y0 = (idx / mwu) % mhu;
                        let z0 = idx / (mwu * mhu);
                        turf_pos_map.insert(*tid, (x0 as i32 + 1, y0 as i32 + 1, z0 as i32 + 1));
                    }
                }
                let mut pos = 0usize;
                let mut extra_cells: Vec<usize> = Vec::new();
                let mut first_extra_class: Option<u32> = None;
                for (off, inst) in &l.map_add {
                    pos += *off as usize;
                    if let Some(&(_, val)) = l.inst_list.get(*inst as usize) {
                        if first_extra_class.is_none() {
                            first_extra_class = Some(val);
                        }
                        let mut fields: HashMap<u32, Val> = HashMap::new();
                        if let Some(d) = defaults.get(val as usize) {
                            for (k, v) in d {
                                fields.insert(*k, *v);
                            }
                        }
                        if let (Some(lid), Some(tid)) = (loc_id, cell_turf.get(pos).copied()) {
                            if tid != u32::MAX {
                                fields.insert(lid, Val { tag: 0x29, data: tid });
                            }
                        }
                        o.push(ObjSlot { class_id: val, fields });
                        extras += 1;
                        extra_cells.push(pos);
                    }
                }
                let mut hist: Vec<(String, usize)> = turf_hist
                    .iter()
                    .map(|(c, n)| {
                        (
                            class_paths.get(*c as usize).cloned().unwrap_or_default(),
                            *n,
                        )
                    })
                    .collect();
                hist.sort_by(|a, b| b.1.cmp(&a.1));
                println!("MAP turf types: {hist:?}");
                if !extra_cells.is_empty() {
                    let show: Vec<usize> = extra_cells.iter().take(9).copied().collect();
                    let ecn = first_extra_class
                        .and_then(|c| class_paths.get(c as usize).cloned())
                        .unwrap_or_default();
                    println!("MAP extras at cells {show:?} first={ecn}");
                }
            }
            let tn = first_turf_class
                .and_then(|c| class_paths.get(c as usize).cloned())
                .unwrap_or_default();
            let an = first_area_class
                .and_then(|c| class_paths.get(c as usize).cloned())
                .unwrap_or_default();
            println!(
                "MAP {mw}x{mh}x{mz} cells={cells} turfs={turfs}({tn}) areas={areas}({an}) extras={extras} objects={}",
                objects.borrow().len()
            );
        }
    }
    let class_index: HashMap<String, u32> = class_paths
        .iter()
        .enumerate()
        .map(|(i, p)| (p.clone(), i as u32))
        .collect();
    let mut proc_class: Vec<u32> = Vec::with_capacity(proc_paths.len());
    let mut proc_suffix: Vec<String> = Vec::with_capacity(proc_paths.len());
    for p in &proc_paths {
        let mut cid = 0xFFFFu32;
        let mut suffix = String::new();
        let mut idx = p.len();
        while let Some(pos) = p[..idx].rfind('/') {
            if let Some(&c) = class_index.get(&p[..pos]) {
                cid = c;
                suffix = p[pos..].to_string();
                break;
            }
            if pos == 0 {
                break;
            }
            idx = pos;
        }
        proc_class.push(cid);
        proc_suffix.push(suffix);
    }
    let type_field: u32 = strings
        .iter()
        .position(|x| x == "type")
        .unwrap_or(37) as u32;
    let proc_index: HashMap<String, usize> = proc_paths
        .iter()
        .enumerate()
        .map(|(i, p)| (p.clone(), i))
        .collect();
    if exec_idx != usize::MAX || boot {
        if std::env::var("DM_DEBUG_VAS").is_ok() {
            for key in [
                "/datum/config_entry/proc/ValidateAndSet",
                "/datum/config_entry/string/ValidateAndSet",
                "/datum/config_entry/string/stationname/ValidateAndSet",
            ] {
                eprintln!("[pidx] {} -> {:?}", key, proc_index.get(key));
            }
        }
        let mut vm = Vm {
            lists: &lists,
            procs: &proc_infos,
            len_id: strings
                .iter()
                .position(|s| s == "len")
                .map(|i| i as u32)
                .unwrap_or(57),
            t2t_seen: Cell::new(0),
            grid_turfs: Rc::new(grid_turfs.clone()),
            turf_pos: Rc::new(turf_pos_map.clone()),
            world_dims,
            x_id,
            y_id,
            z_id,
            loc_id_spatial,
            parents_rc: parents_rc.clone(),
            class_tags_rc: class_tags_rc.clone(),
            parent_type_id,
            globals: globals.clone(),
            objects: objects.clone(),
            dmlists: lists_h.clone(),
            assoc: assoc_h.clone(),
            strings: &strings,
            string_raw: &string_raw,
            class_paths: &class_paths,
            class_parents: &class_parents,
            proc_class: &proc_class,
            proc_suffix: &proc_suffix,
            proc_index: &proc_index,
            proc_paths: &proc_paths,
            class_defaults: defaults_rc.clone(),
            pending: RefCell::new(Vec::new()),
            now: Cell::new(0),
            rng: Cell::new(0x2545F4914F6CDD1D),
            dyn_strings: RefCell::new(Vec::new()),
            intern: RefCell::new(HashMap::new()),
            base_dir: base_dir.clone(),
            cur_proc: Cell::new(usize::MAX),
            call_stack: RefCell::new(Vec::new()),
            lenient: false,
            serve: false,
            gv_newop_seen: Cell::new(0),
            resume_slot: Cell::new(false),
            suspended: Cell::new(false),
            sleep_seen: Cell::new(0),
            master_new_seen: Cell::new(0),
            gv_new_seen: Cell::new(0),
            crash_seen: Cell::new(0),
            copy_seen: Cell::new(0),
            tag3e_seen: Cell::new(0),
            master_init: Cell::new(0),
            sub_any: Cell::new(0),
            sub_init: Cell::new(0),
            sub_fire: Cell::new(0),
            proc_calls: Cell::new(0),
            type_field,
            class_inits: class_inits.clone(),
            created_cfg: Cell::new(0),
            typekey_sets: Cell::new(0),
            err_log: RefCell::new(Vec::new()),
            missing: RefCell::new(std::collections::HashSet::new()),
        };
        vm.lenient = lenient;
        if boot {
            let genesis = proc_index
                .get("/world/Genesis")
                .or_else(|| proc_index.get("/world/proc/Genesis"))
                .copied();
            let wnew = proc_index.get("/world/New").copied();
            if let Some(g) = genesis {
                match vm.call(g, vec![Val::num(0.0)], 0, Val::null()) {
                    Ok(_) => println!("BOOT /world/Genesis ok"),
                    Err(e) => println!("BOOT /world/Genesis error: {e}"),
                }
            } else {
                println!("BOOT no /world/Genesis proc");
            }
            if let Some(w) = wnew {
                match vm.call(w, Vec::new(), 0, Val::null()) {
                    Ok(v) => println!("BOOT /world/New ok result={} (tag 0x{:02x})", v.as_f32(), v.tag),
                    Err(e) => println!("BOOT /world/New error: {e}"),
                }
            } else {
                println!("BOOT no /world/New proc");
            }
            println!(
                "DIAG config_entry objects created = {}, typepath keys stored = {}",
                vm.created_cfg.get(),
                vm.typekey_sets.get()
            );
            if serve_ticks > 0 {
                vm.serve = true;
                for _ in 0..serve_ticks {
                    vm.drain();
                    let t = vm.now.get();
                    vm.now.set(t + 1);
                }
                println!(
                    "ACTIVITY: proc_calls={} master_Init={} sub_any={} subsystem_Init={} subsystem_fire={} now={} pending={}",
                    vm.proc_calls.get(),
                    vm.master_init.get(),
                    vm.sub_any.get(),
                    vm.sub_init.get(),
                    vm.sub_fire.get(),
                    vm.now.get(),
                    vm.pending.borrow().len()
                );
                println!("ACTIVITY stack_depth={} copy_seen={}", vm.call_stack.borrow().len(), vm.copy_seen.get());
                if std::env::var("DM_DEBUG_SUB").is_ok() {
                    let dep_id = vm.strings.iter().position(|s| s == "dependencies").map(|i| i as u32);
                    let dependents_id = vm.strings.iter().position(|s| s == "dependents").map(|i| i as u32);
                    let mut out = String::new();
                    let objs = vm.objects.borrow();
                    for o in objs.iter() {
                        let path = vm.class_paths.get(o.class_id as usize).cloned().unwrap_or_default();
                        if !path.starts_with("/datum/controller/subsystem/") {
                            continue;
                        }
                        let items: Vec<Val> = dep_id
                            .and_then(|id| o.fields.get(&id).copied())
                            .filter(|v| v.tag == 0x28)
                            .and_then(|v| vm.dmlists.borrow().get(v.data as usize).cloned())
                            .unwrap_or_default();
                        let deps: Vec<String> = items
                            .iter()
                            .map(|v| vm.class_paths.get(v.data as usize).cloned().unwrap_or_default())
                            .collect();
                        let items2: Vec<Val> = dependents_id
                            .and_then(|id| o.fields.get(&id).copied())
                            .filter(|v| v.tag == 0x28)
                            .and_then(|v| vm.dmlists.borrow().get(v.data as usize).cloned())
                            .unwrap_or_default();
                        let mut depnts: Vec<String> = items2
                            .iter()
                            .map(|v| {
                                if v.tag == 0x29 {
                                    vm.objects.borrow().get(v.data as usize).and_then(|x| vm.class_paths.get(x.class_id as usize).cloned()).unwrap_or_default()
                                } else {
                                    format!("tag0x{:x}", v.tag)
                                }
                            })
                            .collect();
                        depnts.sort();
                        out.push_str(&format!("EDGE\t{}\tDEPS\t{}\tDEPENDENTS\t{}\n", path, deps.join(","), depnts.join(",")));
                    }
                    let _ = std::fs::write("edge_dump.txt", out);
                }
                let errs = vm.err_log.borrow();
                println!("SERVE: {} errors captured over {} ticks", errs.len(), serve_ticks);
                let mut seen = std::collections::HashSet::new();
                let mut shown = 0;
                for e in errs.iter() {
                    if seen.insert(e.clone()) {
                        println!("SERVE-ERR: {e}");
                        shown += 1;
                        if shown >= 80 {
                            println!("SERVE-ERR: ... (truncated)");
                            break;
                        }
                    }
                }
            }
        } else {
            let argv: Vec<Val> = arg_floats.iter().map(|&v| Val::num(v)).collect();
            match vm.call(exec_idx, argv, 0, Val::null()) {
                Ok(v) => {
                    if v.tag == 0x06 {
                        println!("EXEC ok result=\"{}\" (string)", vm.render_val(&v));
                    } else {
                        println!("EXEC ok result={} (tag 0x{:02x})", v.as_f32(), v.tag);
                    }
                }
                Err(e) => println!("EXEC error: {e}"),
            }
        }
        vm.drain();
    }

    if !exec_seq.is_empty() {
        let vm = Vm {
            lists: &lists,
            procs: &proc_infos,
            len_id: strings
                .iter()
                .position(|s| s == "len")
                .map(|i| i as u32)
                .unwrap_or(57),
            t2t_seen: Cell::new(0),
            grid_turfs: Rc::new(grid_turfs.clone()),
            turf_pos: Rc::new(turf_pos_map.clone()),
            world_dims,
            x_id,
            y_id,
            z_id,
            loc_id_spatial,
            parents_rc: parents_rc.clone(),
            class_tags_rc: class_tags_rc.clone(),
            parent_type_id,
            globals: globals.clone(),
            objects: objects.clone(),
            dmlists: lists_h.clone(),
            assoc: assoc_h.clone(),
            strings: &strings,
            string_raw: &string_raw,
            class_paths: &class_paths,
            class_parents: &class_parents,
            proc_class: &proc_class,
            proc_suffix: &proc_suffix,
            proc_index: &proc_index,
            proc_paths: &proc_paths,
            class_defaults: defaults_rc.clone(),
            pending: RefCell::new(Vec::new()),
            now: Cell::new(0),
            rng: Cell::new(0x2545F4914F6CDD1D),
            dyn_strings: RefCell::new(Vec::new()),
            intern: RefCell::new(HashMap::new()),
            base_dir: base_dir.clone(),
            cur_proc: Cell::new(usize::MAX),
            call_stack: RefCell::new(Vec::new()),
            lenient: false,
            serve: false,
            gv_newop_seen: Cell::new(0),
            resume_slot: Cell::new(false),
            suspended: Cell::new(false),
            sleep_seen: Cell::new(0),
            master_new_seen: Cell::new(0),
            gv_new_seen: Cell::new(0),
            crash_seen: Cell::new(0),
            copy_seen: Cell::new(0),
            tag3e_seen: Cell::new(0),
            master_init: Cell::new(0),
            sub_any: Cell::new(0),
            sub_init: Cell::new(0),
            sub_fire: Cell::new(0),
            proc_calls: Cell::new(0),
            type_field,
            class_inits: class_inits.clone(),
            created_cfg: Cell::new(0),
            typekey_sets: Cell::new(0),
            err_log: RefCell::new(Vec::new()),
            missing: RefCell::new(std::collections::HashSet::new()),
        };
        for idx in &exec_seq {
            match vm.call(*idx, Vec::new(), 0, Val::null()) {
                Ok(v) => println!("SEQ proc[{idx}] -> {} (tag 0x{:02x})", v.as_f32(), v.tag),
                Err(e) => {
                    println!("SEQ proc[{idx}] error: {e}");
                    break;
                }
            }
            let t = vm.now.get();
            vm.now.set(t + 1);
            vm.drain();
        }
    }
}





















