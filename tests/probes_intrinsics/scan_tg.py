#!/usr/bin/env python3
"""Scan a .dmb for access-modifier / opcode usage in proc bytecode.

Read-only: parses the sections, disassembles every proc with the operand table
from src/opcodes.rs, and reports which AM_* modifiers appear (target: tgstation).

Usage: python scan_tg.py <dmb> <opcodes.rs> <out.txt>
"""
import re
import struct
import sys
from collections import Counter, defaultdict

# ---------- opcode operand table from opcodes.rs ----------
KINDS = ["U32", "I32", "F32", "Label", "Proc", "DmString", "Value", "Variable", "Opaque"]


def load_opcodes(path):
    text = open(path, "r", encoding="utf-8").read()
    table = {}
    pat = re.compile(r'0x([0-9a-fA-F]+)\s*=>\s*Some\(\("([A-Za-z0-9_]+)",\s*&\[([^\]]*)\]\)\)')
    for m in pat.finditer(text):
        op = int(m.group(1), 16)
        name = m.group(2)
        kinds = re.findall(r"OpKind::(\w+)", m.group(3))
        table[op] = (name, kinds)
    return table


# Opaque operand word counts (per dmasm spec / runtime decoders)
OPAQUE_WORDS = {
    0x52: 2,   # IterLoad: type filter + is_in params word
    0x78: None,  # Switch: count, pairs(Value,Label), default
    0x79: None,  # PickSwitch: count, pairs(u32,Label), default
    0x7A: None,  # SwitchRange: count, triples(Value,Value,Label), SwitchParams
    0xB1: None,  # PickProb: count, count labels
    0xA9: 1,   # IsIn: kind word
    0x17A: 2,  # CallExtLoaded: 2 opaque words
}
# 0x17E KeyValueIter takes exactly one Variable operand (dmasm spec).
KEYVALUE_ITER = 0x17E


class Reader:
    def __init__(self, d, p=0):
        self.d = d
        self.p = p

    def u8(self):
        v = self.d[self.p]
        self.p += 1
        return v

    def u16(self):
        v = struct.unpack_from("<H", self.d, self.p)[0]
        self.p += 2
        return v

    def u32(self):
        v = struct.unpack_from("<I", self.d, self.p)[0]
        self.p += 4
        return v

    def f32(self):
        v = struct.unpack_from("<f", self.d, self.p)[0]
        self.p += 4
        return v

    def id(self, large):
        return self.u32() if large else self.u16()


class Dmb:
    def __init__(self, path):
        self.d = open(path, "rb").read()
        self.parse_header()

    def parse_header(self):
        d = self.d
        pos = 0
        while True:
            eol = d.index(b"\n", pos)
            line = d[pos:eol]
            if line[:1] == b"#":
                pos = eol + 1
                continue
            text = line.decode()
            assert text.startswith("world bin v"), text
            self.base = pos
            self.vgen = int(text[11:])
            pos = eol + 1
            break
        eol = d.index(b"\n", pos)
        text = d[pos:eol].decode()
        bits = text.replace("min compatibility v", "").split()
        self.lhs = int(bits[0])
        self.rhs = int(bits[1]) if len(bits) > 1 else self.lhs
        self.flags = struct.unpack_from("<I", d, eol + 1)[0]
        self.large = bool(self.flags & 0x40000000)

    def parse_grid(self):
        r = Reader(self.d, self.base)
        r.p = self.d.index(b"\n", r.p) + 1
        r.p = self.d.index(b"\n", r.p) + 1
        r.u32()  # grid flags
        if self.flags & 0x80000000:
            r.u32()
        self.gw, self.gh, self.gz = r.u16(), r.u16(), r.u16()
        total = self.gw * self.gh * self.gz
        got = 0
        while got < total:
            r.id(self.large)
            r.id(self.large)
            r.id(self.large)
            got += r.u8()
        self.total_str = r.u32()
        self.post_str = r.p

    def parse_classes(self):
        d = self.d
        r = Reader(d, self.post_str)
        n = r.id(self.large)
        self.class_count = n
        self.class_names = []
        self.class_init = []
        self.class_var_list = []
        self.class_overrides = []
        profile516 = self.large and self.vgen >= 516 and self.rhs >= 516
        for _ in range(n):
            if profile516:
                start = r.p
                name = r.u32()
                parent = r.u32()
                r.u32(); r.u32(); r.u32(); r.u32()
                r.u8()
                special = r.u8()
                sh = 4 if special == 0x0F else 0
                size = 88 + sh
                if d[start + 0x52 + sh] != 0:
                    size += 24
                if d[start + 0x53 + sh] != 0:
                    size += 80
                r.p = start + size
                init = struct.unpack_from("<I", d, start + 0x3E + sh)[0]
                ov = struct.unpack_from("<I", d, start + 0x42 + sh)[0]
                vl = struct.unpack_from("<I", d, start + 0x46 + sh)[0]
                self.class_names.append(name)
                self.class_init.append(init)
                self.class_var_list.append(vl)
                self.class_overrides.append(ov)
            else:
                name = r.id(self.large)
                r.id(self.large); r.id(self.large); r.id(self.large); r.id(self.large); r.id(self.large)
                r.u8()
                if self.vgen >= 307:
                    st = r.u8()
                    if st == 0x0F:
                        r.u32()
                r.id(self.large)  # text
                if self.rhs >= 494:
                    r.id(self.large); r.u16(); r.u16()
                if self.rhs >= 508:
                    r.u16(); r.u16()
                r.id(self.large)  # suffix
                if self.vgen >= 306:
                    r.u32()
                else:
                    r.u8()
                r.id(self.large); r.id(self.large)
                init = r.id(self.large)
                r.id(self.large)  # initialized vars
                r.id(self.large)  # var table
                ov = 0xFFFF
                vl = 0xFFFF
                if self.vgen >= 516:
                    r.u32()
                    tail = [r.id(self.large) for _ in range(6)]
                    init, ov, vl = tail[2], tail[3], tail[4]
                    r.f32(); r.u16(); r.u16()
                else:
                    if self.vgen >= 267:
                        r.f32()
                    if self.rhs >= 500:
                        if r.u8():
                            for _ in range(6):
                                r.f32()
                    if self.rhs >= 509:
                        if r.u8():
                            for _ in range(20):
                                r.f32()
                    if self.vgen >= 306:
                        r.id(self.large)
                self.class_names.append(name)
                self.class_init.append(init)
                self.class_var_list.append(vl)
                self.class_overrides.append(ov)
        self.classes_end = r.p

    def parse_mobtypes(self):
        r = Reader(self.d, self.classes_end)
        self.mobtypes_pos = r.p
        n = r.id(self.large)
        self.mobtype_count = n
        for _ in range(n):
            r.id(self.large)
            r.id(self.large)
            sf = r.u8()
            if sf >= 0x80:
                r.u32(); r.u8(); r.u8()
        self.mobtypes_end = r.p

    def parse_strings(self):
        r = Reader(self.d, self.mobtypes_end)
        self.strings_pos = r.p
        n = r.id(self.large)
        self.string_count = n
        out = []
        base = self.base
        for _ in range(n):
            total = 0
            while True:
                lp = r.p
                raw = struct.unpack_from("<H", self.d, r.p)[0]
                r.p += 2
                ln = raw ^ ((lp - base) & 0xFFFF)
                if ln == 0xFFFF:
                    total += 0xFFFF
                    continue
                total += ln
                break
            data_pos = r.p
            key = (data_pos - base) & 0xFF
            buf = bytearray(self.d[r.p:r.p + total])
            for i in range(len(buf)):
                buf[i] ^= key
                key = (key + 9) & 0xFF
            r.p += total
            out.append(bytes(buf))
        if self.vgen >= 468:
            r.p += 4
        self.strings = out
        self.lists_pos = r.p

    def parse_lists(self):
        r = Reader(self.d, self.lists_pos)
        n = r.id(self.large)
        self.list_count = n
        self.lists = []
        for _ in range(n):
            cnt = r.u16()
            self.lists.append([r.id(self.large) for _ in range(cnt)])
        self.procs_pos = r.p

    def parse_procs(self):
        r = Reader(self.d, self.procs_pos)
        n = r.id(self.large)
        self.proc_count = n
        self.procs = []  # (path_id, code, locals, args, flags)
        for _ in range(n):
            if self.vgen >= 224 or self.large:
                pid = r.id(self.large)
            else:
                pid = 0xFFFF
            r.id(self.large)  # name
            r.id(self.large)  # desc
            r.id(self.large)  # verb cat
            r.u8(); r.u8()
            flags = r.u8()
            if flags >= 0x80:
                r.u32(); r.u8()
            code = r.id(self.large)
            locals_ = r.id(self.large)
            args = r.id(self.large)
            self.procs.append((pid, code, locals_, args, flags))
        self.vars_pos = r.p

    def proc_name(self, i):
        pid = self.procs[i][0]
        if pid >= len(self.strings):
            return f"<null#{pid}>"
        return self.strings[pid].decode("utf-8", "replace")


# ---------- bytecode decoder ----------
AM_NAMES = {
    0xFFCD: "usr", 0xFFCE: "src", 0xFFCF: "args", 0xFFD0: "dot",
    0xFFD1: "0xD1?", 0xFFD2: "0xD2?", 0xFFD3: "0xD3?", 0xFFD4: "0xD4?",
    0xFFD5: "ptr_deref", 0xFFD6: "0xD6?", 0xFFD7: "0xD7?",
    0xFFD8: "cache", 0xFFD9: "arg", 0xFFDA: "local", 0xFFDB: "global",
    0xFFDC: "set_cache", 0xFFDD: "dynamic_proc", 0xFFDE: "dynamic_verb",
    0xFFDF: "static_proc", 0xFFE0: "static_verb", 0xFFE1: "0xE1?",
    0xFFE2: "0xE2?", 0xFFE3: "cache_key", 0xFFE4: "cache_index",
    0xFFE5: "world", 0xFFE6: "null", 0xFFE7: "initial", 0xFFE8: "is_saved",
    0xFFE9: "0xE9?", 0xFFEA: "0xEA?", 0xFFEB: "0xEB?", 0xFFEC: "0xEC?",
    0xFFED: "0xED?", 0xFFEE: "0xEE?", 0xFFEF: "ptr_ref",
    0xFFF0: "caller", 0xFFF1: "callee",
}
VAR_OPERAND_AMS = {0xFFD9, 0xFFDA, 0xFFDB}  # arg/local/global: 1 word
VAR_NESTED_AMS = {0xFFDC: 2, 0xFFE7: 1, 0xFFE8: 1, 0xFFEF: 1, 0xFFD5: 1}
VAR_PROC_AMS = {0xFFDD, 0xFFDE, 0xFFDF, 0xFFE0}


def decode_ops(words, opcodes, stats, am_stats, am_samples, proc_name, path_only=False):
    i = 0
    n = len(words)
    while i < n:
        op = words[i]
        i += 1
        ent = opcodes.get(op)
        if ent is None:
            stats["unknown_opcode"][op] += 1
            stats["bad_procs"].add(proc_name)
            return
        name, kinds = ent
        stats["op"][op] += 1
        stats["opname"][name] += 1
        try:
            if op == KEYVALUE_ITER:
                i = decode_variable(words, i, am_stats, am_samples, proc_name)
                continue
            for k in kinds:
                if k in ("U32", "I32", "F32", "Label", "Proc", "DmString"):
                    i += 1
                elif k == "Value":
                    tag = words[i] & 0xFF
                    i += 2
                    if tag == 0x2A:
                        i += 1
                elif k == "Variable":
                    i = decode_variable(words, i, am_stats, am_samples, proc_name)
                elif k == "Opaque":
                    ow = OPAQUE_WORDS.get(op)
                    if ow is None:
                        i = decode_opaque(op, words, i)
                    else:
                        i += ow
                    break
        except IndexError:
            stats["bad_procs"].add(proc_name)
            return
        if i > n:
            stats["bad_procs"].add(proc_name)
            return


def decode_variable(words, i, am_stats, am_samples, proc_name):
    w = words[i]
    if not (0xFFCD <= w <= 0xFFF1):
        return i + 1  # field read
    am = AM_NAMES.get(w, f"0x{w:x}")
    am_stats[w] += 1
    if len(am_samples[w]) < 6 and proc_name not in [s[0] for s in am_samples[w]]:
        am_samples[w].append((proc_name, i))
    i += 1
    if w in VAR_OPERAND_AMS:
        return i + 1
    if w in VAR_PROC_AMS:
        return i + 1
    if w in VAR_NESTED_AMS:
        for _ in range(VAR_NESTED_AMS[w]):
            i = decode_variable(words, i, am_stats, am_samples, proc_name)
        return i
    return i


def decode_opaque(op, words, i):
    if op == 0x78:  # Switch
        cnt = words[i]
        i += 1
        for _ in range(cnt):
            tag = words[i] & 0xFF
            i += 2
            if tag == 0x2A:
                i += 1
            i += 1  # label
        return i + 1
    if op == 0x79:  # PickSwitch
        cnt = words[i]
        i += 1
        return i + cnt * 2 + 1
    if op == 0x7A:  # SwitchRange
        cnt = words[i]
        i += 1
        for _ in range(cnt):
            for _ in range(2):
                tag = words[i] & 0xFF
                i += 2
                if tag == 0x2A:
                    i += 1
            i += 1
        cnt2 = words[i]
        i += 1
        for _ in range(cnt2):
            tag = words[i] & 0xFF
            i += 2
            if tag == 0x2A:
                i += 1
            i += 1
        return i + 1
    if op == 0xB1:  # PickProb
        cnt = words[i]
        i += 1
        return i + cnt
    raise IndexError("unknown opaque")


def main():
    dmb_path, opcodes_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
    opcodes = load_opcodes(opcodes_path)
    dmb = Dmb(dmb_path)
    dmb.parse_grid()
    dmb.parse_classes()
    dmb.parse_mobtypes()
    dmb.parse_strings()
    dmb.parse_lists()
    dmb.parse_procs()

    stats = {
        "op": Counter(),
        "opname": Counter(),
        "unknown_opcode": Counter(),
        "bad_procs": set(),
    }
    am_stats = Counter()
    am_samples = defaultdict(list)
    procs_total = 0
    words_total = 0
    for pi in range(dmb.proc_count):
        pid, code, _l, _a, flags = dmb.procs[pi]
        if code >= len(dmb.lists):
            continue
        words = dmb.lists[code]
        if not words:
            continue
        nm = dmb.proc_name(pi)
        procs_total += 1
        words_total += len(words)
        decode_ops(words, opcodes, stats, am_stats, am_samples, nm)

    L = []
    L.append(f"file={dmb_path}")
    L.append(
        f"header gen={dmb.vgen} lhs={dmb.lhs} rhs={dmb.rhs} large={dmb.large} "
        f"classes={dmb.class_count} mobtypes={dmb.mobtype_count if hasattr(dmb,'mobtype_count') else '?'}"
    )
    L.append(f"strings={dmb.string_count} lists={dmb.list_count} procs={dmb.proc_count}")
    L.append(f"proc code words decoded={words_total} (non-empty procs={procs_total})")
    L.append(f"decode-bad procs={len(stats['bad_procs'])}")
    L.append("")
    L.append("== ACCESS MODIFIER usage in proc bytecode ==")
    for w in range(0xFFCD, 0xFFF2):
        nm = AM_NAMES.get(w, f"0x{w:x}")
        L.append(f"  0x{w:04X} {nm:<14} count={am_stats.get(w,0)}")
        for (pn, pc) in am_samples.get(w, [])[:6]:
            L.append(f"          e.g. {pn} @word {pc}")
    L.append("")
    L.append("== class per-type default tables (profile-dependent) ==")
    init_n = sum(1 for x in dmb.class_init if x != 0xFFFF)
    vl_n = sum(1 for x in dmb.class_var_list if x != 0xFFFF)
    ov_n = sum(1 for x in dmb.class_overrides if x != 0xFFFF)
    L.append(f"  classes with initializer proc = {init_n}")
    L.append(f"  classes with var_list        = {vl_n}")
    L.append(f"  classes with overrides       = {ov_n}")
    L.append("")
    L.append("== opcode usage (all, sorted by count) ==")
    for op, cnt in stats["op"].most_common():
        L.append(f"  0x{op:03X} {stats['opname'].get(opcodes[op][0], '?'):<26} {cnt}")
    L.append("")
    L.append("== unknown/undecodable opcodes ==")
    for op, cnt in stats["unknown_opcode"].most_common():
        L.append(f"  0x{op:03X} count={cnt}")
    L.append("")
    L.append("sample bad procs:")
    for p in list(stats["bad_procs"])[:20]:
        L.append(f"  {p}")

    open(out_path, "w", encoding="utf-8").write("\n".join(L) + "\n")
    print("\n".join(L[:20]))


if __name__ == "__main__":
    main()
