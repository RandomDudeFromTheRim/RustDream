//! Runtime value, frame, object, and VM state types.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use crate::bytecode::*;

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Val {
    pub(crate) tag: u8,
    pub(crate) data: u32,
}

/// Insertion-ordered associative list contents: (key, value) pairs.
pub(crate) type Assoc = Vec<((u8, u32), Val)>;

pub(crate) fn assoc_find(a: &Assoc, key: (u8, u32)) -> Option<&Val> {
    a.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

pub(crate) fn assoc_setv(a: &mut Assoc, key: (u8, u32), val: Val) {
    if let Some(slot) = a.iter_mut().find(|(k, _)| *k == key) {
        slot.1 = val;
    } else {
        a.push((key, val));
    }
}

impl Val {
    pub(crate) fn null() -> Self {
        Val { tag: 0, data: 0 }
    }
    pub(crate) fn num(v: f32) -> Self {
        Val { tag: 0x2A, data: v.to_bits() }
    }
    pub(crate) fn as_f32(&self) -> f32 {
        if self.tag == 0x2A {
            f32::from_bits(self.data)
        } else {
            0.0
        }
    }
    pub(crate) fn truthy(&self) -> bool {
        match self.tag {
            0x00 => false,
            0x2A => {
                let v = self.as_f32();
                !(v == 0.0) // NaN is true
            }
            _ => true,
        }
    }
}

pub(crate) enum Var {
    Arg(usize),
    Local(usize),
    Src,
    Usr,
    Dot,
    Cache,
    CacheKey,
    CacheIndex,
    World,
    Null,
    Field(u32),
    StaticProc(u32),
    DynamicProc(u32),
    Initial(Box<Var>),
    Global(usize),
    SetCache(Box<Var>, Box<Var>),
    Other,
}

#[derive(Clone)]
pub(crate) struct IterState {
    pub(crate) items: Vec<Val>,
    pub(crate) index: usize,
    pub(crate) kind: u32,
}

#[derive(Clone)]
pub(crate) struct Frame {
    pub(crate) args: Vec<Val>,
    pub(crate) locals: Vec<Val>,
    pub(crate) src: Val,
    pub(crate) usr: Val,
    pub(crate) dot: Val,
    pub(crate) cache: Cell<Val>,
    pub(crate) cache_key: Cell<Val>,
    pub(crate) flag: bool,
    pub(crate) globals: Rc<RefCell<Vec<Val>>>,
    pub(crate) objects: Rc<RefCell<Vec<ObjSlot>>>,
    pub(crate) dmlists: Rc<RefCell<Vec<Vec<Val>>>>,
    pub(crate) assoc: Rc<RefCell<Vec<Assoc>>>,
    pub(crate) class_defaults: Rc<Vec<Vec<(u32, Val)>>>,
    pub(crate) iters: Vec<IterState>,
    pub(crate) saved_iters: Vec<IterState>,
    /// Interned string id of `len`, the only built-in var a list carries.
    pub(crate) len_id: u32,
    pub(crate) parents: Rc<Vec<u32>>,
    pub(crate) class_tags: Rc<Vec<u8>>,
    pub(crate) parent_type_id: u32,
    pub(crate) grid_turfs: Rc<Vec<u32>>,
    pub(crate) turf_pos: Rc<std::collections::HashMap<u32, (i32, i32, i32)>>,
    pub(crate) world_dims: (i32, i32, i32),
    pub(crate) x_id: u32,
    pub(crate) y_id: u32,
    pub(crate) z_id: u32,
    pub(crate) loc_id_spatial: u32,
}

pub(crate) fn decode_var(words: &[u32], i: &mut usize) -> Var {
    let w = *words.get(*i).unwrap_or(&0);
    if !is_access_modifier(w) {
        *i += 1;
        return Var::Field(w & !0x1000_0000);
    }
    *i += 1;
    match w {
        AM_ARG => {
            let n = *words.get(*i).unwrap_or(&0) as usize;
            *i += 1;
            Var::Arg(n)
        }
        AM_LOCAL => {
            let n = *words.get(*i).unwrap_or(&0) as usize;
            *i += 1;
            Var::Local(n)
        }
        AM_GLOBAL => {
            let id = *words.get(*i).unwrap_or(&0) as usize;
            *i += 1;
            Var::Global(id)
        }
        AM_SRC => Var::Src,
        AM_USR => Var::Usr,
        AM_DOT => Var::Dot,
        AM_CACHE => Var::Cache,
        AM_CACHE_KEY => Var::CacheKey,
        AM_CACHE_INDEX => Var::CacheIndex,
        AM_WORLD => Var::World,
        AM_NULL => Var::Null,
        AM_SET_CACHE => {
            let a = decode_var(words, i);
            let b = decode_var(words, i);
            Var::SetCache(Box::new(a), Box::new(b))
        }
        AM_INITIAL => {
            let inner = decode_var(words, i);
            Var::Initial(Box::new(inner))
        }
        AM_IS_SAVED | AM_PTR_REF | AM_PTR_DEREF => {
            let _inner = decode_var(words, i);
            Var::Other
        }
        AM_STATIC_PROC | AM_STATIC_VERB => {
            let id = *words.get(*i).unwrap_or(&0);
            *i += 1;
            Var::StaticProc(id)
        }
        AM_DYNAMIC_PROC | AM_DYNAMIC_VERB => {
            let id = *words.get(*i).unwrap_or(&0);
            *i += 1;
            Var::DynamicProc(id)
        }
        _ => Var::Other,
    }
}

pub(crate) fn field_target(f: &Frame) -> Option<usize> {
    if f.cache.get().tag == 0x29 {
        Some(f.cache.get().data as usize)
    } else if f.src.tag == 0x29 {
        Some(f.src.data as usize)
    } else {
        None
    }
}


/// Follows an atom's `loc` chain up to its containing turf. Returns the turf object id.
pub(crate) fn atom_turf(f: &Frame, id: u32) -> Option<u32> {
    let mut cur = id;
    for _ in 0..24 {
        let (tag, loc) = {
            let objs = f.objects.borrow();
            let slot = objs.get(cur as usize)?;
            (
                f.class_tags
                    .get(slot.class_id as usize)
                    .copied()
                    .unwrap_or(0x20),
                slot.fields.get(&f.loc_id_spatial).copied(),
            )
        };
        if tag == 0x0A {
            return Some(cur);
        }
        match loc {
            Some(v) if v.tag == 0x29 => cur = v.data,
            _ => return None,
        }
    }
    None
}

/// World coordinates of an atom (turf's own coords, or its containing turf's).
pub(crate) fn atom_coords(f: &Frame, id: u32) -> Option<(i32, i32, i32)> {
    let t = atom_turf(f, id)?;
    f.turf_pos.get(&t).copied()
}

/// Coordinate delta for a BYOND direction bitfield.
pub(crate) fn dir_delta(dir: i32) -> (i32, i32, i32) {
    let dx = if dir & 4 != 0 {
        1
    } else if dir & 8 != 0 {
        -1
    } else {
        0
    };
    let dy = if dir & 1 != 0 {
        1
    } else if dir & 2 != 0 {
        -1
    } else {
        0
    };
    let dz = if dir & 16 != 0 {
        1
    } else if dir & 32 != 0 {
        -1
    } else {
        0
    };
    (dx, dy, dz)
}

/// BYOND direction bits from a coordinate delta (horizontal only).
pub(crate) fn delta_dir(dx: i32, dy: i32) -> f32 {
    let mut d = 0i32;
    if dx > 0 {
        d |= 4;
    }
    if dx < 0 {
        d |= 8;
    }
    if dy > 0 {
        d |= 1;
    }
    if dy < 0 {
        d |= 2;
    }
    d as f32
}

pub(crate) fn get_var(f: &Frame, v: &Var) -> Val {
    match v {
        Var::Arg(n) => f.args.get(*n).copied().unwrap_or(Val::null()),
        Var::Local(n) => f.locals.get(*n).copied().unwrap_or(Val::null()),
        Var::Src => f.src,
        Var::Usr => f.usr,
        Var::Dot => f.dot,
        Var::Cache => f.cache.get(),
        Var::CacheKey => f.cache_key.get(),
        Var::CacheIndex => {
            let lst = f.cache.get();
            let key = f.cache_key.get();
            if lst.tag == 0x28 {
                if key.tag == 0x2a {
                    let idx = key.as_f32() as i64;
                    if idx >= 1 {
                        return f
                            .dmlists
                            .borrow()
                            .get(lst.data as usize)
                            .and_then(|l| l.get((idx - 1) as usize))
                            .copied()
                            .unwrap_or(Val::null());
                    }
                }
                if let Some(a) = f.assoc.borrow().get(lst.data as usize) {
                    for (k, val) in a {
                        if k.0 == key.tag && k.1 == key.data {
                            return *val;
                        }
                    }
                }
            }
            Val::null()
        }
        Var::StaticProc(_) | Var::DynamicProc(_) => Val::null(),
        Var::Initial(inner) => {
            if let Var::Field(id) = &**inner {
                let subject = f.cache.get();
                let class_id = if subject.tag == 0x29 {
                    let objs = f.objects.borrow();
                    objs.get(subject.data as usize).map(|o| o.class_id as usize)
                } else if matches!(subject.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
                    Some(subject.data as usize)
                } else {
                    None
                };
                if let Some(cid) = class_id {
                    if let Some(defs) = f.class_defaults.get(cid) {
                        for (k, v) in defs {
                            if k == id {
                                return *v;
                            }
                        }
                    }
                }
            }
            Val::null()
        }
        Var::World => Val::null(),
        Var::Null => Val::null(),
        Var::Field(id) => {
            // `.len` is the built-in length var of a list (real BYOND: 516 accepts
            // `L.len` reads and `L.len = n` resizes the list).
            if *id == f.parent_type_id {
                let cache = f.cache.get();
                let cid = if cache.tag == 0x29 {
                    f.objects
                        .borrow()
                        .get(cache.data as usize)
                        .map(|o| o.class_id as usize)
                } else if matches!(cache.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20) {
                    Some(cache.data as usize)
                } else {
                    None
                };
                if let Some(cid) = cid {
                    let par = *f.parents.get(cid).unwrap_or(&0xFFFF);
                    if par != 0xFFFF && par != 0 {
                        let tag = *f.class_tags.get(par as usize).unwrap_or(&0x20);
                        return Val {
                            tag,
                            data: par,
                        };
                    }
                }
                return Val::null();
            }
            if *id == f.x_id || *id == f.y_id || *id == f.z_id {
                let cache = f.cache.get();
                let is_atom = cache.tag == 0x29 && {
                    let objs = f.objects.borrow();
                    objs.get(cache.data as usize)
                        .map(|o| {
                            matches!(
                                *f.class_tags.get(o.class_id as usize).unwrap_or(&0x20),
                                0x08 | 0x09 | 0x0A | 0x0B
                            )
                        })
                        .unwrap_or(false)
                };
                if is_atom {
                    if let Some((x, y, z)) = atom_coords(f, cache.data) {
                        return Val::num(if *id == f.x_id {
                            x as f32
                        } else if *id == f.y_id {
                            y as f32
                        } else {
                            z as f32
                        });
                    }
                    return Val::num(0.0);
                }
            }
            if *id == f.len_id {
                let subject = if f.cache.get().tag == 0x28 {
                    Some(f.cache.get())
                } else if f.src.tag == 0x28 {
                    Some(f.src)
                } else {
                    None
                };
                if let Some(lst) = subject {
                    let n = f
                        .dmlists
                        .borrow()
                        .get(lst.data as usize)
                        .map(|l| l.len())
                        .unwrap_or(0);
                    return Val::num(n as f32);
                }
            }
            if let Some(o) = field_target(f) {
                let objs = f.objects.borrow();
                if let Some(slot) = objs.get(o) {
                    if let Some(v) = slot.fields.get(id) {
                        return *v;
                    }
                }
            }
            Val::null()
        }
        Var::Global(n) => f.globals.borrow().get(*n).copied().unwrap_or(Val::null()),
        Var::SetCache(lhs, rhs) => {
            let target = get_var(f, lhs);
            f.cache.set(target);
            get_var(f, rhs)
        }
        Var::Other => Val::null(),
    }
}

pub(crate) fn set_var(f: &mut Frame, v: Var, val: Val) {
    match v {
        Var::SetCache(lhs, rhs) => {
            let target = get_var(f, &lhs);
            f.cache.set(target);
            set_var(f, *rhs, val);
        }
        Var::Arg(n) => {
            if n < f.args.len() {
                f.args[n] = val;
            }
        }
        Var::Local(n) => {
            if n < f.locals.len() {
                f.locals[n] = val;
            }
        }
        Var::Dot => f.dot = val,
        Var::Src => f.src = val,
        Var::Usr => f.usr = val,
        Var::Cache => f.cache.set(val),
        Var::CacheKey => f.cache_key.set(val),
        Var::CacheIndex => {
            let lst = f.cache.get();
            let key = f.cache_key.get();
            if lst.tag != 0x28 {
                return;
            }
            if key.tag == 0x2a {
                let idx = key.as_f32() as i64;
                if idx >= 1 {
                    let mut ls = f.dmlists.borrow_mut();
                    if let Some(l) = ls.get_mut(lst.data as usize) {
                        let i = (idx - 1) as usize;
                        if i >= l.len() {
                            l.resize(i + 1, Val::null());
                        }
                        l[i] = val;
                    }
                    return;
                }
            }
            let mut as_ = f.assoc.borrow_mut();
            while as_.len() <= lst.data as usize {
                as_.push(Vec::new());
            }
            let entry = &mut as_[lst.data as usize];
            if let Some(slot) = entry.iter_mut().find(|(k, _)| k.0 == key.tag && k.1 == key.data) {
                slot.1 = val;
            } else {
                entry.push(((key.tag, key.data), val));
            }
        }
        Var::Field(id) => {
            if id == f.len_id && f.cache.get().tag == 0x28 {
                let lid = f.cache.get().data as usize;
                let mut ls = f.dmlists.borrow_mut();
                if let Some(list) = ls.get_mut(lid) {
                    let n = val.as_f32().max(0.0) as usize;
                    list.resize(n, Val::null());
                }
                return;
            }
            if let Some(o) = field_target(f) {
                let mut objs = f.objects.borrow_mut();
                if let Some(slot) = objs.get_mut(o) {
                    slot.fields.insert(id, val);
                }
            }
        }
        Var::Global(n) => {
            let mut g = f.globals.borrow_mut();
            if n < g.len() {
                g[n] = val;
            }
        }
        _ => {}
    }
}

pub(crate) fn decode_value_val(words: &[u32], i: &mut usize) -> Val {
    let tag_word = *words.get(*i).unwrap_or(&0);
    let data_word = *words.get(*i + 1).unwrap_or(&0);
    *i += 2;
    let tag = (tag_word & 0xFF) as u8;
    let data = ((tag_word & 0xFF00) << 8) | data_word;
    if tag == 0x2A {
        let lower = *words.get(*i).unwrap_or(&0);
        *i += 1;
        Val { tag: 0x2A, data: (data << 16) | lower }
    } else {
        Val { tag, data }
    }
}

#[derive(Clone, Default)]
pub(crate) struct ObjSlot {
    pub(crate) class_id: u32,
    pub(crate) fields: HashMap<u32, Val>,
}

pub(crate) struct ProcInfo {
    pub(crate) code: usize,
    pub(crate) locals: usize,
    pub(crate) args: usize,
    pub(crate) waitfor: bool,
}

/// Post-call behaviour of a suspended frame when the callee's value is delivered.
/// Sleep suspends the *whole* call chain; each enclosing frame stores the continuation
/// of the call site (pc after the call, stack before the result push) plus the action
/// that the call site would have performed with the callee's value.
#[derive(Clone, Copy)]
pub(crate) enum ResumeAction {
    /// Continue without consuming a value (statement-position call, spawn, ...).
    None,
    /// Push the callee's return value.
    Push,
    /// Discard the callee's return value.
    Discard,
    /// Store truthiness in `f.flag` and push the value (`..()` in a condition, 0x2c).
    PushSetFlag,
    /// Push a fixed value instead of the callee's (`new()` ignores `New`'s result).
    PushConst(Val),
}

/// One suspended frame of a call chain. `frames[0]` is the innermost (deepest) frame.
#[derive(Clone)]
pub(crate) struct Cont {
    pub(crate) words: Vec<u32>,
    pub(crate) pc: usize,
    pub(crate) stack: Vec<Val>,
    pub(crate) f: Frame,
    pub(crate) proc: usize,
    pub(crate) action: ResumeAction,
}

#[derive(Clone)]
pub(crate) struct TaskState {
    pub(crate) frames: Vec<Cont>,
    pub(crate) wake: u64,
    pub(crate) call: Option<(usize, Vec<Val>, Val)>,
}

pub(crate) enum Outcome {
    Done(Val),
    Yielded,
}

pub(crate) struct Vm<'a> {
    pub(crate) lists: &'a [Vec<u32>],
    pub(crate) procs: &'a [ProcInfo],
    /// Interned string id of `len` (built-in list length var).
    pub(crate) len_id: u32,
    pub(crate) globals: Rc<RefCell<Vec<Val>>>,
    pub(crate) objects: Rc<RefCell<Vec<ObjSlot>>>,
    pub(crate) dmlists: Rc<RefCell<Vec<Vec<Val>>>>,
    pub(crate) assoc: Rc<RefCell<Vec<Assoc>>>,
    pub(crate) strings: &'a [String],
    pub(crate) string_raw: &'a [Vec<u8>],
    pub(crate) class_paths: &'a [String],
    pub(crate) class_parents: &'a [u32],
    pub(crate) proc_class: &'a [u32],
    pub(crate) proc_suffix: &'a [String],
    pub(crate) proc_index: &'a HashMap<String, usize>,
    pub(crate) proc_paths: &'a [String],
    pub(crate) class_defaults: Rc<Vec<Vec<(u32, Val)>>>,
    pub(crate) pending: RefCell<Vec<TaskState>>,
    pub(crate) now: Cell<u64>,
    pub(crate) rng: Cell<u64>,
    pub(crate) dyn_strings: RefCell<Vec<String>>,
    pub(crate) intern: RefCell<HashMap<String, u32>>,
    pub(crate) base_dir: String,
    pub(crate) cur_proc: Cell<usize>,
    pub(crate) call_stack: RefCell<Vec<usize>>,
    pub(crate) lenient: bool,
    pub(crate) serve: bool,
    pub(crate) gv_newop_seen: Cell<u32>,
    pub(crate) resume_slot: Cell<bool>,
    /// Set when a synchronous callee suspended (sleep); the enclosing exec frame must
    /// store its continuation and unwind instead of continuing with a null result.
    pub(crate) suspended: Cell<bool>,
    pub(crate) sleep_seen: Cell<u32>,
    pub(crate) t2t_seen: Cell<u32>,
    pub(crate) master_new_seen: Cell<u32>,
    pub(crate) gv_new_seen: Cell<u32>,
    pub(crate) crash_seen: Cell<u32>,
    pub(crate) copy_seen: Cell<u32>,
    pub(crate) tag3e_seen: Cell<u32>,
    pub(crate) master_init: Cell<u32>,
    pub(crate) sub_any: Cell<u32>,
    pub(crate) sub_init: Cell<u32>,
    pub(crate) sub_fire: Cell<u32>,
    pub(crate) proc_calls: Cell<u32>,
    pub(crate) type_field: u32,
    pub(crate) class_inits: Vec<u32>,
    pub(crate) parents_rc: Rc<Vec<u32>>,
    pub(crate) class_tags_rc: Rc<Vec<u8>>,
    pub(crate) parent_type_id: u32,
    pub(crate) grid_turfs: Rc<Vec<u32>>,
    pub(crate) turf_pos: Rc<std::collections::HashMap<u32, (i32, i32, i32)>>,
    pub(crate) world_dims: (i32, i32, i32),
    pub(crate) x_id: u32,
    pub(crate) y_id: u32,
    pub(crate) z_id: u32,
    pub(crate) loc_id_spatial: u32,
    pub(crate) created_cfg: Cell<u32>,
    pub(crate) typekey_sets: Cell<u32>,
    pub(crate) err_log: RefCell<Vec<String>>,
    pub(crate) missing: RefCell<std::collections::HashSet<u32>>,
}

pub(crate) fn class_type_tag(path: &str) -> u8 {
    if path.starts_with("/mob") {
        0x08
    } else if path.starts_with("/obj") {
        0x09
    } else if path.starts_with("/turf") {
        0x0A
    } else if path.starts_with("/area") {
        0x0B
    } else {
        0x20
    }
}

pub(crate) fn val_eq(a: &Val, b: &Val) -> bool {
    if a.tag == 0x00 || b.tag == 0x00 {
        return a.tag == 0x00 && b.tag == 0x00;
    }
    if a.tag == 0x2A && b.tag == 0x2A {
        return a.as_f32() == b.as_f32();
    }
    a.tag == b.tag && a.data == b.data
}

pub(crate) fn dm_format(pat: &[u8], args: &[Val], strings: &[String]) -> String {
    let mut out = String::new();
    let mut ai = 0usize;
    let mut i = 0usize;
    while i < pat.len() {
        let b = pat[i];
        if b == 0xFF {
            i += 1;
            if i >= pat.len() {
                break;
            }
            let code = pat[i];
            i += 1;
            match code {
                1..=4 => {
                    if let Some(v) = args.get(ai) {
                        ai += 1;
                        out.push_str(&format_val(v, strings));
                    }
                }
                5 => out.push_str("\t"),
                _ => {}
            }
            continue;
        }
        if b < 32 && b != 9 && b != 10 && b != 13 {
            i += 1;
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

pub(crate) fn dm_format_str(pat: &[u8], args: &[String]) -> String {
    let mut out = String::new();
    let mut ai = 0usize;
    let mut i = 0usize;
    while i < pat.len() {
        let b = pat[i];
        if b == 0xFF {
            i += 1;
            if i >= pat.len() {
                break;
            }
            let code = pat[i];
            i += 1;
            match code {
                1..=4 => {
                    if let Some(v) = args.get(ai) {
                        ai += 1;
                        out.push_str(v);
                    }
                }
                5 => out.push_str("\t"),
                _ => {}
            }
            continue;
        }
        if b < 32 && b != 9 && b != 10 && b != 13 {
            i += 1;
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

pub(crate) fn format_val(v: &Val, strings: &[String]) -> String {
    match v.tag {
        0x00 => String::new(),
        0x2A => {
            let f = v.as_f32();
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", f as i64)
            } else {
                format!("{}", f)
            }
        }
        0x06 => strings
            .get(v.data as usize)
            .cloned()
            .unwrap_or_else(|| format!("str#{}", v.data)),
        _ => format!("type{}", v.tag),
    }
}

impl Frame {
    pub(crate) fn push_list(&self, items: Vec<Val>) -> u32 {
        let id = {
            let mut ls = self.dmlists.borrow_mut();
            ls.push(items);
            (ls.len() - 1) as u32
        };
        let mut a = self.assoc.borrow_mut();
        if a.len() <= id as usize {
            a.resize(id as usize + 1, Vec::new());
        }
        id
    }
}

