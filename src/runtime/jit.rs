//! Chaplain compiles procedures whose effects can be handed back to the VM.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::Write;
use std::mem::MaybeUninit;
use std::path::Path;
use std::ptr::{self, NonNull};
use std::time::Instant;

use super::field_sites::{FieldSites, NumericFieldExit};
use super::predecode::{Slot, live_val};
use super::state::{
    Frame, Outcome, Val, Var, Vm, WORLD_CONTENTS, decode_value_val, decode_var, val_eq,
};

const DEFAULT_WORD_LIMIT: usize = 256;
const MAX_WORDS: usize = 1024;
const MAX_INSTRUCTIONS: usize = 512;
const MAX_CFG_EDGES: usize = 768;
const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_COMPILE_MS: usize = 500;
const ARG_COUNT: usize = 16;
const LOCAL_COUNT: usize = 32;
const STACK_COUNT: usize = 32;
const LOCALS: usize = ARG_COUNT;
const STACK: usize = LOCALS + LOCAL_COUNT;
const DOT: usize = STACK + STACK_COUNT;
const RESULT: usize = DOT + 1;
const SRC: usize = RESULT + 1;
const LIMIT: usize = SRC + 1;
const VALUE_COUNT: usize = LIMIT + 1;
type TagLane = [u64; SRC + 1];

const LOOP_LEFT: usize = 0;
const FUEL: usize = 1;
const FLAG: usize = 2;
const FILE: usize = 3;
const LINE: usize = 4;
const WRITTEN: usize = 5;
const ENTRY_PC: usize = 6;
const NUMERIC_ARGS: usize = 7;
const NULL_ARGS: usize = 8;
const WRITABLE_ARGS: usize = 9;
const WRITTEN_ARGS: usize = 10;
const DOT_STATE: usize = 11;
const CONTROL_COUNT: usize = 12;
const DOT_NUMERIC: u32 = 1;
const DOT_WRITABLE: u32 = 2;
const DOT_WRITTEN: u32 = 4;
const RETURN_VALUE: u32 = u32::MAX;
const RETURN_DOT: u32 = RETURN_VALUE - 1;
const CALL_BASE: u32 = MAX_WORDS as u32;
const MAX_JUMPS: u32 = 4096;
const CALL_WARMUP: u8 = 32;
const BACKEDGE_WARMUP: u16 = 256;
const MAX_COMPILE_ATTEMPTS: u8 = 64;
const INITIAL_GUARD_LIMIT: u8 = 64;
const GUARD_COOLDOWN_CALLS: u16 = 256;

type Compile = unsafe extern "C" fn(
    *const c_char,
    *const c_void,
    *mut *mut c_void,
    *mut c_char,
    usize,
) -> *mut c_void;
type Free = unsafe extern "C" fn(*mut c_void);
type CodeBytes = unsafe extern "C" fn(*const c_void) -> usize;
#[cfg(target_arch = "x86_64")]
type Entry = unsafe extern "sysv64" fn(*mut f32, *mut u32, *const c_void, *mut u64, *const f32) -> u32;
#[cfg(not(target_arch = "x86_64"))]
type Entry = unsafe extern "C" fn(*mut f32, *mut u32, *const c_void, *mut u64, *const f32) -> u32;

struct Backend {
    compile: Compile,
    free: Free,
    code_bytes: CodeBytes,
}

impl Backend {
    fn open(path: &Path) -> Result<Self, String> {
        let [version, compile, free, code_bytes] = super::native::load_exact_symbols(
            path,
            [
                c"chaplain_holyc_abi_version",
                c"chaplain_holyc_compile",
                c"chaplain_holyc_free",
                c"chaplain_holyc_code_bytes",
            ],
        )?;
        // SAFETY: this is an explicit host configuration pointing at the Chaplain library.
        let version: unsafe extern "C" fn() -> u32 = unsafe { std::mem::transmute(version) };
        if unsafe { version() } != 2 {
            return Err("unsupported Chaplain compiler ABI".into());
        }
        Ok(Self {
            compile: unsafe { std::mem::transmute::<*mut c_void, Compile>(compile) },
            free: unsafe { std::mem::transmute::<*mut c_void, Free>(free) },
            code_bytes: unsafe { std::mem::transmute::<*mut c_void, CodeBytes>(code_bytes) },
        })
    }

    fn compile(&self, program: Program) -> Result<Compiled, String> {
        let mut entry = ptr::null_mut();
        let mut message = [0; 512];
        let callback = if !program.helpers.is_empty() {
            read_scalar as *const c_void
        } else {
            ptr::null()
        };
        // SAFETY: the C interface receives a generated C string and writable outputs.
        let module = unsafe {
            (self.compile)(
                program.source.as_ptr(),
                callback,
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
            entry_misses: Cell::new(0),
            profile: None,
        })
    }
}

struct Compiled {
    entry: Entry,
    module: NonNull<c_void>,
    free: Free,
    program: Program,
    entry_misses: Cell<u8>,
    profile: Option<Box<ProcedureProfile>>,
}

impl Drop for Compiled {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of the handle, after the last native call ends.
        unsafe { (self.free)(self.module.as_ptr()) };
    }
}

#[derive(Default)]
struct ProcedureProfile {
    proc: usize,
    words: usize,
    source_bytes: usize,
    code_bytes: u64,
    lower_ns: u64,
    compile_ns: u64,
    entries: Cell<u64>,
    guards: Cell<u64>,
    guard_streak: Cell<u64>,
    peak_guard_streak: Cell<u64>,
    call_resumes: Cell<u64>,
    call_guards: Cell<u64>,
    exits: Cell<u64>,
    handoffs: Cell<u64>,
    prepare_ns: Cell<u64>,
    helper_ns: Cell<u64>,
    generated_ns: Cell<u64>,
    restore_ns: Cell<u64>,
}

impl ProcedureProfile {
    fn prepare(&self, ns: u64, entry: usize, guarded: bool) {
        self.prepare_ns.set(self.prepare_ns.get() + ns);
        match (entry == 0, guarded) {
            (true, false) => {
                self.entries.set(self.entries.get() + 1);
                self.guard_streak.set(0);
            }
            (true, true) => {
                self.guards.set(self.guards.get() + 1);
                let streak = self.guard_streak.get() + 1;
                self.guard_streak.set(streak);
                self.peak_guard_streak.set(self.peak_guard_streak.get().max(streak));
            }
            (false, false) => self.call_resumes.set(self.call_resumes.get() + 1),
            (false, true) => self.call_guards.set(self.call_guards.get() + 1),
        }
    }

    fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "proc": self.proc,
            "words": self.words,
            "source_bytes": self.source_bytes,
            "code_bytes": self.code_bytes,
            "lower_ns": self.lower_ns,
            "compile_ns": self.compile_ns,
            "guard_streak": self.guard_streak.get(),
            "peak_guard_streak": self.peak_guard_streak.get(),
            "work": {
                "entries": self.entries.get(),
                "guards": self.guards.get(),
                "call_resumes": self.call_resumes.get(),
                "call_guards": self.call_guards.get(),
                "exits": self.exits.get(),
                "call_handoffs": self.handoffs.get(),
                "prepare_ns": self.prepare_ns.get(),
                "helper_ns": self.helper_ns.get(),
                "native_excluding_helpers_ns": self.generated_ns.get(),
                "restore_ns": self.restore_ns.get(),
            },
        })
    }
}

#[derive(Clone, Copy)]
enum Admission {
    Collecting,
    Rejected,
    BudgetExhausted,
    Compiled,
    OtherCode,
    GuardCooldown,
}

impl Admission {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Collecting, "collecting"),
        (Self::Rejected, "rejected"),
        (Self::BudgetExhausted, "budget_exhausted"),
        (Self::Compiled, "compiled"),
        (Self::OtherCode, "other_code"),
        (Self::GuardCooldown, "guard_cooldown"),
    ];
}

#[derive(Default)]
struct AdmissionTiming {
    checks: Cell<u64>,
    ns: Cell<u64>,
}

#[derive(Default)]
struct Stats {
    compiled: Cell<u64>,
    rejected: Cell<u64>,
    entered: Cell<u64>,
    guards: Cell<u64>,
    cooldown_starts: Cell<u64>,
    cooldown_skips: Cell<u64>,
    cooldown_recoveries: Cell<u64>,
    exits: Cell<u64>,
    call_promotions: Cell<u64>,
    loop_promotions: Cell<u64>,
    field_reads: Cell<u64>,
    field_guards: Cell<u64>,
    field_exits: [Cell<u64>; NumericFieldExit::ALL.len()],
    field_exit_sites: RefCell<BTreeMap<(usize, usize, NumericFieldExit), u64>>,
    other_field_exit_sites: Cell<u64>,
    null_arg_entries: Cell<u64>,
    argument_writebacks: Cell<u64>,
    dot_writebacks: Cell<u64>,
    tagged_entries: Cell<u64>,
    tagged_ops: Cell<u64>,
    list_reads: Cell<u64>,
    list_guards: Cell<u64>,
    call_handoffs: Cell<u64>,
    parent_handoffs: Cell<u64>,
    method_handoffs: Cell<u64>,
    call_resumes: Cell<u64>,
    call_guards: Cell<u64>,
    lower_ns: Cell<u64>,
    compile_ns: Cell<u64>,
    compile_peak_ns: Cell<u64>,
    native_ns: Cell<u64>,
    admission: [AdmissionTiming; Admission::ALL.len()],
    hotness_ns: Cell<u64>,
    sample_resume_ns: Cell<u64>,
    prepare_ns: Cell<u64>,
    helper_ns: Cell<u64>,
    restore_ns: Cell<u64>,
    code_bytes: Cell<u64>,
    rejections: RefCell<BTreeMap<Rejection, u64>>,
    other_rejections: Cell<u64>,
}

impl Stats {
    fn record_admission(&self, start: Option<Instant>, outcome: Admission) {
        if start.is_some() {
            let timing = &self.admission[outcome as usize];
            record_elapsed(start, &timing.ns);
            timing.checks.set(timing.checks.get() + 1);
        }
    }

    fn phase_times(&self) -> serde_json::Value {
        let mut phases = serde_json::json!({
            "lookups": self.admission.iter().map(|timing| timing.checks.get()).sum::<u64>(),
            "lookup_ns": self.admission.iter().map(|timing| timing.ns.get()).sum::<u64>(),
            "hotness_ns": self.hotness_ns.get(),
            "sample_resume_ns": self.sample_resume_ns.get(),
            "prepare_ns": self.prepare_ns.get(),
            "helper_ns": self.helper_ns.get(),
            "restore_ns": self.restore_ns.get(),
            "native_excluding_helpers_ns": self.native_ns.get().saturating_sub(self.helper_ns.get()),
        });
        for (outcome, name) in Admission::ALL {
            let timing = &self.admission[outcome as usize];
            phases[format!("lookup_{name}_checks")] = timing.checks.get().into();
            phases[format!("lookup_{name}_ns")] = timing.ns.get().into();
        }
        phases
    }

    fn rejection(&self, reason: Rejection, log: bool) {
        self.rejected.set(self.rejected.get() + 1);
        if !log {
            return;
        }
        let mut reasons = self.rejections.borrow_mut();
        if reasons.len() < 64 || reasons.contains_key(&reason) {
            *reasons.entry(reason).or_default() += 1;
        } else {
            self.other_rejections.set(self.other_rejections.get() + 1);
        }
    }

    fn field_exit(&self, proc: usize, pc: usize, reason: NumericFieldExit) {
        let count = &self.field_exits[reason as usize];
        count.set(count.get().saturating_add(1));
        let mut sites = self.field_exit_sites.borrow_mut();
        let key = (proc, pc, reason);
        if sites.len() < 32 || sites.contains_key(&key) {
            *sites.entry(key).or_default() += 1;
        } else {
            let other = &self.other_field_exit_sites;
            other.set(other.get().saturating_add(1));
        }
    }
}

fn record_elapsed(start: Option<Instant>, total: &Cell<u64>) -> u64 {
    let Some(start) = start else { return 0 };
    let ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    total.set(total.get().saturating_add(ns));
    ns
}

#[derive(Clone, Copy)]
enum Helper {
    Field(usize),
    ListArgument(usize),
    Equal { negate: bool },
    Truth { negate: bool, scratch: bool },
    IsNull,
}

struct RuntimeInputs<'call, 'dmb> {
    vm: &'call Vm<'dmb>,
    frame: &'call Frame,
    words: &'call [u32],
    fields: Option<&'call FieldSites>,
    helpers: &'call [Helper],
    cache: Cell<Val>,
    deletion_epoch: u64,
    proc: usize,
    log: bool,
    phase_timing: bool,
    stats: &'call Stats,
}

impl RuntimeInputs<'_, '_> {
    fn numeric_field(&self, pc: usize) -> Result<f32, NumericFieldExit> {
        let (number, cache) = self
            .fields
            .and_then(|sites| sites.at(self.words, pc))
            .ok_or(NumericFieldExit::MissingSite)?
            .numeric_read(self.vm, self.frame, self.cache.get())?;
        self.cache.set(cache);
        Ok(number)
    }

    fn numeric_list_item(&self, argument: usize, index: f32) -> Option<f32> {
        // The vector argument keeps the receiver rooted. Native argument stores can
        // replace only null or numeric slots, so they cannot change a list receiver.
        if self.frame.args_list.get().is_some() {
            return None;
        }
        let list = self.frame.argument(argument);
        if list.tag != 0x28
            || list == WORLD_CONTENTS
            || self.frame.vars_proxies.borrow().contains_key(&list.data)
        {
            return None;
        }
        let contents = self.frame.contents.borrow();
        if contents.direct_owner_of_view(list.data).is_some()
            || contents.area_of_view(list.data).is_some()
        {
            return None;
        }
        drop(contents);
        let lists = self.frame.lists();
        if !lists.is_live(list.data) || lists.is_alist(list.data) {
            return None;
        }
        let value = super::execute::positional_list_item(self.frame, list.data, index)?;
        let number = value.as_f32();
        (value.tag == 0x2a && number.is_finite()).then_some(number)
    }
}

#[cfg(target_arch = "x86_64")]
extern "sysv64" fn read_scalar(
    context: *const c_void,
    site: u32,
    index: f32,
    result: *mut f32,
    left: u64,
    right: u64,
) -> u32 {
    // SAFETY: this symbol is registered only for trusted generated code using RuntimeInputs.
    unsafe { scalar_result(context, site, index, result, left, right) }
}

#[cfg(not(target_arch = "x86_64"))]
extern "C" fn read_scalar(
    context: *const c_void,
    site: u32,
    index: f32,
    result: *mut f32,
    left: u64,
    right: u64,
) -> u32 {
    // SAFETY: this symbol is registered only for trusted generated code using RuntimeInputs.
    unsafe { scalar_result(context, site, index, result, left, right) }
}

unsafe fn scalar_result(
    context: *const c_void,
    site: u32,
    index: f32,
    result: *mut f32,
    left: u64,
    right: u64,
) -> u32 {
    // SAFETY: the invocation owns this read-only context and the validated output slot.
    let inputs = unsafe { &*context.cast::<RuntimeInputs<'_, '_>>() };
    let Some(helper) = inputs.helpers.get(site as usize) else {
        return 0;
    };
    let started = inputs.phase_timing.then(Instant::now);
    let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if inputs.vm.world.deletion_epoch.get() != inputs.deletion_epoch {
            return Err(NumericFieldExit::Invalidated);
        }
        match *helper {
            Helper::Field(pc) => inputs.numeric_field(pc).map(Some),
            Helper::ListArgument(argument) => Ok(inputs.numeric_list_item(argument, index)),
            Helper::Equal { negate } => {
                let a = unpack_value(left, unsafe { result.read() });
                let b = unpack_value(right, index);
                Ok((!frame_reference(b)).then(|| f32::from(val_eq(&a, &b) != negate)))
            }
            Helper::Truth { negate, scratch } => {
                let value = unpack_value(left, index);
                Ok((!scratch || !frame_reference(value))
                    .then(|| f32::from(inputs.vm.truthy(&value) != negate)))
            }
            Helper::IsNull => Ok(Some(f32::from(super::execute::is_null_value(
                inputs.frame,
                unpack_value(left, index),
            )))),
        }
    }))
    .unwrap_or(Err(NumericFieldExit::Panic));
    let (reads, guards) = if let Helper::Field(pc) = *helper {
        if inputs.log
            && let Err(reason) = value
        {
            inputs.stats.field_exit(inputs.proc, pc, reason);
        }
        (&inputs.stats.field_reads, &inputs.stats.field_guards)
    } else if matches!(helper, Helper::ListArgument(_)) {
        (&inputs.stats.list_reads, &inputs.stats.list_guards)
    } else {
        if let Ok(Some(value)) = value {
            unsafe { result.write(value) };
            if inputs.log {
                let count = &inputs.stats.tagged_ops;
                count.set(count.get().saturating_add(1));
            }
            record_elapsed(started, &inputs.stats.helper_ns);
            return 1;
        }
        record_elapsed(started, &inputs.stats.helper_ns);
        return 0;
    };
    let status = if let Ok(Some(value)) = value {
        unsafe { result.write(value) };
        reads.set(reads.get().saturating_add(1));
        1
    } else {
        guards.set(guards.get().saturating_add(1));
        0
    };
    record_elapsed(started, &inputs.stats.helper_ns);
    status
}

#[derive(Clone, Copy, Default)]
struct Heat {
    calls: u8,
    may_loop: bool,
    backedges: u16,
    state: CodeState,
}

impl Heat {
    fn call(&mut self, words: &[u32]) {
        if self.calls == 0 {
            // Operand words can be false positives. Samples only count actual checked jumps.
            self.may_loop = words.iter().any(|word| matches!(word, 0xf8..=0xfa));
        }
        self.calls = self.calls.saturating_add(1).min(CALL_WARMUP);
    }

    fn record_backedges(&mut self, count: u16) {
        self.backedges = self.backedges.saturating_add(count).min(BACKEDGE_WARMUP);
    }

    fn hot(self) -> bool {
        self.calls >= CALL_WARMUP || self.backedges >= BACKEDGE_WARMUP
    }
}

#[derive(Clone, Copy, Default)]
enum CodeState {
    #[default]
    Collecting,
    Rejected,
    Compiled(u8),
    GuardCooldown { index: u8, remaining: u16 },
}

#[derive(Clone, Copy, Debug)]
enum PromotionLimit {
    Attempts,
    CompileTime,
}

pub(super) struct LoopSamples<'a> {
    heat: &'a Cell<Heat>,
    promotion_limit: &'a Cell<Option<PromotionLimit>>,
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
        if self.backedges != 0 && self.promotion_limit.get().is_none() {
            let mut heat = self.heat.get();
            if matches!(heat.state, CodeState::Collecting) {
                heat.record_backedges(self.backedges);
                self.heat.set(heat);
            }
        }
    }
}

pub(crate) struct Chaplain {
    backend: Option<Backend>,
    heat: OnceCell<Box<[Cell<Heat>]>>,
    code: RefCell<Vec<Compiled>>,
    compile_attempts: Cell<u8>,
    promotion_limit: Cell<Option<PromotionLimit>>,
    word_limit: usize,
    compile_budget_ns: u64,
    stats: Stats,
    log: bool,
    phase_timing: bool,
}

fn bounded_env(name: &str, default: usize, maximum: usize) -> usize {
    let Some(value) = std::env::var_os(name) else {
        return default;
    };
    if let Some(number) = value
        .to_str()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|number| (1..=maximum).contains(number))
    {
        return number;
    }
    eprintln!("[chaplain] {name} requires an integer from 1 to {maximum}. Using {default}.");
    default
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
        let log = std::env::var_os("RUSTYOND_CHAPLAIN_STATS").is_some();
        Self {
            backend,
            heat: OnceCell::new(),
            code: RefCell::default(),
            compile_attempts: Cell::new(0),
            promotion_limit: Cell::new(None),
            word_limit: bounded_env("RUSTYOND_CHAPLAIN_MAX_WORDS", DEFAULT_WORD_LIMIT, MAX_WORDS),
            compile_budget_ns: bounded_env("RUSTYOND_CHAPLAIN_COMPILE_MS", MAX_COMPILE_MS, MAX_COMPILE_MS) as u64
                * 1_000_000,
            stats: Stats::default(),
            log,
            phase_timing: log && std::env::var_os("RUSTYOND_CHAPLAIN_PROFILE_PHASES").is_some(),
        }
    }
}

impl Drop for Chaplain {
    fn drop(&mut self) {
        if self.log && self.backend.is_some() {
            eprintln!(
                "[chaplain] compiled={} rejected={} entered={} guards={} exits={} call_promotions={} loop_promotions={} field_reads={} field_guards={} list_reads={} list_guards={} call_handoffs={} parent_handoffs={} method_handoffs={} call_resumes={} call_guards={} lower_ns={} compile_ns={} compile_peak_ns={} native_ns={} code_bytes={} null_arg_entries={} argument_writebacks={} dot_writebacks={} tagged_entries={} tagged_ops={} cooldown_starts={} cooldown_skips={} cooldown_recoveries={}",
                self.stats.compiled.get(),
                self.stats.rejected.get(),
                self.stats.entered.get(),
                self.stats.guards.get(),
                self.stats.exits.get(),
                self.stats.call_promotions.get(),
                self.stats.loop_promotions.get(),
                self.stats.field_reads.get(),
                self.stats.field_guards.get(),
                self.stats.list_reads.get(),
                self.stats.list_guards.get(),
                self.stats.call_handoffs.get(),
                self.stats.parent_handoffs.get(),
                self.stats.method_handoffs.get(),
                self.stats.call_resumes.get(),
                self.stats.call_guards.get(),
                self.stats.lower_ns.get(),
                self.stats.compile_ns.get(),
                self.stats.compile_peak_ns.get(),
                self.stats.native_ns.get(),
                self.stats.code_bytes.get(),
                self.stats.null_arg_entries.get(),
                self.stats.argument_writebacks.get(),
                self.stats.dot_writebacks.get(),
                self.stats.tagged_entries.get(),
                self.stats.tagged_ops.get(),
                self.stats.cooldown_starts.get(),
                self.stats.cooldown_skips.get(),
                self.stats.cooldown_recoveries.get(),
            );
            let fields: BTreeMap<_, _> = NumericFieldExit::ALL
                .into_iter()
                .map(|reason| {
                    (
                        format!("{reason:?}"),
                        self.stats.field_exits[reason as usize].get(),
                    )
                })
                .filter(|(_, count)| *count != 0)
                .collect();
            let mut sites: Vec<_> = self.stats.field_exit_sites.get_mut().iter().collect();
            sites.sort_by_key(|(site, count)| (std::cmp::Reverse(**count), **site));
            let sites: Vec<_> = sites.into_iter().map(|(&(proc, pc, reason), &count)| {
                serde_json::json!({"proc": proc, "pc": pc, "reason": format!("{reason:?}"), "count": count})
            }).collect();
            let rejections: BTreeMap<_, _> = self
                .stats
                .rejections
                .get_mut()
                .iter()
                .map(|(&reason, &count)| (reason.label(), count))
                .collect();
            eprintln!(
                "[chaplain-reasons] {}",
                serde_json::json!({
                    "field_exits": fields, "field_exit_sites": sites,
                    "other_field_exit_sites": self.stats.other_field_exit_sites.get(),
                    "rejections": rejections,
                    "other_rejections": self.stats.other_rejections.get(),
                    "promotion_limit": self.promotion_limit.get().map(|limit| format!("{limit:?}"))
                })
            );
            if self.phase_timing {
                eprintln!("[chaplain-timing] {}", self.stats.phase_times());
                self.report_procedure_profile("chaplain-procedures");
            }
        }
    }
}

pub(super) enum NativeResult {
    Done(Outcome),
    Resume(usize),
    Call {
        at: usize,
        continuation: CallContinuation,
    },
}

pub(super) struct CallContinuation {
    pub(super) after: usize,
    pub(super) resume: usize,
    fuel: u32,
}

pub(super) enum EntryMode<'a, 'sample> {
    Initial(&'sample mut Option<LoopSamples<'a>>),
    AfterCall(CallContinuation),
}

impl NativeResult {
    pub(super) fn apply(
        self,
        pc: &mut usize,
        next_call: &mut Option<CallContinuation>,
    ) -> Option<Outcome> {
        match self {
            Self::Done(outcome) => return Some(outcome),
            Self::Resume(at) => *pc = at,
            Self::Call { at, continuation } => {
                *pc = at;
                *next_call = Some(continuation);
            }
        }
        None
    }
}

impl Chaplain {
    fn report_procedure_profile(&self, label: &str) {
        let code = self.code.borrow();
        let procedures: Vec<_> = code
            .iter()
            .filter_map(|compiled| compiled.profile.as_ref())
            .map(|profile| profile.snapshot())
            .collect();
        eprintln!("[{label}] {}", serde_json::json!({ "procedures": procedures }));
    }

    pub(crate) fn report_checkpoint(&self, phase: &str) {
        if self.log && self.backend.is_some() {
            eprintln!(
                "[chaplain-{phase}] {}",
                serde_json::json!({
                    "compiled": self.stats.compiled.get(),
                    "rejected": self.stats.rejected.get(),
                    "entered": self.stats.entered.get(),
                    "guards": self.stats.guards.get(),
                    "cooldown_starts": self.stats.cooldown_starts.get(),
                    "cooldown_skips": self.stats.cooldown_skips.get(),
                    "cooldown_recoveries": self.stats.cooldown_recoveries.get(),
                    "exits": self.stats.exits.get(),
                    "tagged_entries": self.stats.tagged_entries.get(),
                    "call_handoffs": self.stats.call_handoffs.get(),
                    "call_resumes": self.stats.call_resumes.get(),
                    "call_guards": self.stats.call_guards.get(),
                    "compile_ns": self.stats.compile_ns.get(),
                    "native_ns": self.stats.native_ns.get(),
                    "code_bytes": self.stats.code_bytes.get(),
                })
            );
            if self.phase_timing {
                eprintln!("[chaplain-{phase}-timing] {}", self.stats.phase_times());
                self.report_procedure_profile(&format!("chaplain-{phase}-procedures"));
            }
        }
    }

    pub(super) fn enabled_for(&self, words: &[u32]) -> bool {
        self.backend.is_some() && (1..=self.word_limit).contains(&words.len())
    }

    fn is_original_proc(vm: &Vm<'_>, proc: usize, words: &[u32]) -> bool {
        vm.procs
            .get(proc)
            .and_then(|entry| vm.lists.get(entry.code))
            .is_some_and(|original| ptr::eq(original.as_slice(), words))
    }

    fn heat(&self, proc: usize) -> Option<&Cell<Heat>> {
        self.heat.get()?.get(proc)
    }

    pub(super) fn sample_loops(&self, vm: &Vm<'_>, words: &[u32]) -> Option<LoopSamples<'_>> {
        let start = self.phase_timing.then(Instant::now);
        let proc = vm.cur_proc.get();
        let samples = self
            .heat(proc)
            .and_then(|heat| self.loop_samples_for(heat))
            .filter(|_| Self::is_original_proc(vm, proc, words));
        record_elapsed(start, &self.stats.sample_resume_ns);
        samples
    }

    fn loop_samples_for<'a>(&'a self, heat: &'a Cell<Heat>) -> Option<LoopSamples<'a>> {
        let current = heat.get();
        (current.may_loop
            && !current.hot()
            && matches!(current.state, CodeState::Collecting)
            && self.promotion_limit.get().is_none())
            .then(|| LoopSamples {
                heat,
                promotion_limit: &self.promotion_limit,
                backedges: 0,
            })
    }

    #[inline]
    pub(super) fn run<'a>(
        &'a self,
        vm: &Vm<'_>,
        words: &[u32],
        frame: &mut Frame,
        stack: &mut Vec<Val>,
        fields: Option<&FieldSites>,
        mode: EntryMode<'a, '_>,
        deletion_epoch: &mut u64,
    ) -> Option<NativeResult> {
        let lookup = self.phase_timing.then(Instant::now);
        let proc = vm.cur_proc.get();
        let heat = self.heat(proc);
        match heat.map(|heat| (heat, heat.get().state)) {
            Some((_, CodeState::Rejected)) => {
                self.stats.record_admission(lookup, Admission::Rejected);
                None
            }
            None | Some((_, CodeState::Collecting)) if self.promotion_limit.get().is_some() => {
                self.stats.record_admission(lookup, Admission::BudgetExhausted);
                None
            }
            Some((slot, CodeState::GuardCooldown { index, remaining }))
                if remaining > 0 && matches!(mode, EntryMode::Initial(_)) =>
            {
                let mut heat = slot.get();
                heat.state = CodeState::GuardCooldown { index, remaining: remaining - 1 };
                slot.set(heat);
                if self.log {
                    self.stats.cooldown_skips.set(self.stats.cooldown_skips.get() + 1);
                }
                self.stats.record_admission(lookup, Admission::GuardCooldown);
                None
            }
            _ => self.try_candidate(vm, words, frame, stack, fields, mode, deletion_epoch, proc, lookup),
        }
    }

    #[inline(never)]
    fn try_candidate<'a>(
        &'a self,
        vm: &Vm<'_>,
        words: &[u32],
        frame: &mut Frame,
        stack: &mut Vec<Val>,
        fields: Option<&FieldSites>,
        mode: EntryMode<'a, '_>,
        deletion_epoch: &mut u64,
        proc: usize,
        lookup: Option<Instant>,
    ) -> Option<NativeResult> {
        let backend = self.backend.as_ref()?;
        if frame.loop_slice.background || !frame.tries.is_empty() {
            return None;
        }
        let (entry, fuel, samples) = match mode {
            EntryMode::AfterCall(continuation) if continuation.fuel != 0 => {
                (continuation.resume, continuation.fuel, None)
            }
            EntryMode::Initial(samples) if stack.is_empty() => (0, MAX_JUMPS, Some(samples)),
            _ => return None,
        };
        let heat = self.heat(proc);
        let state = heat.map_or(CodeState::Collecting, |heat| heat.get().state);
        if !Self::is_original_proc(vm, proc, words) {
            self.stats.record_admission(lookup, Admission::OtherCode);
            return None;
        }
        self.stats.record_admission(
            lookup,
            match state {
                CodeState::Compiled(_) | CodeState::GuardCooldown { .. } => Admission::Compiled,
                _ => Admission::Collecting,
            },
        );
        let (index, slot) = match state {
            CodeState::Compiled(index) | CodeState::GuardCooldown { index, .. } => (index, heat?),
            CodeState::Collecting if entry == 0 => {
                let heat = heat.unwrap_or_else(|| {
                    &self.heat.get_or_init(|| {
                        (0..vm.procs.len()).map(|_| Cell::default()).collect()
                    })[proc]
                });
                if let Some(index) = self.promote(vm, backend, heat, proc, words) {
                    (index, heat)
                } else {
                    if let Some(samples) = samples {
                        let start = self.phase_timing.then(Instant::now);
                        *samples = self.loop_samples_for(heat);
                        record_elapsed(start, &self.stats.hotness_ns);
                    }
                    return None;
                }
            }
            _ => return None,
        };
        let code = self.code.borrow();
        let compiled = &code[index as usize];
        let profile = compiled.profile.as_deref();

        if vm.sync_frame_deletions(frame, stack, deletion_epoch) {
            return Some(NativeResult::Done(Outcome::Done(frame.dot)));
        }
        let prepare = self.phase_timing.then(Instant::now);
        let mut tagged_storage = MaybeUninit::<TagLane>::uninit();
        let mut tags = compiled
            .program
            .tagged
            .then(|| tagged_storage.write([0; SRC + 1]));
        let Some(ScalarInputs {
            mut values,
            numeric_args,
            null_args,
            writable_args,
            dot_state,
        }) = compiled
            .program
            .inputs(frame, stack, entry, tags.as_deref_mut())
        else {
            let guards = if entry == 0 {
                &self.stats.guards
            } else {
                &self.stats.call_guards
            };
            guards.set(guards.get() + 1);
            if entry == 0 {
                let misses = (compiled.entry_misses.get() + 1).min(INITIAL_GUARD_LIMIT);
                compiled.entry_misses.set(misses);
                if misses == INITIAL_GUARD_LIMIT {
                    let mut heat = slot.get();
                    heat.state = CodeState::GuardCooldown { index, remaining: GUARD_COOLDOWN_CALLS };
                    slot.set(heat);
                    if self.log {
                        self.stats.cooldown_starts.set(self.stats.cooldown_starts.get() + 1);
                    }
                }
            }
            let prepare_ns = record_elapsed(prepare, &self.stats.prepare_ns);
            if let Some(profile) = profile {
                profile.prepare(prepare_ns, entry, true);
            }
            return None;
        };
        if entry == 0 && compiled.entry_misses.get() != 0 {
            compiled.entry_misses.set(0);
            if matches!(state, CodeState::GuardCooldown { .. }) {
                let mut heat = slot.get();
                heat.state = CodeState::Compiled(index);
                slot.set(heat);
                if self.log {
                    self.stats.cooldown_recoveries.set(self.stats.cooldown_recoveries.get() + 1);
                }
            }
        }
        let mut control: [u32; CONTROL_COUNT] = [
            frame.loop_slice.left,
            fuel,
            u32::from(frame.flag),
            frame.dbg_file,
            frame.dbg_line,
            0,
            entry as u32,
            numeric_args,
            null_args,
            writable_args,
            0,
            dot_state,
        ];
        self.stats.entered.set(self.stats.entered.get() + 1);
        if self.log && tags.is_some() {
            self.stats
                .tagged_entries
                .set(self.stats.tagged_entries.get() + 1);
        }
        if self.log && compiled.program.null_arguments != 0 {
            self.stats
                .null_arg_entries
                .set(self.stats.null_arg_entries.get() + 1);
        }
        if entry != 0 {
            self.stats
                .call_resumes
                .set(self.stats.call_resumes.get() + 1);
        }
        let inputs = RuntimeInputs {
            vm,
            frame,
            words,
            fields,
            helpers: &compiled.program.helpers,
            cache: Cell::new(frame.cache.get()),
            deletion_epoch: vm.world.deletion_epoch.get(),
            proc,
            log: self.log,
            phase_timing: self.phase_timing,
            stats: &self.stats,
        };
        // SAFETY: generated indices fit the buffers. A tagged reference is borrowed
        // from the frame's src or its unmaterialized arguments. Writes cannot
        // replace those references and helpers neither publish nor release them.
        // The program owns the constant buffer and generated code only reads it.
        let prepare_ns = record_elapsed(prepare, &self.stats.prepare_ns);
        if let Some(profile) = profile {
            profile.prepare(prepare_ns, entry, false);
        }
        let helper_ns_before = profile.map(|_| self.stats.helper_ns.get());
        let start = self.log.then(Instant::now);
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::from_ref(&inputs).cast(),
                tags.as_deref_mut()
                    .map_or(ptr::null_mut(), |lane| lane.as_mut_ptr()),
                compiled.program.constants.as_ptr(),
            )
        };
        let native_ns = record_elapsed(start, &self.stats.native_ns);
        if let Some((profile, helper_ns_before)) = profile.zip(helper_ns_before) {
            let helper_ns = self.stats.helper_ns.get().saturating_sub(helper_ns_before);
            profile.helper_ns.set(profile.helper_ns.get() + helper_ns);
            profile.generated_ns.set(profile.generated_ns.get() + native_ns.saturating_sub(helper_ns));
        }
        let restore = self.phase_timing.then(Instant::now);
        let (resume_pc, call) = match status {
            RETURN_VALUE | RETURN_DOT => (None, None),
            status if status >= CALL_BASE => {
                let at = (status - CALL_BASE) as usize;
                let index = compiled
                    .program
                    .calls
                    .binary_search_by_key(&at, |call| call.at)
                    .ok()?;
                (Some(at), Some(&compiled.program.calls[index]))
            }
            pc => (Some(pc as usize), None),
        };
        let resume_depth = match resume_pc {
            None => 0,
            Some(pc) => compiled.program.facts.get(pc)?.as_ref()?.depth,
        };
        let written_args = control[WRITTEN_ARGS];
        let written_dot = control[DOT_STATE] & DOT_WRITTEN != 0;
        if control[WRITTEN] & !compiled.program.locals != 0
            || written_args & !writable_args != 0
            || written_dot && dot_state & DOT_WRITABLE == 0
        {
            return None;
        }
        let receiver = inputs.cache.get();

        frame.loop_slice.left = control[LOOP_LEFT];
        frame.flag = control[FLAG] != 0;
        if receiver != frame.cache.get() {
            vm.replace_cache(frame, stack, receiver);
        }
        vm.note_dbg_file(frame, control[FILE]);
        vm.note_dbg_line(frame, control[LINE]);
        if written_dot {
            frame.dot = Val::num(values[DOT]);
            if self.log {
                self.stats
                    .dot_writebacks
                    .set(self.stats.dot_writebacks.get() + 1);
            }
        }
        if written_args != 0 {
            // The writable mask admits only existing vector slots with no held reference.
            for (i, &value) in values[..ARG_COUNT].iter().enumerate() {
                if written_args & (1 << i) != 0 {
                    frame.args[i] = Val::num(value);
                }
            }
            if self.log {
                self.stats.argument_writebacks.set(
                    self.stats
                        .argument_writebacks
                        .get()
                        .saturating_add(u64::from(written_args.count_ones())),
                );
            }
        }
        for i in 0..LOCAL_COUNT {
            if control[WRITTEN] & (1 << i) != 0 {
                frame.locals[i] = Val::num(values[LOCALS + i]);
            }
        }
        stack.clear();
        let result = match status {
            RETURN_VALUE => Some(NativeResult::Done(Outcome::Done(unpack_value(
                tags.as_deref().map_or(0, |lane| lane[RESULT]),
                values[RESULT],
            )))),
            RETURN_DOT => Some(NativeResult::Done(Outcome::Done(frame.dot))),
            _ => {
                if let Some(tags) = tags {
                    stack.extend(
                        (STACK..STACK + resume_depth).map(|i| unpack_value(tags[i], values[i])),
                    );
                } else {
                    stack.extend(
                        values[STACK..STACK + resume_depth]
                            .iter()
                            .copied()
                            .map(Val::num),
                    );
                }
                let at = resume_pc?;
                if let Some(call) = call {
                    self.stats
                        .call_handoffs
                        .set(self.stats.call_handoffs.get() + 1);
                    let counter = match call.kind {
                        CallKind::Global => None,
                        CallKind::Parent => Some(&self.stats.parent_handoffs),
                        CallKind::Method => Some(&self.stats.method_handoffs),
                    };
                    if let Some(counter) = counter {
                        counter.set(counter.get() + 1);
                    }
                    Some(NativeResult::Call {
                        at,
                        continuation: CallContinuation {
                            after: call.after,
                            resume: call.resume,
                            fuel: control[FUEL],
                        },
                    })
                } else {
                    self.stats.exits.set(self.stats.exits.get() + 1);
                    Some(NativeResult::Resume(at))
                }
            }
        };
        let restore_ns = record_elapsed(restore, &self.stats.restore_ns);
        if let Some(profile) = profile {
            profile.restore_ns.set(profile.restore_ns.get() + restore_ns);
            match result {
                Some(NativeResult::Call { .. }) => profile.handoffs.set(profile.handoffs.get() + 1),
                Some(NativeResult::Resume(_)) => profile.exits.set(profile.exits.get() + 1),
                _ => {}
            }
        }
        result
    }

    fn promote(
        &self,
        vm: &Vm<'_>,
        backend: &Backend,
        slot: &Cell<Heat>,
        proc: usize,
        words: &[u32],
    ) -> Option<u8> {
        let mut heat = slot.get();
        let bookkeeping = self.phase_timing.then(Instant::now);
        heat.call(words);
        let hot = heat.hot();
        record_elapsed(bookkeeping, &self.stats.hotness_ns);
        if !hot {
            slot.set(heat);
            return None;
        }
        heat.state = CodeState::Rejected;
        slot.set(heat);
        let promotions = if heat.backedges >= BACKEDGE_WARMUP {
            &self.stats.loop_promotions
        } else {
            &self.stats.call_promotions
        };
        promotions.set(promotions.get() + 1);

        let start = self.log.then(Instant::now);
        let program = Program::lower_world(words, self.word_limit, vm.mob_classes, vm.class_paths);
        let lower_ns = record_elapsed(start, &self.stats.lower_ns);
        let program = match program {
            Ok(program) => program,
            Err(reason) => {
                self.stats.rejection(reason, self.log);
                return None;
            }
        };
        let attempts = self.compile_attempts.get() + 1;
        self.compile_attempts.set(attempts);
        let start = Instant::now();
        let result = backend.compile(program);
        let compile_ns = record_elapsed(Some(start), &self.stats.compile_ns);
        if attempts >= MAX_COMPILE_ATTEMPTS {
            self.promotion_limit.set(Some(PromotionLimit::Attempts));
        } else if self.stats.compile_ns.get() >= self.compile_budget_ns {
            self.promotion_limit.set(Some(PromotionLimit::CompileTime));
        }
        self.stats
            .compile_peak_ns
            .set(self.stats.compile_peak_ns.get().max(compile_ns));
        match result {
            Ok(mut compiled) => {
                if self.log {
                    // SAFETY: the module is alive and owned by this successful result.
                    let bytes = unsafe { (backend.code_bytes)(compiled.module.as_ptr()) };
                    self.stats
                        .code_bytes
                        .set(self.stats.code_bytes.get().saturating_add(bytes as u64));
                    if self.phase_timing {
                        compiled.profile = Some(Box::new(ProcedureProfile {
                            proc,
                            words: words.len(),
                            source_bytes: compiled.program.source.as_bytes().len(),
                            code_bytes: bytes as u64,
                            lower_ns,
                            compile_ns,
                            ..ProcedureProfile::default()
                        }));
                    }
                }
                let mut code = self.code.borrow_mut();
                let index = code.len() as u8;
                code.push(compiled);
                heat.state = CodeState::Compiled(index);
                slot.set(heat);
                self.stats.compiled.set(self.stats.compiled.get() + 1);
                Some(index)
            }
            Err(error) => {
                if self.log {
                    eprintln!("[chaplain] procedure {proc} compile failed: {error}");
                }
                self.stats.rejection(Rejection::Compiler, self.log);
                None
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Rejection {
    Size,
    Instructions,
    ControlFlow,
    SourceSize,
    Opcode(u32),
    Operand { opcode: u32, mode: Option<u32> },
    ConstantTag(u8),
    NonfiniteConstant,
    InvalidTarget,
    StackShape,
    UninitializedLocal,
    NoScalarWork,
    UncheckedCycle,
    Compiler,
}

impl Rejection {
    fn label(self) -> String {
        match self {
            Self::Opcode(op) => format!("Opcode(0x{op:x})"),
            Self::Operand {
                opcode,
                mode: Some(mode),
            } => format!("Operand(0x{opcode:x},0x{mode:x})"),
            Self::Operand { opcode, mode: None } => format!("Truncated(0x{opcode:x})"),
            Self::ConstantTag(tag) => format!("ConstantTag(0x{tag:x})"),
            _ => format!("{self:?}"),
        }
    }
}

// The proc profiler supplies exclusive VM time, ordered by cost. Analyze only this
// bounded prefix and do it after execution to keep lowering out of measured time.
pub(super) fn profile_interpreter(vm: &Vm<'_>, rows: &[(usize, u64, f64)]) {
    if vm.chaplain.backend.is_some() || std::env::var_os("RUSTYOND_CHAPLAIN_PROFILE").is_none() {
        return;
    }
    let mut families = BTreeMap::<String, (u64, u64, f64)>::new();
    let mut heaviest = Vec::new();
    for &(proc, calls, us) in rows.iter().take(128) {
        let Some(words) = vm
            .procs
            .get(proc)
            .and_then(|entry| vm.lists.get(entry.code))
        else {
            continue;
        };
        let reason = match Program::lower_world(words, vm.chaplain.word_limit, vm.mob_classes, vm.class_paths) {
            Ok(_) => "Eligible".to_owned(),
            Err(reason) => reason.label(),
        };
        let family = families.entry(reason.clone()).or_default();
        family.0 += 1;
        family.1 += calls;
        family.2 += us;
        if heaviest.len() < 20 {
            heaviest.push(serde_json::json!({
                "proc": proc, "path": vm.proc_paths.get(proc),
                "segments": calls, "self_us": us.round() as u64,
                "words": words.len(), "first_blocker": reason
            }));
        }
    }
    let mut families: Vec<_> = families.into_iter().collect();
    families.sort_by(|a, b| b.1.2.total_cmp(&a.1.2).then_with(|| a.0.cmp(&b.0)));
    let grouped: Vec<_> = families.into_iter().take(20)
        .map(|(reason, (procedures, segments, us))| serde_json::json!({
            "first_blocker": reason, "procedures": procedures, "segments": segments, "self_us": us.round() as u64
        }))
        .collect();
    eprintln!(
        "[chaplain-profile] {}",
        serde_json::json!({
            "profiled_procedures": rows.len(), "analyzed_max": 128,
            "by_first_blocker": grouped, "heaviest_procedures": heaviest
        })
    );
}

#[derive(Clone, Copy)]
enum CallKind {
    Global,
    Parent,
    Method,
}

#[derive(Clone, Copy)]
enum Op {
    Argument(usize),
    IsNullArgument(usize),
    Local(usize),
    Src,
    Dot,
    Field,
    ListItem {
        argument: usize,
        index: IndexOperand,
    },
    Call {
        count: usize,
        kind: CallKind,
    },
    Constant(f32),
    TaggedConstant(Val),
    SetLocal {
        index: usize,
        keep: bool,
    },
    SetArgument {
        index: usize,
        keep: bool,
    },
    SetDot {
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
    IsNull,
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

#[derive(Clone, Copy)]
enum IndexOperand {
    Argument(usize),
    Local(usize),
    Constant(f32),
}

impl IndexOperand {
    fn decode(words: &[u32], pc: &mut usize) -> Option<Self> {
        let index = match Op::decode(words, pc).ok()? {
            Op::Argument(index) => Self::Argument(index),
            Op::Local(index) => Self::Local(index),
            Op::Constant(value) => Self::Constant(value),
            _ => return None,
        };
        if words.get(*pc) != Some(&0x7b) {
            return None;
        }
        *pc += 1;
        Some(index)
    }
}

impl Op {
    fn decode(words: &[u32], pc: &mut usize) -> Result<Self, Rejection> {
        let word = *words.get(*pc).ok_or(Rejection::InvalidTarget)?;
        *pc += 1;
        let operand = Rejection::Operand {
            opcode: word,
            mode: words.get(*pc).copied(),
        };
        let operation = match word {
            0x00 => Self::ReturnDot,
            0x12 => Self::ReturnValue,
            0x0d => Self::SetFlag,
            0x0e => Self::Not,
            0x9e => Self::IsNull,
            0x36 => Self::PushFlag,
            0x3d => Self::Negate,
            0x4f => Self::InvertFlag,
            0x51 => Self::Drop(1),
            0x37..=0x3c => {
                Self::Compare(["==", "!=", "<", ">", "<=", ">="][(word - 0x37) as usize])
            }
            0x3e..=0x41 => Self::Binary(["+", "-", "*", "/"][(word - 0x3e) as usize]),
            0x2c => Self::Call {
                count: 0,
                kind: CallKind::Parent,
            },
            0x29 | 0x2a => {
                let mut target = decode_var(words, pc);
                while let Var::SetCache(_, member) = target {
                    target = *member;
                }
                if !matches!(
                    target,
                    Var::Field(_) | Var::StaticProc(_) | Var::DynamicProc(_)
                ) {
                    return Err(operand);
                }
                let count = *words.get(*pc).ok_or(operand)?;
                *pc += 1;
                if count == u32::from(u16::MAX) {
                    return Err(operand);
                }
                Self::Call {
                    count: count as usize,
                    kind: CallKind::Method,
                }
            }
            0x2d | 0x30 => {
                let count = *words.get(*pc).ok_or(operand)? as usize;
                *pc += 1;
                if word == 0x30 {
                    words.get(*pc).ok_or(operand)?;
                    *pc += 1;
                }
                Self::Call {
                    count,
                    kind: if word == 0x2d {
                        CallKind::Parent
                    } else {
                        CallKind::Global
                    },
                }
            }
            0x33 if words.get(*pc) == Some(&crate::bytecode::AM_NULL) => {
                *pc += 1;
                Self::TaggedConstant(Val::null())
            }
            0x33 if words.get(*pc) == Some(&crate::bytecode::AM_SET_CACHE) => {
                *pc += 1;
                if !matches!(Slot::decode(words, pc).ok_or(operand)?, Slot::Src)
                    || !matches!(Slot::decode(words, pc).ok_or(operand)?, Slot::Field(_))
                {
                    return Err(operand);
                }
                Self::Field
            }
            0x33..=0x35 => match (word, Slot::decode(words, pc).ok_or(operand)?) {
                (0x33, Slot::Arg(index)) if (index as usize) < ARG_COUNT => {
                    Self::Argument(index as usize)
                }
                (0x33, Slot::Local(index)) if (index as usize) < LOCAL_COUNT => {
                    Self::Local(index as usize)
                }
                (0x33, Slot::Field(_)) => Self::Field,
                (0x33, Slot::Src) => Self::Src,
                (0x33, Slot::Dot) => Self::Dot,
                (0x34 | 0x35, Slot::Local(index)) if (index as usize) < LOCAL_COUNT => {
                    Self::SetLocal {
                        index: index as usize,
                        keep: word == 0x35,
                    }
                }
                (0x34 | 0x35, Slot::Arg(index)) if (index as usize) < ARG_COUNT => {
                    Self::SetArgument {
                        index: index as usize,
                        keep: word == 0x35,
                    }
                }
                (0x34 | 0x35, Slot::Dot) => Self::SetDot { keep: word == 0x35 },
                _ => return Err(operand),
            },
            0x45..=0x48 | 0x62..=0x67 => {
                let Slot::Local(index) = Slot::decode(words, pc).ok_or(operand)? else {
                    return Err(operand);
                };
                let index = index as usize;
                if index >= LOCAL_COUNT {
                    return Err(operand);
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
                if *pc > words.len() {
                    return Err(operand);
                }
                if value.tag == 0x2a {
                    if !value.as_f32().is_finite() {
                        return Err(Rejection::NonfiniteConstant);
                    }
                    Self::Constant(value.as_f32())
                } else if static_tag(value) || value.tag == 0x3e {
                    Self::TaggedConstant(value)
                } else {
                    return Err(Rejection::ConstantTag(value.tag));
                }
            }
            0x0f..=0x11 | 0xf8..=0xfa => {
                let to = *words.get(*pc).ok_or(operand)? as usize;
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
                let value = *words.get(*pc).ok_or(operand)?;
                *pc += 1;
                match word {
                    0x50 => Self::Constant(value as i32 as f32),
                    0x84 => Self::Debug { field: FILE, value },
                    0x85 => Self::Debug { field: LINE, value },
                    _ => Self::Drop(value as usize),
                }
            }
            _ => return Err(Rejection::Opcode(word)),
        };
        Ok(operation)
    }

    fn stack_effect(self) -> (usize, usize) {
        match self {
            Self::Argument(_)
            | Self::IsNullArgument(_)
            | Self::Local(_)
            | Self::Src
            | Self::Dot
            | Self::Field
            | Self::ListItem { .. }
            | Self::Constant(_)
            | Self::TaggedConstant(_)
            | Self::PushFlag => (0, 1),
            Self::SetLocal { keep, .. }
            | Self::SetArgument { keep, .. }
            | Self::SetDot { keep } => (1, usize::from(keep)),
            Self::ModifyLocal { .. } => (1, 0),
            Self::Call { count, .. } => (count, 1),
            Self::AdjustLocal { result, .. } => (0, usize::from(result.is_some())),
            Self::Compare(_) | Self::Binary(_) => (2, 1),
            Self::Negate | Self::Not | Self::IsNull => (1, 1),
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

struct ScalarInputs {
    values: [f32; VALUE_COUNT],
    numeric_args: u32,
    null_args: u32,
    writable_args: u32,
    dot_state: u32,
}

struct CallSite {
    at: usize,
    after: usize,
    resume: usize,
    kind: CallKind,
}

struct Program {
    source: CString,
    constants: Vec<f32>,
    arguments: u32,
    null_arguments: u32,
    mutable_arguments: u32,
    uses_dot: bool,
    uses_src: bool,
    tagged: bool,
    locals: u32,
    facts: Vec<Option<Facts>>,
    helpers: Vec<Helper>,
    calls: Vec<CallSite>,
}

impl Program {
    #[cfg(test)]
    fn lower(words: &[u32], word_limit: usize) -> Result<Self, Rejection> {
        Self::lower_world(words, word_limit, &[], &[])
    }

    fn lower_world(words: &[u32], word_limit: usize, mobs: &[u32], paths: &[String]) -> Result<Self, Rejection> {
        if words.is_empty() || words.len() > word_limit.min(MAX_WORDS) {
            return Err(Rejection::Size);
        }
        let mut decoded = vec![None; words.len()];
        let mut pc = 0;
        let mut instructions = 0;
        let mut edges = 0;
        while pc < words.len() {
            let start = pc;
            let mut op = Op::decode(words, &mut pc)?;
            // PushVal encodes mobs through a separate table. A generic
            // typepath already indexes the class table and only needs its tag.
            if let Op::TaggedConstant(ref mut value) = op {
                match value.tag {
                    0x08 => value.data = *mobs.get(value.data as usize)
                        .ok_or(Rejection::ConstantTag(0x08))?,
                    0x3e => {
                        let path = paths.get(value.data as usize)
                            .ok_or(Rejection::ConstantTag(0x3e))?;
                        value.tag = super::state::class_type_tag(path);
                    }
                    _ => {}
                }
            }
            let mut end = pc;
            if let Op::Argument(argument) = op {
                if words.get(pc) == Some(&0x9e) {
                    op = Op::IsNullArgument(argument);
                    pc += 1;
                } else if let Some(index) = IndexOperand::decode(words, &mut end) {
                    // The two pure loads are replayed together on a guard failure.
                    op = Op::ListItem { argument, index };
                    pc = end;
                }
            }
            instructions += 1;
            edges += op.successors(pc).into_iter().flatten().count();
            if instructions > MAX_INSTRUCTIONS {
                return Err(Rejection::Instructions);
            }
            if edges > MAX_CFG_EDGES {
                return Err(Rejection::ControlFlow);
            }
            decoded[start] = Some((op, pc));
        }
        let mut facts = vec![None; words.len()];
        facts[0] = Some(Facts {
            depth: 0,
            written: 0,
        });
        let mut pending = VecDeque::from([0]);
        let mut arguments = 0;
        let mut null_arguments = 0;
        let mut mutable_arguments = 0;
        let mut uses_dot = false;
        let mut uses_src = false;
        let mut tagged = false;
        let mut locals = 0;
        let mut uses_helpers = false;
        let mut has_scalar_work = false;
        while let Some(pc) = pending.pop_front() {
            let Facts { depth, mut written } = facts[pc].ok_or(Rejection::InvalidTarget)?;
            let (op, next) = decoded[pc].ok_or(Rejection::InvalidTarget)?;
            let (pops, pushes) = op.stack_effect();
            let depth = depth.checked_sub(pops).ok_or(Rejection::StackShape)? + pushes;
            if depth > STACK_COUNT {
                return Err(Rejection::StackShape);
            }
            match op {
                Op::Argument(index) => arguments |= 1 << index,
                Op::IsNullArgument(index) => null_arguments |= 1 << index,
                Op::SetArgument { index, .. } => mutable_arguments |= 1 << index,
                Op::Dot | Op::SetDot { .. } => uses_dot = true,
                Op::Src => {
                    uses_src = true;
                    tagged = true;
                }
                Op::TaggedConstant(_) => tagged = true,
                Op::Field => uses_helpers = true,
                Op::ListItem { index, .. } => {
                    uses_helpers = true;
                    match index {
                        IndexOperand::Argument(index) => arguments |= 1 << index,
                        IndexOperand::Local(index) if written & (1 << index) == 0 => {
                            return Err(Rejection::UninitializedLocal);
                        }
                        _ => {}
                    }
                }
                Op::Local(index)
                | Op::ModifyLocal { index, .. }
                | Op::AdjustLocal { index, .. }
                    if written & (1 << index) == 0 =>
                {
                    return Err(Rejection::UninitializedLocal);
                }
                Op::SetLocal { index, .. } => {
                    written |= 1 << index;
                    locals |= 1 << index;
                }
                _ => {}
            }
            has_scalar_work |= matches!(
                op,
                Op::Binary(_)
                    | Op::Compare(_)
                    | Op::ModifyLocal { .. }
                    | Op::AdjustLocal { .. }
                    | Op::Field
                    | Op::ListItem { .. }
                    | Op::Negate
                    | Op::Not
                    | Op::Jump { checked: true, .. }
            );
            for dest in op.successors(next).into_iter().flatten() {
                decoded
                    .get(dest)
                    .and_then(Option::as_ref)
                    .ok_or(Rejection::InvalidTarget)?;
                match &mut facts[dest] {
                    Some(fact) => {
                        if fact.depth != depth {
                            return Err(Rejection::StackShape);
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
        if !has_scalar_work {
            return Err(Rejection::NoScalarWork);
        }
        if !loop_paths_are_checked(&decoded, &facts) {
            return Err(Rejection::UncheckedCycle);
        }

        let mut constants = Vec::new();
        let mut helpers = Vec::new();
        let mut source = String::new();
        if uses_helpers || tagged {
            source.push_str(
                "extern \"c\" U32 ChaplainCallback(U8 *state, U32 site, F32 index, F32 *out, U64 left, U64 right);\n",
            );
        }
        source.push_str("U32 ChaplainEntry(F32 *v, U32 *c, U8 *state, U64 *t, F32 *constants) {\n  F32 temp;\n");
        let mut calls = Vec::new();
        for (at, (op, fact)) in decoded.iter().zip(&facts).enumerate() {
            if let (Some((Op::Call { kind, .. }, after)), Some(_)) = (op, fact) {
                // Leave the actual discard to the VM because it may release a reference.
                let resume = if words.get(*after) == Some(&0x51)
                    && matches!(decoded[*after], Some((Op::Drop(1), _)))
                {
                    *after + 1
                } else {
                    *after
                };
                calls.push(CallSite {
                    at,
                    after: *after,
                    resume,
                    kind: *kind,
                });
                let _ = writeln!(source, "  if (c[{ENTRY_PC}] == {after}) goto L{after};");
                if resume != *after {
                    let _ = writeln!(source, "  if (c[{ENTRY_PC}] == {resume}) goto L{resume};");
                }
            }
        }
        for (pc, (decoded, fact)) in decoded.into_iter().zip(&facts).enumerate() {
            if let (Some((op, next)), Some(fact)) = (decoded, fact) {
                emit(
                    &mut source,
                    &mut constants,
                    &mut helpers,
                    null_arguments | mutable_arguments,
                    tagged,
                    op,
                    pc,
                    next,
                    fact.depth,
                );
            }
        }
        source.push_str("}\n");
        if source.len() > MAX_SOURCE_BYTES {
            return Err(Rejection::SourceSize);
        }
        Ok(Self {
            source: CString::new(source).map_err(|_| Rejection::Compiler)?,
            constants,
            arguments,
            null_arguments,
            mutable_arguments,
            uses_dot,
            uses_src,
            tagged,
            locals,
            helpers,
            calls,
            facts,
        })
    }

    fn inputs(
        &self,
        frame: &Frame,
        stack: &[Val],
        entry: usize,
        mut tags: Option<&mut TagLane>,
    ) -> Option<ScalarInputs> {
        let Facts { depth, written } = *self.facts.get(entry)?.as_ref()?;
        if stack.len() != depth {
            return None;
        }
        let mut values = [0.0; VALUE_COUNT];
        let mut numeric_args = 0;
        let mut null_args = 0;
        let mut writable_args = 0;
        let mut dot_state = 0;
        if self.uses_dot && matches!(frame.dot.tag, 0 | 0x2a) {
            dot_state |= DOT_WRITABLE;
            if let Some(number) = finite_number(frame.dot) {
                values[DOT] = number;
                dot_state |= DOT_NUMERIC;
            }
        }
        if self.uses_src {
            let src = live_val(frame, frame.src);
            if let Some(number) = finite_number(src) {
                values[SRC] = number;
            } else if static_tag(src) || src.tag == 0x2a || frame_reference(src) {
                tags.as_deref_mut()?[SRC] = pack_tag(src);
            } else {
                return None;
            }
        }
        let deferred_args = self.null_arguments | self.mutable_arguments;
        let vector_args = frame.args_list.get().is_none();
        let mut arguments = self.arguments | deferred_args;
        while arguments != 0 {
            let i = arguments.trailing_zeros() as usize;
            let mask = 1 << i;
            arguments &= !mask;
            let arg = frame.argument(i);
            if self.mutable_arguments & mask != 0
                && vector_args
                && i < frame.args.len()
                && matches!(arg.tag, 0 | 0x2a)
            {
                writable_args |= mask;
            }
            if self.null_arguments & mask != 0
                && super::execute::is_null_value(frame, live_val(frame, arg))
            {
                null_args |= mask;
            }
            if self.arguments & mask != 0 {
                let arg = if tags.is_some() {
                    live_val(frame, arg)
                } else {
                    arg
                };
                if let Some(number) = finite_number(arg) {
                    numeric_args |= mask;
                    values[i] = number;
                } else if let Some(tags) = tags.as_deref_mut() {
                    if !(static_tag(arg) || arg.tag == 0x2a || vector_args && frame_reference(arg))
                    {
                        return None;
                    }
                    tags[i] = pack_tag(arg);
                } else if deferred_args & mask == 0 {
                    return None;
                }
            }
        }
        let mut locals = self.locals | written;
        while locals != 0 {
            let i = locals.trailing_zeros() as usize;
            let mask = 1 << i;
            locals &= !mask;
            let value = *frame.locals.get(i)?;
            if self.locals & mask != 0 && !matches!(value.tag, 0x00 | 0x2a) {
                return None;
            }
            if written & mask != 0 {
                values[LOCALS + i] = finite_number(value)?;
            }
        }
        for (i, operand) in stack.iter().enumerate() {
            if let Some(number) = finite_number(*operand) {
                values[STACK + i] = number;
            } else if let Some(tags) = tags.as_deref_mut()
                && (static_tag(*operand) || operand.tag == 0x2a)
            {
                // Returned references may be owned solely by the operand stack.
                // Leave those continuations to the interpreter.
                tags[STACK + i] = pack_tag(*operand);
            } else {
                return None;
            }
        }
        values[LIMIT] = f32::MAX;
        Some(ScalarInputs {
            values,
            numeric_args,
            null_args,
            writable_args,
            dot_state,
        })
    }
}

fn static_tag(value: Val) -> bool {
    matches!(value.tag, 0 | 0x06 | 0x08..=0x0b | 0x20)
}

fn frame_reference(value: Val) -> bool {
    matches!(value.tag, 0x28 | 0x29)
}

// Zero selects the F32 lane. Other words hold the BYOND tag and 32-bit payload.
fn pack_tag(value: Val) -> u64 {
    ((u64::from(value.tag) + 1) << 32) | u64::from(value.data)
}

fn unpack_value(tag: u64, number: f32) -> Val {
    if tag == 0 {
        Val::num(number)
    } else {
        Val {
            tag: ((tag >> 32) - 1) as u8,
            data: tag as u32,
        }
    }
}

fn finite_number(value: Val) -> Option<f32> {
    let number = value.as_f32();
    (value.tag == 0x2a && number.is_finite()).then_some(number)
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
    helpers: &mut Vec<Helper>,
    deferred_args: u32,
    tagged: bool,
    op: Op,
    pc: usize,
    next: usize,
    depth: usize,
) {
    let top = STACK + depth.saturating_sub(1);
    let lhs = STACK + depth.saturating_sub(2);
    let push = STACK + depth;
    let _ = writeln!(source, "L{pc}:");
    if tagged {
        match op {
            Op::Binary(_) | Op::Compare("<" | ">" | "<=" | ">=") => {
                let _ = writeln!(source, "  if (t[{lhs}] || t[{top}]) return {pc};");
            }
            Op::SetLocal { .. }
            | Op::SetArgument { .. }
            | Op::SetDot { .. }
            | Op::ModifyLocal { .. }
            | Op::Negate => {
                let _ = writeln!(source, "  if (t[{top}]) return {pc};");
            }
            _ => {}
        }
    }
    let _ = match op {
        Op::Argument(index) if tagged => {
            writeln!(source, "  v[{push}] = v[{index}]; t[{push}] = t[{index}];")
        }
        Op::Argument(index) => {
            emit_numeric_arg_guard(source, pc, index, deferred_args);
            writeln!(source, "  v[{push}] = v[{index}];")
        }
        Op::Src => writeln!(source, "  v[{push}] = v[{SRC}]; t[{push}] = t[{SRC}];"),
        Op::IsNullArgument(index) => writeln!(
            source,
            "  v[{push}] = (c[{NULL_ARGS}] & {}) != 0;",
            1_u32 << index
        ),
        Op::Local(index) => writeln!(source, "  v[{push}] = v[{}];", LOCALS + index),
        Op::Dot => writeln!(
            source,
            "  if (!(c[{DOT_STATE}] & {DOT_NUMERIC})) return {pc}; v[{push}] = v[{DOT}];"
        ),
        Op::Field => {
            let site = helpers.len();
            helpers.push(Helper::Field(pc));
            writeln!(
                source,
                "  if (!ChaplainCallback(state, {site}, 0, &v[{push}], 0, 0)) return {pc};"
            )
        }
        Op::Call { .. } => writeln!(
            source,
            "  if (c[{FUEL}] == 0) return {pc}; c[{FUEL}] -= 1; return {};",
            CALL_BASE + pc as u32
        ),
        Op::ListItem { argument, index } => {
            let site = helpers.len();
            helpers.push(Helper::ListArgument(argument));
            let (buffer, index) = match index {
                IndexOperand::Argument(index) => {
                    if tagged {
                        let _ = writeln!(source, "  if (t[{index}]) return {pc};");
                    } else {
                        emit_numeric_arg_guard(source, pc, index, deferred_args);
                    }
                    ("v", index)
                }
                IndexOperand::Local(index) => ("v", LOCALS + index),
                IndexOperand::Constant(value) => {
                    let index = constants.len();
                    constants.push(value);
                    ("constants", index)
                }
            };
            writeln!(
                source,
                "  if (!ChaplainCallback(state, {site}, {buffer}[{index}], &v[{push}], 0, 0)) return {pc};"
            )
        }
        Op::Constant(value) => {
            let index = constants.len();
            constants.push(value);
            writeln!(source, "  v[{push}] = constants[{index}];")
        }
        Op::TaggedConstant(value) => writeln!(source, "  t[{push}] = {};", pack_tag(value)),
        Op::SetLocal { index, .. } => writeln!(
            source,
            "  v[{}] = v[{top}]; c[{WRITTEN}] |= {};",
            LOCALS + index,
            1_u32 << index
        ),
        Op::SetArgument { index, .. } => {
            let mask = 1_u32 << index;
            let _ = writeln!(
                source,
                "  if (!(c[{WRITABLE_ARGS}] & {mask})) return {pc};\n  v[{index}] = v[{top}]; c[{WRITTEN_ARGS}] |= {mask};\n  c[{NUMERIC_ARGS}] |= {mask}; c[{NULL_ARGS}] &= {};",
                !mask
            );
            if tagged {
                writeln!(source, "  t[{index}] = 0;")
            } else {
                Ok(())
            }
        }
        Op::SetDot { .. } => writeln!(
            source,
            "  if (!(c[{DOT_STATE}] & {DOT_WRITABLE})) return {pc}; v[{DOT}] = v[{top}]; c[{DOT_STATE}] = {};",
            DOT_NUMERIC | DOT_WRITABLE | DOT_WRITTEN
        ),
        Op::Binary(symbol) => emit_binary(source, pc, symbol, lhs, top),
        Op::ModifyLocal { index, symbol } => {
            let _ = emit_binary(source, pc, symbol, LOCALS + index, top);
            writeln!(source, "  c[{WRITTEN}] |= {};", 1_u32 << index)
        }
        Op::AdjustLocal {
            index,
            delta,
            result,
        } => {
            let local = LOCALS + index;
            let constant = constants.len();
            constants.push(delta);
            if result == Some(false) {
                let _ = writeln!(source, "  v[{push}] = v[{local}];");
            }
            let _ = writeln!(
                source,
                "  v[{local}] = v[{local}] + constants[{constant}]; c[{WRITTEN}] |= {};",
                1_u32 << index
            );
            if result == Some(true) {
                writeln!(source, "  v[{push}] = v[{local}];")
            } else {
                Ok(())
            }
        }
        Op::Compare(symbol @ ("==" | "!=")) if tagged => {
            let site = helpers.len();
            helpers.push(Helper::Equal {
                negate: symbol == "!=",
            });
            writeln!(
                source,
                "  if (t[{lhs}] || t[{top}]) {{\n    if (!ChaplainCallback(state, {site}, v[{top}], &v[{lhs}], t[{lhs}], t[{top}])) return {pc};\n    c[{FLAG}] = v[{lhs}] != 0.0; t[{lhs}] = 0;\n  }} else {{ c[{FLAG}] = v[{lhs}] {symbol} v[{top}]; v[{lhs}] = c[{FLAG}]; }}"
            )
        }
        Op::Compare(symbol) => writeln!(
            source,
            "  c[{FLAG}] = v[{lhs}] {symbol} v[{top}]; v[{lhs}] = c[{FLAG}];"
        ),
        Op::Negate => writeln!(source, "  v[{top}] = -v[{top}];"),
        Op::Not | Op::IsNull | Op::SetFlag if tagged => {
            let site = helpers.len();
            let helper = match op {
                Op::Not => Helper::Truth {
                    negate: true,
                    scratch: false,
                },
                Op::SetFlag => Helper::Truth {
                    negate: false,
                    scratch: true,
                },
                _ => Helper::IsNull,
            };
            helpers.push(helper);
            let _ = writeln!(
                source,
                "  if (t[{top}]) {{\n    if (!ChaplainCallback(state, {site}, v[{top}], &temp, t[{top}], 0)) return {pc};"
            );
            if matches!(op, Op::SetFlag) {
                writeln!(
                    source,
                    "    c[{FLAG}] = temp != 0.0;\n  }} else {{ c[{FLAG}] = v[{top}] != 0.0; }}"
                )
            } else if matches!(op, Op::Not) {
                writeln!(
                    source,
                    "    v[{top}] = temp; t[{top}] = 0;\n  }} else {{ v[{top}] = v[{top}] == 0.0; }}"
                )
            } else {
                writeln!(
                    source,
                    "    v[{top}] = temp; t[{top}] = 0;\n  }} else {{ v[{top}] = 0.0; }}"
                )
            }
        }
        Op::Not => writeln!(source, "  v[{top}] = (v[{top}] == 0.0);"),
        Op::IsNull => writeln!(source, "  v[{top}] = 0.0;"),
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
        Op::ReturnValue => {
            if tagged {
                let _ = writeln!(source, "  t[{RESULT}] = t[{top}];");
            }
            writeln!(source, "  v[{RESULT}] = v[{top}]; return {RETURN_VALUE};")
        }
    };
    if tagged
        && matches!(
            op,
            Op::Local(_)
                | Op::Dot
                | Op::Field
                | Op::ListItem { .. }
                | Op::Constant(_)
                | Op::IsNullArgument(_)
                | Op::PushFlag
                | Op::AdjustLocal {
                    result: Some(_),
                    ..
                }
        )
    {
        let _ = writeln!(source, "  t[{push}] = 0;");
    }
}

fn emit_numeric_arg_guard(source: &mut String, pc: usize, index: usize, deferred_args: u32) {
    let mask = 1_u32 << index;
    if deferred_args & mask != 0 {
        let _ = writeln!(source, "  if (!(c[{NUMERIC_ARGS}] & {mask})) return {pc};");
    }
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
    use super::{
        Backend, CALL_BASE, CONTROL_COUNT, DEFAULT_WORD_LIMIT, ENTRY_PC, FUEL, Helper, LIMIT,
        MAX_CFG_EDGES, MAX_INSTRUCTIONS, MAX_WORDS, NULL_ARGS, NUMERIC_ARGS, Program, RESULT,
        RETURN_VALUE, Rejection, STACK, VALUE_COUNT, WRITABLE_ARGS, WRITTEN_ARGS,
    };
    use crate::bytecode::{AM_ARG, AM_LOCAL, AM_SRC};
    use std::{path::Path, ptr, sync::Mutex};

    static COMPILER_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn validates_instruction_targets_and_requires_checked_cycles() {
        assert!(matches!(
            Program::lower(&[0x50, 1, 0x0f, 1], DEFAULT_WORD_LIMIT),
            Err(super::Rejection::InvalidTarget)
        ));
        assert!(Program::lower(&[0x0f, 0], DEFAULT_WORD_LIMIT).is_err());
        assert!(Program::lower(&[0xf8, 0], DEFAULT_WORD_LIMIT).is_ok());
    }

    #[test]
    fn rejects_different_stack_depths_and_locals_not_initialized_on_every_path() {
        assert!(Program::lower(&[0x10, 6, 0x50, 1, 0x0f, 6, 0x00], DEFAULT_WORD_LIMIT).is_err());
        assert!(
            Program::lower(&[0x10, 7, 0x50, 1, 0x34, AM_LOCAL, 0, 0x33, AM_LOCAL, 0, 0x12], DEFAULT_WORD_LIMIT)
                .is_err()
        );
    }

    #[test]
    fn list_read_fusion_guards_only_the_index_and_rejects_jumps_inside() {
        let body = [0x33, AM_ARG, 0, 0x33, AM_ARG, 1, 0x7b, 0x12];
        let program = Program::lower(&body, DEFAULT_WORD_LIMIT).unwrap();
        assert_eq!(program.arguments, 1 << 1);
        assert!(matches!(
            program.helpers.as_slice(),
            [Helper::ListArgument(0)]
        ));
        let mut branch_into_read = vec![0x10, 5];
        branch_into_read.extend(body);
        assert!(Program::lower(&branch_into_read, DEFAULT_WORD_LIMIT).is_err());
    }

    #[test]
    fn larger_bodies_still_reject_excessive_instruction_and_edge_counts() {
        let words = vec![0x51; MAX_INSTRUCTIONS + 1];
        assert!(matches!(
            Program::lower(&words, MAX_WORDS),
            Err(Rejection::Instructions)
        ));
        let branches = [0x10, 0].repeat(MAX_CFG_EDGES / 2 + 1);
        assert!(matches!(
            Program::lower(&branches, MAX_WORDS),
            Err(Rejection::ControlFlow)
        ));
    }

    #[test]
    #[ignore = "requires RUSTYOND_CHAPLAIN pointing to a built compiler library"]
    fn generated_code_executes_a_larger_bounded_body() {
        let _active = COMPILER_TEST_LOCK.lock().unwrap();
        let path = std::env::var_os("RUSTYOND_CHAPLAIN").expect("path to the Stage 0 library");
        let backend = Backend::open(Path::new(&path)).unwrap();
        let mut words = vec![0x33, AM_ARG, 0];
        words.extend([0x50, 1, 0x3e].repeat(110));
        words.push(0x12);
        assert!(matches!(Program::lower(&words, DEFAULT_WORD_LIMIT), Err(Rejection::Size)));
        let compiled = backend.compile(Program::lower(&words, MAX_WORDS).unwrap()).unwrap();
        let mut values = [0.0; VALUE_COUNT];
        let mut control = [0; CONTROL_COUNT];
        values[0] = 2.0;
        values[LIMIT] = f32::MAX;
        // SAFETY: the generated function uses the live numeric, control and constant buffers.
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::null(),
                ptr::null_mut(),
                compiled.program.constants.as_ptr(),
            )
        };
        assert_eq!(status, RETURN_VALUE);
        assert_eq!(values[RESULT].to_bits(), 112.0_f32.to_bits());
    }

    #[test]
    #[ignore = "requires RUSTYOND_CHAPLAIN pointing to a built compiler library"]
    fn generated_code_resumes_at_verified_global_call_successor() {
        let _active = COMPILER_TEST_LOCK.lock().unwrap();
        let path = std::env::var_os("RUSTYOND_CHAPLAIN").expect("path to the Stage 0 library");
        let backend = Backend::open(Path::new(&path)).unwrap();
        let words = [
            0x33, AM_ARG, 0, 0x50, 1, 0x3e, 0x30, 1, 7, 0x33, AM_ARG, 0, 0x3f, 0x12,
        ];
        let compiled = backend.compile(Program::lower(&words, DEFAULT_WORD_LIMIT).unwrap()).unwrap();
        let mut values = [0.0; VALUE_COUNT];
        let mut control = [0; CONTROL_COUNT];
        values[0] = 16_777_216.0;
        values[LIMIT] = f32::MAX;
        control[FUEL] = 2;
        // SAFETY: the module's validated scalar function uses both live buffers and no helper.
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::null(),
                ptr::null_mut(),
                compiled.program.constants.as_ptr(),
            )
        };
        assert_eq!(status, CALL_BASE + 6);
        assert_eq!(control[FUEL], 1);
        assert_eq!(values[STACK].to_bits(), values[0].to_bits());
        control[ENTRY_PC] = 9;
        // Model a callee that returned its argument, leaving the same numeric stack slot.
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::null(),
                ptr::null_mut(),
                compiled.program.constants.as_ptr(),
            )
        };
        assert_eq!(status, RETURN_VALUE);
        assert_eq!(values[RESULT].to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    #[ignore = "requires RUSTYOND_CHAPLAIN pointing to a built compiler library"]
    fn generated_code_resumes_after_the_vm_discards_a_call_result() {
        let _active = COMPILER_TEST_LOCK.lock().unwrap();
        let path = std::env::var_os("RUSTYOND_CHAPLAIN").expect("path to the Stage 0 library");
        let backend = Backend::open(Path::new(&path)).unwrap();
        let words = [0x30, 0, 7, 0x51, 0x50, 9, 0x50, 3, 0x3e, 0x12];
        let compiled = backend.compile(Program::lower(&words, DEFAULT_WORD_LIMIT).unwrap()).unwrap();
        assert_eq!(compiled.program.calls[0].after, 3);
        assert_eq!(compiled.program.calls[0].resume, 4);
        let mut values = [0.0; VALUE_COUNT];
        let mut control = [0; CONTROL_COUNT];
        values[LIMIT] = f32::MAX;
        control[FUEL] = 1;
        control[ENTRY_PC] = 4;
        // SAFETY: the validated post-discard entry expects an empty operand stack.
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::null(),
                ptr::null_mut(),
                compiled.program.constants.as_ptr(),
            )
        };
        assert_eq!(status, RETURN_VALUE);
        assert_eq!(values[RESULT], 12.0);
    }

    #[test]
    #[ignore = "requires RUSTYOND_CHAPLAIN pointing to a built compiler library"]
    fn generated_code_updates_default_argument_shadow() {
        let _active = COMPILER_TEST_LOCK.lock().unwrap();
        let path = std::env::var_os("RUSTYOND_CHAPLAIN").expect("path to the Stage 0 library");
        let backend = Backend::open(Path::new(&path)).unwrap();
        let words = [
            0x33, AM_ARG, 0, 0x9e, 0x0d, 0x11, 12, 0x50, 7, 0x34, AM_ARG, 0, 0x33, AM_ARG, 0, 0x50,
            2, 0x3e, 0x12,
        ];
        let compiled = backend.compile(Program::lower(&words, DEFAULT_WORD_LIMIT).unwrap()).unwrap();
        let mut values = [0.0; VALUE_COUNT];
        values[LIMIT] = f32::MAX;
        for writable in [true, false] {
            let mut control = [0; CONTROL_COUNT];
            control[FUEL] = 2;
            control[NULL_ARGS] = 1;
            control[WRITABLE_ARGS] = u32::from(writable);
            values[0] = 0.0;
            // SAFETY: both live buffers match the validated function and it uses no helper.
            let status = unsafe {
                (compiled.entry)(
                    values.as_mut_ptr(),
                    control.as_mut_ptr(),
                    ptr::null(),
                    ptr::null_mut(),
                    compiled.program.constants.as_ptr(),
                )
            };
            if writable {
                assert_eq!(status, RETURN_VALUE);
                assert_eq!(values[RESULT], 9.0);
                assert_eq!(values[0], 7.0);
                assert_eq!(control[WRITTEN_ARGS], 1);
                assert_eq!(control[NULL_ARGS], 0);
                assert_eq!(control[NUMERIC_ARGS], 1);
            } else {
                assert_eq!(status, 9);
                assert_eq!(values[STACK], 7.0);
                assert_eq!(values[0], 0.0);
                assert_eq!(control[WRITTEN_ARGS], 0);
            }
        }
    }

    #[test]
    #[ignore = "requires RUSTYOND_CHAPLAIN pointing to a built compiler library"]
    fn generated_code_preserves_a_tagged_payload() {
        let _active = COMPILER_TEST_LOCK.lock().unwrap();
        let path = std::env::var_os("RUSTYOND_CHAPLAIN").expect("path to the Stage 0 library");
        let backend = Backend::open(Path::new(&path)).unwrap();
        let words = [0x50, 1, 0x50, 1, 0x3e, 0x51, 0x60, 0x1206, 0x3456, 0x12];
        let compiled = backend.compile(Program::lower(&words, DEFAULT_WORD_LIMIT).unwrap()).unwrap();
        let mut values = [0.0; VALUE_COUNT];
        values[LIMIT] = f32::MAX;
        let mut control = [0; CONTROL_COUNT];
        let mut tags = [0; super::SRC + 1];
        // SAFETY: the function uses the three live buffers and has no callback.
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::null(),
                tags.as_mut_ptr(),
                compiled.program.constants.as_ptr(),
            )
        };
        assert_eq!(status, RETURN_VALUE);
        let value = super::unpack_value(tags[RESULT], values[RESULT]);
        assert_eq!(value.tag, 0x06);
        assert_eq!(value.data, 0x123456);
    }

    #[test]
    #[ignore = "requires RUSTYOND_CHAPLAIN pointing to a built compiler library"]
    fn generated_code_preserves_the_frame_source() {
        let _active = COMPILER_TEST_LOCK.lock().unwrap();
        let path = std::env::var_os("RUSTYOND_CHAPLAIN").expect("path to the Stage 0 library");
        let backend = Backend::open(Path::new(&path)).unwrap();
        let words = [0x50, 1, 0x50, 1, 0x3e, 0x51, 0x33, AM_SRC, 0x12];
        let compiled = backend.compile(Program::lower(&words, DEFAULT_WORD_LIMIT).unwrap()).unwrap();
        let src = super::Val { tag: 0x29, data: 0x1234 };
        let mut values = [0.0; VALUE_COUNT];
        values[LIMIT] = f32::MAX;
        let mut control = [0; CONTROL_COUNT];
        let mut tags = [0; super::SRC + 1];
        tags[super::SRC] = super::pack_tag(src);
        // SAFETY: the generated function copies the source tag and payload without dereferencing it.
        let status = unsafe {
            (compiled.entry)(
                values.as_mut_ptr(),
                control.as_mut_ptr(),
                ptr::null(),
                tags.as_mut_ptr(),
                compiled.program.constants.as_ptr(),
            )
        };
        assert_eq!(status, RETURN_VALUE);
        assert_eq!(super::unpack_value(tags[RESULT], values[RESULT]), src);
    }
}
