//! Built-in procedures, lists, formatting, and JSON conversion.

use super::state::*;

fn file_pattern_matches(mut pattern: &[u8], mut name: &[u8]) -> bool {
    let mut retry = None;
    while let Some((&byte, rest)) = name.split_first() {
        match pattern.split_first() {
            Some((&b'*', tail)) => {
                retry = Some((tail, name));
                pattern = tail;
            }
            Some((&token, tail)) if token == byte || token == b'?' && byte != b'.' => {
                pattern = tail;
                name = rest;
            }
            _ if matches!(pattern.first(), Some(b'?')) && byte == b'.' => {
                pattern = &pattern[1..];
            }
            _ => {
                let Some((tail, remaining)) = retry else { return false };
                let Some((_, remaining)) = remaining.split_first() else { return false };
                retry = Some((tail, remaining));
                pattern = tail;
                name = remaining;
            }
        }
    }
    pattern.iter().all(|&byte| matches!(byte, b'*' | b'?'))
}

impl<'a> Vm<'a> {
    pub(crate) fn next_u64(&self) -> u64 {
        let mut x = self.rng.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng.set(x);
        x
    }

    pub(crate) fn next_f64(&self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    pub(crate) fn render_val(&self, v: &Val) -> String {
        match v.tag {
            0x00 => String::new(),
            0x2A => format_val(v, self.strings),
            0x06 => self.string_of(v.data),
            0x26 => self.proc_paths.get(v.data as usize).cloned().unwrap_or_default(),
            0x27 if *v != CONSOLE_LOG => self.string_of(v.data),
            0x08 | 0x09 | 0x0A | 0x0B | 0x20 => self
                .class_paths
                .get(v.data as usize)
                .cloned()
                .unwrap_or_else(|| format!("type{}", v.tag)),
            _ => format_val(v, self.strings),
        }
    }

    pub(crate) fn render_interpolation(&self, value: Val, code: u8, article: u8) -> String {
        if value.tag != 0x29 {
            return self.render_val(&value);
        }
        let objects = self.objects.borrow();
        let Some(object) = objects.get(value.data as usize) else { return String::new() };
        let class = object.class_id as usize;
        let path = self.class_paths.get(class).map_or("", String::as_str);
        let Some(name) = object.fields.get(&self.name_id) else { return path.to_owned() };
        let text = self.render_val(name);
        let atom = matches!(self.class_tags_rc.get(class), Some(0x08..=0x0B));
        if !atom || text.is_empty() {
            return text;
        }
        let marker = (name.tag == 0x06)
            .then(|| self.string_raw.get(name.data as usize)).flatten()
            .and_then(|raw| raw.strip_prefix(&[0xFF])).and_then(|raw| raw.first());
        let text = if matches!(marker, Some(0x15 | 0x16)) {
            text.trim_start_matches('\u{fffd}').trim_start_matches(['\u{15}', '\u{16}'])
        } else { &text };
        let proper = marker == Some(&0x15) || marker != Some(&0x16)
            && text.chars().next().is_some_and(char::is_uppercase);
        if proper || text.is_empty() {
            return text.to_owned();
        }
        let vowel = text.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']);
        let prefix = match (article, code) {
            (6, _) if vowel => "an ",
            (6, _) => "a ",
            (7, _) if vowel => "An ",
            (7, _) => "A ",
            (9, _) | (_, 2) => "The ",
            (8, _) | (_, 1) => "the ",
            _ => "",
        };
        format!("{prefix}{text}")
    }

    pub(crate) fn output(&self, target: Val, text: &str) -> Result<(), String> {
        use std::io::Write;

        if target.tag == 0x27 && target != CONSOLE_LOG {
            let path = self.resolve_path(&self.string_of(target.data));
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path)
                .map_err(|err| format!("output to {}: {err}", path.display()))?;
            writeln!(file, "{text}").map_err(|err| format!("output to {}: {err}", path.display()))?;
        } else {
            println!("{text}");
        }
        Ok(())
    }

    pub(crate) fn string_of(&self, id: u32) -> String {
        if let Some(s) = self.strings.get(id as usize) {
            return s.clone();
        }
        let base = self.strings.len() as u32;
        if id >= base {
            if let Some(s) = self.dyn_strings.borrow().get((id - base) as usize) {
                return s.clone();
            }
        }
        String::new()
    }

    pub(crate) fn alloc_string(&self, s: String) -> u32 {
        let mut map = self.intern.borrow_mut();
        if map.is_empty() {
            for (i, t) in self.strings.iter().enumerate() {
                map.entry(t.clone()).or_insert(i as u32);
            }
        }
        if let Some(&id) = map.get(&s) {
            return id;
        }
        let base = self.strings.len() as u32;
        let mut d = self.dyn_strings.borrow_mut();
        d.push(s.clone());
        let id = base + (d.len() as u32 - 1);
        drop(d);
        map.insert(s, id);
        id
    }

    pub(crate) fn resolve_path(&self, rel: &str) -> std::path::PathBuf {
        let mut p = std::path::PathBuf::from(&self.base_dir);
        for part in rel.split('/') {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." {
                p.pop();
                continue;
            }
            p.push(part);
        }
        p
    }

    pub(crate) fn flist(&self, value: Val) -> Result<Vec<Val>, String> {
        // BYOND treats a non-text argument like an omitted path.
        let path = if value.tag == 0x06 {
            self.string_of(value.data).replace('\\', "/")
        } else {
            String::new()
        };
        let (directory, pattern) = path.rsplit_once('/').unwrap_or(("", &path));
        // BYOND expands wildcards only in the final path component.
        if directory.contains(['*', '?']) {
            return Ok(Vec::new());
        }
        let directory = self.resolve_path(directory);
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(err) if matches!(err.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {
                return Ok(Vec::new());
            }
            Err(err) => return Err(format!("flist({path:?}): {err}")),
        };
        let pattern = if pattern.is_empty() { "*".to_owned() } else { pattern.to_ascii_lowercase() };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|err| format!("flist({path:?}): {err}"))?;
            let mut name = entry.file_name().to_string_lossy().into_owned();
            if !file_pattern_matches(pattern.as_bytes(), name.to_ascii_lowercase().as_bytes()) {
                continue;
            }
            if entry.path().is_dir() {
                name.push('/');
            }
            names.push(name);
        }
        names.sort_by_cached_key(|name| (name.to_ascii_lowercase(), name.clone()));
        Ok(names.into_iter().map(|name| Val { tag: 0x06, data: self.alloc_string(name) }).collect())
    }

    pub(crate) fn next_rand(&self) -> f32 {
        let mut x = self.rng.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng.set(x);
        ((x >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// `list += value` mutates the list in place in BYOND (aliases see the change).
    pub(crate) fn dm_add_inplace(&self, f: &Frame, a: Val, b: Val) -> Val {
        if a.tag == 0x28 {
            if b.tag == 0x28 {
                let more = f
                    .dmlists
                    .borrow()
                    .get(b.data as usize)
                    .cloned()
                    .unwrap_or_default();
                let mut dl = f.dmlists.borrow_mut();
                if let Some(l) = dl.get_mut(a.data as usize) {
                    l.extend(more);
                }
            } else if b.tag != 0x00 {
                let mut dl = f.dmlists.borrow_mut();
                if let Some(l) = dl.get_mut(a.data as usize) {
                    l.push(b);
                }
            }
            return a;
        }
        self.dm_add(f, a, b)
    }

    /// `list -= value` removes matching elements in place.
    pub(crate) fn dm_sub_inplace(&self, f: &Frame, a: Val, b: Val) -> Val {
        if a.tag == 0x28 {
            let rm = if b.tag == 0x28 {
                f.dmlists
                    .borrow()
                    .get(b.data as usize)
                    .cloned()
                    .unwrap_or_default()
            } else {
                vec![b]
            };
            let mut dl = f.dmlists.borrow_mut();
            if let Some(l) = dl.get_mut(a.data as usize) {
                if rm.iter().any(|r| val_eq(r, &a)) {
                    // keep non-list elements only (handled below)
                }
                for r in &rm {
                    if let Some(pos) = l.iter().rposition(|x| val_eq(x, r)) {
                        l.remove(pos);
                    }
                }
            }
            return a;
        }
        Val::num(a.as_f32() - b.as_f32())
    }

    /// `L &= M` keeps only the items that are present in M (list intersection, in place).
    pub(crate) fn dm_band(&self, f: &Frame, a: Val, b: Val) -> Val {
        if a.tag == 0x28 {
            let keep: Vec<Val> = if b.tag == 0x28 {
                f.dmlists
                    .borrow()
                    .get(b.data as usize)
                    .cloned()
                    .unwrap_or_default()
            } else {
                vec![b]
            };
            let mut dl = f.dmlists.borrow_mut();
            if let Some(l) = dl.get_mut(a.data as usize) {
                l.retain(|x| keep.iter().any(|k| val_eq(x, k)));
            }
            return a;
        }
        Val::num(((a.as_f32() as i64) & (b.as_f32() as i64)) as f32)
    }

    /// `L |= x` on a list is BYOND's union: append if not already present.
    pub(crate) fn dm_bor(&self, f: &Frame, a: Val, b: Val) -> Val {
        if a.tag == 0x28 || a.tag == 0x00 {
            let mut items = if a.tag == 0x28 {
                f.dmlists
                    .borrow()
                    .get(a.data as usize)
                    .cloned()
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            if b.tag == 0x28 {
                let more = f
                    .dmlists
                    .borrow()
                    .get(b.data as usize)
                    .cloned()
                    .unwrap_or_default();
                for m in more {
                    if !items.iter().any(|x| val_eq(x, &m)) {
                        items.push(m);
                    }
                }
            } else if b.tag != 0x00 && !items.iter().any(|x| val_eq(x, &b)) {
                items.push(b);
            }
            if a.tag == 0x28 {
                let mut dl = f.dmlists.borrow_mut();
                if let Some(l) = dl.get_mut(a.data as usize) {
                    *l = items;
                }
                return a;
            }
            let id = f.push_list(items);
            return Val { tag: 0x28, data: id };
        }
        Val::num(((a.as_f32() as i64) | (b.as_f32() as i64)) as f32)
    }

    pub(crate) fn dm_add(&self, f: &Frame, a: Val, b: Val) -> Val {
        if a.tag == 0x28 {
            let mut items = f
                .dmlists
                .borrow()
                .get(a.data as usize)
                .cloned()
                .unwrap_or_default();
            if b.tag == 0x28 {
                let more = f
                    .dmlists
                    .borrow()
                    .get(b.data as usize)
                    .cloned()
                    .unwrap_or_default();
                items.extend(more);
            } else if b.tag != 0x00 {
                items.push(b);
            }
            let id = f.push_list(items);
            Val { tag: 0x28, data: id }
        } else if a.tag == 0x06 || b.tag == 0x06 || a.tag == 0x00 || b.tag == 0x00 {
            let sa = if a.tag == 0x06 {
                self.string_of(a.data)
            } else if a.tag == 0x00 {
                String::new()
            } else {
                self.render_val(&a)
            };
            let sb = if b.tag == 0x06 {
                self.string_of(b.data)
            } else if b.tag == 0x00 {
                String::new()
            } else {
                self.render_val(&b)
            };
            let id = self.alloc_string(format!("{sa}{sb}"));
            Val { tag: 0x06, data: id }
        } else {
            Val::num(a.as_f32() + b.as_f32())
        }
    }

    pub(crate) fn builtin_call(
        &self,
        cname: &str,
        target: Val,
        argv: &[Val],
        f: &Frame,
    ) -> Option<Result<Val, String>> {
        if cname == "length" || cname == "file" || cname == "file2text"
            || cname == "fexists" || cname == "text2file" || cname == "text2path"
        {
            let a0 = argv.first().copied().unwrap_or(Val::null());
            match cname {
                "text2path" => {
                    let raw = self.string_of(a0.data);
                    let full = if raw.starts_with('/') {
                        raw.clone()
                    } else {
                        format!("/{raw}")
                    };
                    let mut out = Val::null();
                    for (i, cp) in self.class_paths.iter().enumerate() {
                        if *cp == full {
                            let tag = if cp.starts_with("/mob") {
                                0x08
                            } else if cp.starts_with("/obj") {
                                0x09
                            } else if cp.starts_with("/turf") {
                                0x0A
                            } else if cp.starts_with("/area") {
                                0x0B
                            } else {
                                0x20
                            };
                            out = Val { tag, data: i as u32 };
                            break;
                        }
                    }
                    if out.tag == 0x00 {
                        if let Some(i) = self.proc_index.get(&full) {
                            out = Val { tag: 0x26, data: *i as u32 };
                        }
                    }
                    return Some(Ok(out));
                }
                "length" => {
                    let n = if a0.tag == 0x28 {
                        f.dmlists
                            .borrow()
                            .get(a0.data as usize)
                            .map(|l| l.len())
                            .unwrap_or(0)
                    } else if a0.tag == 0x06 {
                        self.string_of(a0.data).len()
                    } else {
                        0
                    };
                    return Some(Ok(Val::num(n as f32)));
                }
                "file" => {
                    let p = self.resolve_path(&self.string_of(a0.data));
                    let s = p.to_string_lossy().into_owned();
                    let id = self.alloc_string(s);
                    return Some(Ok(Val { tag: 0x27, data: id }));
                }
                "fexists" => {
                    let p = self.resolve_path(&self.string_of(a0.data));
                    return Some(Ok(Val::num(if p.exists() { 1.0 } else { 0.0 })));
                }
                "file2text" => {
                    let p = self.resolve_path(&self.string_of(a0.data));
                    let bytes = match std::fs::read(&p) {
                        Ok(b) => b,
                        Err(_) => return Some(Ok(Val::null())),
                    };
                    let mut s = String::from_utf8_lossy(&bytes).into_owned();
                    if s.contains('\r') {
                        s = s.replace("\r\n", "\n").replace('\r', "\n");
                    }
                    let id = self.alloc_string(s);
                    return Some(Ok(Val { tag: 0x06, data: id }));
                }
                "text2file" => {
                    let text = argv
                        .first()
                        .map(|v| self.string_of(v.data))
                        .unwrap_or_default();
                    let fp = self.resolve_path(
                        &argv
                            .get(1)
                            .map(|v| self.string_of(v.data))
                            .unwrap_or_default(),
                    );
                    if let Some(parent) = fp.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let ok = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&fp)
                        .and_then(|mut fh| std::io::Write::write_all(&mut fh, text.as_bytes()))
                        .is_ok();
                    return Some(Ok(Val::num(if ok { 1.0 } else { 0.0 })));
                }
                _ => {}
            }
        }
        if cname == "ispath" || cname == "islist" || cname == "istype" || cname == "isnum"
            || cname == "istext" || cname == "isfile" || cname == "ismob" || cname == "isobj"
            || cname == "isturf" || cname == "isarea" || cname == "isdatum"
        {
            let v = argv.first().copied().unwrap_or(Val::null());
            let type_tags = [0x20u8, 0x08, 0x09, 0x0A, 0x0B];
            let truth = match cname {
                "ispath" => type_tags.contains(&v.tag) || (v.tag == 0x00 && false),
                "islist" => v.tag == 0x28,
                "isnum" => v.tag == 0x2A,
                "istext" => v.tag == 0x06,
                "isfile" => v.tag == 0x27,
                "ismob" => v.tag == 0x08,
                "isobj" => v.tag == 0x09,
                "isturf" => v.tag == 0x0A,
                "isarea" => v.tag == 0x0B,
                "isdatum" => v.tag == 0x20,
                _ => {
                    // istype(value, type)
                    let ty = argv.get(1).copied().unwrap_or(Val::null());
                    let mut ok = false;
                    if type_tags.contains(&ty.tag) || ty.tag == 0x29 {
                        let target = ty.data as usize;
                        let subj = if v.tag == 0x29 {
                            f.objects.borrow().get(v.data as usize).map(|o| o.class_id as usize)
                        } else if type_tags.contains(&v.tag) {
                            Some(v.data as usize)
                        } else {
                            None
                        };
                        if let Some(mut ci) = subj {
                            for _ in 0..64 {
                                if ci == target {
                                    ok = true;
                                    break;
                                }
                                let p = *self.class_parents.get(ci).unwrap_or(&0xFFFF);
                                if p == 0xFFFF || p as usize >= self.class_paths.len() {
                                    break;
                                }
                                ci = p as usize;
                            }
                        }
                    } else {
                        ok = v.tag != 0x00;
                    }
                    ok
                }
            };
            return Some(Ok(Val::num(if truth { 1.0 } else { 0.0 })));
        }
        if cname == "type2top" || cname == "type2top_quiet" {
            if let Some(a) = argv.first() {
                let mut out = Val::null();
                if let Some(p) = self.class_paths.get(a.data as usize) {
                    let seg = p.rsplit('/').next().unwrap_or("").to_string();
                    let id = self.alloc_string(seg);
                    out = Val { tag: 0x06, data: id };
                }
                return Some(Ok(out));
            }
            return Some(Ok(Val::null()));
        }
        if target.tag == 0x28 {
            let known = matches!(
                cname,
                "Join" | "Add" | "Remove" | "Find" | "Copy" | "Cut" | "Insert" | "Swap" | "Splice"
            );
            if known {
                return Some(self.list_method(cname, target.data, argv, f));
            }
        }
        None
    }

    pub(crate) fn list_method(&self, name: &str, id: u32, argv: &[Val], f: &Frame) -> Result<Val, String> {
        let items = f
            .dmlists
            .borrow()
            .get(id as usize)
            .cloned()
            .unwrap_or_default();
        match name {
            "Join" => {
                let sep = argv.first().copied().unwrap_or(Val::null());
                let sp = self.string_of(sep.data);
                let parts: Vec<String> = items
                    .iter()
                    .map(|v| {
                        if v.tag == 0x06 {
                            self.string_of(v.data)
                        } else {
                            self.render_val(v)
                        }
                    })
                    .collect();
                let sid = self.alloc_string(parts.join(&sp));
                Ok(Val { tag: 0x06, data: sid })
            }
            "Add" => {
                let mut ls = f.dmlists.borrow_mut();
                let list = &mut ls[id as usize];
                for v in argv.iter() {
                    list.push(*v);
                }
                Ok(Val::null())
            }
            "Remove" => {
                for v in argv.iter() {
                    let mut ls = f.dmlists.borrow_mut();
                    if let Some(pos) = ls[id as usize].iter().rposition(|x| val_eq(x, v)) {
                        ls[id as usize].remove(pos);
                        continue;
                    }
                    drop(ls);
                    let mut a = f.assoc.borrow_mut();
                    if let Some(m) = a.get_mut(id as usize) {
                        if let Some(pos) = m
                            .iter()
                            .rposition(|(k, val)| {
                                val_eq(val, v) || val_eq(&Val { tag: k.0, data: k.1 }, v)
                            })
                        {
                            m.remove(pos);
                        }
                    }
                }
                Ok(Val::null())
            }
            "Find" => {
                let mut out = Val::num(0.0);
                if let Some(v) = argv.first() {
                    let start = argv
                        .get(1)
                        .map(|s| s.as_f32())
                        .filter(|x| *x > 0.0)
                        .map(|x| (x as usize).saturating_sub(1))
                        .unwrap_or(0);
                    if start < items.len() {
                        if let Some(pos) = items[start..].iter().position(|x| val_eq(x, v)) {
                            out = Val::num((start + pos + 1) as f32);
                        }
                    }
                }
                Ok(out)
            }
            "Copy" => {
                let start = argv.first().map(|v| v.as_f32()).unwrap_or(1.0);
                let end = argv.get(1).map(|v| v.as_f32()).unwrap_or(0.0);
                let len = items.len();
                let s0 = if start < 1.0 {
                    0
                } else {
                    (start as usize - 1).min(len)
                };
                let e0 = if end <= 0.0 {
                    len
                } else {
                    ((end as usize).saturating_sub(1)).min(len)
                }
                .max(s0);
                let sub: Vec<Val> = items[s0..e0].to_vec();
                let nid = f.push_list(sub);
                Ok(Val { tag: 0x28, data: nid })
            }
            "Cut" => {
                let start = argv.first().map(|v| v.as_f32()).unwrap_or(1.0);
                let end = argv.get(1).map(|v| v.as_f32()).unwrap_or(0.0);
                let len = items.len();
                let s0 = if start < 1.0 {
                    0
                } else {
                    (start as usize - 1).min(len)
                };
                let e0 = if end <= 0.0 {
                    len
                } else {
                    ((end as usize).saturating_sub(1)).min(len)
                }
                .max(s0);
                let mut ls = f.dmlists.borrow_mut();
                ls[id as usize].drain(s0..e0);
                Ok(Val::null())
            }
            "Insert" => {
                let idx = argv.first().map(|v| v.as_f32()).unwrap_or(1.0);
                if let Some(v) = argv.get(1) {
                    let mut ls = f.dmlists.borrow_mut();
                    let list = &mut ls[id as usize];
                    let n = if idx < 1.0 {
                        0
                    } else {
                        (idx as usize - 1).min(list.len())
                    };
                    list.insert(n, *v);
                }
                Ok(Val::null())
            }
            "Swap" => {
                let a = argv.first().map(|v| v.as_f32()).unwrap_or(0.0) as usize;
                let b = argv.get(1).map(|v| v.as_f32()).unwrap_or(0.0) as usize;
                let mut ls = f.dmlists.borrow_mut();
                let list = &mut ls[id as usize];
                if a >= 1 && b >= 1 && a <= list.len() && b <= list.len() {
                    list.swap(a - 1, b - 1);
                }
                Ok(Val::null())
            }
            "Splice" => {
                let start = argv.first().map(|v| v.as_f32()).unwrap_or(1.0);
                let end = argv.get(1).map(|v| v.as_f32()).unwrap_or(0.0);
                let repl: Vec<Val> = if argv.len() > 2 {
                    if argv[2].tag == 0x28 {
                        f.dmlists
                            .borrow()
                            .get(argv[2].data as usize)
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        vec![argv[2]]
                    }
                } else {
                    Vec::new()
                };
                let mut ls = f.dmlists.borrow_mut();
                let list = &mut ls[id as usize];
                let len = list.len();
                let s0 = (start.max(1.0) as usize - 1).min(len);
                let e0 = if end <= 0.0 {
                    len
                } else {
                    (end as usize - 1).min(len)
                };
                let e0 = e0.max(s0);
                list.splice(s0..e0, repl.into_iter());
                Ok(Val::null())
            }
            _ => Ok(Val::null()),
        }
    }

    pub(crate) fn json_encode_val(&self, f: &Frame, v: &Val) -> String {
        match v.tag {
            0x00 => "null".to_string(),
            0x2A => {
                let x = v.as_f32();
                if x.is_nan() {
                    "null".to_string()
                } else if x.fract() == 0.0 && x.abs() < 1e15 {
                    format!("{}", x as i64)
                } else {
                    format!("{}", x)
                }
            }
            0x06 => serde_json::to_string(&self.string_of(v.data)).unwrap_or_else(|_| "null".into()),
            0x28 => {
                let assoc = f
                    .assoc
                    .borrow()
                    .get(v.data as usize)
                    .cloned()
                    .unwrap_or_default();
                if !assoc.is_empty() {
                    let mut map = serde_json::Map::new();
                    for ((tag, data), val) in assoc.iter() {
                        let key = if *tag == 0x06 {
                            self.string_of(*data)
                        } else {
                            format!("{}", Val { tag: *tag, data: *data }.as_f32())
                        };
                        let jv = serde_json::from_str(&self.json_encode_val(f, val))
                            .unwrap_or(serde_json::Value::Null);
                        map.insert(key, jv);
                    }
                    serde_json::Value::Object(map).to_string()
                } else {
                    let items = f
                        .dmlists
                        .borrow()
                        .get(v.data as usize)
                        .cloned()
                        .unwrap_or_default();
                    let arr: Vec<serde_json::Value> = items
                        .iter()
                        .map(|x| {
                            serde_json::from_str(&self.json_encode_val(f, x))
                                .unwrap_or(serde_json::Value::Null)
                        })
                        .collect();
                    serde_json::Value::Array(arr).to_string()
                }
            }
            _ => "null".to_string(),
        }
    }

    pub(crate) fn json_to_val(&self, f: &Frame, j: &serde_json::Value) -> Val {
        match j {
            serde_json::Value::Null => Val::null(),
            serde_json::Value::Bool(b) => Val::num(if *b { 1.0 } else { 0.0 }),
            serde_json::Value::Number(n) => Val::num(n.as_f64().unwrap_or(0.0) as f32),
            serde_json::Value::String(t) => {
                let id = self.alloc_string(t.clone());
                Val { tag: 0x06, data: id }
            }
            serde_json::Value::Array(a) => {
                let items: Vec<Val> = a.iter().map(|x| self.json_to_val(f, x)).collect();
                let id = f.push_list(items);
                Val { tag: 0x28, data: id }
            }
            serde_json::Value::Object(o) => {
                let id = f.push_list(Vec::new());
                for (k, v) in o.iter() {
                    let kid = self.alloc_string(k.clone());
                    let val = self.json_to_val(f, v);
                    assoc_setv(&mut f.assoc.borrow_mut()[id as usize], (0x06, kid), val);
                }
                Val { tag: 0x28, data: id }
            }
        }
    }


}
