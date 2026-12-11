//! Chaplain compiles scalar procedures whose effects can be handed back to the VM.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::Write;
use std::path::Path;
use std::ptr::{self, NonNull};

use super::predecode::Slot;
use super::state::{Frame, Outcome, Val, Vm, decode_value_val};

const MAX_WORDS: usize = 256;
const ARG_COUNT: usize = 16;
const LOCAL_COUNT: usize = 32;
const STACK_COUNT: usize = 32;
const LOCALS: usize = ARG_COUNT;
const STACK: usize = LOCALS + LOCAL_COUNT;
const RESULT: usize = STACK + STACK_COUNT;
const LIMIT: usize = RESULT + 1;
const CONSTANTS: usize = LIMIT + 1;
const VALUE_COUNT: usize = CONSTANTS + MAX_WORDS;

const LOOP_LEFT: usize = 0;
const FUEL: usize = 1;
const FLAG: usize = 2;
const FILE: usize = 3;
const LINE: usize = 4;
const WRITTEN: usize = 5;
const CONTROL_COUNT: usize = 6;
const RETURN_VALUE: u32 = u32::MAX;
const RETURN_DOT: u32 = RETURN_VALUE - 1;
const MAX_JUMPS: u32 = 4096;
const CALL_WARMUP: u8 = 32;
const BACKEDGE_WARMUP: u16 = 256;
const MAX_COMPILE_ATTEMPTS: u8 = 64;

type Compile = unsafe extern "C" fn(
    *const c_char,
    *const c_void,
    *mut *mut c_void,
    *mut c_char,
    usize,
) -> *mut c_void;
type Free = unsafe extern "C" fn(*mut c_void);
#[cfg(target_arch = "x86_64")]
type Entry = unsafe extern "sysv64" fn(*mut f32, *mut u32) -> u32;
#[cfg(not(target_arch = "x86_64"))]
type Entry = unsafe extern "C" fn(*mut f32, *mut u32) -> u32;

struct Backend {
    compile: Compile,
    free: Free,
}

impl Backend {
    fn open(path: &Path) -> Result<Self, String> {
        let [version, compile, free] = super::native::load_exact_symbols(
            path,
            [
                c"chaplain_holyc_abi_version",
                c"chaplain_holyc_compile",
                c"chaplain_holyc_free",
            ],
        )?;
        // SAFETY: this is an explicit host configuration pointing at the Chaplain library.
        let version: unsafe extern "C" fn() -> u32 = unsafe { std::mem::transmute(version) };
        if unsafe { version() } != 1 {
            return Err("unsupported Chaplain compiler ABI".into());
        }
        Ok(Self {
            compile: unsafe { std::mem::transmute::<*mut c_void, Compile>(compile) },
            free: unsafe { std::mem::transmute::<*mut c_void, Free>(free) },
        })
    }

    fn compile(&self, program: Program) -> Result<Compiled, String> {
        let mut entry = ptr::null_mut();
        let mut message = [0; 512];
        // SAFETY: the C interface receives a generated C string and writable outputs.
        let module = unsafe {
            (self.compile)(
                program.source.as_ptr(),
                ptr::null(),
                &mut entry,
                message.as_mut_ptr(),
                message.len(),
            )
        };
        let Some(module) = NonNull::new(module) else {
            // SAFETY: the compiler writes a nul-terminated diagnostic into this buffer.
            return Err(unsafe { CStr::from_ptr(message.as_ptr()) }
                .to_string_lossy()
                .into_owned());
        };
        if entry.is_null() {
            // SAFETY: this handle was produced by the compiler and has no Rust owner yet.
            unsafe { (self.free)(module.as_ptr()) };
            return Err("the Chaplain compiler returned a module without an entry point".into());
        }
        // SAFETY: Program creates the sole exported entry with the known function signature.
        let entry = unsafe { std::mem::transmute::<*mut c_void, Entry>(entry) };
        Ok(Compiled {
            entry,
            module,
            free: self.free,
            program,
        })
    }
}

struct Compiled {
    entry: Entry,
    module: NonNull<c_void>,
    free: Free,
    program: Program,
}

impl Drop for Compiled {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of the handle, after the last native call ends.
        unsafe { (self.free)(self.module.as_ptr()) };
    }
}

#[derive(Default)]
struct Stats {
    compiled: Cell<u64>,
    rejected: Cell<u64>,
    entered: Cell<u64>,
    guards: Cell<u64>,
    exits: Cell<u64>,
    call_promotions: Cell<u64>,
    loop_promotions: Cell<u64>,
}

#[derive(Clone, Copy, Default)]
struct Heat {
    calls: u8,
    backedges: u16,
}

impl Heat {
    fn call(&mut self) {
        self.calls = self.calls.saturating_add(1).min(CALL_WARMUP);
    }

    fn record_backedges(&mut self, count: u16) {
        self.backedges = self.backedges.saturating_add(count).min(BACKEDGE_WARMUP);
    }

    fn hot(self) -> bool {
        self.calls >= CALL_WARMUP || self.backedges >= BACKEDGE_WARMUP
    }
}

#[derive(Default)]
struct Cache {
    heat: Vec<Heat>,
    code: HashMap<usize, Option<Compiled>>,
    compile_attempts: u8,
}

pub(super) struct LoopSamples<'a> {
    cache: &'a RefCell<Cache>,
    proc: usize,
    backedges: u16,
}

impl LoopSamples<'_> {
    pub(super) fn jump(&mut self, from: usize, to: usize) {
        if to <= from {
            self.backedges = self.backedges.saturating_add(1).min(BACKEDGE_WARMUP);
        }
    }
}

impl Drop for LoopSamples<'_> {
    fn drop(&mut self) {
        if self.backedges != 0 {
            self.cache.borrow_mut().heat[self.proc].record_backedges(self.backedges);
        }
    }
}

pub(crate) struct Chaplain {
    backend: Option<Backend>,
    cache: RefCell<Cache>,
    stats: Stats,
    log: bool,
}

impl Default for Chaplain {
    fn default() -> Self {
        let backend = std::env::var_os("RUSTYOND_CHAPLAIN").and_then(|path| {
            match Backend::open(Path::new(&path)) {
                Ok(backend) => Some(backend),
                Err(error) => {
                    eprintln!("[chaplain] {error}");
                    None
                }
            }
        });
        Self {
            backend,
            cache: RefCell::default(),
            stats: Stats::default(),
            log: std::env::var_os("RUSTYOND_CHAPLAIN_STATS").is_some(),
        }
    }
}

impl Drop for Chaplain {
    fn drop(&mut self) {
        if self.log && self.backend.is_some() {
            eprintln!(
                "[chaplain] compiled={} rejected={} entered={} guards={} exits={} call_promotions={} loop_promotions={}",
                self.stats.compiled.get(),
                self.stats.rejected.get(),
                self.stats.entered.get(),
                self.stats.guards.get(),
                self.stats.exits.get(),
                self.stats.call_promotions.get(),
                self.stats.loop_promotions.get()
            );
        }
    }
}

pub(super) enum NativeResult {
    Done(Outcome),
    Resume(usize),
}

impl Chaplain {
    pub(super) fn enabled(&self) -> bool {
        self.backend.is_some()
    }

    fn procedure(vm: &Vm<'_>, words: &[u32]) -> Option<usize> {
        let proc = vm.cur_proc.get();
        let original = vm.lists.get(vm.procs.get(proc)?.code)?;
        ptr::eq(original.as_slice(), words).then_some(proc)
    }

    pub(super) fn sample_loops(&self, vm: &Vm<'_>, words: &[u32]) -> Option<LoopSamples<'_>> {
        let proc = Self::procedure(vm, words)?;
        let cache = self.cache.borrow();
        let heat = cache.heat.get(proc)?;
        (!heat.hot() && !cache.code.contains_key(&proc)).then(|| LoopSamples {
            cache: &self.cache,
            proc,
            backedges: 0,
        })
    }

    pub(super) fn run(
        &self,
        vm: &Vm<'_>,
        words: &[u32],
        frame: &mut Frame,
        stack: &mut Vec<Val>,
    ) -> Option<NativeResult> {
        let backend = self.backend.as_ref()?;
        if !stack.is_empty() || frame.loop_slice.background || !frame.tries.is_empty() {
            return None;
        }
        let proc = Self::procedure(vm, words)?;
        let mut cache = self.cache.borrow_mut();
        if !cache.code.contains_key(&proc) {
            if cache.heat.is_empty() {
                cache.heat.resize(vm.procs.len(), Heat::default());
            }
            let heat = &mut cache.heat[proc];
            heat.call();
            if !heat.hot() {
                return None;
            }
            let promotions = if heat.backedges >= BACKEDGE_WARMUP {
                &self.stats.loop_promotions
            } else {
                &self.stats.call_promotions
            };
            promotions.set(promotions.get() + 1);
            let result = if cache.compile_attempts >= MAX_COMPILE_ATTEMPTS {
                None
            } else {
                Program::lower(words).and_then(|program| {
                    cache.compile_attempts += 1;
                    match backend.compile(program) {
                        Ok(compiled) => Some(compiled),
                        Err(error) => {
                            if self.log {
                                eprintln!("[chaplain] procedure {proc} compile failed: {error}");
                            }
                            None
                        }
                    }
                })
            };
            let counter = if result.is_some() {
                &self.stats.compiled
            } else {
                &self.stats.rejected
            };
            counter.set(counter.get() + 1);
            cache.code.insert(proc, result);
        }
        let compiled = cache.code.get(&proc)?.as_ref()?;

        let Some(mut values) = compiled.program.inputs(frame) else {
            self.stats.guards.set(self.stats.guards.get() + 1);
            return None;
        };
        let mut control: [u32; CONTROL_COUNT] = [
            frame.loop_slice.left,
            MAX_JUMPS,
            u32::from(frame.flag),
            frame.dbg_file,
            frame.dbg_line,
            0,
        ];
        self.stats.entered.set(self.stats.entered.get() + 1);
        // SAFETY: this program's validated indices fit these buffers and no callback can reenter Rust.
        let status = unsafe { (compiled.entry)(values.as_mut_ptr(), control.as_mut_ptr()) };
        let resume_depth = match status {
            RETURN_VALUE | RETURN_DOT => 0,
            pc => *compiled.program.depths.get(pc as usize)?.as_ref()?,
        };
        if control[WRITTEN] & !compiled.program.locals != 0 {
            return None;
        }

        frame.loop_slice.left = control[LOOP_LEFT];
        frame.flag = control[FLAG] != 0;
        vm.note_dbg_file(frame, control[FILE]);
        vm.note_dbg_line(frame, control[LINE]);
        for i in 0..LOCAL_COUNT {
            if control[WRITTEN] & (1 << i) != 0 {
                frame.locals[i] = Val::num(values[LOCALS + i]);
            }
        }
        match status {
            RETURN_VALUE => Some(NativeResult::Done(Outcome::Done(Val::num(values[RESULT])))),
            RETURN_DOT => Some(NativeResult::Done(Outcome::Done(frame.dot))),
            pc => {
                self.stats.exits.set(self.stats.exits.get() + 1);
                stack.extend(
                    values[STACK..STACK + resume_depth]
                        .iter()
                        .copied()
                        .map(Val::num),
                );
                Some(NativeResult::Resume(pc as usize))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Op {
    Argument(usize),
    Local(usize),
    Constant(f32),
    SetLocal {
        index: usize,
        keep: bool,
    },
    ModifyLocal {
        index: usize,
        symbol: &'static str,
    },
    AdjustLocal {
        index: usize,
        delta: f32,
        result: Option<bool>,
    },
    Binary(&'static str),
    Compare(&'static str),
    Negate,
    Not,
    SetFlag,
    InvertFlag,
    PushFlag,
    Drop(usize),
    Jump {
        to: usize,
        on: Option<bool>,
        checked: bool,
    },
    Debug {
        field: usize,
        value: u32,
    },
    ReturnValue,
    ReturnDot,
}

impl Op {
    fn decode(words: &[u32], pc: &mut usize) -> Option<Self> {
        let word = *words.get(*pc)?;
        *pc += 1;
        let operation = match word {
            0x00 => Self::ReturnDot,
            0x12 => Self::ReturnValue,
            0x0d => Self::SetFlag,
            0x0e => Self::Not,
            0x36 => Self::PushFlag,
            0x3d => Self::Negate,
            0x4f => Self::InvertFlag,
            0x51 => Self::Drop(1),
            0x37..=0x3c => {
                Self::Compare(["==", "!=", "<", ">", "<=", ">="][(word - 0x37) as usize])
            }
            0x3e..=0x41 => Self::Binary(["+", "-", "*", "/"][(word - 0x3e) as usize]),
            0x33..=0x35 => match (word, Slot::decode(words, pc)?) {
                (0x33, Slot::Arg(index)) if (index as usize) < ARG_COUNT => {
                    Self::Argument(index as usize)
                }
                (0x33, Slot::Local(index)) if (index as usize) < LOCAL_COUNT => {
                    Self::Local(index as usize)
                }
                (0x34 | 0x35, Slot::Local(index)) if (index as usize) < LOCAL_COUNT => {
                    Self::SetLocal {
                        index: index as usize,
                        keep: word == 0x35,
                    }
                }
                _ => return None,
            },
            0x45..=0x48 | 0x62..=0x67 => {
                let Slot::Local(index) = Slot::decode(words, pc)? else {
                    return None;
                };
                let index = index as usize;
                if index >= LOCAL_COUNT {
                    return None;
                }
                if word <= 0x48 {
                    Self::ModifyLocal {
                        index,
                        symbol: ["+", "-", "*", "/"][(word - 0x45) as usize],
                    }
                } else {
                    let delta = if matches!(word, 0x62 | 0x63 | 0x66) {
                        1.0
                    } else {
                        -1.0
                    };
                    let result = match word {
                        0x62 | 0x64 => Some(true),
                        0x63 | 0x65 => Some(false),
                        _ => None,
                    };
                    Self::AdjustLocal {
                        index,
                        delta,
                        result,
                    }
                }
            }
            0x60 => {
                let value = decode_value_val(words, pc);
                if value.tag != 0x2a || !value.as_f32().is_finite() {
                    return None;
                }
                return (*pc <= words.len()).then_some(Self::Constant(value.as_f32()));
            }
            0x0f..=0x11 | 0xf8..=0xfa => {
                let to = *words.get(*pc)? as usize;
                let on = match word {
                    0x0f | 0xf8 => None,
                    0x10 | 0xf9 => Some(true),
                    _ => Some(false),
                };
                *pc += 1;
                Self::Jump {
                    to,
                    on,
                    checked: word >= 0xf8,
                }
            }
            0x50 | 0x84 | 0x85 | 0xfb => {
                let value = *words.get(*pc)?;
                *pc += 1;
                match word {
                    0x50 => Self::Constant(value as i32 as f32),
                    0x84 => Self::Debug { field: FILE, value },
                    0x85 => Self::Debug { field: LINE, value },
                    _ => Self::Drop(value as usize),
                }
            }
            _ => return None,
        };
        Some(operation)
    }

    fn stack_effect(self) -> (usize, usize) {
        match self {
            Self::Argument(_) | Self::Local(_) | Self::Constant(_) | Self::PushFlag => (0, 1),
            Self::SetLocal { keep, .. } => (1, usize::from(keep)),
            Self::ModifyLocal { .. } => (1, 0),
            Self::AdjustLocal { result, .. } => (0, usize::from(result.is_some())),
            Self::Compare(_) | Self::Binary(_) => (2, 1),
            Self::Negate | Self::Not => (1, 1),
            Self::SetFlag | Self::ReturnValue => (1, 0),
            Self::Drop(count) => (count, 0),
            _ => (0, 0),
        }
    }

    fn successors(self, next: usize) -> [Option<usize>; 2] {
        match self {
            Self::ReturnDot | Self::ReturnValue => [None, None],
            Self::Jump { to, on, .. } => [Some(to), on.map(|_| next)],
            _ => [Some(next), None],
        }
    }
}

#[derive(Clone, Copy)]
struct Facts {
    depth: usize,
    written: u32,
}

struct Program {
    source: CString,
    constants: Vec<f32>,
    arguments: u32,
    locals: u32,
    depths: Vec<Option<usize>>,
}

impl Program {
    fn lower(words: &[u32]) -> Option<Self> {
        if words.is_empty() || words.len() > MAX_WORDS {
            return None;
        }
        let mut decoded = vec![None; words.len()];
        let mut pc = 0;
        while pc < words.len() {
            let start = pc;
            let op = Op::decode(words, &mut pc)?;
            decoded[start] = Some((op, pc));
        }
        let mut facts = vec![None; words.len()];
        facts[0] = Some(Facts {
            depth: 0,
            written: 0,
        });
        let mut pending = VecDeque::from([0]);
        let mut arguments = 0;
        let mut locals = 0;
        while let Some(pc) = pending.pop_front() {
            let Facts { depth, mut written } = facts[pc]?;
            let (op, next) = decoded[pc]?;
            let (pops, pushes) = op.stack_effect();
            let depth = depth.checked_sub(pops)? + pushes;
            if depth > STACK_COUNT {
                return None;
            }
            match op {
                Op::Argument(index) => arguments |= 1 << index,
                Op::Local(index)
                | Op::ModifyLocal { index, .. }
                | Op::AdjustLocal { index, .. }
                    if written & (1 << index) == 0 =>
                {
                    return None;
                }
                Op::SetLocal { index, .. } => {
                    written |= 1 << index;
                    locals |= 1 << index;
                }
                _ => {}
            }
            for dest in op.successors(next).into_iter().flatten() {
                decoded.get(dest)?.as_ref()?;
                match &mut facts[dest] {
                    Some(fact) => {
                        if fact.depth != depth {
                            return None;
                        }
                        let overlap = fact.written & written;
                        if overlap != fact.written {
                            fact.written = overlap;
                            pending.push_back(dest);
                        }
                    }
                    fact @ None => {
                        *fact = Some(Facts { depth, written });
                        pending.push_back(dest);
                    }
                }
            }
        }
        if !loop_paths_are_checked(&decoded, &facts) {
            return None;
        }

        let mut constants = Vec::new();
        let mut source = String::from("U32 ChaplainEntry(F32 *v, U32 *c) {\n  F32 temp;\n");
        for (pc, (decoded, fact)) in decoded.into_iter().zip(&facts).enumerate() {
            if let (Some((op, next)), Some(fact)) = (decoded, fact) {
                emit(&mut source, &mut constants, op, pc, next, fact.depth);
            }
        }
        source.push_str("}\n");
        Some(Self {
            source: CString::new(source).ok()?,
            constants,
            arguments,
            locals,
            depths: facts
                .into_iter()
                .map(|fact| fact.map(|f| f.depth))
                .collect(),
        })
    }

    fn inputs(&self, frame: &Frame) -> Option<[f32; VALUE_COUNT]> {
        let mut values = [0.0; VALUE_COUNT];
        for (i, slot) in values[..ARG_COUNT].iter_mut().enumerate() {
            if self.arguments & (1 << i) != 0 {
                let arg = frame.argument(i);
                let value = arg.as_f32();
                if arg.tag != 0x2a || !value.is_finite() {
                    return None;
                }
                *slot = value;
            }
        }
        for i in 0..LOCAL_COUNT {
            if self.locals & (1 << i) != 0 && !matches!(frame.locals.get(i)?.tag, 0x00 | 0x2a) {
                return None;
            }
        }
        values[LIMIT] = f32::MAX;
        values[CONSTANTS..CONSTANTS + self.constants.len()].copy_from_slice(&self.constants);
        Some(values)
    }
}

fn loop_paths_are_checked(decoded: &[Option<(Op, usize)>], facts: &[Option<Facts>]) -> bool {
    let mut incoming = vec![0; decoded.len()];
    let edges = |pc: usize| {
        let (op, next) = decoded[pc].unwrap();
        if matches!(op, Op::Jump { checked: true, .. }) {
            [None, None]
        } else {
            op.successors(next)
        }
    };
    let reachable = facts.iter().filter(|fact| fact.is_some()).count();
    for (pc, fact) in facts.iter().enumerate() {
        if fact.is_some() {
            for dest in edges(pc).into_iter().flatten() {
                incoming[dest] += 1;
            }
        }
    }
    let mut pending: Vec<_> = (0..facts.len())
        .filter(|&pc| facts[pc].is_some() && incoming[pc] == 0)
        .collect();
    let mut visited = 0;
    while let Some(pc) = pending.pop() {
        visited += 1;
        for dest in edges(pc).into_iter().flatten() {
            incoming[dest] -= 1;
            if incoming[dest] == 0 {
                pending.push(dest);
            }
        }
    }
    visited == reachable
}

fn emit(
    source: &mut String,
    constants: &mut Vec<f32>,
    op: Op,
    pc: usize,
    next: usize,
    depth: usize,
) {
    let top = STACK + depth.saturating_sub(1);
    let lhs = STACK + depth.saturating_sub(2);
    let push = STACK + depth;
    let _ = writeln!(source, "L{pc}:");
    let _ = match op {
        Op::Argument(index) => writeln!(source, "  v[{push}] = v[{index}];"),
        Op::Local(index) => writeln!(source, "  v[{push}] = v[{}];", LOCALS + index),
        Op::Constant(value) => {
            let index = CONSTANTS + constants.len();
            constants.push(value);
            writeln!(source, "  v[{push}] = v[{index}];")
        }
        Op::SetLocal { index, .. } => writeln!(
            source,
            "  v[{}] = v[{top}]; c[{WRITTEN}] |= {};",
            LOCALS + index,
            1_u32 << index
        ),
        Op::Binary(symbol) => emit_binary(source, pc, symbol, lhs, top),
        Op::ModifyLocal { index, symbol } => emit_binary(source, pc, symbol, LOCALS + index, top),
        Op::AdjustLocal {
            index,
            delta,
            result,
        } => {
            let local = LOCALS + index;
            let constant = CONSTANTS + constants.len();
            constants.push(delta);
            if result == Some(false) {
                let _ = writeln!(source, "  v[{push}] = v[{local}];");
            }
            let _ = writeln!(source, "  v[{local}] = v[{local}] + v[{constant}];");
            if result == Some(true) {
                writeln!(source, "  v[{push}] = v[{local}];")
            } else {
                Ok(())
            }
        }
        Op::Compare(symbol) => writeln!(
            source,
            "  c[{FLAG}] = v[{lhs}] {symbol} v[{top}]; v[{lhs}] = c[{FLAG}];"
        ),
        Op::Negate => writeln!(source, "  v[{top}] = -v[{top}];"),
        Op::Not => writeln!(source, "  v[{top}] = (v[{top}] == 0.0);"),
        Op::SetFlag => writeln!(source, "  c[{FLAG}] = v[{top}] != 0.0;"),
        Op::InvertFlag => writeln!(source, "  c[{FLAG}] = !c[{FLAG}];"),
        Op::PushFlag => writeln!(source, "  v[{push}] = c[{FLAG}];"),
        Op::Drop(_) => writeln!(source, "  goto L{next};"),
        Op::Debug { field, value } => writeln!(source, "  c[{field}] = {value};"),
        Op::Jump { to, on, checked } => {
            let _ = writeln!(source, "  if (c[{FUEL}] == 0) return {pc}; c[{FUEL}] -= 1;");
            if checked {
                let _ = writeln!(
                    source,
                    "  if (c[{LOOP_LEFT}] <= 2) return {pc}; c[{LOOP_LEFT}] -= 1;"
                );
            }
            match on {
                None => writeln!(source, "  goto L{to};"),
                Some(on) => writeln!(
                    source,
                    "  if (c[{FLAG}] == {}) goto L{to}; goto L{next};",
                    u8::from(on)
                ),
            }
        }
        Op::ReturnDot => writeln!(source, "  return {RETURN_DOT};"),
        Op::ReturnValue => writeln!(source, "  v[{RESULT}] = v[{top}]; return {RETURN_VALUE};"),
    };
}

fn emit_binary(
    source: &mut String,
    pc: usize,
    symbol: &str,
    lhs: usize,
    rhs: usize,
) -> std::fmt::Result {
    if symbol == "/" {
        writeln!(source, "  if (v[{rhs}] == 0.0) return {pc};")?;
    }
    writeln!(
        source,
        "  temp = v[{lhs}] {symbol} v[{rhs}];\n  if (temp > v[{LIMIT}] || temp < -v[{LIMIT}]) return {pc};\n  v[{lhs}] = temp;"
    )
}

#[cfg(test)]
mod tests {
    use super::Program;
    use crate::bytecode::AM_LOCAL;

    #[test]
    fn validates_instruction_targets_and_requires_checked_cycles() {
        assert!(Program::lower(&[0x50, 1, 0x0f, 1]).is_none());
        assert!(Program::lower(&[0x0f, 0]).is_none());
        assert!(Program::lower(&[0xf8, 0]).is_some());
    }

    #[test]
    fn rejects_different_stack_depths_and_locals_not_initialized_on_every_path() {
        assert!(Program::lower(&[0x10, 6, 0x50, 1, 0x0f, 6, 0x00]).is_none());
        assert!(
            Program::lower(&[0x10, 7, 0x50, 1, 0x34, AM_LOCAL, 0, 0x33, AM_LOCAL, 0, 0x12,])
                .is_none()
        );
    }
}
