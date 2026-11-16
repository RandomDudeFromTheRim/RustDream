//! Procedure invocation and call dispatch.

use super::state::*;
use std::cell::Cell;

impl<'a> Vm<'a> {
    fn world_proc(&self, name: &str) -> Option<usize> {
        self.proc_index.get(&format!("/world/proc/{name}"))
            .or_else(|| self.proc_index.get(&format!("/world/{name}"))).copied()
    }

    pub(crate) fn has_call(&self, target: Val, name: &str) -> bool {
        if target.tag == 0x28 {
            return matches!(name, "Join" | "Add" | "Remove" | "Find" | "Copy" | "Cut" | "Insert" | "Swap" | "Splice");
        }
        let class = if target.tag == 0x29 {
            self.objects.borrow().get(target.data as usize).map(|slot| slot.class_id)
        } else if target == WORLD {
            return self.world_proc(&name.replace(' ', "_")).is_some();
        } else {
            None
        };
        let name = name.replace(' ', "_");
        std::iter::successors(class, |class| {
            self.class_parents.get(*class as usize).copied().filter(|&id| id != 0xffff)
        }).take(64).any(|class| {
            self.class_paths.get(class as usize).is_some_and(|path| {
                self.proc_index.contains_key(&format!("{path}/proc/{name}"))
                    || self.proc_index.contains_key(&format!("{path}/{name}"))
            })
        })
    }

    pub(crate) fn find_new_proc(&self, class_id: u32) -> Option<usize> {
        let mut class = class_id as usize;
        for _ in 0..64 {
            let path = self.class_paths.get(class)?;
            if !path.is_empty() {
                let callback = format!("{path}/New");
                let explicit = format!("{path}/proc/New");
                if let Some(proc) = self.proc_index.get(&callback).or_else(|| self.proc_index.get(&explicit)) {
                    return Some(*proc);
                }
            }
            class = *self.class_parents.get(class)? as usize;
        }
        None
    }

    pub(crate) fn invoke(&self, mut var: Var, argv: Vec<Val>, f: &Frame, depth: usize, arglist: Option<Val>, receiver: Option<Val>) -> Result<Val, String> {
        if std::env::var("DM_DEBUG_MI").is_ok() {
            if let Some(pp) = self.proc_paths.get(self.cur_proc.get()) {
                if pp.ends_with("/proc/init_subsystem") {
                    let a0 = f.argument(0);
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
        let mut target = if let Some(receiver) = receiver {
            receiver
        } else if let Var::StaticProc(id) = &var {
            let owner = self.proc_class.get(*id as usize).copied();
            let caller = self.proc_class.get(self.cur_proc.get()).copied();
            if owner != caller && f.cache.get().tag == 0x29 {
                f.cache.get()
            } else {
                f.src
            }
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
                    let cached = f.cache.get();
                    if cached.tag == 0x28 {
                        let owner = self.proc_class.get(resolved).copied();
                        let class = if target.tag == 0x29 {
                            self.objects.borrow().get(target.data as usize).map(|slot| slot.class_id)
                        } else {
                            None
                        };
                        let owned_by_source = std::iter::successors(class, |class| {
                            self.class_parents.get(*class as usize).copied().filter(|&id| id != 0xffff)
                        }).take(64).any(|class| Some(class) == owner);
                        if !owned_by_source && let Some(result) = self.builtin_call(&name, cached, &argv, f) {
                            return result;
                        }
                    }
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
                let args = arglist.map_or_else(|| argv.clone(), |list| self.bind_arglist(resolved, list, f));
                r = self.call(resolved, args, depth + 1, target)?;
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
                        let args = arglist.map_or_else(|| argv.clone(), |list| self.bind_arglist(*i, list, f));
                        r = self.call(*i, args, depth + 1, target)?;
                        if self.suspended.get() {
                            return Ok(Val::null());
                        }
                        dispatched = true;
                    }
                }
                let mut found = (target == WORLD).then(|| self.world_proc(&cname_path)).flatten();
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
                    let args = arglist.map_or_else(|| argv.clone(), |list| self.bind_arglist(i, list, f));
                    r = self.call(i, args, depth + 1, target)?;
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

    /// Runs generated class initializers before New().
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
        let waitfor = self.procs.get(idx).is_none_or(|proc| proc.waitfor);
        self.suspended.set(false);
        self.proc_calls.set(self.proc_calls.get() + 1);
        if self.boot_progress.is_some() {
            if let Some(value) = self.diagnose_skip_ship(idx) {
                return Ok(value);
            }
            if self.proc_calls.get() % 8192 == 0 {
                self.boot_progress("proc", false, None);
            }
        }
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
            self.audit_call(pp, src, &args);
            self.audit_subsystem_init(idx, src, &args, None);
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
        if std::env::var("DM_TRACE_LOG").is_ok() {
            if let Some(path) = self.proc_paths.get(idx) {
                if path.ends_with("/datum/log_holder/proc/init_logging")
                    || path.ends_with("/datum/log_holder/proc/init_log_category")
                    || path.ends_with("/datum/log_holder/proc/assemble_log_category_tree")
                    || path.ends_with("/datum/log_holder/proc/Log")
                {
                    let rendered: Vec<String> = args.iter().take(3).map(|v| self.render_val(v)).collect();
                    if path.ends_with("/datum/log_holder/proc/init_log_category") {
                        let subs: Vec<String> = args.get(1).map(|v| {
                            let items = self.dmlists.borrow().get(v.data as usize).cloned().unwrap_or_default();
                            items.iter().map(|x| self.render_val(x)).collect()
                        }).unwrap_or_default();
                        eprintln!("[log-trace] init_log_category cat={:?} subs={subs:?}", rendered.first());
                    } else {
                        eprintln!("[log-trace] depth={depth} path={path} args={rendered:?}");
                    }
                }
            }
        }
        if let Some(path) = self.proc_paths.get(idx) {
            if path == "/world/proc/Genesis" || path == "/world/Genesis" {
                self.genesis_seen.set(true);
            }
        }
        if std::env::var("DM_TRACE_INIT").is_ok() {
            if let Some(path) = self.proc_paths.get(idx) {
                if path == "/world/proc/Genesis"
                    || path == "/datum/tracy/New"
                    || path == "/datum/debugger/New"
                    || path == "/datum/log_holder/Initialize"
                    || path == "/datum/controller/master/New"
                {
                    let rendered: Vec<String> = args.iter().take(3).map(|v| self.render_val(v)).collect();
                    let chain: Vec<String> = self.call_stack.borrow().iter().rev().take(4)
                        .filter_map(|i| self.proc_paths.get(*i).cloned()).collect();
                    eprintln!("[init-trace] depth={depth} path={path} args={rendered:?} chain={chain:?}");
                }
            }
        }
        let code = self.lists.get(p.code).ok_or_else(|| format!("bad code list {}", p.code))?;
        let nlocals = self.lists.get(p.locals).map(|v| v.len()).unwrap_or(0);
        let nargs = self.lists.get(p.args).map_or(0, |v| v.len() / 4);
        let mut argv = args;
        argv.resize(argv.len().max(nargs), Val::null());
        let mut f = Frame {
            detached_spawn: false,
            world: self.world.clone(),
            args: argv,
            args_list: Cell::new(None),
            locals: vec![Val::null(); nlocals],
            src,
            usr: Val::null(),
            dot: Val::null(),
            cache: Cell::new(Val::null()),
            cache_key: Cell::new(Val::null()),
            contents: self.contents.clone(),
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
            contents_id: self.contents_id,
            x_id: self.x_id,
            y_id: self.y_id,
            z_id: self.z_id,
            size_id: self.size_id,
            vectors: self.vectors.clone(),
            loc_id_spatial: self.loc_id_spatial,
            vars_id: self.vars_id,
            class_var_order: self.class_var_order.clone(),
            builtin_var_ids: self.builtin_var_ids.clone(),
            world_var_ids: self.world_var_ids.clone(),
            vars_proxies: self.vars_proxies.clone(),
            alist_ids: self.alist_ids.clone(),
        };
        if let Some(pp) = self.proc_paths.get(idx) {
            if pp.contains("/datum/controller/global_vars/") {
                eprintln!("[diag] call {pp}");
            }
        }
        self.call_stack.borrow_mut().push(idx);
        if self.boot_progress.is_some() && self.proc_paths.get(idx).is_some_and(|path| {
            path == "/datum/controller/master/proc/init_subsystem"
        }) {
            self.boot_progress("subsystem_init", true, None);
        }
        self.report_boot_ship(idx, &f, None);
        self.audit_reagent_lookup(idx, &f);
        let mut stack: Vec<Val> = Vec::new();
        let out = self.exec(code, &mut f, depth, &mut stack, 0);
        self.call_stack.borrow_mut().pop();
        self.cur_proc.set(prev_proc);
        let result = match out {
            Ok(Outcome::Done(v)) => {
                self.report_boot_ship(idx, &f, Some(v));
                if !f.detached_spawn {
                    self.audit_subsystem_init(idx, f.src, &f.args, Some(true));
                }
                self.audit_initializer_outcome(idx, "returned");
                self.record_completion(idx);
                Ok(v)
            }
            Ok(Outcome::Yielded) => {
                // A non-waiting proc runs inline until its first yield. Its
                // continuation is already queued, and its caller receives dot.
                self.suspended.set(waitfor);
                Ok(if waitfor { Val::null() } else { f.dot })
            }
            Err(e) => {
                self.report_frame_error(idx, &f, &e);
                if self.serve || depth != 0 {
                    Ok(f.dot)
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
