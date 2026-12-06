//! Hot DMB procedures retain a fixed-width operand record at each original word PC.
//! Branches, parked continuations, profiling and diagnostics keep using word offsets.

use std::cell::{Cell, OnceCell};

use crate::bytecode::*;
use super::state::{Frame, Val, Var, Vm, decode_value_val};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Src,
    Local(u32),
    Arg(u32),
    Global(u32),
    Field(u32),
    Cache,
    Dot,
    Usr,
}

impl Slot {
    pub(super) fn decode(words: &[u32], pc: &mut usize) -> Option<Self> {
        let token = *words.get(*pc)?;
        *pc += 1;
        Some(match token {
            AM_SRC => Self::Src,
            AM_CACHE => Self::Cache,
            AM_DOT => Self::Dot,
            AM_USR => Self::Usr,
            AM_LOCAL | AM_ARG | AM_GLOBAL => {
                let id = *words.get(*pc)?;
                *pc += 1;
                match token {
                    AM_LOCAL => Self::Local(id),
                    AM_ARG => Self::Arg(id),
                    _ => Self::Global(id),
                }
            }
            field if !is_access_modifier(field) => Self::Field(field & !0x1000_0000),
            _ => return None,
        })
    }

    #[inline]
    pub(super) fn read(self, vm: &Vm<'_>, f: &Frame) -> Result<Val, String> {
        let value = match self {
            Self::Src => f.src,
            Self::Usr => f.usr,
            Self::Dot => f.dot,
            Self::Cache => f.cache.get(),
            Self::Local(i) => f.locals.get(i as usize).copied().unwrap_or_else(Val::null),
            Self::Arg(i) => f.argument(i as usize),
            Self::Global(i) => {
                let v = f.globals.borrow().get(i as usize).copied().unwrap_or_else(Val::null);
                if v.tag == 0x52 {
                    return vm.read_var(f, &Var::Global(i as usize));
                }
                v
            }
            Self::Field(_) => return vm.read_var(f, &self.var()),
        };
        Ok(live_val(f, value))
    }

    #[inline]
    pub(super) fn var(self) -> Var {
        match self {
            Self::Src => Var::Src,
            Self::Cache => Var::Cache,
            Self::Dot => Var::Dot,
            Self::Usr => Var::Usr,
            Self::Local(n) => Var::Local(n as usize),
            Self::Arg(n) => Var::Arg(n as usize),
            Self::Global(n) => Var::Global(n as usize),
            Self::Field(id) => Var::Field(id),
        }
    }
}

#[inline]
pub(super) fn live_val(f: &Frame, v: Val) -> Val {
    if v.tag == 0x28 && f.lists().is_dead(v.data) {
        Val::null()
    } else {
        v
    }
}

#[derive(Clone, Copy)]
pub(super) enum Operands {
    Raw,
    Variable(Slot),
    Member(Slot, u32),
    Constant(Val),
    GlobalCall { argc: u32, proc: u32 },
}

#[derive(Clone, Copy)]
pub(super) struct Instruction {
    pub(super) next: u32,
    pub(super) operands: Operands,
}

impl Instruction {
    fn at(words: &[u32], start: usize) -> Self {
        let mut pc = start + 1;
        let operands = match words[start] {
            0x33 if words.get(pc) == Some(&AM_SET_CACHE) => {
                pc += 1;
                match (Slot::decode(words, &mut pc), Slot::decode(words, &mut pc)) {
                    (Some(base), Some(Slot::Field(field))) => Operands::Member(base, field),
                    _ => Operands::Raw,
                }
            }
            0x33..=0x35 => Slot::decode(words, &mut pc).map_or(Operands::Raw, Operands::Variable),
            0x50 if pc < words.len() => {
                let int = words[pc] as i32;
                pc += 1;
                Operands::Constant(Val::num(int as f32))
            }
            0x60 => {
                let value = decode_value_val(words, &mut pc);
                if pc > words.len() || matches!(value.tag, 0x08 | 0x29 | 0x3e) {
                    Operands::Raw
                } else {
                    Operands::Constant(value)
                }
            }
            0x30 if pc + 1 < words.len() => {
                let argc = words[pc];
                let proc = words[pc + 1];
                pc += 2;
                Operands::GlobalCall { argc, proc }
            }
            _ => Operands::Raw,
        };
        Self { next: pc as u32, operands }
    }
}

#[derive(Default)]
struct Procedure {
    entries: Cell<u8>,
    code: OnceCell<Box<[Instruction]>>,
}

pub(crate) struct Predecode {
    enabled: bool,
    procedures: OnceCell<Vec<Procedure>>,
    bytes: Cell<usize>,
}

impl Default for Predecode {
    fn default() -> Self {
        let enabled = !matches!(
            std::env::var("RUSTYOND_PREDECODE").as_deref(),
            Ok("0") | Ok("off") | Ok("false")
        );
        Self { enabled, procedures: OnceCell::new(), bytes: Cell::new(0) }
    }
}

impl Predecode {
    pub(super) fn instructions(&self, vm: &Vm<'_>, index: usize, words: &[u32]) -> Option<&[Instruction]> {
        if !self.enabled {
            return None;
        }
        let list = vm.procs.get(index)?.code;
        if !std::ptr::eq(vm.lists.get(list)?.as_slice(), words) {
            return None;
        }
        let slots = self
            .procedures
            .get_or_init(|| (0..vm.procs.len()).map(|_| Procedure::default()).collect());
        let slot = &slots[index];
        if let Some(code) = slot.code.get() {
            return Some(code);
        }
        const HOT: u8 = 16;
        const CAP: usize = 64 << 20;
        let hits = slot.entries.get().saturating_add(1);
        slot.entries.set(hits);
        let bytes = words.len().saturating_mul(size_of::<Instruction>());
        if hits < HOT || bytes > CAP.saturating_sub(self.bytes.get()) {
            return None;
        }
        self.bytes.set(self.bytes.get() + bytes);
        Some(slot.code.get_or_init(|| (0..words.len()).map(|pc| Instruction::at(words, pc)).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_predecodes_common_operands_and_excludes_special_constants() {
        let bits = 1.5f32.to_bits();
        let words = [
            0x33, AM_SET_CACHE, AM_SRC, 42,
            0x33, AM_LOCAL, 3,
            0x50, 7,
            0x60, 0x2a, bits >> 16, bits & 0xffff,
            0x60, 0x08, 1,
            0x30, 2, 9,
        ];
        let i0 = Instruction::at(&words, 0);
        assert_eq!(i0.next, 4);
        assert!(matches!(i0.operands, Operands::Member(Slot::Src, 42)));

        let i1 = Instruction::at(&words, 4);
        assert_eq!(i1.next, 7);
        assert!(matches!(i1.operands, Operands::Variable(Slot::Local(3))));

        let i2 = Instruction::at(&words, 7);
        assert_eq!(i2.next, 9);
        assert!(matches!(i2.operands, Operands::Constant(v) if v == Val::num(7.0)));

        let i3 = Instruction::at(&words, 9);
        assert_eq!(i3.next, 13);
        assert!(matches!(i3.operands, Operands::Constant(v) if v == Val::num(1.5)));

        let i4 = Instruction::at(&words, 13);
        assert!(matches!(i4.operands, Operands::Raw));

        let i5 = Instruction::at(&words, 16);
        assert_eq!(i5.next, 19);
        assert!(matches!(i5.operands, Operands::GlobalCall { argc: 2, proc: 9 }));
    }
}
