//! Bytecode operands, access modifiers, and instruction disassembly.

use crate::opcodes::{opcode, OpKind};

pub(crate) const AM_USR: u32 = 0xFFCD;
pub(crate) const AM_SRC: u32 = 0xFFCE;
pub(crate) const AM_ARGS: u32 = 0xFFCF;
pub(crate) const AM_DOT: u32 = 0xFFD0;
pub(crate) const AM_PTR_DEREF: u32 = 0xFFD5;
pub(crate) const AM_CACHE: u32 = 0xFFD8;
pub(crate) const AM_ARG: u32 = 0xFFD9;
pub(crate) const AM_LOCAL: u32 = 0xFFDA;
pub(crate) const AM_GLOBAL: u32 = 0xFFDB;
pub(crate) const AM_SET_CACHE: u32 = 0xFFDC;
pub(crate) const AM_DYNAMIC_PROC: u32 = 0xFFDD;
pub(crate) const AM_DYNAMIC_VERB: u32 = 0xFFDE;
pub(crate) const AM_STATIC_PROC: u32 = 0xFFDF;
pub(crate) const AM_STATIC_VERB: u32 = 0xFFE0;
pub(crate) const AM_CACHE_KEY: u32 = 0xFFE3;
pub(crate) const AM_CACHE_INDEX: u32 = 0xFFE4;
pub(crate) const AM_WORLD: u32 = 0xFFE5;
pub(crate) const AM_NULL: u32 = 0xFFE6;
pub(crate) const AM_INITIAL: u32 = 0xFFE7;
pub(crate) const AM_IS_SAVED: u32 = 0xFFE8;
pub(crate) const AM_PTR_REF: u32 = 0xFFEF;
pub(crate) const AM_CALLER: u32 = 0xFFF0;
pub(crate) const AM_CALLEE: u32 = 0xFFF1;

pub(crate) fn is_access_modifier(v: u32) -> bool {
    (0xFFCD..=0xFFF1).contains(&v)
}

pub(crate) fn decode_variable(words: &[u32], i: &mut usize, out: &mut Vec<String>) -> bool {
    if *i >= words.len() {
        return false;
    }
    let w = words[*i];
    if !is_access_modifier(w) {
        *i += 1;
        let id = w & !0x1000_0000;
        out.push(format!("field[{id}]"));
        return true;
    }
    *i += 1;
    let name = match w {
        AM_USR => "usr",
        AM_SRC => "src",
        AM_ARGS => "args",
        AM_DOT => "dot",
        AM_CACHE => "cache",
        AM_CACHE_KEY => "cache_key",
        AM_CACHE_INDEX => "cache_index",
        AM_WORLD => "world",
        AM_NULL => "null",
        AM_CALLER => "caller",
        AM_CALLEE => "callee",
        _ => "",
    };
    match w {
        AM_ARG | AM_LOCAL => {
            if *i >= words.len() {
                return false;
            }
            let idx = words[*i];
            *i += 1;
            out.push(format!("{}({idx})", if w == AM_ARG { "arg" } else { "local" }));
            true
        }
        AM_GLOBAL => {
            if *i >= words.len() {
                return false;
            }
            let id = words[*i];
            *i += 1;
            out.push(format!("global[{id}]"));
            true
        }
        AM_SET_CACHE => {
            let mut sub = Vec::new();
            let a = decode_variable(words, i, &mut sub);
            let b = decode_variable(words, i, &mut sub);
            out.push(format!("set_cache({})", sub.join(", ")));
            a && b
        }
        AM_INITIAL | AM_IS_SAVED | AM_PTR_REF | AM_PTR_DEREF => {
            let label = match w {
                AM_INITIAL => "initial",
                AM_IS_SAVED => "is_saved",
                AM_PTR_REF => "ptr_ref",
                _ => "ptr_deref",
            };
            let mut sub = Vec::new();
            let ok = decode_variable(words, i, &mut sub);
            out.push(format!("{label}({})", sub.join(", ")));
            ok
        }
        AM_DYNAMIC_PROC | AM_DYNAMIC_VERB | AM_STATIC_PROC | AM_STATIC_VERB => {
            if *i >= words.len() {
                return false;
            }
            let id = words[*i];
            *i += 1;
            let label = match w {
                AM_DYNAMIC_PROC => "dynamic_proc",
                AM_DYNAMIC_VERB => "dynamic_verb",
                AM_STATIC_PROC => "static_proc",
                _ => "static_verb",
            };
            out.push(format!("{label}[{id}]"));
            true
        }
        _ => {
            if name.is_empty() {
                out.push(format!("var?0x{w:x}"));
                false
            } else {
                out.push(name.to_string());
                true
            }
        }
    }
}

pub(crate) fn decode_value(words: &[u32], i: &mut usize, out: &mut Vec<String>) -> bool {
    if *i + 1 >= words.len() {
        return false;
    }
    let tag_word = words[*i];
    let data_word = words[*i + 1];
    *i += 2;
    let tag = tag_word & 0xFF;
    let data = ((tag_word & 0xFF00) << 8) | data_word;
    if tag == 0x00 && data == 0 {
        out.push("null".into());
        return true;
    }
    if tag == 0x2A {
        if *i >= words.len() {
            return false;
        }
        let lower = words[*i];
        *i += 1;
        let bits = (data << 16) | lower;
        out.push(format!("{}", f32::from_bits(bits)));
        return true;
    }
    out.push(format!("val(tag=0x{tag:02x},data={data})"));
    true
}

pub(crate) fn disasm(words: &[u32]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut steps = 0usize;
    while i < words.len() && steps < 500 {
        steps += 1;
        let pc = i;
        let op = words[i];
        i += 1;
        let Some((name, kinds)) = opcode(op) else {
            out.push(format!("{pc:04x}: ??? 0x{op:x}"));
            break;
        };
        let mut args: Vec<String> = Vec::new();
        let mut ok = true;
        for k in kinds {
            match k {
                OpKind::U32 | OpKind::I32 | OpKind::F32 | OpKind::Label | OpKind::Proc
                | OpKind::DmString => {
                    if i >= words.len() {
                        ok = false;
                        break;
                    }
                    let v = words[i];
                    i += 1;
                    match k {
                        OpKind::Label => args.push(format!("->{v:x}")),
                        OpKind::DmString => args.push(format!("str[{}]", v & !0x1000_0000)),
                        OpKind::Proc => args.push(format!("proc[{v}]")),
                        _ => args.push(format!("{v}")),
                    }
                }
                OpKind::Value => {
                    if !decode_value(words, &mut i, &mut args) {
                        ok = false;
                        break;
                    }
                }
                OpKind::Variable => {
                    if !decode_variable(words, &mut i, &mut args) {
                        ok = false;
                        break;
                    }
                }
                OpKind::Opaque => {
                    // Opaque operands are still one bytecode word. They used to stop the
                    // disassembler at the first iterator/switch, hiding the rest of a proc.
                    if i < words.len() {
                        i += 1;
                    }
                    args.push("<opaque>".into());
                }
            }
        }
        out.push(format!("{pc:04x}: {name} {}", args.join(", ")));
        if !ok {
            break;
        }
    }
    out
}

