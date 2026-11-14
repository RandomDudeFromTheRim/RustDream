//! Procedure invocation and call dispatch.

use super::state::*;
use std::cell::Cell;

impl<'a> Vm<'a> {
    pub(crate) fn call_new(&self, obj: Val, argv: Vec<Val>, depth: usize) -> Result<Val, String> {
        if depth > 200 {
            return Err("new depth exceeded".into());
        }
        if obj.tag != 0x29 {
            return Ok(Val::null());
        }
        let class_id = {
            let objs = self.objects.borrow();
            match objs.get(obj.data as usize) {
                Some(o) => o.class_id as usize,
                None => return Ok(Val::null()),
            }
        };
        let mut ci = class_id;
        for _ in 0..64 {
            let cp = match self.class_paths.get(ci) {
                Some(p) => p.clone(),
                None => break,
            };
            if !cp.is_empty() {
                let want = format!("{}/New", cp);
                let want2 = format!("{}/proc/New", cp);
                for (i, p) in self.proc_paths.iter().enumerate() {
                    if *p == want || *p == want2 {
                        let _ = self.call(i, argv.clone(), depth + 1, obj)?;
                        return Ok(obj);
                    }
                }
            }
            let parent = *self.class_parents.get(ci).unwrap_or(&0xFFFF);
            if parent == 0xFFFF || parent as usize >= self.class_paths.len() {
                break;
            }
            ci = parent as usize;
        }
        Ok(obj)
    }

    pub(crate) fn invoke(&self, mut var: Var, argv: Vec<Val>, f: &Frame, depth: usize) -> Result<Val, String> {
        if std::env::var("DM_DEBUG_MI").is_ok() {
            if let Some(pp) = self.proc_paths.get(self.cur_proc.get()) {
                if pp.ends_with("/proc/init_subsystem") {
                    let a0 = f.args.first().copied().unwrap_or(Val::null());
                    let cls = if a0.tag == 0x29 {
                        self.objects.borrow().get(a0.data as usize)
                            .and_then(|o| self.class_paths.get(o.class_id as usize).cloned())
                            .unwrap_or_default()
                    } else { format!("argtag0x{:x}", a0.tag) };
                    eprintln!("[initsub] ss={} now={}", cls, self.now.get());
                }
            }
            if let Var::DynamicProc(nid) | Var::Field(nid) = &var {
                let nm = self.string_of(*nid);
                if nm == "Initialize" && f.cache.get().tag == 0x29 {
                    let cls = self.objects.borrow().get(f.cache.get().data as usize)
                        .and_then(|o| self.class_paths.get(o.class_id as usize).cloned())
                        .unwrap_or_default();
                    if cls.contains("/subsystem/") {
                        eprintln!("[ssinit] {} now={}", cls, self.now.get());
                    }
                }
            }
        }

        // Implicit proc calls use the frame src; receiver calls that were not wrapped
        // in an explicit set_cache use whatever receiver the cache holds.
        let mut target = if matches!(var, Var::StaticProc(_)) {
            f.src
        } else {
            f.cache.get()
        };
        loop {
            match var {
                Var::SetCache(lhs, rhs) => {
                    let t = get_var(f, &lhs);
                    f.cache.set(t);
                    target = t;
                    var = *rhs;
                }
                _ => break,
            }
        }
        let mut r = Val::null();
        let mut dispatched = false;
        let mut dyn_name: Option<String> = None;
        match var {
            Var::StaticProc(id) => {
                // DM proc calls are virtual: the operand names the proc as resolved at
                // compile time, but the runtime src class may override it.
                let mut resolved = id as usize;
                if let Some(pp) = self.proc_paths.get(resolved) {
                    let name = pp.rsplit('/').next().unwrap_or("").to_string();
                    if !name.is_empty() {
                        let mut ci = if target.tag == 0x29 {
                            self.objects
                                .borrow()
                                .get(target.data as usize)
                                .map(|o| o.class_id as usize)
                        } else if matches!(target.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
                            Some(target.data as usize)
                        } else {
                            None
                        };
                        let mut guard = 0;
                        while let Some(c) = ci {
                            guard += 1;
                            if guard > 64 {
                                break;
                            }
                            if let Some(cp) = self.class_paths.get(c) {
                                let a = format!("{cp}/proc/{name}");
                                let b = format!("{cp}/{name}");
                                if let Some(i) =
                                    self.proc_index.get(&a).or_else(|| self.proc_index.get(&b))
                                {
                                    resolved = *i;
                                    break;
                                }
                            }
                            let p = *self.class_parents.get(c).unwrap_or(&0xFFFF);
                            ci = if p == 0xFFFF || p as usize >= self.class_paths.len() {
                                None
                            } else {
                                Some(p as usize)
                            };
                        }
                    }
                }
                r = self.call(resolved, argv.clone(), depth + 1, target)?;
                if self.suspended.get() {
                    return Ok(Val::null());
                }
                dispatched = true;
            }
            Var::DynamicProc(name_id) | Var::Field(name_id) => {
                let cname = self.string_of(name_id);
                // dmb stores the display name (spaces) while proc paths use underscores.
                let cname_path = cname.replace(' ', "_");
                dyn_name = Some(cname.clone());
                if std::env::var("DM_DEBUG_DYN").is_ok() && self.sleep_seen.get() < 20 {
                    self.sleep_seen.set(self.sleep_seen.get() + 1);
                    eprintln!("[dyn] id={} name={:?} target_tag=0x{:x}", name_id, cname, target.tag);
                }
                let class_path = if target.tag == 0x29 {
                    let objs = f.objects.borrow();
                    objs.get(target.data as usize)
                        .map(|o| self.class_paths.get(o.class_id as usize).cloned().unwrap_or_default())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                if cname.starts_with('/') {
                    if let Some(i) = self.proc_index.get(&cname) {
                        r = self.call(*i, argv.clone(), depth + 1, target)?;
                        if self.suspended.get() {
                            return Ok(Val::null());
                        }
                        dispatched = true;
                    }
                }
                let mut found: Option<usize> = None;
                // walk the class chain: <class>/proc/<name> or <class>/<name>
                let mut ci: Option<usize> = None;
                if target.tag == 0x29 {
                    let objs = f.objects.borrow();
                    ci = objs.get(target.data as usize).map(|o| o.class_id as usize);
                }
                let mut guard = 0;
                while let Some(c) = ci {
                    guard += 1;
                    if guard > 64 {
                        break;
                    }
                    if let Some(cp) = self.class_paths.get(c) {
                        let a = format!("{cp}/proc/{cname_path}");
                        let b = format!("{cp}/{cname_path}");
                        if let Some(i) = self.proc_index.get(&a).or_else(|| self.proc_index.get(&b)) {
                            found = Some(*i);
                            break;
                        }
                    }
                    let p = *self.class_parents.get(c).unwrap_or(&0xFFFF);
                    ci = if p == 0xFFFF || p as usize >= self.class_paths.len() {
                        None
                    } else {
                        Some(p as usize)
                    };
                }
                if std::env::var("DM_DEBUG_VAS").is_ok()
                    && cname == "ValidateAndSet"
                    && self.tag3e_seen.get() < 4
                {
                    self.tag3e_seen.set(self.tag3e_seen.get() + 1);
                    let mut ci2 = if target.tag == 0x29 {
                        self.objects.borrow().get(target.data as usize).map(|o| o.class_id as usize)
                    } else {
                        None
                    };
                    let mut chain: Vec<String> = Vec::new();
                    for _ in 0..10 {
                        match ci2 {
                            Some(c) => {
                                chain.push(self.class_paths.get(c).cloned().unwrap_or_default());
                                let p2 = *self.class_parents.get(c).unwrap_or(&0xFFFF);
                                ci2 = if p2 == 0xFFFF || p2 as usize >= self.class_paths.len() {
                                    None
                                } else {
                                    Some(p2 as usize)
                                };
                            }
                            None => break,
                        }
                    }
                    eprintln!(
                        "[vas2] chain={:?} found={:?}",
                        chain,
                        found.map(|i| self.proc_paths.get(i).cloned().unwrap_or_default())
                    );
                }
                if std::env::var("DM_DEBUG_VIRT").is_ok() && cname == "f" {
                    let cls = if target.tag == 0x29 {
                        self.objects.borrow().get(target.data as usize)
                            .and_then(|o| self.class_paths.get(o.class_id as usize).cloned())
                            .unwrap_or_default()
                    } else {
                        format!("tag0x{:x}", target.tag)
                    };
                    eprintln!(
                        "[virt] target={} found={:?} cache_class={:?}",
                        cls,
                        found.map(|i| self.proc_paths.get(i).cloned().unwrap_or_default()),
                        if f.cache.get().tag == 0x29 {
                            self.objects.borrow().get(f.cache.get().data as usize)
                                .and_then(|o| self.class_paths.get(o.class_id as usize).cloned())
                        } else { None }
                    );
                }
                if found.is_none() {
                    // native/builtin methods (list.Join, list.Copy, ...) take priority
                    if let Some(res) = self.builtin_call(&cname, target, &argv, f) {
                        return res;
                    }
                    // global proc referenced by bare name
                    let global = format!("/proc/{cname}");
                    if let Some(i) = self.proc_index.get(&global) {
                        found = Some(*i);
                    }
                }
                if let Some(i) = found {
                    if let Some(nm) = &dyn_name {
                        if nm == "Copy" && self.copy_seen.get() < 25 {
                            self.copy_seen.set(self.copy_seen.get() + 1);
                            let tclass = if target.tag == 0x29 {
                                let objs = f.objects.borrow();
                                objs.get(target.data as usize)
                                    .and_then(|o| self.class_paths.get(o.class_id as usize).cloned())
                                    .unwrap_or_default()
                            } else {
                                format!("tag0x{:x}", target.tag)
                            };
                            eprintln!(
                                "[copyd] target={} -> {}",
                                tclass,
                                self.proc_paths.get(i).cloned().unwrap_or_default()
                            );
                        }
                    }
                    if let Some(p) = self.proc_paths.get(i) {
                        if p.ends_with("/proc/Log") && p.contains("log_holder") {
                            let nullmsg = argv.get(1).map(|v| v.tag == 0x00).unwrap_or(true);
                            if nullmsg {
                                eprintln!("[diag] Log with NULL message, stack:");
                                let cs = self.call_stack.borrow();
                                for (n, pidx) in cs.iter().rev().take(6).enumerate() {
                                    let pp = self.proc_paths.get(*pidx).cloned().unwrap_or_default();
                                    eprintln!("  > #{} {}", n, pp);
                                }
                            }
                        }
                    }
                    r = self.call(i, argv.clone(), depth + 1, target)?;
                    if self.suspended.get() {
                        return Ok(Val::null());
                    }
                    dispatched = true;
                }
            }
            _ => {}
        }
        if !dispatched {
            if let Some(n) = &dyn_name {
                if let Some(res) = self.builtin_call(n, target, &argv, f) {
                    return res;
                }
            }
            // Unknown dynamic proc: BYOND raises a runtime error; keep booting with null.
            r = Val::null();
        }
        Ok(r)
    }

    pub(crate) fn replace_text_impl(
        &self,
        hay: &str,
        needle: &str,
        repl: &str,
        start: i64,
        end: i64,
        ci: bool,
    ) -> String {
        if needle.is_empty() {
            return hay.to_string();
        }
        let hay_c: Vec<char> = hay.chars().collect();
        let n = hay_c.len() as i64;
        let hi = if end <= 0 { n } else { end.min(n) };
        let needle_c: Vec<char> = needle.chars().collect();
        let begin = if start <= 1 { 0 } else { (start - 1).min(n) };
        let mut out = String::new();
        let mut done = 0i64;
        while done < begin {
            out.push(hay_c[done as usize]);
            done += 1;
        }
        let mut i = begin;
        while i + needle_c.len() as i64 <= hi {
            let mut hit = true;
            for k in 0..needle_c.len() {
                let a = hay_c[(i + k as i64) as usize];
                let b = needle_c[k];
                let eq = if ci {
                    a.to_lowercase().collect::<String>() == b.to_lowercase().collect::<String>()
                } else {
                    a == b
                };
                if !eq {
                    hit = false;
                    break;
                }
            }
            if hit {
                while done < i {
                    out.push(hay_c[done as usize]);
                    done += 1;
                }
                out.push_str(repl);
                i += needle_c.len() as i64;
                done = i;
            } else {
                i += 1;
            }
        }
        while done < n {
            out.push(hay_c[done as usize]);
            done += 1;
        }
        out
    }

    /// BYOND initializes complex (list) variable defaults via a generated
    /// per-class initializer proc, run at object creation before New().
    pub(crate) fn spatial_bounds_items_pub(
        &self,
        f: &Frame,
        x1: i32,
        y1: i32,
        z1: i32,
        x2: i32,
        y2: i32,
        z2: i32,
    ) -> Vec<Val> {
        self.spatial_bounds_items(f, x1, y1, z1, x2, y2, z2, None)
    }

    fn spatial_bounds_items(
        &self,
        f: &Frame,
        x1: i32,
        y1: i32,
        z1: i32,
        x2: i32,
        y2: i32,
        z2: i32,
        skip_obj: Option<u32>,
    ) -> Vec<Val> {
        let (lo_x, hi_x) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
        let (lo_y, hi_y) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
        let (lo_z, hi_z) = if z1 <= z2 { (z1, z2) } else { (z2, z1) };
        let mut out = Vec::new();
        let n = f.objects.borrow().len();
        for i in 0..n {
            if out.len() >= 20000 {
                break;
            }
            if Some(i as u32) == skip_obj {
                continue;
            }
            if let Some((x, y, z)) = crate::runtime::state::atom_coords(f, i as u32) {
                if x >= lo_x && x <= hi_x && y >= lo_y && y <= hi_y && z >= lo_z && z <= hi_z {
                    out.push(Val { tag: 0x29, data: i as u32 });
                }
            }
        }
        out
    }

    pub(crate) fn range_items(&self, f: &Frame, center: Val, dist: i32, orange: bool) -> Vec<Val> {
        if let Some((cx, cy, cz)) = self.val_coords(f, center) {
            let d = dist.max(0);
            self.spatial_bounds_items(f, cx - d, cy - d, cz, cx + d, cy + d, cz, None)
        } else {
            Vec::new()
        }
    }

    pub(crate) fn block_items(&self, f: &Frame, a: Val, b: Val) -> Vec<Val> {
        if let (Some((x1, y1, z1)), Some((x2, y2, z2))) =
            (self.val_coords(f, a), self.val_coords(f, b))
        {
            self.spatial_bounds_items(f, x1, y1, z1, x2, y2, z2, None)
        } else {
            Vec::new()
        }
    }

    pub(crate) fn val_coords(&self, f: &Frame, v: Val) -> Option<(i32, i32, i32)> {
        if v.tag == 0x29 {
            crate::runtime::state::atom_coords(f, v.data)
        } else {
            None
        }
    }

    pub(crate) fn val_turf(&self, f: &Frame, v: Val) -> Option<u32> {
        if v.tag == 0x29 {
            crate::runtime::state::atom_turf(f, v.data)
        } else {
            None
        }
    }

    pub(crate) fn turf_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let (w, h, d) = self.world_dims;
        if x < 1 || y < 1 || z < 1 || x > w || y > h || z > d {
            return None;
        }
        let idx = ((z - 1) as usize * h as usize + (y - 1) as usize) * w as usize
            + (x - 1) as usize;
        self.grid_turfs
            .get(idx)
            .copied()
            .filter(|t| *t != u32::MAX)
    }

    /// One step from `from`'s turf in direction `dir` (null when off-map).
    pub(crate) fn step_dir(&self, f: &Frame, from: Val, dir: i32) -> Val {
        if let Some((x, y, z)) = self.val_coords(f, from) {
            let (dx, dy, dz) = crate::runtime::state::dir_delta(dir);
            if let Some(t) = self.turf_at(x + dx, y + dy, z + dz) {
                return Val { tag: 0x29, data: t };
            }
        }
        Val::null()
    }

    /// One step toward/away from `target`, with optional min/max distance.
    pub(crate) fn step_rel(&self, f: &Frame, from: Val, target: Val, limited: bool, limit: i32, away: bool) -> Val {
        let a = self.val_coords(f, from);
        let b = self.val_coords(f, target);
        if let (Some((x, y, z)), Some((tx, ty, _))) = (a, b) {
            let d = (x - tx).abs().max((y - ty).abs());
            if away {
                if limited && d >= limit {
                    return Val::null();
                }
            } else if limited && d <= limit {
                return Val::null();
            }
            let mut dx = 0;
            let mut dy = 0;
            if tx > x {
                dx = 1;
            } else if tx < x {
                dx = -1;
            }
            if ty > y {
                dy = 1;
            } else if ty < y {
                dy = -1;
            }
            if away {
                dx = -dx;
                dy = -dy;
            }
            if let Some(t) = self.turf_at(x + dx, y + dy, z) {
                return Val { tag: 0x29, data: t };
            }
        }
        Val::null()
    }

    pub(crate) fn dist_between(&self, f: &Frame, a: Val, b: Val) -> f32 {
        if a.tag == 0x29 && b.tag == 0x29 && a.data == b.data {
            return -1.0;
        }
        if let (Some((x, y, _)), Some((tx, ty, _))) = (self.val_coords(f, a), self.val_coords(f, b)) {
            return (x - tx).abs().max((y - ty).abs()) as f32;
        }
        f32::INFINITY
    }

    pub(crate) fn dir_between(&self, f: &Frame, a: Val, b: Val) -> f32 {
        if let (Some((x, y, z)), Some((tx, ty, tz))) = (self.val_coords(f, a), self.val_coords(f, b)) {
            let _ = (z, tz);
            return crate::runtime::state::delta_dir(tx - x, ty - y);
        }
        0.0
    }

    pub(crate) fn run_initializers(&self, class_id: u32, obj: Val, depth: usize) -> Result<(), String> {
        let mut chain: Vec<usize> = Vec::new();
        let mut ci = class_id as usize;
        for _ in 0..64 {
            chain.push(ci);
            let p = self.class_parents.get(ci).copied().unwrap_or(0xFFFF);
            if p == 0xFFFF || (p as usize) >= self.class_parents.len() {
                break;
            }
            ci = p as usize;
        }
        chain.reverse();
        for c in chain {
            let init = self.class_inits.get(c).copied().unwrap_or(0xFFFF);
            if init == 0xFFFF || init == 0 {
                continue;
            }
            if (init as usize) >= self.proc_paths.len() {
                continue;
            }
            let _ = self.call(init as usize, Vec::new(), depth + 1, obj)?;
            if self.suspended.get() {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn call(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val) -> Result<Val, String> {
        let args_dbg = args.first().copied();
        if std::env::var("DM_DEBUG_MI").is_ok() && self.gv_newop_seen.get() < 400 {
            if let Some(cp) = self.proc_paths.get(self.cur_proc.get()) {
                if cp.ends_with("/datum/controller/master/Initialize") {
                    self.gv_newop_seen.set(self.gv_newop_seen.get() + 1);
                    eprintln!(
                        "[micall] #{} -> {} @now={}",
                        self.gv_newop_seen.get(),
                        self.proc_paths.get(idx).cloned().unwrap_or_default(),
                        self.now.get()
                    );
                }
            }
        }
        if std::env::var("DM_DEBUG_MI").is_ok() {
            if let Some(pp) = self.proc_paths.get(idx) {
                if pp.ends_with("/datum/controller/master/Initialize") {
                    let vals: Vec<String> = args
                        .iter()
                        .map(|v| format!("tag=0x{:x} as_f32={} render={:?}", v.tag, v.as_f32(), self.render_val(v)))
                        .collect();
                    eprintln!("[minit-args] n={} {:?}", args.len(), vals);
                }
            }
        }
        if depth > 64 {
            return Err("call depth exceeded".into());
        }
        if self.resume_slot.get() {
            self.resume_slot.set(false);
        } else if let Some(p) = self.procs.get(idx) {
            if !p.waitfor {
                self.pending.borrow_mut().push(TaskState {
                    frames: Vec::new(),
                    wake: self.now.get(),
                    call: Some((idx, args.clone(), src)),
                });
                return Ok(Val::null());
            }
        }
        self.suspended.set(false);
        self.proc_calls.set(self.proc_calls.get() + 1);
        if let Some(pp0) = self.proc_paths.get(idx) {
            if pp0.ends_with("/datum/controller/master/New") {
                self.master_new_seen.set(self.master_new_seen.get() + 1);
                let parent = self
                    .call_stack
                    .borrow()
                    .last()
                    .and_then(|i| self.proc_paths.get(*i))
                    .cloned()
                    .unwrap_or_default();
                eprintln!(
                    "[mnew] #{} parent={} depth={}",
                    self.master_new_seen.get(),
                    parent,
                    self.call_stack.borrow().len()
                );
            }
            if pp0.ends_with("/datum/controller/global_vars/New") {
                self.gv_new_seen.set(self.gv_new_seen.get() + 1);
                let parent = self
                    .call_stack
                    .borrow()
                    .last()
                    .and_then(|i| self.proc_paths.get(*i))
                    .cloned()
                    .unwrap_or_default();
                eprintln!(
                    "[gvnew] #{ } parent={} stack_depth={}",
                    self.gv_new_seen.get(),
                    parent,
                    self.call_stack.borrow().len()
                );
            }
        }
        if let Some(pp) = self.proc_paths.get(idx) {
            if pp.ends_with("/datum/controller/master/Initialize") {
                self.master_init.set(self.master_init.get() + 1);
                eprintln!("[act] Master.Initialize called");
            }
            if pp.contains("/subsystem/") {
                self.sub_any.set(self.sub_any.get() + 1);
                if pp.ends_with("/Initialize") || pp.ends_with("/proc/Initialize") {
                    self.sub_init.set(self.sub_init.get() + 1);
                } else if pp.ends_with("/fire") || pp.ends_with("/proc/fire") {
                    self.sub_fire.set(self.sub_fire.get() + 1);
                }
            }
        }
        if let Some(pp) = self.proc_paths.get(idx) {
            if pp.ends_with("/proc/typecacheof") {
                if let Some(a0) = args.first() {
                    eprintln!(
                        "[tc] arg tag=0x{:x} data={} render={:?}",
                        a0.tag,
                        a0.data,
                        self.render_val(a0)
                    );
                    if !matches!(a0.tag, 0x00 | 0x2A | 0x06 | 0x08 | 0x09 | 0x0A | 0x0B | 0x20 | 0x28 | 0x29) {
                        let cs = self.call_stack.borrow();
                        let tail: Vec<String> = cs
                            .iter()
                            .rev()
                            .take(10)
                            .map(|i| {
                                self.proc_paths
                                    .get(*i)
                                    .cloned()
                                    .unwrap_or_else(|| format!("proc[{i}]"))
                            })
                            .collect();
                        eprintln!("[tc] BAD tag={:#x} caller chain: {}", a0.tag, tail.join(" <- "));
                    }
                }
            }
        }
        let prev_proc = self.cur_proc.get();
        self.cur_proc.set(idx);
        let p = self.procs.get(idx).ok_or_else(|| format!("bad proc {idx}"))?;
        let code = self.lists.get(p.code).ok_or_else(|| format!("bad code list {}", p.code))?;
        let nlocals = self.lists.get(p.locals).map(|v| v.len()).unwrap_or(0);
        let nargs = self.lists.get(p.args).map(|v| v.len()).unwrap_or(args.len());
        let mut argv = args;
        argv.resize(nargs, Val::null());
        let mut f = Frame {
            args: argv,
            locals: vec![Val::null(); nlocals],
            src,
            usr: Val::null(),
            dot: Val::null(),
            cache: Cell::new(Val::null()),
            cache_key: Cell::new(Val::null()),
            flag: false,
            globals: self.globals.clone(),
            objects: self.objects.clone(),
            dmlists: self.dmlists.clone(),
            assoc: self.assoc.clone(),
            class_defaults: self.class_defaults.clone(),
            iters: Vec::new(),
            saved_iters: Vec::new(),
            len_id: self.len_id,
            parents: self.parents_rc.clone(),
            class_tags: self.class_tags_rc.clone(),
            parent_type_id: self.parent_type_id,
            grid_turfs: self.grid_turfs.clone(),
            turf_pos: self.turf_pos.clone(),
            world_dims: self.world_dims,
            x_id: self.x_id,
            y_id: self.y_id,
            z_id: self.z_id,
            loc_id_spatial: self.loc_id_spatial,
        };
        if let Some(pp) = self.proc_paths.get(idx) {
            if pp.contains("/datum/controller/global_vars/") {
                eprintln!("[diag] call {pp}");
            }
        }
        self.call_stack.borrow_mut().push(idx);
        let mut stack: Vec<Val> = Vec::new();
        let out = self.exec(code, &mut f, depth, &mut stack, 0);
        self.call_stack.borrow_mut().pop();
        self.cur_proc.set(prev_proc);
        let result = match out {
            Ok(Outcome::Done(v)) => Ok(v),
            Ok(Outcome::Yielded) => {
                // The callee chain suspended (sleep). The enclosing exec frame stores its
                // own continuation when it sees `suspended`; nothing resumes here.
                self.suspended.set(true);
                Ok(Val::null())
            }
            Err(e) => {
                if self.serve {
                    let mut log = self.err_log.borrow_mut();
                    if log.len() < 5000 {
                        log.push(e);
                    }
                    Ok(Val::null())
                } else {
                    Err(e)
                }
            }
        };
        if std::env::var("DM_DEBUG_MI").is_ok() {
            if let Some(pp) = self.proc_paths.get(idx) {
                if pp.ends_with("/proc/ValidateAndSet") && self.t2t_seen.get() < 30 {
                    self.t2t_seen.set(self.t2t_seen.get() + 1);
                    let parent = self
                        .call_stack
                        .borrow()
                        .iter()
                        .rev()
                        .nth(1)
                        .and_then(|i| self.proc_paths.get(*i))
                        .cloned()
                        .unwrap_or_default();
                    eprintln!("[vascall] idx={} path={} parent={}", idx, pp, parent);
                    let cls = if src.tag == 0x29 {
                        let objs = self.objects.borrow();
                        objs.get(src.data as usize)
                            .and_then(|o| self.class_paths.get(o.class_id as usize).cloned())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    eprintln!("[vas] src={} args={}", cls, args_dbg.map(|v| self.render_val(&v)).unwrap_or_default());
                }
                if pp.ends_with("/proc/type2top") && self.t2t_seen.get() < 12 {
                    self.t2t_seen.set(self.t2t_seen.get() + 1);
                    let a0 = args_dbg.unwrap_or(Val::null());
                    let ap = self.class_paths.get(a0.data as usize).cloned().unwrap_or_default();
                    let r = match &result { Ok(v) => *v, Err(_) => Val::null() };
                    eprintln!("[t2t] arg=0x{:x}/{} -> {:?} tag=0x{:x}", a0.data, ap, self.render_val(&r), r.tag);
                }
            }
        }
        if std::env::var("DM_DEBUG_MI").is_ok() {
            if let Some(pp) = self.proc_paths.get(idx) {
                if pp.ends_with("/datum/controller/master/Initialize") {
                    eprintln!(
                        "[minit-done] now={} result_tag=0x{:x} err={}",
                        self.now.get(),
                        result.as_ref().map(|v| v.tag).unwrap_or(0xEE),
                        result.is_err()
                    );
                }
            }
        }
        result
    }

}
