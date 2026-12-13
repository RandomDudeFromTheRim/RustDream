//! Procedure invocation and call dispatch.

use super::state::*;
use std::cell::Cell;
use std::collections::HashMap;

fn index_class_methods(procs: &HashMap<String, usize>) -> HashMap<&str, HashMap<&str, usize>> {
    let mut index: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    for (path, &proc) in procs {
        let split = path.rfind("/operator").filter(|&at| {
            let symbol = &path[at + 9..];
            !symbol.is_empty() && !symbol.chars().any(|c| c.is_alphanumeric() || c == '_')
        });
        let parts = split.map(|at| (&path[..at], &path[at + 1..]))
            .or_else(|| path.rsplit_once('/'));
        let Some((owner, name)) = parts else { continue };
        for owner in [Some(owner), owner.strip_suffix("/proc"), owner.strip_suffix("/verb")]
            .into_iter().flatten()
        {
            index.entry(owner).or_default().entry(name)
                .and_modify(|old| *old = (*old).max(proc)).or_insert(proc);
        }
    }
    index
}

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
        // The default removes the atom from the world; rustyond's deletion path
        // already clears those side tables, so `..()` from an override is a no-op.
        "Del",
    ]),
    ("/atom/movable", &["Bump"]),
    // The default `/world/New` does nothing a DM program can observe.
    ("/world", &["New", "Topic", "Tick", "Profile"]),
];

fn table_has(table: &[(&str, &[&str])], class_path: &str, name: &str) -> bool {
    table.iter().any(|(path, names)| *path == class_path && names.contains(&name))
}

/// The call depth past which dd.exe raises "Maximum recursion level reached" while
/// `world.loop_checks` is on: 201 frames below `/world/New` (tests/probes_diff/opfix).
const DD_RECURSION_LIMIT: usize = 200;
/// rustyond's own limit with loop checks off, bounded by the VM thread's stack.
const HARD_RECURSION_LIMIT: usize = 1000;

const DISPATCH_CACHE_BITS: u32 = 12;
const DISPATCH_CACHE_LEN: usize = 1 << DISPATCH_CACHE_BITS;

impl<'a> Vm<'a> {
    #[inline]
    fn class_methods_table(&self) -> &[HashMap<&'a str, usize>] {
        self.class_methods.get_or_init(|| {
            let methods = self.method_index.get_or_init(|| index_class_methods(self.proc_index));
            let mut table = vec![HashMap::new(); self.class_paths.len()];
            for (i, path) in self.class_paths.iter().enumerate() {
                if let Some(m) = methods.get(path.as_str()) {
                    table[i] = m.clone();
                }
            }
            table
        })
    }

    /// The classes `v` dispatches through, nearest first: an object's class chain, or
    /// the type itself for a type value.
    pub(crate) fn dispatch_classes(&self, v: Val) -> Option<usize> {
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
        let table = self.class_methods_table();
        let mut c = class;
        for _ in 0..64 {
            let Some(map) = table.get(c) else { break };
            if !map.is_empty()
                && let Some(&proc) = map.get(name)
            {
                return Some(proc);
            }
            let Some(&parent) = self.class_parents.get(c) else { break };
            let p = parent as usize;
            if p == 0xFFFF || p >= table.len() {
                break;
            }
            c = p;
        }
        None
    }

    #[inline]
    fn resolve_static_method(&self, class: usize, id: usize, name: &str) -> usize {
        let cache = self.static_dispatch_cache.get_or_init(|| {
            (0..DISPATCH_CACHE_LEN).map(|_| Cell::new((u64::MAX, 0))).collect()
        });
        let key = ((class as u64) << 32) | (id as u64);
        let slot = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - DISPATCH_CACHE_BITS)) as usize;
        let (k, v) = cache[slot].get();
        if k == key {
            return v as usize;
        }
        let resolved = self.class_method(class, name).unwrap_or(id);
        cache[slot].set((key, resolved as u32));
        resolved
    }

    #[inline]
    fn resolve_dyn_method(&self, class: usize, name_id: u32, cname_path: &str) -> Option<usize> {
        let cache = self.dyn_dispatch_cache.get_or_init(|| {
            (0..DISPATCH_CACHE_LEN).map(|_| Cell::new((u64::MAX, u32::MAX))).collect()
        });
        let key = ((class as u64) << 32) | (name_id as u64);
        let slot = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - DISPATCH_CACHE_BITS)) as usize;
        let (k, v) = cache[slot].get();
        if k == key {
            return (v != u32::MAX).then_some(v as usize);
        }
        let found = self.class_method(class, cname_path);
        cache[slot].set((key, found.map_or(u32::MAX, |p| p as u32)));
        found
    }

    /// Cached `..()` parent-proc resolution for `0x2c`/`0x2d`/`0xc9`.
    pub(crate) fn resolved_parent_proc(&self, cur: usize) -> Option<usize> {
        let table = self.resolved_parent_procs.get_or_init(|| {
            let mut out = vec![None; self.proc_paths.len()];
            for (idx, slot) in out.iter_mut().enumerate() {
                if let Some(prev) = self.previous_proc.get(idx).copied().flatten() {
                    *slot = Some(prev);
                    continue;
                }
                let name = self.proc_paths.get(idx).and_then(|p| p.rsplit('/').next()).unwrap_or("");
                let client_builtin_parent = self
                    .proc_class
                    .get(idx)
                    .copied()
                    .is_some_and(|cid| self.class_is_client(cid) && self.is_client_builtin(name));
                if client_builtin_parent {
                    continue;
                }
                let cid = *self.proc_class.get(idx).unwrap_or(&0xFFFF);
                let suffix = self.proc_suffix.get(idx).map(String::as_str).unwrap_or("");
                let seg = suffix.trim_start_matches('/');
                let mut parent = *self.class_parents.get(cid as usize).unwrap_or(&0xFFFF);
                while parent != 0xFFFF {
                    let Some(ppath) = self.class_paths.get(parent as usize) else {
                        break;
                    };
                    let want = format!("{ppath}{suffix}");
                    let want_proc = format!("{ppath}/proc/{seg}");
                    if let Some(&pidx) = self
                        .proc_index
                        .get(&want)
                        .or_else(|| self.proc_index.get(&want_proc))
                    {
                        *slot = Some(pidx);
                        break;
                    }
                    parent = *self.class_parents.get(parent as usize).unwrap_or(&0xFFFF);
                }
            }
            out
        });
        table.get(cur).copied().flatten()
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

    /// The empty method name used by the two-operand dynamic call opcodes
    /// when the selector is neither nonempty text nor a proc reference.
    pub(super) fn invalid_dynamic_selector(&self, f: &Frame, receiver: Val) -> String {
        if receiver.tag == 0x06 {
            // Dynamic text receivers are reserved for the library-call syntax.
            return "library call must use a constant library name or call_ext()".into();
        }
        let prototype = match receiver {
            LIST_TYPE => Some("/list".to_owned()),
            Val { tag: 0x59, data } => self.class_paths.get(data as usize)
                .filter(|path| matches!(path.as_str(), "/alist" | "/vector"))
                .cloned()
                .or_else(|| {
                    if receiver == ALIST_TYPE { Some("/alist".into()) }
                    else if receiver == VECTOR_TYPE { Some("/vector".into()) }
                    else { None }
                }),
            Val { tag: 0x24, data } => {
                Some(builtin_type_path(data).map_or_else(|| self.string_of(data), str::to_owned))
            }
            Val { tag: 0x08..=0x0b | 0x20 | 0x26 | 0x3f, .. }
            | Val { tag: 0x3b, data: 0 } => Some(self.render_val(&receiver)),
            _ => None,
        };
        if let Some(path) = prototype {
            let mut chars = path.chars();
            let mut label: String = chars.by_ref().take(30).collect();
            if chars.next().is_some() {
                label.push_str("...");
            }
            return format!("Cannot execute {label} ({path}).().");
        }
        let path = match receiver.tag {
            _ if receiver == WORLD => String::new(),
            VEC_TAG | super::appearance::APPEARANCE => String::new(),
            super::icons::PIXELS => "/icon".into(),
            0x28 if self.lists().is_alist(receiver.data) => "/alist".into(),
            0x28 => "/list".into(),
            0x29 => {
                let builtin = self.builtin_types.borrow();
                let path = builtin.get(&receiver.data).map(|t| t.path.as_str())
                    .or_else(|| {
                        let class = self.dispatch_classes(receiver)?;
                        self.class_paths.get(class).map(String::as_str)
                    });
                match path {
                    Some("/image" | super::filters::FILTER_PATH) | None => String::new(),
                    Some(path) => path.to_owned(),
                }
            }
            _ => return format!("Cannot execute {}.().", self.describe_arg(f, receiver)),
        };
        format!("undefined proc or verb {path}/().\n")
    }

    /// A call that found no DM proc and no rustyond built-in.
    fn unresolved_call(&self, f: &Frame, target: Val, name: &str, argv: &[Val], depth: usize) -> Result<Val, String> {
        if let Some(result) = self.savefile_datum_builtin(name, target, argv, f, depth) {
            return result;
        }
        if let Some(result) = self.client_builtin(name, target, argv, f, depth) {
            return result;
        }
        if target == WORLD && name == "Export" {
            return self.start_world_export(argv, f);
        }
        if target == WORLD && name == "Import" {
            return Ok(self.start_world_import());
        }
        if let Some(result) = self.world_builtin(name, target, argv, f) {
            return result;
        }
        if let Some(result) = self.datum_builtin_del(name, target, f) {
            return result;
        }
        if let Some(result) = self.matrix_builtin(f, target, name, argv) {
            return result;
        }
        if let Some(result) = self.vector_builtin(target, name, argv) {
            return result;
        }
        let Some((path, roots)) = self.call_type_paths(target) else {
            let description = self.describe_arg(f, target);
            // A method call on a bare typepath is a runtime error in DM: the
            // caller aborts and yields null, rather than the method silently
            // returning null. This is the `string_list(/datum/foo)` shape.
            if self.class_paths.get(target.data as usize).is_some()
                && matches!(target.tag, 0x08..=0x0B | 0x20 | 0x24 | 0x3E)
            {
                return Err(format!("Cannot execute {description}.{name}().\n"));
            }
            self.diagnose(f, format!("call to {name}() on unsupported value {description}"));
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

    pub(crate) fn world_proc(&self, name: &str) -> Option<usize> {
        // `/world/proc/Foo()` and `/world/Foo()` are both world procs. dd.exe
        // dispatches to the last definition in the DMB, regardless of which form
        // declared it: TG ships a null TGS stub first and the real override
        // second, while other DMBs do the reverse. The method index already
        // keeps the highest (latest) proc id for duplicate names.
        let methods = self.method_index.get_or_init(|| index_class_methods(self.proc_index));
        methods.get("/world").and_then(|names| names.get(name)).copied()
    }

    /// A user override of a built-in `/client` proc uses the built-in as its
    /// `..()` parent, even when `/datum` defines the same proc name.
    pub(crate) fn is_client_builtin(&self, name: &str) -> bool {
        table_has(BUILTIN_PROCS, "/client", name)
    }

    pub(crate) fn has_call(&self, target: Val, name: &str) -> bool {
        if target.tag == 0x28 {
            return matches!(name, "Join" | "Add" | "Remove" | "RemoveAll" | "Find" | "Copy" | "Cut" | "Insert" | "Swap" | "Splice");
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
        let table = self.new_procs.get_or_init(|| {
            let methods = self.class_methods_table();
            let mut own = vec![None; self.class_paths.len()];
            for (c, path) in self.class_paths.iter().enumerate() {
                if !path.is_empty() && methods.get(c).is_some_and(|m| m.contains_key("New")) {
                    let callback = format!("{path}/New");
                    let explicit = format!("{path}/proc/New");
                    own[c] = self
                        .proc_index
                        .get(&callback)
                        .or_else(|| self.proc_index.get(&explicit))
                        .copied();
                }
            }
            let mut resolved = vec![None; self.class_paths.len()];
            for class in 0..self.class_paths.len() {
                let mut c = class;
                for _ in 0..64 {
                    if let Some(proc) = own.get(c).copied().flatten() {
                        resolved[class] = Some(proc);
                        break;
                    }
                    let Some(&parent) = self.class_parents.get(c) else { break };
                    let p = parent as usize;
                    if p == 0xFFFF || p >= self.class_paths.len() {
                        break;
                    }
                    c = p;
                }
            }
            resolved
        });
        table.get(class_id as usize).copied().flatten()
    }

    pub(crate) fn invoke(&self, mut var: Var, argv: Vec<Val>, f: &Frame, depth: usize, arglist: Option<Val>, receiver: Option<Val>) -> Result<Val, String> {
        let _caller = super::refcount::ActiveFrame::enter(f);
        if self.debug.mi {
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
            f.set_cache(t);
            target = t;
            var = *rhs;
            explicit = true;
        }
        let method: Option<std::borrow::Cow<'_, str>> = match &var {
            Var::StaticProc(id) => self
                .proc_paths
                .get(*id as usize)
                .and_then(|p| p.rsplit('/').next())
                .map(std::borrow::Cow::Borrowed),
            Var::DynamicProc(id) | Var::Field(id) => Some(match self.strings.get(*id as usize) {
                Some(s) => std::borrow::Cow::Borrowed(s.as_str()),
                None => std::borrow::Cow::Owned(self.string_of(*id)),
            }),
            _ => None,
        };
        if explicit && matches!(target.tag, 0x00 | 0x06 | 0x2A) {
            let name = method.as_deref().unwrap_or("");
            return Err(format!("Cannot execute {}.{name}().", self.describe_arg(f, target)));
        }
        let mut r = Val::null();
        let mut dispatched = false;
        let mut dyn_name: Option<std::borrow::Cow<'_, str>> = None;
        match var {
            Var::StaticProc(id) => {
                // stddef.dm defines /matrix/proc/Scale and friends as thin wrappers
                // over BYOND internals. Handle them before the DMB body so the
                // matrix procs keep their documented in-place semantics.
                if target.tag == 0x29
                    && let Some(name) = method.as_deref()
                    && let Some(result) = self.matrix_builtin(f, target, name, &argv)
                {
                    return result;
                }
                // DM proc calls are virtual: the operand names the proc as resolved at
                // compile time, but the runtime src class may override it.
                let mut resolved = id as usize;
                if let Some(name) = method.as_deref() {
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
                    {
                        resolved = self.resolve_static_method(class, resolved, name);
                    }
                }
                let args = match arglist {
                    Some(list) => self.bind_arglist(resolved, list, f)?,
                    None => argv,
                };
                r = self.call_as(resolved, args, depth + 1, target, f.usr)?;
                if self.suspended.get() {
                    return Ok(Val::null());
                }
                return Ok(r);
            }
            Var::DynamicProc(name_id) | Var::Field(name_id) => {
                let cname = method.as_deref().unwrap_or("");
                // A list method called on a bare typepath is a runtime error even
                // when the receiver came through a `list/...` parameter. dd.exe
                // never wraps the typepath, and there is no /list/proc to dispatch.
                if matches!(cname, "Join" | "Add" | "Remove" | "RemoveAll" | "Find"
                    | "Copy" | "Cut" | "Insert" | "Swap" | "Splice")
                    && matches!(target.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20 | 0x3E)
                {
                    return Err(format!(
                        "Cannot execute {}.{cname}().",
                        self.describe_arg(f, target),
                    ));
                }
                // dmb stores the display name (spaces) while proc paths use underscores.
                let cname_path: std::borrow::Cow<'_, str> = if cname.as_bytes().contains(&b' ') {
                    std::borrow::Cow::Owned(cname.replace(' ', "_"))
                } else {
                    std::borrow::Cow::Borrowed(cname)
                };
                if self.debug.dynamic && self.sleep_seen.get() < 20 {
                    self.sleep_seen.set(self.sleep_seen.get() + 1);
                    eprintln!("[dyn] id={} name={:?} target_tag=0x{:x}", name_id, cname, target.tag);
                }
                if cname.starts_with('/') {
                    if let Some(&i) = self.proc_index.get(cname) {
                        let args = match arglist {
                            Some(list) => self.bind_arglist(i, list, f)?,
                            None => argv,
                        };
                        r = self.call_as(i, args, depth + 1, target, f.usr)?;
                        if self.suspended.get() {
                            return Ok(Val::null());
                        }
                        return Ok(r);
                    }
                }
                let mut found = (target == WORLD).then(|| self.world_proc(&cname_path)).flatten();
                if target.tag == 0x29
                    && let Some(class) = self.dispatch_classes(target)
                {
                    found = found.or_else(|| {
                        if (name_id as usize) < self.strings.len() {
                            self.resolve_dyn_method(class, name_id, &cname_path)
                        } else {
                            self.class_method(class, &cname_path)
                        }
                    });
                }
                if found.is_none() {
                    if target == WORLD && cname == "Profile" && let Some(list) = arglist {
                        return Ok(self.world_profile(f, &self.bind_profile_args(list, f)?));
                    }
                    if let Some(res) = self.atom_builtin(&cname_path, target, &argv, f, depth) {
                        return res;
                    }
                    // native/builtin methods (list.Join, list.Copy, ...) take priority
                    if let Some(res) = self.builtin_call(cname, target, &argv, f) {
                        return res;
                    }
                    // global proc referenced by bare name
                    let global = format!("/proc/{cname}");
                    if let Some(&i) = self.proc_index.get(&global) {
                        found = Some(i);
                    }
                }
                if let Some(i) = found {
                    let args = match arglist {
                        Some(list) => self.bind_arglist(i, list, f)?,
                        None => argv,
                    };
                    r = self.call_as(i, args, depth + 1, target, f.usr)?;
                    if self.suspended.get() {
                        return Ok(Val::null());
                    }
                    return Ok(r);
                }
                dyn_name = method.clone();
                let _ = &mut dispatched;
            }
            _ => {}
        }
        if !dispatched {
            if let Some(n) = dyn_name.as_deref() {
                if let Some(res) = self.builtin_call(n, target, &argv, f) {
                    return res;
                }
            }
            return self.unresolved_call(f, target, &method.as_deref().unwrap_or("").replace(' ', "_"), &argv, depth);
        }
        Ok(r)
    }

    /// `replacetext()` and its Ex/_char forms on plain text. Start and End are 1-based
    /// positions in bytes (or characters for `_char`); End is exclusive, 0 means the
    /// end of the text, and a negative Start or End counts back from it
    /// (`replacetext("abcb", "b", "X", 1, -1)` is "aXcb"). An empty needle inserts the
    /// replacement between units ("abc" -> "a-b-c"). tests/probes_diff/lowprio.
    pub(crate) fn replace_text_impl(
        &self,
        hay: &str,
        needle: &str,
        repl: &str,
        start: i64,
        end: i64,
        ci: bool,
        chars: bool,
    ) -> String {
        let bytes = hay.as_bytes();
        // Byte offset of every unit boundary, the end included.
        let bounds: Vec<usize> = if chars {
            hay.char_indices().map(|(i, _)| i).chain(std::iter::once(bytes.len())).collect()
        } else {
            (0..=bytes.len()).collect()
        };
        let n = bounds.len() as i64 - 1;
        let position = |p: i64, default: i64| -> i64 {
            let p = if p == 0 { default } else if p < 0 { n + 1 + p } else { p };
            p.clamp(1, n + 1)
        };
        let (lo, hi) = (position(start, 1), position(end, n + 1));
        // An empty needle inserts the replacement before each unit k with
        // max(Start, 2) <= k <= min(End, len): never before the first unit or after the
        // last (dd.exe: replacetext("ABCDEF", null, "G", 1, 2) is "AGBCDEF").
        if needle.is_empty() {
            let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
            for (k, w) in bounds.windows(2).enumerate() {
                let k = k as i64 + 1;
                if k >= lo.max(2) && k <= hi.min(n) {
                    out.extend_from_slice(repl.as_bytes());
                }
                out.extend_from_slice(&bytes[w[0]..w[1]]);
            }
            return String::from_utf8_lossy(&out).into_owned();
        }
        if lo >= hi {
            return hay.to_string();
        }
        let (lo, hi) = (bounds[(lo - 1) as usize], bounds[(hi - 1) as usize]);
        let needle = needle.as_bytes();
        let fold = |b: u8| if ci { b.to_ascii_lowercase() } else { b };
        let mut out: Vec<u8> = bytes[..lo].to_vec();
        {
            let mut i = lo;
            while i < hi {
                if i + needle.len() <= hi && needle.iter().enumerate().all(|(k, b)| fold(bytes[i + k]) == fold(*b)) {
                    out.extend_from_slice(repl.as_bytes());
                    i += needle.len();
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
        }
        out.extend_from_slice(&bytes[hi..]);
        String::from_utf8_lossy(&out).into_owned()
    }

    pub(crate) fn call(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val) -> Result<Val, String> {
        self.call_as(idx, args, depth, src, Val::null())
    }

    pub(crate) fn call_frame_nowait(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val, f: &Frame) -> Result<Val, String> {
        let _caller = super::refcount::ActiveFrame::enter(f);
        self.call_as_waitfor(idx, args, depth, src, f.usr, Some(false))
    }

    /// A proc call made from inside `f`. DM's `usr` is the user who started the
    /// current call chain and stays set through nested calls.
    pub(crate) fn call_frame(
        &self,
        idx: usize,
        args: Vec<Val>,
        depth: usize,
        src: Val,
        f: &Frame,
    ) -> Result<Val, String> {
        let _caller = super::refcount::ActiveFrame::enter(f);
        self.call_as(idx, args, depth, src, f.usr)
    }

    pub(crate) fn call_as(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val, usr: Val) -> Result<Val, String> {
        self.call_as_waitfor(idx, args, depth, src, usr, None)
    }

    fn call_as_waitfor(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val, usr: Val, wait_override: Option<bool>) -> Result<Val, String> {
        self.call_as_program(idx, args, depth, src, usr, wait_override, None)
    }

    pub(crate) fn call_as_program(&self, idx: usize, args: Vec<Val>, depth: usize, src: Val, usr: Val, wait_override: Option<bool>, program: Option<&[u32]>) -> Result<Val, String> {
        if depth > DD_RECURSION_LIMIT {
            // dd.exe's safety check, which `world.loop_checks = 0` turns off. Past that
            // rustyond still stops at its own (stack-bound) limit.
            if self.loop_checks_on() {
                return Err("Maximum recursion level reached (perhaps there is an infinite loop)\n\
                    To avoid this safety check, set world.loop_checks=0.".into());
            }
            if depth > HARD_RECURSION_LIMIT {
                return Err(format!("[rustyond] call depth limit {HARD_RECURSION_LIMIT} reached"));
            }
        }
        // A Byondapi proc call (runtime/byondapi.rs) is waitfor=0.
        let api_call = super::byondapi::take_nowait();
        let waitfor = wait_override.unwrap_or(!api_call && self.procs.get(idx).is_none_or(|proc| proc.waitfor));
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
        if self.boot_audit.is_some()
            && let Some(pp) = self.proc_paths.get(idx)
        {
            self.audit_call(pp, src, &args);
            self.audit_subsystem_init(idx, src, &args, None);
        }
        let prev_proc = self.cur_proc.get();
        self.cur_proc.set(idx);
        let _crash_proc = crate::crash_record::ProcScope::enter(idx);
        let p = self.procs.get(idx).ok_or_else(|| format!("bad proc {idx}"))?;
        if !self.genesis_seen.get()
            && let Some(path) = self.proc_paths.get(idx)
            && (path == "/world/proc/Genesis" || path == "/world/Genesis")
        {
            self.genesis_seen.set(true);
        }
        let code = program.unwrap_or(self.lists.get(p.code).ok_or_else(|| format!("bad code list {}", p.code))?);
        let nlocals = self.lists.get(p.locals).map(|v| v.len()).unwrap_or(0);
        let nargs = self.lists.get(p.args).map_or(0, |v| v.len() / 4);
        let mut argv = args;
        argv.resize(argv.len().max(nargs), Val::null());
        let locals = if nlocals == 0 {
            Vec::new()
        } else {
            let mut v = self.take_val_vec();
            v.resize(nlocals, Val::null());
            v
        };
        let mut f = Frame {
            env: self.frame_env(),
            code_snapshot: std::cell::RefCell::new(None),
            profile_wall: Cell::new(None),
            profile_fresh: Cell::new(true),
            detached_spawn: false,
            error_reported: false,
            proc_index: idx,
            proc_ref: std::cell::RefCell::new(None),
            has_proc_ref: Cell::new(false),
            args: argv,
            args_list: Cell::new(None),
            locals,
            src,
            usr,
            dot: Val::null(),
            cache: Cell::new(Val::null()),
            cache_key: Cell::new(Val::null()),
            flag: false,
            iters: Vec::new(),
            saved_iters: Vec::new(),
            tries: Vec::new(),
            dbg_file: super::errors::NO_FILE,
            dbg_line: 0,
            loop_slice: LoopSlice::new(
                p.is_background(),
                self.world.ticker.loop_budget,
            ),
        };
        self.call_stack.borrow_mut().push(idx);
        let saved_dbg = self.push_trace_frame(idx, &f);
        if self.boot_progress.is_some() {
            let init_sub = *self
                .init_subsystem_proc
                .get_or_init(|| self.proc_index.get("/datum/controller/master/proc/init_subsystem").copied());
            if init_sub == Some(idx) {
                self.boot_progress("subsystem_init", true, None);
            }
            self.report_boot_ship(idx, &f, None);
        }
        if self.boot_audit.is_some() {
            self.audit_reagent_lookup(idx, &f);
        }
        // Zero transitions produced by this frame are tagged with it, so a
        // nested safe point cannot reclaim a value still on this frame's
        // operand stack. Nested calls install their own frame and restore ours.
        let _current_frame = super::refcount::CurrentFrame::enter(&f);
        let zero_seq_at_entry = self.world.ref_counts.borrow().candidate_seq();
        let mut stack = self.take_val_vec();
        let out = self.exec(code, &mut f, depth, &mut stack, 0);
        let returned = match &out {
            Ok(Outcome::Done(value)) => *value,
            Ok(Outcome::Yielded) | Err(_) => f.dot,
        };
        self.call_stack.borrow_mut().pop();
        self.pop_trace_frame(saved_dbg);
        self.cur_proc.set(prev_proc);
        // The frame is about to go away. A suspended copy, if any, is still a
        // native root, so these candidates are deferred until that copy ends.
        // Single-borrow release skips `returned`, `f.src`, held/pinned containers,
        // and non-collapsible objects; frames with no pending zero transitions
        // skip the root scan entirely.
        if self.release_frame_roots_on_exit(&f, returned, zero_seq_at_entry) {
            self.settle_zero_queue_on_exit(&f, returned);
        }
        let result = match out {
            Ok(Outcome::Done(v)) => {
                if self.boot_progress.is_some() {
                    self.report_boot_ship(idx, &f, Some(v));
                }
                if self.boot_audit.is_some() {
                    if !f.detached_spawn {
                        self.audit_subsystem_init(idx, f.src, &f.args, Some(true));
                    }
                    self.audit_initializer_outcome(idx, "returned");
                }
                // `Master.Initialize()` may be spawned with `set waitfor = 0`: the
                // frame is detached from its caller, but its own completion still
                // means the MC is ready. Completion tracking is independent of
                // whether the caller waits for this proc.
                self.record_completion(idx);
                // The first return after a Byondapi await also ends the caller.
                if super::byondapi::take_extra_return() {
                    self.recycle_val_vec(stack);
                    self.recycle_val_vec(f.locals);
                    self.recycle_val_vec(f.args);
                    return Err(super::byondapi::EXTRA_RETURN_MARK.into());
                }
                Ok(v)
            }
            Ok(Outcome::Yielded) => {
                // A non-waiting proc runs inline until its first yield. Its
                // continuation is already queued, and its caller receives dot.
                self.suspended.set(waitfor);
                Ok(if waitfor { Val::null() } else { f.dot })
            }
            // This proc's callee was that first return: it ends here with its `.`.
            Err(e) if super::byondapi::is_extra_return(&e) => Ok(f.dot),
            // A caller up the chain has an open `try`: unwind to it unreported.
            Err(e) if self.open_tries.get() > 0 => Err(e),
            Err(e) => {
                if !f.error_reported { self.report_frame_error(idx, &f, &e); }
                if self.serve || depth != 0 {
                    Ok(f.dot)
                } else {
                    Err(e)
                }
            }
        };
        self.recycle_val_vec(stack);
        self.recycle_val_vec(f.locals);
        self.recycle_val_vec(f.args);
        result
    }

}

#[cfg(test)]
mod method_index_tests {
    use super::*;

    #[test]
    fn index_matches_exact_path_lookup_and_namespace_precedence() {
        let procs: HashMap<String, usize> = [
            ("/base/ping", 9), ("/base/proc/ping", 2),
            ("/base/verb/ping", 7), ("/base/proc/other", 4),
            ("/proc/global", 5), ("/base/proc/proc/deep", 11),
            ("/base/child/proc/ping", 1),
            ("/base/proc/operator/", 12), ("/base/proc/operator/=", 13),
            ("/operator/New", 14),
        ].into_iter().map(|(path, id)| (path.to_owned(), id)).collect();
        let index = index_class_methods(&procs);
        for class in ["", "/base", "/base/proc", "/base/verb", "/base/child", "/operator", "/absent"] {
            for name in ["ping", "other", "deep", "global", "absent", "operator/", "operator/=", "New"] {
                let expected = [format!("{class}/proc/{name}"),
                    format!("{class}/verb/{name}"), format!("{class}/{name}")]
                    .iter().filter_map(|path| procs.get(path).copied()).max();
                assert_eq!(index.get(class).and_then(|names| names.get(name)).copied(),
                    expected, "{class}/{name}");
            }
        }
    }
}
