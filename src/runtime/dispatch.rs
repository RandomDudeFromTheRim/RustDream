//! Procedure invocation and call dispatch.

use super::state::*;
use std::cell::Cell;

/// DM's built-in procs, by the type that defines them. A call that reaches one of these
/// with no DM override and no rustyond implementation is a gap in rustyond, not the
/// `undefined proc` error dd.exe would raise for an unknown name.
const BUILTIN_PROCS: &[(&str, &[&str])] = &[
    ("/datum", &["New", "Del", "Topic", "Read", "Write"]),
    ("/atom", &[
        "Click", "DblClick", "MouseDown", "MouseDrag", "MouseDrop", "MouseEntered", "MouseExited",
        "MouseMove", "MouseUp", "MouseWheel", "Enter", "Entered", "Exit", "Exited", "Cross",
        "Crossed", "Uncross", "Uncrossed", "Stat",
    ]),
    ("/atom/movable", &["Move", "Bump"]),
    ("/mob", &["Login", "Logout"]),
    ("/client", &[
        "New", "Del", "Topic", "Move", "North", "South", "East", "West", "Northeast", "Northwest",
        "Southeast", "Southwest", "Center", "Click", "DblClick", "MouseDown", "MouseDrag",
        "MouseDrop", "MouseEntered", "MouseExited", "MouseMove", "MouseUp", "MouseWheel", "Stat",
        "Command", "Export", "Import", "AllowUpload", "CheckPassport", "GetAPI", "SetAPI",
        "IsByondMember", "MeasureText", "SendPage", "RenderIcon", "SoundQuery",
    ]),
    ("/world", &[
        "New", "Del", "Reboot", "Topic", "Export", "Import", "IsBanned", "IsSubscribed", "Error",
        "Profile", "GetConfig", "SetConfig", "OpenPort", "SetMedal", "GetMedal", "ClearMedal",
        "SetScores", "GetScores", "Tick", "AddCredits", "GetCredits", "PayCredits",
    ]),
    ("/list", &["Add", "Remove", "RemoveAll", "Find", "Copy", "Cut", "Insert", "Join", "Swap", "Splice"]),
    ("/savefile", &["ExportText", "ImportText", "Flush", "Lock", "Unlock"]),
    ("/regex", &["Find", "Replace"]),
    ("/icon", &[
        "Blend", "Crop", "DrawBox", "Flip", "GetPixel", "Height", "IconStates", "Insert",
        "MapColors", "Scale", "SetIntensity", "Shift", "SwapColor", "Turn", "Width",
    ]),
    ("/database", &["Close", "Error", "ErrorMsg", "Open"]),
    ("/database/query", &[
        "Add", "Close", "Columns", "Error", "ErrorMsg", "Execute", "GetColumn", "GetRowData",
        "NextRow", "Reset", "RowsAffected",
    ]),
    ("/matrix", &["Add", "Interpolate", "Invert", "Multiply", "Scale", "Subtract", "Translate", "Turn"]),
    ("/generator", &["Rand"]),
];

/// Built-ins whose default does nothing and returns null, so falling through is exact.
const NOOP_BUILTINS: &[(&str, &[&str])] = &[
    ("/datum", &["New", "Topic"]),
    ("/atom", &[
        "Click", "DblClick", "MouseDown", "MouseDrag", "MouseDrop", "MouseEntered", "MouseExited",
        "MouseMove", "MouseUp", "MouseWheel", "Entered", "Exited", "Crossed", "Uncrossed", "Stat",
    ]),
    ("/atom/movable", &["Bump"]),
    ("/world", &["Topic", "Tick"]),
];

fn table_has(table: &[(&str, &[&str])], class_path: &str, name: &str) -> bool {
    table.iter().any(|(path, names)| *path == class_path && names.contains(&name))
}

impl<'a> Vm<'a> {
    /// The classes `v` dispatches through, nearest first: an object's class chain, or
    /// the type itself for a type value.
    fn dispatch_classes(&self, v: Val) -> Option<usize> {
        if v.tag == 0x29 {
            self.objects.borrow().get(v.data as usize).map(|o| o.class_id as usize)
        } else if matches!(v.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
            Some(v.data as usize)
        } else {
            None
        }
    }

    fn class_chain(&self, start: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(start, |&c| {
            self.class_parents.get(c).map(|&p| p as usize).filter(|&p| p != 0xFFFF && p < self.class_paths.len())
        }).take(64)
    }

    /// The proc or verb `name` (underscored) that `class` resolves, nearest class first.
    pub(crate) fn class_method(&self, class: usize, name: &str) -> Option<usize> {
        self.class_chain(Some(class)).find_map(|c| {
            let cp = self.class_paths.get(c)?;
            [format!("{cp}/proc/{name}"), format!("{cp}/verb/{name}"), format!("{cp}/{name}")]
                .iter()
                .find_map(|path| self.proc_index.get(path).copied())
        })
    }

    /// The type path dd.exe names in `undefined proc or verb <path>/<name>()`, and the
    /// built-in type roots to look the name up under.
    fn call_type_paths(&self, target: Val) -> Option<(String, Vec<String>)> {
        if target == WORLD {
            return Some((String::new(), vec!["/world".into()]));
        }
        if target.tag == 0x28 {
            return Some(("/list".into(), vec!["/list".into()]));
        }
        if target.tag != 0x29 {
            return None;
        }
        let class = self.dispatch_classes(target)?;
        let path = self.class_paths.get(class).cloned().unwrap_or_default();
        let mut roots: Vec<String> = self.class_chain(Some(class))
            .filter_map(|c| self.class_paths.get(c).cloned())
            .collect();
        roots.push("/datum".into());
        Some((path, roots))
    }

    /// A call that found no DM proc and no rustyond built-in.
    fn unresolved_call(&self, f: &Frame, target: Val, name: &str, argv: &[Val], depth: usize) -> Result<Val, String> {
        if let Some(result) = self.client_builtin(name, target, argv, f, depth) {
            return result;
        }
        let Some((path, roots)) = self.call_type_paths(target) else {
            self.diagnose(f, format!("call to {name}() on unsupported value {}", self.describe_arg(f, target)));
            return Ok(Val::null());
        };
        if roots.iter().any(|root| table_has(NOOP_BUILTINS, root, name)) {
            return Ok(Val::null());
        }
        if roots.iter().any(|root| table_has(BUILTIN_PROCS, root, name)) {
            let path = if path.is_empty() { "/world" } else { &path };
            self.diagnose(f, format!("unimplemented built-in proc {path}/{name}()"));
            return Ok(Val::null());
        }
        Err(format!("undefined proc or verb {path}/{name}().\n"))
    }

    /// `..()` found no DM parent, and rustyond has no built-in for it either.
    pub(crate) fn unresolved_parent_call(&self, f: &Frame, name: &str) {
        let Some((path, roots)) = self.call_type_paths(f.src) else { return };
        if !roots.iter().any(|root| table_has(NOOP_BUILTINS, root, name))
            && roots.iter().any(|root| table_has(BUILTIN_PROCS, root, name))
        {
            let path = if path.is_empty() { "/world" } else { &path };
            self.diagnose(f, format!("unimplemented built-in proc {path}/{name}() behind ..()"));
        }
    }

    fn world_proc(&self, name: &str) -> Option<usize> {
        self.proc_index.get(&format!("/world/proc/{name}"))
            .or_else(|| self.proc_index.get(&format!("/world/{name}"))).copied()
    }

    pub(crate) fn has_call(&self, target: Val, name: &str) -> bool {
        if target.tag == 0x28 {
            return matches!(name, "Join" | "Add" | "Remove" | "Find" | "Copy" | "Cut" | "Insert" | "Swap" | "Splice");
        }
        if target == WORLD {
            return self.world_proc(&name.replace(' ', "_")).is_some();
        }
        if target.tag != 0x29 {
            return false;
        }
        self.dispatch_classes(target).is_some_and(|class| self.class_method(class, &name.replace(' ', "_")).is_some())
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
        // `a.f()`, and implicit `f()` inside a proc (compiled as `src.f()`), name their
        // receiver; dd.exe refuses to run a proc on one that isn't an object.
        let mut explicit = receiver.is_some();
        while let Var::SetCache(lhs, rhs) = var {
            let t = self.read_var(f, &lhs)?;
            f.cache.set(t);
            target = t;
            var = *rhs;
            explicit = true;
        }
        let method = match &var {
            Var::StaticProc(id) => self.proc_paths.get(*id as usize).and_then(|p| p.rsplit('/').next()).map(str::to_owned),
            Var::DynamicProc(id) | Var::Field(id) => Some(self.string_of(*id)),
            _ => None,
        };
        if explicit && matches!(target.tag, 0x00 | 0x06 | 0x2A) {
            let name = method.unwrap_or_default();
            return Err(format!("Cannot execute {}.{name}().", self.describe_arg(f, target)));
        }
        let mut r = Val::null();
        let mut dispatched = false;
        let mut dyn_name: Option<String> = None;
        match var {
            Var::StaticProc(id) => {
                // DM proc calls are virtual: the operand names the proc as resolved at
                // compile time, but the runtime src class may override it.
                let mut resolved = id as usize;
                if let Some(name) = &method {
                    let cached = f.cache.get();
                    if cached.tag == 0x28 {
                        let owner = self.proc_class.get(resolved).map(|&c| c as usize);
                        let owned_by_source = self.class_chain(self.dispatch_classes(target)).any(|class| Some(class) == owner);
                        if !owned_by_source && let Some(result) = self.builtin_call(name, cached, &argv, f) {
                            return result;
                        }
                    }
                    if !name.is_empty()
                        && let Some(class) = self.dispatch_classes(target)
                        && let Some(i) = self.class_method(class, name)
                    {
                        resolved = i;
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
                if target.tag == 0x29
                    && let Some(class) = self.dispatch_classes(target)
                {
                    found = found.or_else(|| self.class_method(class, &cname_path));
                }
                if found.is_none() && !dispatched {
                    if let Some(res) = self.atom_builtin(&cname_path, target, &argv, f, depth) {
                        return res;
                    }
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
                if let Some(i) = found.filter(|_| !dispatched) {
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
            return self.unresolved_call(f, target, &method.unwrap_or_default().replace(' ', "_"), &argv, depth);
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
        self.call_as(idx, args, depth, src, Val::null())
    }

    pub(crate) fn call_as(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val, usr: Val) -> Result<Val, String> {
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
        if let Some(path) = self.proc_paths.get(idx) {
            if path == "/world/proc/Genesis" || path == "/world/Genesis" {
                self.genesis_seen.set(true);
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
            usr,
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
            tries: Vec::new(),
            dbg_file: super::errors::NO_FILE,
            dbg_line: 0,
        };
        if let Some(pp) = self.proc_paths.get(idx) {
            if pp.contains("/datum/controller/global_vars/") {
                eprintln!("[diag] call {pp}");
            }
        }
        self.call_stack.borrow_mut().push(idx);
        self.trace.borrow_mut().push(super::errors::TraceFrame::of(idx, &f));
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
        self.trace.borrow_mut().pop();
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
            // A caller up the chain has an open `try`: unwind to it unreported.
            Err(e) if self.open_tries.get() > 0 => Err(e),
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
