//! Bytecode instruction execution.

use super::state::*;
use std::collections::HashMap;
use crate::opcodes::{opcode, OpKind};

impl<'a> Vm<'a> {
    pub(crate) fn exec(&self, words: &[u32], f: &mut Frame, depth: usize, stack: &mut Vec<Val>, mut pc: usize) -> Result<Outcome, String> {
        let mut budget: u64 = 0;
        while pc < words.len() {
            budget += 1;
            if budget > 50_000_000 {
                return Err(format!("instruction budget exceeded at pc {pc}"));
            }
            let here = pc;
            let op = words[pc];
            if std::env::var("DM_DEBUG_MI").is_ok()
                && self.proc_paths.get(self.cur_proc.get()).map(|p| p.ends_with("/datum/controller/master/Initialize")).unwrap_or(false)
            {
                self.typekey_sets.set(pc as u32);
            }
            pc += 1;
            match op {
                0x00 => return Ok(Outcome::Done(f.dot)),
                0x01 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut nargs: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        nargs.push(stack.pop().unwrap_or(Val::null()));
                    }
                    nargs.reverse();
                    let tp = stack.pop().unwrap_or(Val::null());
                    if tp.tag == 0x28 {
                        let n = nargs
                            .first()
                            .map(|v| v.as_f32().max(0.0) as usize)
                            .unwrap_or(0)
                            .min(1_000_000);
                        let id = f.push_list(vec![Val::null(); n]);
                        stack.push(Val { tag: 0x28, data: id });
                        continue;
                    }
                    if tp.tag == 0x27 {
                        let path_id = nargs
                            .first()
                            .map(|v| {
                                if v.tag == 0x06 {
                                    v.data
                                } else {
                                    let t = self.render_val(v);
                                    self.alloc_string(t)
                                }
                            })
                            .unwrap_or(0);
                        stack.push(Val { tag: 0x27, data: path_id });
                        continue;
                    }
                    let class_id = if matches!(tp.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20)
                        && (tp.data as usize) < self.class_paths.len()
                    {
                        tp.data
                    } else {
                        // new null()/non-typepath is a runtime error in BYOND; result is null.
                        // Never silently instantiate class id 0.
                        stack.push(Val::null());
                        continue;
                    };
                    if self
                        .class_paths
                        .get(class_id as usize)
                        .map(|p| p.contains("config_entry"))
                        .unwrap_or(false)
                    {
                        self.created_cfg.set(self.created_cfg.get() + 1);
                    }
                    if self
                        .class_paths
                        .get(class_id as usize)
                        .map(|p| p == "/datum/controller/global_vars")
                        .unwrap_or(false)
                        && self.gv_newop_seen.get() < 4
                    {
                        self.gv_newop_seen.set(self.gv_newop_seen.get() + 1);
                        let cs = self.call_stack.borrow();
                        let chain: Vec<String> = cs
                            .iter()
                            .rev()
                            .take(7)
                            .map(|i| {
                                self.proc_paths
                                    .get(*i)
                                    .cloned()
                                    .unwrap_or_else(|| format!("proc[{i}]"))
                            })
                            .collect();
                        eprintln!(
                            "[gvnewop] #{} now={} depth={} chain={:?}",
                            self.gv_newop_seen.get(),
                            self.now.get(),
                            cs.len(),
                            chain
                        );
                    }
                    let mut fields: HashMap<u32, Val> = HashMap::new();
                    if let Some(d) = self.class_defaults.get(class_id as usize) {
                        for (k, v) in d {
                            fields.insert(*k, *v);
                        }
                    }
                    {
                        let tag = self
                            .class_paths
                            .get(class_id as usize)
                            .map(|p| class_type_tag(p))
                            .unwrap_or(0x20);
                        fields.insert(self.type_field, Val { tag, data: class_id });
                    }
                    let id = {
                        let mut objs = f.objects.borrow_mut();
                        objs.push(ObjSlot { class_id, fields });
                        (objs.len() - 1) as u32
                    };
                    let obj = Val { tag: 0x29, data: id };
                    if matches!(object_tag(f, id), 0x08 | 0x09) {
                        set_loc(f, id, nargs.first().copied().unwrap_or(Val::null()));
                    }
                    self.run_initializers(class_id, obj, depth)?;
                    self.call_new(obj, nargs, depth)?;
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::PushConst(obj));
                        return Ok(Outcome::Yielded);
                    }
                    stack.push(obj);
                }
                0xcf => {
                    let lst = stack.pop().unwrap_or(Val::null());
                    let mut nargs: Vec<Val> = Vec::new();
                    if lst.tag == 0x28 {
                        nargs = f
                            .dmlists
                            .borrow()
                            .get(lst.data as usize)
                            .cloned()
                            .unwrap_or_default();
                    }
                    let tp = stack.pop().unwrap_or(Val::null());
                    if tp.tag == 0x28 {
                        let n = nargs
                            .first()
                            .map(|v| v.as_f32().max(0.0) as usize)
                            .unwrap_or(0)
                            .min(1_000_000);
                        let id = f.push_list(vec![Val::null(); n]);
                        stack.push(Val { tag: 0x28, data: id });
                        continue;
                    }
                    if tp.tag == 0x27 {
                        let path_id = nargs
                            .first()
                            .map(|v| {
                                if v.tag == 0x06 {
                                    v.data
                                } else {
                                    let t = self.render_val(v);
                                    self.alloc_string(t)
                                }
                            })
                            .unwrap_or(0);
                        stack.push(Val { tag: 0x27, data: path_id });
                        continue;
                    }
                    let class_id = if matches!(tp.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20)
                        && (tp.data as usize) < self.class_paths.len()
                    {
                        tp.data
                    } else {
                        // new null()/non-typepath is a runtime error in BYOND; result is null.
                        // Never silently instantiate class id 0.
                        stack.push(Val::null());
                        continue;
                    };
                    if self
                        .class_paths
                        .get(class_id as usize)
                        .map(|p| p.contains("config_entry"))
                        .unwrap_or(false)
                    {
                        self.created_cfg.set(self.created_cfg.get() + 1);
                    }
                    if self
                        .class_paths
                        .get(class_id as usize)
                        .map(|p| p == "/datum/controller/global_vars")
                        .unwrap_or(false)
                        && self.gv_newop_seen.get() < 4
                    {
                        self.gv_newop_seen.set(self.gv_newop_seen.get() + 1);
                        let cs = self.call_stack.borrow();
                        let chain: Vec<String> = cs
                            .iter()
                            .rev()
                            .take(7)
                            .map(|i| {
                                self.proc_paths
                                    .get(*i)
                                    .cloned()
                                    .unwrap_or_else(|| format!("proc[{i}]"))
                            })
                            .collect();
                        eprintln!(
                            "[gvnewop] #{} now={} depth={} chain={:?}",
                            self.gv_newop_seen.get(),
                            self.now.get(),
                            cs.len(),
                            chain
                        );
                    }
                    let mut fields: HashMap<u32, Val> = HashMap::new();
                    if let Some(d) = self.class_defaults.get(class_id as usize) {
                        for (k, v) in d {
                            fields.insert(*k, *v);
                        }
                    }
                    {
                        let tag = self
                            .class_paths
                            .get(class_id as usize)
                            .map(|p| class_type_tag(p))
                            .unwrap_or(0x20);
                        fields.insert(self.type_field, Val { tag, data: class_id });
                    }
                    let id = {
                        let mut objs = f.objects.borrow_mut();
                        objs.push(ObjSlot { class_id, fields });
                        (objs.len() - 1) as u32
                    };
                    let obj = Val { tag: 0x29, data: id };
                    if matches!(object_tag(f, id), 0x08 | 0x09) {
                        set_loc(f, id, nargs.first().copied().unwrap_or(Val::null()));
                    }
                    self.run_initializers(class_id, obj, depth)?;
                    self.call_new(obj, nargs, depth)?;
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::PushConst(obj));
                        return Ok(Outcome::Yielded);
                    }
                    stack.push(obj);
                }
                0x09b => {
                    let dst = stack.pop().unwrap_or(Val::null());
                    let src = stack.pop().unwrap_or(Val::null());
                    let sp = self.resolve_path(&self.string_of(src.data));
                    let dp = self.resolve_path(&self.string_of(dst.data));
                    let ok = std::fs::copy(&sp, &dp).is_ok();
                    stack.push(Val::num(if ok { 1.0 } else { 0.0 }));
                }
                0x0b2 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let top = *stack.last().unwrap_or(&Val::null());
                    if top.truthy() {
                        pc = l;
                    } else {
                        stack.pop();
                    }
                }
                0x0b3 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let top = *stack.last().unwrap_or(&Val::null());
                    if !top.truthy() {
                        pc = l;
                    } else {
                        stack.pop();
                    }
                }
                0x0b4 => {
                    let p = stack.pop().unwrap_or(Val::null());
                    let path = self.resolve_path(&self.string_of(p.data));
                    let ok = std::fs::remove_file(&path).is_ok();
                    stack.push(Val::num(if ok { 1.0 } else { 0.0 }));
                }
                0x0d => {
                    let v = stack.pop().unwrap_or(Val::null());
                    f.flag = v.truthy();
                }
                0x0da => {
                    let seed = stack.pop().unwrap_or(Val::null());
                    let bits = (seed.as_f32() as u64).wrapping_mul(6364136223846793005).wrapping_add(1);
                    self.rng.set(bits.max(1));
                }
                0x0e => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(if v.truthy() { 0.0 } else { 1.0 }));
                }
                0x0f => {
                    pc = *words.get(pc).unwrap_or(&0) as usize;
                }
                0x0f8 => {
                    pc = *words.get(pc).unwrap_or(&0) as usize;
                }
                0x0f9 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if f.flag {
                        pc = l;
                    }
                }
                0x0fa => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if !f.flag {
                        pc = l;
                    }
                }
                0x0fb => {
                    let n = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    for _ in 0..n {
                        stack.pop();
                    }
                }
                0x10 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if f.flag {
                        pc = l;
                    }
                }
                0x109 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data);
                    use md5::{Digest, Md5};
                    let mut h = Md5::new();
                    h.update(text.as_bytes());
                    let digest = h.finalize();
                    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
                    let id = self.alloc_string(hex);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x10a => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data);
                    let mut out = Val::null();
                    for (i, p) in self.class_paths.iter().enumerate() {
                        if *p == text {
                            out = Val { tag: 0x20, data: i as u32 };
                            break;
                        }
                    }
                    stack.push(out);
                }
                0x11 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if !f.flag {
                        pc = l;
                    }
                }
                0x116 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    for _ in 0..argc {
                        stack.pop();
                    }
                    let _func = stack.pop();
                    let _lib = stack.pop();
                    stack.push(Val::null());
                }
                0x12 => return Ok(Outcome::Done(stack.pop().unwrap_or(Val::null()))),
                0x12a => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    for _ in 0..argc {
                        stack.pop();
                    }
                    let cls = self
                        .class_paths
                        .iter()
                        .position(|p| p == "/matrix")
                        .map(|i| i as u32)
                        .unwrap_or(0);
                    let mut objs = f.objects.borrow_mut();
                    objs.push(ObjSlot { class_id: cls, fields: HashMap::new() });
                    let oid = objs.len() as u32 - 1;
                    drop(objs);
                    stack.push(Val { tag: 0x29, data: oid });
                }
                0x12c | 0x12e => {
                    pc += 1;
                }
                0x130 | 0x131 => {
                    let end = stack.pop().unwrap_or(Val::null()).as_f32() as i64;
                    let start = stack.pop().unwrap_or(Val::null()).as_f32() as i64;
                    let repl = self.render_val(&stack.pop().unwrap_or(Val::null()));
                    let needle = self.render_val(&stack.pop().unwrap_or(Val::null()));
                    let hay = self.render_val(&stack.pop().unwrap_or(Val::null()));
                    let out = self.replace_text_impl(&hay, &needle, &repl, start, end, op == 0x130);
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }

                0x131 => {
                    let _end = stack.pop();
                    let _start = stack.pop();
                    let repl = stack.pop().unwrap_or(Val::null());
                    let needle = stack.pop().unwrap_or(Val::null());
                    let hay = stack.pop().unwrap_or(Val::null());
                    let h = self.string_of(hay.data);
                    let n = self.string_of(needle.data);
                    let r = self.string_of(repl.data);
                    let out = if n.is_empty() { h } else { h.replace(&n, &r) };
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x138 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let out = self.json_encode_val(f, &v);
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x139 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data);
                    let parsed = serde_json::from_str::<serde_json::Value>(&text);
                    match parsed {
                        Ok(j) => {
                            let out = self.json_to_val(f, &j);
                            stack.push(out);
                        }
                        Err(_) => stack.push(Val::null()),
                    }
                }
                0x13a => {
                    let _flags = *words.get(pc).unwrap_or(&0);
                    pc += 1;
                    let _pattern = stack.pop();
                    stack.push(Val::null());
                }
                0x13b => {
                    let _args = stack.pop();
                    stack.push(Val::null());
                }
                0x13c => {
                    let v = *stack.last().unwrap_or(&Val::null());
                    stack.push(v);
                }
                0x13d | 0x13e => {
                    let v = stack.pop().unwrap_or(Val::null());
                    f.cache.set(v);
                    let label = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if v.tag == 0x00 {
                        if op == 0x13d {
                            stack.push(v);
                        }
                        pc = label;
                    }
                }
                0x13f => stack.push(Val::null()),
                0x140 | 0x141 => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    let eq = val_eq(&a, &b);
                    let t = if op == 0x140 { eq } else { !eq };
                    f.flag = t;
                    stack.push(Val::num(if t { 1.0 } else { 0.0 }));
                }
                0x142 => stack.insert(0, f.cache.get()),
                0x143 => {
                    if !stack.is_empty() {
                        let v = stack.remove(0);
                        f.cache.set(v);
                    }
                }
                0x144 => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(x.tan()));
                }
                0x145 => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(x.atan()));
                }
                0x146 => {
                    let y = stack.pop().unwrap_or(Val::null()).as_f32();
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(y.atan2(x)));
                }
                0x147 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(if v.tag == 0x28 { 1.0 } else { 0.0 }));
                }
                0x148 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = format!("0x{:x}", ((v.tag as u32) << 24) | v.data);
                    let id = self.alloc_string(text);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x14d => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data);
                    stack.push(Val::num(text.chars().count() as f32));
                }
                0x14e => {
                    let end = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let start = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let tv = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(tv.data);
                    let chars: Vec<char> = text.chars().collect();
                    let len = chars.len();
                    let s0 = if start < 1 { 0 } else { (start as usize - 1).min(len) };
                    let e0 = if end <= 0 { len } else { ((end as usize).saturating_sub(1)).min(len) };
                    let e0 = e0.max(s0);
                    let out: String = chars[s0..e0].iter().collect();
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x159 => {
                    let radix = stack.pop().unwrap_or(Val::null()).as_f32() as u32;
                    let digits = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let n = stack.pop().unwrap_or(Val::null()).as_f32();
                    let _ = digits;
                    let text = if radix == 10 || radix < 2 {
                        format!("{}", n as i64)
                    } else {
                        let mut x = n as i64;
                        let neg = x < 0;
                        if neg { x = -x; }
                        let mut d = Vec::new();
                        if x == 0 { d.push(b'0'); }
                        while x > 0 {
                            let r = (x % radix as i64) as u32;
                            d.push(if r < 10 { b'0' + r as u8 } else { b'a' + (r - 10) as u8 });
                            x /= radix as i64;
                        }
                        if neg { d.push(b'-'); }
                        d.reverse();
                        String::from_utf8_lossy(&d).into_owned()
                    };
                    let id = self.alloc_string(text);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x15d => {
                    let _argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let _tz = stack.pop().unwrap_or(Val::null());
                    let _fmt = stack.pop().unwrap_or(Val::null());
                    let t = stack.pop().unwrap_or(Val::null());
                    let secs = (t.as_f32() as i64).max(0) / 10;
                    let out = format!("{:02}:{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60, secs % 60);
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x16e => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data);
                    let id = self.alloc_string(text.trim().to_string());
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x19 => {
                    let n = stack.pop().unwrap_or(Val::null()).as_f32().max(0.0) as usize;
                    let n = n.min(1_000_000);
                    let id = f.push_list(vec![Val::null(); n]);
                    stack.push(Val { tag: 0x28, data: id });
                }
                0x1a => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut items: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        items.push(stack.pop().unwrap_or(Val::null()));
                    }
                    items.reverse();
                    let id = f.push_list(items);
                    stack.push(Val { tag: 0x28, data: id });
                }
                0x21 => {
                    let p = stack.pop().unwrap_or(Val::null()).as_f32();
                    let hit = if p <= 0.0 {
                        false
                    } else if p >= 100.0 {
                        true
                    } else {
                        self.next_f64() * 100.0 < p as f64
                    };
                    stack.push(Val::num(if hit { 1.0 } else { 0.0 }));
                }
                0x23 => {
                    let hi = stack.pop().unwrap_or(Val::null()).as_f32() as i64;
                    let lo = stack.pop().unwrap_or(Val::null()).as_f32() as i64;
                    let n = (hi - lo + 1).max(1) as f32;
                    let r = self.next_rand();
                    stack.push(Val::num((lo + (r * n) as i64) as f32));
                }
                0x24 => {
                    if std::env::var("DM_DEBUG_MI").is_ok() {
                        let pp = self.proc_paths.get(self.cur_proc.get()).cloned().unwrap_or_default();
                        if pp.ends_with("/datum/controller/master/Initialize") {
                            eprintln!("[mIsleep] pc={} stack={} now={}", pc, stack.len(), self.now.get());
                        }
                    }
                    let d = stack.pop().unwrap_or(Val::null()).as_f32().max(0.0);
                    let wake = self.now.get() + ((d / self.world.tick_lag.get()).ceil() as u64).max(1);
                    if self.sleep_seen.get() < 12 {
                        self.sleep_seen.set(self.sleep_seen.get() + 1);
                        let cur = self
                            .call_stack
                            .borrow()
                            .last()
                            .and_then(|i| self.proc_paths.get(*i))
                            .cloned()
                            .unwrap_or_default();
                        eprintln!("[sleep] d={} in={} depth={}", d, cur, self.call_stack.borrow().len());
                    }
                    self.pending.borrow_mut().push(TaskState {
                        frames: vec![Cont {
                            words: words.to_vec(),
                            pc,
                            stack: stack.clone(),
                            f: f.clone(),
                            proc: self.cur_proc.get(),
                            action: ResumeAction::None,
                        }],
                        wake,
                        call: None,
                    });
                    return Ok(Outcome::Yielded);
                }
                0x25 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let wake = self.now.get();
                    self.pending.borrow_mut().push(TaskState {
                        frames: vec![Cont {
                            words: words.to_vec(),
                            pc: l,
                            stack: Vec::new(),
                            f: f.clone(),
                            proc: self.cur_proc.get(),
                            action: ResumeAction::None,
                        }],
                        wake,
                        call: None,
                    });
                }
                0x29 | 0x2a => {
                    let var = decode_var(words, &mut pc);
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argv.reverse();
                    let r = self.invoke(var, argv, f, depth)?;
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::Push);
                        return Ok(Outcome::Yielded);
                    }
                    // BOTH 0x29 (Call) and 0x2a (CallStatement) leave a result on the
                    // stack. The compiler emits an explicit Pop after a statement call,
                    // so dropping the value here unbalances loops (observed: Master.
                    // Initialize's ForRange underflowed in tgstation.dmb).
                    stack.push(r);
                }
                0x2b => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argv.reverse();
                    let pv = stack.pop().unwrap_or(Val::null());
                    let mut found = None;
                    if pv.tag == 0x26 {
                        found = Some(pv.data as usize);
                    } else if pv.tag == 0x06 {
                        let path = self.string_of(pv.data);
                        if path.starts_with('/') {
                            found = self.proc_index.get(&path).copied();
                        }
                    }
                    let r = match found {
                        Some(i) => self.call(i, argv, depth + 1, Val::null())?,
                        None => Val::null(),
                    };
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::Push);
                        return Ok(Outcome::Yielded);
                    }
                    stack.push(r);
                }
                0x2c => {
                    let cur = self.cur_proc.get();
                    let mut out = Val::null();
                    if cur != usize::MAX {
                        let cid = *self.proc_class.get(cur).unwrap_or(&0xFFFF);
                        if cid != 0xFFFF {
                            let parent = *self.class_parents.get(cid as usize).unwrap_or(&0xFFFF);
                            if parent != 0xFFFF && (parent as usize) < self.class_paths.len() {
                                let suffix = self.proc_suffix.get(cur).cloned().unwrap_or_default();
                                let ppath = &self.class_paths[parent as usize];
                                let seg = suffix.trim_start_matches('/');
                                let want = format!("{}{}", ppath, suffix);
                                let want_proc = format!("{}/proc/{}", ppath, seg);
                                let found = self
                                    .proc_index
                                    .get(&want)
                                    .or_else(|| self.proc_index.get(&want_proc));
                                if let Some(pidx) = found {
                                    out = self.call(*pidx, f.args.clone(), depth + 1, f.src)?;
                                    if self.suspended.get() {
                                        self.suspend_frame(words, pc, stack, f, ResumeAction::PushSetFlag);
                                        return Ok(Outcome::Yielded);
                                    }
                                    f.flag = out.truthy();
                                }
                            }
                        }
                    }
                    stack.push(out);
                }
                0x30 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let pid = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argv.reverse();
                    let r = self.call(pid, argv, depth + 1, Val::null())?;
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::Push);
                        return Ok(Outcome::Yielded);
                    }
                    stack.push(r);
                }
                0x33 => {
                    let var = decode_var(words, &mut pc);
                    let v = self.read_var(f, &var)?;
                    stack.push(v);
                }
                0x34 | 0x35 => {
                    let var = decode_var(words, &mut pc);
                    let v = stack.pop().unwrap_or(Val::null());
                    set_var(f, var, v);
                    if op == 0x35 {
                        stack.push(v);
                    }
                }
                0x36 => stack.push(Val::num(if f.flag { 1.0 } else { 0.0 })),
                0x3e | 0x3f | 0x40 | 0x41 | 0x42 | 0x6a => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    let list_op = (op == 0x3e || op == 0x3f) && (a.tag == 0x28 || b.tag == 0x28);
                    let r = if list_op {
                        let a_items = if a.tag == 0x28 {
                            f.dmlists.borrow().get(a.data as usize).cloned().unwrap_or_default()
                        } else {
                            vec![a]
                        };
                        let out: Vec<Val> = if op == 0x3e {
                            let mut out = a_items;
                            if b.tag == 0x28 {
                                out.extend(
                                    f.dmlists.borrow().get(b.data as usize).cloned().unwrap_or_default(),
                                );
                            } else {
                                out.push(b);
                            }
                            out
                        } else {
                            let rm = if b.tag == 0x28 {
                                f.dmlists.borrow().get(b.data as usize).cloned().unwrap_or_default()
                            } else {
                                vec![b]
                            };
                            a_items.into_iter().filter(|x| !rm.iter().any(|r| val_eq(x, r))).collect()
                        };
                        let id = f.push_list(out);
                        Val { tag: 0x28, data: id }
                    } else if op == 0x3e {
                        self.dm_add(f, a, b)
                    } else {
                        let (x, y) = (a.as_f32(), b.as_f32());
                        Val::num(match op {
                            0x3f => x - y,
                            0x40 => x * y,
                            0x41 => x / y,
                            0x42 => x % y,
                            _ => x.powf(y),
                        })
                    };
                    stack.push(r);
                }
                0x13 | 0x14 | 0x15 | 0x16 | 0x17 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let ok = if v.tag == 0x29 {
                        let objs = f.objects.borrow();
                        if let Some(o) = objs.get(v.data as usize) {
                            let p = self
                                .class_paths
                                .get(o.class_id as usize)
                                .cloned()
                                .unwrap_or_default();
                            match op {
                                0x13 => true,
                                0x14 => p.starts_with("/mob"),
                                0x15 => p.starts_with("/obj"),
                                0x16 => p.starts_with("/area"),
                                _ => p.starts_with("/turf"),
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    f.flag = ok;
                }
                0x35 => {
                    let var = decode_var(words, &mut pc);
                    let v = stack.pop().unwrap_or(Val::null());
                    set_var(f, var, v);
                    stack.push(v);
                }
                0x79 => {
                    // PickSwitch: count, then (threshold, label) pairs, then default label.
                    let count = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut table: Vec<(u32, u32)> = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        let thr = *words.get(pc).unwrap_or(&0);
                        let lbl = *words.get(pc + 1).unwrap_or(&0);
                        pc += 2;
                        table.push((thr, lbl));
                    }
                    let default = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut seed = self.rng.get();
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    self.rng.set(seed);
                    let roll = ((seed >> 33) as u32) & 0xFFFF;
                    let mut dest = default;
                    for (thr, lbl) in table {
                        if roll < thr {
                            dest = lbl as usize;
                            break;
                        }
                    }
                    pc = dest;
                }
                0x97 => {
                    let cont = stack.pop().unwrap_or(Val::null());
                    let ty = stack.pop().unwrap_or(Val::null());
                    let mut out = Val::null();
                    let tc = ty.data as usize;
                    let is_sub = |ci: usize| -> bool {
                        let mut c = ci;
                        for _ in 0..64 {
                            if c == tc {
                                return true;
                            }
                            let p = *self.class_parents.get(c).unwrap_or(&0xFFFF);
                            if p == 0xFFFF || p as usize >= self.class_paths.len() {
                                return false;
                            }
                            c = p as usize;
                        }
                        false
                    };
                    if cont.tag == 0x28 {
                        let items = f
                            .dmlists
                            .borrow()
                            .get(cont.data as usize)
                            .cloned()
                            .unwrap_or_default();
                        for it in items {
                            if it.tag == 0x29 {
                                let ci = f.objects.borrow().get(it.data as usize).map(|o| o.class_id as usize);
                                if let Some(ci) = ci {
                                    if is_sub(ci) {
                                        out = it;
                                        break;
                                    }
                                }
                            }
                        }
                    } else {
                        let objs = f.objects.borrow();
                        for (i, o) in objs.iter().enumerate() {
                            if is_sub(o.class_id as usize) {
                                out = Val { tag: 0x29, data: i as u32 };
                                break;
                            }
                        }
                    }
                    stack.push(out);
                }
                0x128 => {
                    let lst = stack.pop().unwrap_or(Val::null());
                    let mut out = Val::null();
                    if lst.tag == 0x28 {
                        if let Some(m) = f.assoc.borrow().get(lst.data as usize) {
                            for (k, v) in m {
                                if k.0 == 0x2a && k.1 == 1 {
                                    out = *v;
                                }
                            }
                        }
                    }
                    stack.push(out);
                }
                0x14a => {
                    let high = stack.pop().unwrap_or(Val::null()).as_f32();
                    let low = stack.pop().unwrap_or(Val::null()).as_f32();
                    let val = stack.pop().unwrap_or(Val::null()).as_f32();
                    let (lo, hi) = if low > high { (high, low) } else { (low, high) };
                    stack.push(Val::num(val.max(lo).min(hi)));
                }
                0x173 => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(x * x));
                }
                0xbe => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let t = self.render_val(&v);
                    let esc = t
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('"', "&quot;")
                        .replace('\'', "&#39;");
                    let id = self.alloc_string(esc);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x99 => {
                    let file = stack.pop().unwrap_or(Val::null());
                    let text = stack.pop().unwrap_or(Val::null());
                    let t = self.render_val(&text);
                    let path = self.render_val(&file);
                    let full = if path.starts_with('/') {
                        path.clone()
                    } else {
                        format!("{}/{}", self.base_dir, path)
                    };
                    let mut prev = std::fs::read_to_string(&full).unwrap_or_default();
                    prev.push_str(&t);
                    let ok = std::fs::write(&full, prev).is_ok();
                    stack.push(Val::num(if ok { 1.0 } else { 0.0 }));
                }
                0x17e => {
                    let var = decode_var(words, &mut pc);
                    let v = stack.pop().unwrap_or(Val::null());
                    set_var(f, var, v);
                }
                0x1b..=0x1e | 0x59 | 0xad => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    let outer = matches!(op, 0x1c | 0x1e | 0xad);
                    let visible = matches!(op, 0x1b..=0x1e);
                    let id = f.push_list(self.range_items(f, a, b, outer, visible));
                    stack.push(Val { tag: 0x28, data: id });
                }
                0xac => {
                    let path = stack.pop().unwrap_or(Val::null());
                    let id = f.push_list(self.flist(path)?);
                    stack.push(Val { tag: 0x28, data: id });
                }
                0xae => {
                    if let Some(top) = stack.last_mut() {
                        if top.tag == 0x28 {
                            let items = f.dmlists.borrow().get(top.data as usize).cloned()
                                .ok_or_else(|| format!("invalid list {} in CopyList", top.data))?;
                            let assoc = f.assoc.borrow().get(top.data as usize).cloned()
                                .unwrap_or_default();
                            let id = f.push_list(items);
                            f.assoc.borrow_mut()[id as usize] = assoc;
                            top.data = id;
                        }
                    }
                }
                0x1f | 0x20 => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    let id = f.push_list(self.block_items(f, a, b));
                    stack.push(Val { tag: 0x28, data: id });
                }
                0x170 | 0x171 => {
                    let (a, b) = pop_block_coords(stack);
                    let id = f.push_list(self.block_coords(a, b));
                    stack.push(Val { tag: 0x28, data: id });
                }
                0x5a => {
                    let z = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let y = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let x = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let out = self
                        .turf_at(x, y, z)
                        .map(|t| Val { tag: 0x29, data: t })
                        .unwrap_or(Val::null());
                    stack.push(out);
                }
                0x86 => {
                    let dir = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let from = stack.pop().unwrap_or(Val::null());
                    f.flag = false;
                    if from.tag == 0x29 && matches!(object_tag(f, from.data), 0x08 | 0x09) {
                        let target = self.step_dir(f, from, dir);
                        if target.tag != 0 {
                            set_loc(f, from.data, target);
                            f.flag = true;
                        }
                    }
                }
                0x90 => {
                    let dir = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let rf = stack.pop().unwrap_or(Val::null());
                    stack.push(self.step_dir(f, rf, dir));
                }
                0x91..=0x93 => {
                    let limit = if op == 0x93 { Val::null() } else { stack.pop().unwrap_or(Val::null()) };
                    let target = stack.pop().unwrap_or(Val::null());
                    let from = stack.pop().unwrap_or(Val::null());
                    let step = match op {
                        0x91 => self.step_to(f, from, target, limit),
                        0x92 => self.step_away(f, from, target, limit),
                        _ => self.step_towards(f, from, target),
                    };
                    stack.push(step);
                }
                0x94 => {
                    let from = stack.pop().unwrap_or(Val::null());
                    stack.push(self.step_random(f, from));
                }
                0x95 => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(self.dist_between(f, a, b)));
                }
                0x96 => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(self.dir_between(f, a, b)));
                }
                0x50 => {
                    let v = *words.get(pc).unwrap_or(&0) as i32;
                    pc += 1;
                    stack.push(Val::num(v as f32));
                }
                0x51 => {
                    stack.pop();
                }
                0x52 => {
                    let kind = *words.get(pc).unwrap_or(&5);
                    pc += 1;
                    let filter = *words.get(pc).unwrap_or(&0);
                    pc += 1;
                    let top = stack.pop().unwrap_or(Val::null());
                    let mut items: Vec<Val> = Vec::new();
                    match kind {
                        6 => {
                            let a = stack.pop().unwrap_or(Val::null());
                            items = self.block_items(f, a, top);
                        }
                        7 | 8 | 13 | 14 => {
                            let a = stack.pop().unwrap_or(Val::null());
                            items = self.range_items(f, a, top, matches!(kind, 8 | 14), matches!(kind, 7 | 8));
                        }
                        19 => {
                            stack.push(top);
                            let (a, b) = pop_block_coords(stack);
                            items = self.block_coords(a, b);
                        }
                        _ => {
                            let coll = top;
                            if coll.tag == 0x28 {
                                if kind == 20 {
                                    let pos = f
                                        .dmlists
                                        .borrow()
                                        .get(coll.data as usize)
                                        .cloned()
                                        .unwrap_or_default();
                                    for (i, v) in pos.iter().enumerate() {
                                        items.push(Val::num((i + 1) as f32));
                                        items.push(*v);
                                    }
                                    let m = f
                                        .assoc
                                        .borrow()
                                        .get(coll.data as usize)
                                        .cloned()
                                        .unwrap_or_default();
                                    for (k, v) in m {
                                        items.push(Val { tag: k.0, data: k.1 });
                                        items.push(v);
                                    }
                                } else {
                                    items = f
                                        .dmlists
                                        .borrow()
                                        .get(coll.data as usize)
                                        .cloned()
                                        .unwrap_or_default();
                                    let keys: Vec<Val> = f
                                        .assoc
                                        .borrow()
                                        .get(coll.data as usize)
                                        .map(|m| {
                                            m.iter()
                                                .map(|(k, _)| Val { tag: k.0, data: k.1 })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    items.extend(keys);
                                }
                            }
                        }
                    }
                    if matches!(kind, 6..=8 | 13 | 14 | 19) && filter != 0 && filter & 0x1000 == 0 {
                        items.retain(|item| {
                            let bit = match object_tag(f, item.data) {
                                0x08 => 0x1,
                                0x09 => 0x2,
                                0x0A => 0x20,
                                0x0B => 0x100,
                                _ => 0,
                            };
                            filter & bit != 0
                        });
                    }
                    f.iters.push(IterState { items, index: 0, kind });
                }


                0x53 => {
                    let mut pushed = Val::null();
                    let mut value20 = Val::null();
                    let mut more = false;
                    let mut kind20 = false;
                    if let Some(it) = f.iters.last_mut() {
                        kind20 = it.kind == 20;
                        if kind20 {
                            if it.index + 1 < it.items.len() {
                                pushed = it.items[it.index];
                                value20 = it.items[it.index + 1];
                                it.index += 2;
                                more = true;
                            }
                        } else if it.index < it.items.len() {
                            pushed = it.items[it.index];
                            it.index += 1;
                            more = true;
                        }
                    }
                    if !more {
                        f.iters.pop();
                    }
                    f.flag = more;
                    if kind20 {
                        if more {
                            stack.push(pushed);
                            stack.push(value20);
                        } else {
                            stack.push(Val::null());
                            stack.push(Val::null());
                        }
                    } else {
                        stack.push(pushed);
                    }
                }

                0x54 => {
                    if let Some(it) = f.iters.pop() {
                        f.saved_iters.push(it);
                    }
                }
                0x55 => {
                    f.iters.pop();
                    if let Some(it) = f.saved_iters.pop() {
                        f.iters.push(it);
                    }
                }
                0x5b => {
                    let tp = stack.pop().unwrap_or(Val::null());
                    let mut found = Val::null();
                    if matches!(tp.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
                        let target = tp.data as usize;
                        let objs = f.objects.borrow();
                        'outer: for (i, o) in objs.iter().enumerate() {
                            let mut ci = o.class_id as usize;
                            for _ in 0..64 {
                                if ci == target {
                                    found = Val { tag: 0x29, data: i as u32 };
                                    break 'outer;
                                }
                                let p = *self.class_parents.get(ci).unwrap_or(&0xFFFF);
                                if p == 0xFFFF || p as usize >= self.class_paths.len() {
                                    break;
                                }
                                ci = p as usize;
                            }
                        }
                    }
                    stack.push(found);
                }
                0x60 => {
                    let mut v = decode_value_val(words, &mut pc);
                    if v.tag == 0x08 {
                        v.data = *self.mob_classes.get(v.data as usize)
                            .ok_or_else(|| format!("invalid mob type {}", v.data))?;
                    }
                    if v.tag == 0x3E {
                        let resolved = self.class_paths.get(v.data as usize).cloned();
                        if self.tag3e_seen.get() < 8 {
                            self.tag3e_seen.set(self.tag3e_seen.get() + 1);
                            eprintln!("[tag3e] data={} path={:?}", v.data, resolved);
                        }
                        if let Some(p) = resolved {
                            v.tag = class_type_tag(&p);
                        }
                    }
                    stack.push(v);
                }
                0x62 | 0x63 | 0x64 | 0x65 => {
                    let var = decode_var(words, &mut pc);
                    let old = get_var(f, &var);
                    let delta = if op == 0x62 || op == 0x63 { 1.0 } else { -1.0 };
                    let new = Val::num(old.as_f32() + delta);
                    set_var(f, var, new);
                    if op == 0x62 || op == 0x64 {
                        stack.push(new);
                    } else {
                        stack.push(old);
                    }
                }
                0x66 | 0x67 => {
                    let var = decode_var(words, &mut pc);
                    let cur = get_var(f, &var).as_f32();
                    let nv = if op == 0x66 { cur + 1.0 } else { cur - 1.0 };
                    set_var(f, var, Val::num(nv));
                }
                0x68 => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(x.abs()));
                }
                0x69 => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(x.max(0.0).sqrt()));
                }
                0x6b => {
                    let angle = stack.pop().unwrap_or(Val::null()).as_f32();
                    let dir = stack.pop().unwrap_or(Val::null()).as_f32();
                    const ORDER: [i32; 8] = [1, 5, 4, 6, 2, 10, 8, 9];
                    let d = dir as i32;
                    let out = if d == 0 {
                        0
                    } else if let Some(pos) = ORDER.iter().position(|x| *x == d) {
                        let mut steps = (angle / 45.0).round() as i32;
                        steps = ((steps % 8) + 8) % 8;
                        ORDER[((pos as i32 + steps) % 8) as usize]
                    } else {
                        d
                    };
                    stack.push(Val::num(out as f32));
                }
                0x6d => {
                    let v = stack.pop().unwrap_or(Val::null());
                    if std::env::var("DM_DEBUG_LEN").is_ok() && self.tag3e_seen.get() < 200 && (pc - 1) != 505 && (pc - 1) != 564 {
                        if let Some(pp) = self.proc_paths.get(self.cur_proc.get()) {
                            if pp.ends_with("/datum/controller/master/Initialize") {
                                self.tag3e_seen.set(self.tag3e_seen.get() + 1);
                                let n = if v.tag == 0x28 {
                                    f.dmlists.borrow().get(v.data as usize).map(|l| l.len()).unwrap_or(0)
                                        + f.assoc.borrow().get(v.data as usize).map(|a| a.len()).unwrap_or(0)
                                } else { 0 };
                                eprintln!("[len] pc={} tag=0x{:x} listlen={} raw3e={}", pc - 1, v.tag, n, v.data);
                            }
                        }
                    }
                    let n = match v.tag {
                        0x28 => {
                            let pos = f
                                .dmlists
                                .borrow()
                                .get(v.data as usize)
                                .map(|l| l.len())
                                .unwrap_or(0);
                            let assoc = f
                                .assoc
                                .borrow()
                                .get(v.data as usize)
                                .map(|a| a.len())
                                .unwrap_or(0);
                            pos + assoc
                        }
                        0x06 => self
                            .string_raw
                            .get(v.data as usize)
                            .map(|s| s.len())
                            .unwrap_or(0),
                        _ => 0,
                    };
                    stack.push(Val::num(n as f32));
                }
                0x6e => {
                    let end = stack.pop().unwrap_or(Val::null()).as_f32() as i64;
                    let start = stack.pop().unwrap_or(Val::null()).as_f32() as i64;
                    let tv = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(tv.data);
                    let bytes = text.as_bytes();
                    let len = bytes.len() as i64;
                    let s0 = if start < 1 { 0 } else { (start - 1).min(len) } as usize;
                    let e0 = if end <= 0 { len } else { (end - 1).min(len) } as usize;
                    let e0 = e0.max(s0);
                    let out = String::from_utf8_lossy(&bytes[s0..e0]).into_owned();
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x74 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data).to_uppercase();
                    let id = self.alloc_string(text);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x75 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data).to_lowercase();
                    let id = self.alloc_string(text);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x76 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = self.string_of(v.data);
                    let t = text.trim();
                    let out = if let Ok(n) = t.parse::<f64>() {
                        Val::num(n as f32)
                    } else {
                        Val::null()
                    };
                    stack.push(out);
                }
                0x77 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let n = v.as_f32();
                    let text = if n.fract() == 0.0 && n.abs() < 1e15 {
                        format!("{}", n as i64)
                    } else {
                        format!("{}", n)
                    };
                    let id = self.alloc_string(text);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x78 => {
                    let mut k = pc;
                    let count = *words.get(k).unwrap_or(&0) as usize;
                    k += 1;
                    let mut pairs: Vec<(Val, usize)> = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        let v = decode_value_val(words, &mut k);
                        let label = *words.get(k).unwrap_or(&0) as usize;
                        k += 1;
                        pairs.push((v, label));
                    }
                    let default = *words.get(k).unwrap_or(&0) as usize;
                    k += 1;
                    pc = k;
                    let subject = stack.pop().unwrap_or(Val::null());
                    let mut target = default;
                    for (v, label) in &pairs {
                        if val_eq(&subject, v) {
                            target = *label;
                            break;
                        }
                    }
                    pc = target;
                }
                0x7b => {
                    let idx = stack.pop().unwrap_or(Val::null());
                    let lst = stack.pop().unwrap_or(Val::null());
                    let mut out = Val::null();
                    if lst.tag == 0x28 {
                        let proxy_opt = f.vars_proxies.borrow().get(&lst.data).copied();
                        if let Some(proxy) = proxy_opt {
                            if idx.tag == 0x06 {
                                out = vars_value(f, proxy, idx.data);
                            }
                        } else {
                        let key = (idx.tag, idx.data);
                        {
                            let a = f.assoc.borrow();
                            if let Some(m) = a.get(lst.data as usize) {
                                if let Some(x) = assoc_find(m, key) {
                                    out = *x;
                                }
                            }
                        }
                        if out.tag == 0x00 {
                            let i = idx.as_f32();
                            if i >= 1.0 && i.fract() == 0.0 {
                                let n = i as usize - 1;
                                let ls = f.dmlists.borrow();
                                if let Some(v) = ls.get(lst.data as usize) {
                                    if let Some(x) = v.get(n) {
                                        out = *x;
                                    }
                                }
                            }
                        }
                        }
                    }
                    stack.push(out);
                }
                0x7c => {
                    let idx0 = *stack.last().unwrap_or(&Val::null());
                    if idx0.tag == 0x20 {
                        self.typekey_sets.set(self.typekey_sets.get() + 1);
                    }
                    let idx = stack.pop().unwrap_or(Val::null());
                    let lst = stack.pop().unwrap_or(Val::null());
                    let value = stack.pop().unwrap_or(Val::null());
                    if lst.tag == 0x28 {
                        let proxy_opt = f.vars_proxies.borrow().get(&lst.data).copied();
                        if let Some(proxy) = proxy_opt {
                            if idx.tag == 0x06 {
                                vars_set(f, proxy, idx.data, value);
                            }
                        } else {
                        let is_int = idx.tag == 0x2A && {
                            let fv = idx.as_f32();
                            fv.fract() == 0.0 && fv >= 1.0
                        };
                        let key = (idx.tag, idx.data);
                        let has = {
                            let a = f.assoc.borrow();
                            a.get(lst.data as usize)
                                .map(|m| assoc_find(m, key).is_some())
                                .unwrap_or(false)
                        };
                        if !is_int || has {
                            let mut a = f.assoc.borrow_mut();
                            if a.len() <= lst.data as usize {
                                a.resize(lst.data as usize + 1, Vec::new());
                            }
                            assoc_setv(&mut a[lst.data as usize], key, value);
                        } else {
                            let i = idx.as_f32();
                            let n = i as usize - 1;
                            let mut ls = f.dmlists.borrow_mut();
                            if let Some(v) = ls.get_mut(lst.data as usize) {
                                if v.len() <= n {
                                    v.resize(n + 1, Val::null());
                                }
                                v[n] = value;
                            }
                        }
                        }
                    }
                }
                0x7d => {
                    let ty = stack.pop().unwrap_or(Val::null());
                    let v = stack.pop().unwrap_or(Val::null());
                    let mut ok = false;
                    if matches!(ty.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
                        let tc = ty.data as usize;
                        let subj = if v.tag == 0x29 {
                            let objs = f.objects.borrow();
                            objs.get(v.data as usize).map(|o| o.class_id as usize)
                        } else if matches!(v.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
                            Some(v.data as usize)
                        } else {
                            None
                        };
                        if let Some(mut ci) = subj {
                            for _ in 0..64 {
                                if ci == tc {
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
                    if std::env::var("DM_DEBUG_STAGE").is_ok() && self.gv_newop_seen.get() < 200 && pc - 1 > 1200 {
                        if let Some(pp) = self.proc_paths.get(self.cur_proc.get()) {
                            if pp.ends_with("/datum/controller/master/Initialize") {
                                self.gv_newop_seen.set(self.gv_newop_seen.get() + 1);
                                eprintln!(
                                    "[istype] here={} ty=0x{:x}/{} v=0x{:x}/{} tc_path={} ok={}",
                                    pc - 1, ty.tag, ty.data, v.tag, v.data,
                                    self.class_paths.get(ty.data as usize).cloned().unwrap_or_default(),
                                    ok
                                );
                            }
                        }
                    }
                    stack.push(Val::num(if ok { 1.0 } else { 0.0 }));
                }
                0x7e | 0x7f | 0x80 => {
                    let b = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let a = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let r = match op {
                        0x7e => a & b,
                        0x7f => a | b,
                        _ => a ^ b,
                    };
                    stack.push(Val::num(r as f32));
                }
                0x81 => {
                    let a = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    stack.push(Val::num((!a) as f32));
                }
                0x82 => {
                    let b = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let a = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    stack.push(Val::num((a << (b & 31)) as f32));
                }
                0x83 => {
                    let b = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    let a = stack.pop().unwrap_or(Val::null()).as_f32() as i32;
                    stack.push(Val::num((a >> (b & 31)) as f32));
                }
                0x84 => {
                    // DbgFile(strId): debug metadata, no runtime effect
                    pc += 1;
                }
                0x85 => {
                    // DbgLine(line): debug metadata, no runtime effect
                    pc += 1;
                }
                0x87 | 0x88 | 0x89 => {
                    stack.pop();
                    stack.pop();
                    stack.push(Val::num(0.0));
                }
                0x8a => {
                    stack.pop();
                    stack.push(Val::num(0.0));
                }
                0x8b | 0x8c | 0x8d | 0x8e => {
                    stack.pop();
                    stack.pop();
                }
                0x8f => {
                    stack.pop();
                }
                0x9a => {
                    let name = stack.pop().unwrap_or(Val::null());
                    let rel = self.string_of(name.data);
                    let mut p = std::path::PathBuf::from(&self.base_dir);
                    for part in rel.split('/') {
                        if part.is_empty() || part == "." {
                            continue;
                        }
                        p.push(part);
                    }
                    let text = std::fs::read(p)
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default();
                    let id = self.alloc_string(text);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0xe4 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(f32::from(v.tag == 0x27)));
                }
                0x9e => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let deleted = v.tag == 0x29 && f.objects.borrow().get(v.data as usize)
                        .is_some_and(|slot| slot.class_id == DELETED_CLASS);
                    stack.push(Val::num(f32::from(v.tag == 0 || deleted)));
                }
                0x9f => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(if v.tag == 0x2A { 1.0 } else { 0.0 }));
                }
                0xa0 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(if v.tag == 0x06 { 1.0 } else { 0.0 }));
                }
                0xa1 => {
                    stack.pop();
                    stack.pop();
                }
                0xa2 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(Val::num(if v.tag == 0x00 { 0.0 } else { 1.0 }));
                }
                0xa3 => {
                    pc += 1;
                }
                0xa5 | 0xa6 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut vals: Vec<f32> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        vals.push(stack.pop().unwrap_or(Val::null()).as_f32());
                    }
                    let mut best = if op == 0xa5 {
                        f32::INFINITY
                    } else {
                        f32::NEG_INFINITY
                    };
                    for v in vals {
                        if op == 0xa5 {
                            if v < best {
                                best = v;
                            }
                        } else if v > best {
                            best = v;
                        }
                    }
                    stack.push(Val::num(best));
                }
                0xa7 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argsv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argsv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argsv.reverse();
                    if let Some(first) = argsv.first() {
                        if let Some(root) = self.class_paths.get(first.data as usize) {
                            if root == "/datum/controller/subsystem" {
                                let prefix = format!("{root}/");
                                let n = self
                                    .class_paths
                                    .iter()
                                    .filter(|p| *p == root || p.starts_with(&prefix))
                                    .count();
                                eprintln!("[act] typesof(/datum/controller/subsystem) -> {} classes", n);
                            }
                        }
                    }
                    let tag = argsv.first().map(|v| v.tag).unwrap_or(0x09);
                    let mut items: Vec<Val> = Vec::new();
                    for a in &argsv {
                        if a.tag == 0x06 {
                            let group = self.string_of(a.data);
                            if group.ends_with("/proc") || group.ends_with("/verb") {
                                items.extend(self.proc_paths.iter().enumerate().filter_map(|(index, path)| {
                                    let (owner, _) = path.rsplit_once('/')?;
                                    (owner == group).then_some(Val { tag: 0x26, data: index as u32 })
                                }));
                            }
                            continue;
                        }
                        if let Some(root) = self.class_paths.get(a.data as usize) {
                            let prefix = format!("{}/", root);
                            for (i, cp) in self.class_paths.iter().enumerate() {
                                if cp == root || cp.starts_with(&prefix) {
                                    items.push(Val { tag, data: i as u32 });
                                }
                            }
                        }
                    }
                    let id = {
                        let mut ls = f.dmlists.borrow_mut();
                        ls.push(items);
                        (ls.len() - 1) as u32
                    };
                    stack.push(Val { tag: 0x28, data: id });
                }
                0xa9 => {
                    let kind = *words.get(pc).unwrap_or(&5);
                    pc += 1;
                    if std::env::var("DM_DEBUG_ISIN").is_ok() {
                        eprintln!(
                            "[isin] kind={} stack={:?}",
                            kind,
                            stack.iter().rev().take(4).map(|v| (v.tag, v.data, v.as_f32())).collect::<Vec<_>>()
                        );
                    }
                    let mut found = false;
                    match kind {
                        11 => {
                            // x in lo to hi : stack lo, hi, x
                            let x = stack.pop().unwrap_or(Val::null());
                            let hi = stack.pop().unwrap_or(Val::null());
                            let lo = stack.pop().unwrap_or(Val::null());
                            let xv = if x.tag == 0x2a { x.as_f32() } else { 0.0 };
                            found = xv >= lo.as_f32() && xv <= hi.as_f32();
                        }
                        6 => {
                            // block(corner_a, corner_b) membership: stack a, b, x (spatial stub)
                            stack.pop();
                            stack.pop();
                            stack.pop();
                            found = false;
                        }
                        19 => {
                            // block(x1,y1,z1,x2,y2,z2) membership: padded coords then x
                            for _ in 0..7 {
                                stack.pop();
                            }
                            found = false;
                        }
                        _ => {
                            // 5 = Value: stack container, x
                            let needle = stack.pop().unwrap_or(Val::null());
                            let cont = stack.pop().unwrap_or(Val::null());
                            if cont.tag == 0x28 {
                                let items = f
                                    .dmlists
                                    .borrow()
                                    .get(cont.data as usize)
                                    .cloned()
                                    .unwrap_or_default();
                                if std::env::var("DM_DEBUG_ISIN").is_ok() {
                                    eprintln!(
                                        "[isin2] cont={} len={} items={:?} needle=({},{},{})",
                                        cont.data,
                                        items.len(),
                                        items.iter().take(4).map(|v| (v.tag, v.data, v.as_f32())).collect::<Vec<_>>(),
                                        needle.tag, needle.data, needle.as_f32()
                                    );
                                }
                                for it in &items {
                                    if val_eq(it, &needle) {
                                        found = true;
                                        break;
                                    }
                                }
                                if !found {
                                    let a = f.assoc.borrow();
                                    if let Some(m) = a.get(cont.data as usize) {
                                        found = m.iter().any(|(k, v)| {
                                            val_eq(&Val { tag: k.0, data: k.1 }, &needle)
                                                || val_eq(v, &needle)
                                        });
                                    }
                                }
                            }
                        }
                    }
                    f.flag = found;
                }

                0xb5 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argv.reverse();
                    let name = stack.pop().unwrap_or(Val::null());
                    let recv = stack.pop().unwrap_or(Val::null());
                    let mut out = Val::null();
                    let mut found = None;
                    if name.tag == 0x06 {
                        let path = self.string_of(name.data);
                        if path.starts_with('/') {
                            found = self.proc_index.get(&path).copied();
                            if found.is_none() {
                                for (i, p) in self.proc_paths.iter().enumerate() {
                                    if p.ends_with(&path) {
                                        found = Some(i);
                                        break;
                                    }
                                }
                            }
                        }
                    } else if name.tag == 0x26 {
                        found = Some(name.data as usize);
                    }
                    if let Some(i) = found {
                        out = self.call(i, argv, depth + 1, recv)?;
                        if self.suspended.get() {
                            self.suspend_frame(words, pc, stack, f, ResumeAction::Push);
                            return Ok(Outcome::Yielded);
                        }
                    }
                    stack.push(out);
                }
                0xc0 => {
                    let fmt = stack.pop().unwrap_or(Val::null());
                    let t = stack.pop().unwrap_or(Val::null());
                    let _ = fmt;
                    let secs = (t.as_f32() as i64).max(0) / 10;
                    let out = format!("{:02}:{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60, secs % 60);
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0xc7 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let text = if v.tag == 0x06 {
                        self.string_of(v.data)
                    } else {
                        format_val(&v, self.strings)
                    };
                    if self.crash_seen.get() < 3 {
                        self.crash_seen.set(self.crash_seen.get() + 1);
                        eprintln!("[crash] {}", text);
                        let cs = self.call_stack.borrow();
                        for (d, i) in cs.iter().rev().take(14).enumerate() {
                            let name = self
                                .proc_paths
                                .get(*i)
                                .cloned()
                                .unwrap_or_else(|| format!("proc[{i}]"));
                            eprintln!("[crash] frame {d}: {name}");
                        }
                    }
                    return Err(format!("CRASH: {text}"));
                }
                0xc8 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut vals: Vec<Val> = Vec::with_capacity(argc * 2);
                    for _ in 0..(argc * 2) {
                        vals.push(stack.pop().unwrap_or(Val::null()));
                    }
                    vals.reverse();
                    let id = f.push_list(Vec::new());
                    {
                        let mut a = f.assoc.borrow_mut();
                        for pair in vals.chunks(2) {
                            if pair.len() == 2 {
                                assoc_setv(
                                    &mut a[id as usize],
                                    (pair[0].tag, pair[0].data),
                                    pair[1],
                                );
                            }
                        }
                    }
                    stack.push(Val { tag: 0x28, data: id });
                }
                0xcb => {
                    let lst = stack.pop().unwrap_or(Val::null());
                    let pv = stack.pop().unwrap_or(Val::null());
                    let mut argv: Vec<Val> = Vec::new();
                    if lst.tag == 0x28 {
                        argv = f
                            .dmlists
                            .borrow()
                            .get(lst.data as usize)
                            .cloned()
                            .unwrap_or_default();
                    }
                    let mut found = None;
                    if pv.tag == 0x26 {
                        found = Some(pv.data as usize);
                    } else if pv.tag == 0x06 {
                        let path = self.string_of(pv.data);
                        if path.starts_with('/') {
                            found = self.proc_index.get(&path).copied();
                        }
                    }
                    let r = match found {
                        Some(i) => self.call(i, argv, depth + 1, Val::null())?,
                        None => Val::null(),
                    };
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::Push);
                        return Ok(Outcome::Yielded);
                    }
                    stack.push(r);
                }
                0xd0 | 0xd1 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let mut best: Option<f32> = None;
                    let mut consider = |x: f32| {
                        best = Some(match best {
                            None => x,
                            Some(b) => {
                                if op == 0xd0 {
                                    b.min(x)
                                } else {
                                    b.max(x)
                                }
                            }
                        });
                    };
                    if v.tag == 0x28 {
                        let items = f
                            .dmlists
                            .borrow()
                            .get(v.data as usize)
                            .cloned()
                            .unwrap_or_default();
                        for it in items {
                            consider(it.as_f32());
                        }
                    } else {
                        consider(v.as_f32());
                    }
                    stack.push(Val::num(best.unwrap_or(0.0)));
                }
                0xd2 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    let r = self.next_rand();
                    if v.tag == 0x28 {
                        let items = f
                            .dmlists
                            .borrow()
                            .get(v.data as usize)
                            .cloned()
                            .unwrap_or_default();
                        if items.is_empty() {
                            stack.push(Val::null());
                        } else {
                            let idx = ((r as f64) * items.len() as f64) as usize;
                            stack.push(items[idx.min(items.len() - 1)]);
                        }
                    } else {
                        let n = v.as_f32().max(0.0) as i64;
                        stack.push(Val::num((1 + (r * n as f32) as i64) as f32));
                    }
                }
                0xd3 => {
                    let _args = stack.pop();
                    let img_cls = self
                        .class_paths
                        .iter()
                        .position(|p| p == "/image")
                        .map(|i| i as u32)
                        .unwrap_or(0);
                    let mut objs = f.objects.borrow_mut();
                    objs.push(ObjSlot { class_id: img_cls, fields: HashMap::new() });
                    let oid = objs.len() as u32 - 1;
                    drop(objs);
                    stack.push(Val { tag: 0x29, data: oid });
                }
                0xd4 => {
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    for _ in 0..argc {
                        stack.pop();
                    }
                    let cls = self
                        .class_paths
                        .iter()
                        .position(|p| p == "/image")
                        .map(|i| i as u32)
                        .unwrap_or(0);
                    let mut objs = f.objects.borrow_mut();
                    objs.push(ObjSlot { class_id: cls, fields: HashMap::new() });
                    let oid = objs.len() as u32 - 1;
                    drop(objs);
                    stack.push(Val { tag: 0x29, data: oid });
                }
                0xd7 => {
                    let v = stack.pop().unwrap_or(Val::null());
                    stack.push(v);
                }
                0xf5 => {
                    let thing = stack.pop().unwrap_or(Val::null());
                    let ok = matches!(thing.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20 | 0x26);
                    stack.push(Val::num(if ok { 1.0 } else { 0.0 }));
                }
                0xf7 => {
                    let name = stack.pop().unwrap_or(Val::null());
                    let rel = self.string_of(name.data);
                    let p = self.resolve_path(&rel);
                    let mut exists = p.exists();
                    if !exists
                        && (rel.ends_with("libauxlua.so")
                            || rel.ends_with("libdreamluau.so")
                            || rel.ends_with("auxlua.dll")
                            || rel.ends_with("dreamluau.dll"))
                    {
                        exists = true;
                    }
                    stack.push(Val::num(if exists { 1.0 } else { 0.0 }));
                }
                0xf8 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    pc = l;
                }
                0xf9 => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if f.flag {
                        pc = l;
                    }
                }
                0xfa => {
                    let l = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    if !f.flag {
                        pc = l;
                    }
                }
                0xfb => {
                    let n = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    for _ in 0..n {
                        stack.pop();
                    }
                }
                0xfc => {
                    let end_v = stack.pop().unwrap_or(Val::null()).as_f32();
                    let start_v = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(start_v));
                    stack.push(Val::num(end_v - start_v));
                }
                0xfe => {
                    let step_v = stack.pop().unwrap_or(Val::null()).as_f32();
                    let end_v = stack.pop().unwrap_or(Val::null()).as_f32();
                    let start_v = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(start_v));
                    stack.push(Val::num(end_v));
                    stack.push(Val::num(step_v));
                }
                0xfd => {
                    let start_word = pc - 1;
                    let label = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let var = decode_var(words, &mut pc);
                    let n = stack.len();
                    if std::env::var("DM_DEBUG_MI").is_ok() && self.copy_seen.get() < 30 {
                        if let Some(pp) = self.proc_paths.get(self.cur_proc.get()) {
                            if pp.ends_with("/datum/controller/master/Initialize") {
                                self.copy_seen.set(self.copy_seen.get() + 1);
                                eprintln!("[mifr] pc={} label={} stack={} now={}", start_word, label, n, self.now.get());
                            }
                        }
                    }
                    if n < 2 {
                        return Err(format!(
                            "ForRange stack underflow: stack={} pc={} proc={} now={}",
                            n,
                            pc,
                            self.proc_paths.get(self.cur_proc.get()).cloned().unwrap_or_default(),
                            self.now.get()
                        ));
                    }
                    let rem = stack[n - 1].as_f32();
                    let cur = stack[n - 2].as_f32();
                    if rem.is_nan() {
                        pc = label;
                    } else if rem == 0.0 {
                        set_var(f, var, Val::num(cur));
                        stack[n - 1] = Val::num(f32::NAN);
                    } else {
                        let dir = if rem > 0.0 { 1.0 } else { -1.0 };
                        set_var(f, var, Val::num(cur));
                        stack[n - 2] = Val::num(cur + dir);
                        stack[n - 1] = Val::num(rem - dir);
                    }
                }
                0xff => {
                    let label = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let var = decode_var(words, &mut pc);
                    let n = stack.len();
                    if n < 3 {
                        return Err(format!("ForRangeStep stack underflow: stack={} pc={} proc={} now={}", n, pc, self.proc_paths.get(self.cur_proc.get()).cloned().unwrap_or_default(), self.now.get()));
                    }
                    let step = stack[n - 1].as_f32();
                    let end_v = stack[n - 2].as_f32();
                    let cur = stack[n - 3].as_f32();
                    let done = step.is_nan()
                        || step == 0.0
                        || (step > 0.0 && cur > end_v)
                        || (step < 0.0 && cur < end_v);
                    if done {
                        pc = label;
                    } else {
                        set_var(f, var, Val::num(cur));
                        stack[n - 3] = Val::num(cur + step);
                    }
                }
                0x136 | 0x157 => {
                    let _include = stack.pop().unwrap_or(Val::null());
                    let end_v = stack.pop().unwrap_or(Val::null());
                    let start_v = stack.pop().unwrap_or(Val::null());
                    let dlv = stack.pop().unwrap_or(Val::null());
                    let tv = stack.pop().unwrap_or(Val::null());
                    let t = self.string_of(tv.data);
                    let dl = if dlv.tag == 0x06 { self.string_of(dlv.data) } else { String::new() };
                    let parts: Vec<String> = if dl.is_empty() {
                        t.chars().map(|c| c.to_string()).collect()
                    } else {
                        t.split(dl.as_str()).map(|s| s.to_string()).collect()
                    };
                    let start_i = if start_v.as_f32() < 1.0 { 0 } else { start_v.as_f32() as usize - 1 };
                    let end_i = if end_v.tag == 0x00 || end_v.as_f32() <= 0.0 {
                        parts.len()
                    } else {
                        (end_v.as_f32() as usize).saturating_sub(1).min(parts.len())
                    };
                    let start_i = start_i.min(parts.len());
                    let end_i = end_i.max(start_i);
                    let items: Vec<Val> = parts[start_i..end_i]
                        .iter()
                        .map(|p| {
                            let id = self.alloc_string(p.clone());
                            Val { tag: 0x06, data: id }
                        })
                        .collect();
                    let id = f.push_list(items);
                    stack.push(Val { tag: 0x28, data: id });
                }
                0x137 => {
                    let end_v = stack.pop().unwrap_or(Val::null());
                    let start_v = stack.pop().unwrap_or(Val::null());
                    let glue_v = stack.pop().unwrap_or(Val::null());
                    let list_v = stack.pop().unwrap_or(Val::null());
                    let glue = if glue_v.tag == 0x06 { self.string_of(glue_v.data) } else { String::new() };
                    let mut parts: Vec<String> = Vec::new();
                    if list_v.tag == 0x28 {
                        let items = f
                            .dmlists
                            .borrow()
                            .get(list_v.data as usize)
                            .cloned()
                            .unwrap_or_default();
                        for v in items {
                            parts.push(if v.tag == 0x06 {
                                self.string_of(v.data)
                            } else {
                                self.render_val(&v)
                            });
                        }
                    }
                    let start_i = if start_v.as_f32() < 1.0 { 0 } else { start_v.as_f32() as usize - 1 };
                    let end_i = if end_v.tag == 0x00 || end_v.as_f32() <= 0.0 {
                        parts.len()
                    } else {
                        (end_v.as_f32() as usize).saturating_sub(1).min(parts.len())
                    };
                    let start_i = start_i.min(parts.len());
                    let end_i = end_i.max(start_i);
                    let out = parts[start_i..end_i].join(&glue);
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x37 | 0x38 | 0x39 | 0x3a | 0x3b | 0x3c => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    let (x, y) = (a.as_f32(), b.as_f32());
                    let t = match op {
                        0x37 => val_eq(&a, &b),
                        0x38 => !val_eq(&a, &b),
                        0x39 => x < y,
                        0x3a => x > y,
                        0x3b => x <= y,
                        _ => x >= y,
                    };
                    f.flag = t;
                    stack.push(Val::num(if t { 1.0 } else { 0.0 }));
                }
                0x3d => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(-x));
                }
                0x43 => {
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    stack.push(Val::num(x.floor()));
                }
                0x44 => {
                    let n = stack.pop().unwrap_or(Val::null()).as_f32();
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    if n == 0.0 || !n.is_finite() {
                        stack.push(Val::num(x));
                    } else {
                        stack.push(Val::num((x / n + 0.5).floor() * n));
                    }
                }
                0x45 | 0x46 | 0x47 | 0x48 | 0x49 | 0x4a | 0x4b | 0x4c | 0x4d | 0x4e => {
                    let var = decode_var(words, &mut pc);
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = get_var(f, &var);
                    if std::env::var("DM_DEBUG_ASSIGN").is_ok() && self.copy_seen.get() < 600 {
                        if let Some(pp) = self.proc_paths.get(self.cur_proc.get()) {
                            if pp.ends_with("/datum/controller/master/Initialize") {
                                self.copy_seen.set(self.copy_seen.get() + 1);
                                eprintln!("[aug] here={} op={:x}", here, op);
                            }
                        }
                    }
                    let r = if op == 0x45 {
                        self.dm_add_inplace(f, a, b)
                    } else if op == 0x46 {
                        self.dm_sub_inplace(f, a, b)
                    } else if op == 0x4a {
                        self.dm_band(f, a, b)
                    } else if op == 0x4b {
                        self.dm_bor(f, a, b)
                    } else {
                        let (x, y) = (a.as_f32(), b.as_f32());
                        match op {
                            0x46 => Val::num(x - y),
                            0x47 => Val::num(x * y),
                            0x48 => Val::num(x / y),
                            0x49 => Val::num(x % y),
                            0x4a => Val::num(((x as i64) & (y as i64)) as f32),
                            0x4b => Val::num(((x as i64) | (y as i64)) as f32),
                            0x4c => Val::num(((x as i64) ^ (y as i64)) as f32),
                            0x4d => Val::num(((x as i64) << ((y as i64) & 31)) as f32),
                            _ => Val::num(((x as i64) >> ((y as i64) & 31)) as f32),
                        }
                    };
                    set_var(f, var, r);
                }
                0x22 => {
                    let n = stack.pop().unwrap_or(Val::null());
                    let r = self.next_rand();
                    if n.tag == 0x00 {
                        stack.push(Val::num(r));
                    } else {
                        let hi = n.as_f32() as i64;
                        if hi <= 0 {
                            stack.push(Val::num(0.0));
                        } else {
                            stack.push(Val::num(1.0 + (r * hi as f32) as i64 as f32));
                        }
                    }
                }
                0x0cd => {
                    let pid = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let lst = stack.pop().unwrap_or(Val::null());
                    let mut argv: Vec<Val> = Vec::new();
                    if lst.tag == 0x28 {
                        argv = f
                            .dmlists
                            .borrow()
                            .get(lst.data as usize)
                            .cloned()
                            .unwrap_or_default();
                        let assoc_items = f
                            .assoc
                            .borrow()
                            .get(lst.data as usize)
                            .cloned()
                            .unwrap_or_default();
                        // Argument descriptors store four words per parameter.
                        // The third word indexes the variable table.
                        let params = self.procs.get(pid)
                            .and_then(|proc| self.lists.get(proc.args));
                        for ((tag, data), v) in assoc_items {
                            let slot = match tag {
                                0x06 => {
                                    let name = self.string_of(data);
                                    params.and_then(|p| p.chunks_exact(4).position(|arg| {
                                        self.var_names.get(arg[2] as usize)
                                            .and_then(|&id| self.strings.get(id as usize))
                                            .is_some_and(|param| param == &name)
                                    }))
                                }
                                0x2A => {
                                    let index = Val { tag, data }.as_f32();
                                    if index >= 1.0 && index.fract() == 0.0 {
                                        Some(index as usize - 1)
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            };
                            if let Some(slot) = slot.filter(|&i| i < u16::MAX as usize) {
                                if slot >= argv.len() {
                                    argv.resize(slot + 1, Val::null());
                                }
                                argv[slot] = v;
                            }
                        }
                    }
                    let r = self.call(pid, argv, depth + 1, Val::null())?;
                    if self.suspended.get() {
                        self.suspend_frame(words, pc, stack, f, ResumeAction::Push);
                        return Ok(Outcome::Yielded);
                    }
                    stack.push(r);
                }
                0x6f | 0x70 | 0x132 | 0x133 => {
                    let end_v = stack.pop().unwrap_or(Val::null());
                    let start_v = stack.pop().unwrap_or(Val::null());
                    let needle_v = stack.pop().unwrap_or(Val::null());
                    let hay_v = stack.pop().unwrap_or(Val::null());
                    let hay = self.string_of(hay_v.data);
                    let needle = self.string_of(needle_v.data);
                    let fold = op == 0x6f || op == 0x132;
                    let (hb, nb): (Vec<u8>, Vec<u8>) = if fold {
                        (
                            hay.bytes().map(|b| b.to_ascii_lowercase()).collect(),
                            needle.bytes().map(|b| b.to_ascii_lowercase()).collect(),
                        )
                    } else {
                        (hay.as_bytes().to_vec(), needle.as_bytes().to_vec())
                    };
                    let s0 = if start_v.tag == 0x00 || start_v.as_f32() <= 1.0 {
                        0usize
                    } else {
                        (start_v.as_f32() as i64 - 1).max(0) as usize
                    };
                    let last_op = op == 0x132 || op == 0x133;
                    // findlasttext/findlasttextEx compile their optional defaults as
                    // start=0, end=1; both mean "no limit" (real BYOND: end=1 searches
                    // to the end of the string).
                    let e0 = if end_v.tag == 0x00
                        || end_v.as_f32() <= 0.0
                        || (last_op && end_v.as_f32() <= 1.0)
                    {
                        hb.len()
                    } else {
                        ((end_v.as_f32() as i64 - 1).max(0) as usize).min(hb.len())
                    };
                    let s0 = s0.min(hb.len());
                    let region_end = e0.max(s0).min(hb.len());
                    let mut pos = 0usize;
                    if !nb.is_empty() && nb.len() <= region_end - s0.min(region_end) {
                        let region = &hb[s0..region_end];
                        let found = if op == 0x6f || op == 0x70 {
                            region
                                .windows(nb.len())
                                .position(|w| w == nb.as_slice())
                                .map(|p| s0 + p)
                        } else {
                            region
                                .windows(nb.len())
                                .rposition(|w| w == nb.as_slice())
                                .map(|p| s0 + p)
                        };
                        if let Some(p) = found {
                            pos = p + 1;
                        }
                    }
                    stack.push(Val::num(pos as f32));
                }
                0x02 => {
                    let pid = *words.get(pc).unwrap_or(&0);
                    pc += 1;
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argv.reverse();
                    let pat = self.string_raw.get(pid as usize).cloned().unwrap_or_default();
                    let out = dm_format_str(&pat, &argv, |v, code, article| self.render_interpolation(v, code, article));
                    let id = self.alloc_string(out);
                    stack.push(Val { tag: 0x06, data: id });
                }
                0x03 => {
                    let value = stack.pop().unwrap_or(Val::null());
                    let target = stack.pop().unwrap_or(Val::null());
                    self.output(target, &self.render_val(&value))?;
                }
                0x04 => {
                    let pid = *words.get(pc).unwrap_or(&0);
                    pc += 1;
                    let argc = *words.get(pc).unwrap_or(&0) as usize;
                    pc += 1;
                    let mut argv: Vec<Val> = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        argv.push(stack.pop().unwrap_or(Val::null()));
                    }
                    argv.reverse();
                    let target = stack.pop().unwrap_or(Val::null());
                    let pat = self.string_raw.get(pid as usize).cloned().unwrap_or_default();
                    let out = dm_format_str(&pat, &argv, |v, code, article| self.render_interpolation(v, code, article));
                    self.output(target, &out)?;
                }
                0x71 | 0x72 | 0x73 => {
                    if op == 0x71 {
                        let b = stack.pop().unwrap_or(Val::null());
                        let a = stack.pop().unwrap_or(Val::null());
                        let eq = self.string_of(a.data).to_lowercase()
                            == self.string_of(b.data).to_lowercase();
                        stack.push(Val::num(if eq { 1.0 } else { 0.0 }));
                    } else {
                        let argc = *words.get(pc).unwrap_or(&0) as usize;
                        pc += 1;
                        let mut vals: Vec<String> = Vec::with_capacity(argc);
                        for _ in 0..argc {
                            let v = stack.pop().unwrap_or(Val::null());
                            let mut t = self.string_of(v.data);
                            if op == 0x72 {
                                t = t.to_lowercase();
                            }
                            vals.push(t);
                        }
                        vals.reverse();
                        let mut out = 0.0;
                        if vals.len() >= 2 {
                            let mut asc = true;
                            let mut desc = true;
                            for i in 0..vals.len() - 1 {
                                match vals[i].cmp(&vals[i + 1]) {
                                    std::cmp::Ordering::Less => desc = false,
                                    std::cmp::Ordering::Greater => asc = false,
                                    std::cmp::Ordering::Equal => {
                                        asc = false;
                                        desc = false;
                                    }
                                }
                            }
                            out = if asc { 1.0 } else if desc { -1.0 } else { 0.0 };
                        }
                        stack.push(Val::num(out));
                    }
                }
                0x31 | 0x32 => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let x = stack.pop().unwrap_or(Val::null()).as_f32();
                    let r = if op == 0x31 {
                        x.log10()
                    } else if b.tag == 0x00 {
                        x.ln()
                    } else {
                        let base = b.as_f32();
                        if base > 0.0 && base != 1.0 {
                            x.ln() / base.ln()
                        } else {
                            f32::NAN
                        }
                    };
                    stack.push(Val::num(r));
                }
                0x7a => {
                    let mut k = pc;
                    let n_ranges = *words.get(k).unwrap_or(&0) as usize;
                    k += 1;
                    let mut ranges: Vec<(f32, f32, usize)> = Vec::with_capacity(n_ranges.min(1024));
                    for _ in 0..n_ranges {
                        let lo = decode_value_val(words, &mut k);
                        let hi = decode_value_val(words, &mut k);
                        let label = *words.get(k).unwrap_or(&0) as usize;
                        k += 1;
                        ranges.push((lo.as_f32(), hi.as_f32(), label));
                    }
                    let n_exact = *words.get(k).unwrap_or(&0) as usize;
                    k += 1;
                    let mut exact: Vec<(Val, usize)> = Vec::with_capacity(n_exact.min(2048));
                    for _ in 0..n_exact {
                        let v = decode_value_val(words, &mut k);
                        let label = *words.get(k).unwrap_or(&0) as usize;
                        k += 1;
                        exact.push((v, label));
                    }
                    let default = *words.get(k).unwrap_or(&0) as usize;
                    k += 1;
                    pc = k;
                    let subject = stack.pop().unwrap_or(Val::null());
                    let x = subject.as_f32();
                    let mut target = default;
                    let mut hit = false;
                    if subject.tag == 0x2A {
                        for (lo, hi, label) in &ranges {
                            if x >= *lo && x <= *hi {
                                target = *label;
                                hit = true;
                                break;
                            }
                        }
                    }
                    if !hit {
                        for (v, label) in &exact {
                            if val_eq(&subject, v) {
                                target = *label;
                                break;
                            }
                        }
                    }
                    pc = target;
                }
                0x0c => {
                    let v = stack.pop().unwrap_or(Val::null());
                    if v.tag == 0x29 && matches!(object_tag(f, v.data), 0x08 | 0x09) {
                        self.delete_movable(f, v.data);
                    }
                }
                0xf6 => {
                    let b = stack.pop().unwrap_or(Val::null());
                    let a = stack.pop().unwrap_or(Val::null());
                    let type_tags = [0x20u8, 0x08, 0x09, 0x0A, 0x0B];
                    let mut ok = false;
                    if type_tags.contains(&b.tag) && type_tags.contains(&a.tag) {
                        let target = b.data as usize;
                        let mut ci = a.data as usize;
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
                    stack.push(Val::num(if ok { 1.0 } else { 0.0 }));
                }
                _ => return Err(format!("unimplemented opcode 0x{op:x} at word {here}")),
            }
        }
        Ok(Outcome::Done(f.dot))
    }

    fn read_var(&self, f: &Frame, var: &Var) -> Result<Val, String> {
        if let Var::SetCache(base, member) = var {
            let receiver = self.read_var(f, base)?;
            f.cache.set(receiver);
            if receiver.tag == 0 && let Var::Field(id) = **member {
                return Err(format!("Cannot read null.{}", self.string_of(id)));
            }
            return self.read_var(f, member);
        }
        Ok(get_var(f, var))
    }

}

fn pop_block_coords(stack: &mut Vec<Val>) -> ((i32, i32, i32), (i32, i32, i32)) {
    let mut pop = || stack.pop().unwrap_or(Val::null()).as_f32() as i32;
    let (z2, y2, x2, z1, y1, x1) = (pop(), pop(), pop(), pop(), pop(), pop());
    ((x1, y1, z1), (x2, y2, z2))
}
