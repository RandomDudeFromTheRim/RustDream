#!/usr/bin/env python3
"""Generate src/opcodes.rs from dmasm/src/instructions.rs.

OpKind lists only the operand kinds some opcode uses, so the output builds
without dead-code warnings.
"""
import re
import sys

# usage: gen_opcodes.py <dmasm checkout>/src/instructions.rs [out=src/opcodes.rs]
import sys as _sys, os as _os
SRC = _sys.argv[1]
OUT = _sys.argv[2] if len(_sys.argv) > 2 else _os.path.join(_os.path.dirname(_os.path.abspath(__file__)), "..", "..", "src", "opcodes.rs")

TYPE_MAP = {
    "u32": "U32",
    "i32": "I32",
    "f32": "F32",
    "Label": "Label",
    "Proc": "Proc",
    "DMString": "DmString",
    "Value": "Value",
    "Variable": "Variable",
    "IsInParams": "Opaque",
    "SwitchParams": "Opaque",
    "PickSwitchParams": "Opaque",
    "SwitchRangeParams": "Opaque",
    "PickProbParams": "Opaque",
    "TypeFilter": "Opaque",
    "function": "Opaque",
    "other": "Opaque",
}

# Entries dmasm lacks or gets wrong, from the 516.1667 handler table
# (../byond-re/ghidra/annotated/interp/OPCODES.md). They replace or add to the parsed rows.
OVERRIDES = {
    0x006: ("OutputSoundOld", []),
    0x026: ("SpawnProcCall", ["U32"]),
    0x04f: ("NotFlag", []),
    0x09c: ("Nop", []),
    0x09d: ("InputMode0", ["U32", "U32", "U32"]),
    0x0bd: ("ToNull", []),
    0x0ce: ("SpawnArgList", []),
    0x0d5: ("SoundSendLegacy", ["U32"]),
    0x0d6: ("SoundDatumSendLegacy", []),
    0x0d8: ("BadInstruction", []),
    0x17e: ("KeyValueIter", ["Variable"]),
}

line_re = re.compile(r"^\s*0x([0-9a-fA-F]+)\s*=\s*(\w+)\s*(?:\((.*)\))?\s*,?\s*(?://.*)?$")


def main():
    entries = []
    with open(SRC, encoding="utf-8", errors="replace") as f:
        for line in f:
            m = line_re.match(line)
            if not m:
                continue
            op = int(m.group(1), 16)
            name = m.group(2)
            params = m.group(3)
            kinds = []
            if params:
                # split on commas, take the type after the last ':'
                for part in params.split(","):
                    part = part.strip()
                    if not part:
                        continue
                    typ = part.split(":")[-1].strip()
                    kinds.append(TYPE_MAP.get(typ, "Opaque"))
            entries.append((op, name, kinds))

    table = {op: (name, kinds) for op, name, kinds in entries}
    table.update(OVERRIDES)
    entries = [(op, name, kinds) for op, (name, kinds) in sorted(table.items())]

    lines = []
    lines.append("// Generated from dmasm/src/instructions.rs — do not edit by hand.")
    lines.append("#[derive(Copy, Clone, PartialEq, Eq, Debug)]")
    order = ["U32", "I32", "F32", "Label", "Proc", "DmString", "Value", "Variable", "Opaque"]
    used = {k for _, _, kinds in entries for k in kinds}
    lines.append("pub enum OpKind { " + ", ".join(k for k in order if k in used) + " }")
    lines.append("")
    lines.append("pub fn opcode(op: u32) -> Option<(&'static str, &'static [OpKind])> {")
    lines.append("    match op {")
    for op, name, kinds in entries:
        arr = ", ".join(f"OpKind::{k}" for k in kinds)
        lines.append(f"        0x{op:03x} => Some((\"{name}\", &[{arr}])),")
    lines.append("        _ => None,")
    lines.append("    }")
    lines.append("}")
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"wrote {len(entries)} opcodes to {OUT}")


if __name__ == "__main__":
    main()
