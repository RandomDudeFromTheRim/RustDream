#!/usr/bin/env python3
"""Count how often each opcode appears in a 516 large-id .dmb, and which procs use it.

    python tools/scripts/dmb_opcodes.py ..\\tgstation\\tgstation.dmb
    python tools/scripts/dmb_opcodes.py game.dmb --only 0x1b,0x17d   # list procs using these
    python tools/scripts/dmb_opcodes.py game.dmb --missing           # opcodes with no execute.rs arm

Operand widths come from src/opcodes.rs, with the variable-length tables (switches,
iterators, values, variable operands) decoded the way src/runtime/execute.rs reads them.
A proc whose walk hits an unknown opcode or runs off its code is counted as `unwalked`
and its remaining words are skipped, so counts are a lower bound. Read-only.
"""
import argparse
import os
import re
import struct
from collections import Counter, defaultdict

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def load_opcodes():
    text = open(os.path.join(ROOT, "src", "opcodes.rs"), encoding="utf8").read()
    table = {}
    for m in re.finditer(r'(0x[0-9a-f]+) => Some\(\("(\w+)", &\[([^\]]*)\]\)\)', text):
        kinds = [k.strip().replace("OpKind::", "") for k in m.group(3).split(",") if k.strip()]
        table[int(m.group(1), 16)] = (m.group(2), kinds)
    return table


def handled_arms():
    """Opcodes with a top-level match arm in exec_body."""
    src = open(os.path.join(ROOT, "src", "runtime", "execute.rs"), encoding="utf8").read().split("\n")
    start = next(i for i, l in enumerate(src) if "fn exec_body" in l)
    end = next(i for i in range(start, len(src)) if "unimplemented opcode" in src[i])
    out = set()
    for line in src[start:end]:
        m = re.match(r"^ {16}((?:0x[0-9a-fA-F]+|\.\.=|\s*\|\s*)+)\s*(=>|if )", line)
        if not m:
            continue
        pat = m.group(1)
        for a, b in re.findall(r"(0x[0-9a-fA-F]+)\.\.=(0x[0-9a-fA-F]+)", pat):
            out.update(range(int(a, 16), int(b, 16) + 1))
        pat = re.sub(r"0x[0-9a-fA-F]+\.\.=0x[0-9a-fA-F]+", "", pat)
        out.update(int(x, 16) for x in re.findall(r"0x[0-9a-fA-F]+", pat))
    return out


AM_ARG, AM_LOCAL, AM_GLOBAL, AM_SET_CACHE = 0xFFD9, 0xFFDA, 0xFFDB, 0xFFDC
ONE_WORD_INNER = (0xFFE7, 0xFFE8, 0xFFEF, 0xFFD5)  # initial, issaved, &, *
PROC_IDS = (0xFFDD, 0xFFDE, 0xFFDF, 0xFFE0)


def skip_var(w, i):
    v = w[i]
    i += 1
    if not (0xFFCD <= v <= 0xFFF1):
        return i
    if v in (AM_ARG, AM_LOCAL, AM_GLOBAL) or v in PROC_IDS:
        return i + 1
    if v == AM_SET_CACHE:
        return skip_var(w, skip_var(w, i))
    if v in ONE_WORD_INNER:
        return skip_var(w, i)
    return i


def skip_value(w, i):
    tag = w[i] & 0xFF
    return i + (3 if tag == 0x2A else 2)


def walk(words, table):
    i = 0
    while i < len(words):
        op = words[i]
        i += 1
        if op not in table:
            yield op, False
            return
        yield op, True
        if op == 0x78:  # Switch: n, n*(value,label), default
            n = words[i]; i += 1
            for _ in range(n):
                i = skip_value(words, i) + 1
            i += 1
        elif op == 0x7A:  # SwitchRange: n, n*(lo,hi,label), m, m*(value,label), default
            n = words[i]; i += 1
            for _ in range(n):
                i = skip_value(words, skip_value(words, i)) + 1
            m = words[i]; i += 1
            for _ in range(m):
                i = skip_value(words, i) + 1
            i += 1
        elif op == 0x79:  # PickSwitch: n, n*(threshold,label), default
            n = words[i]; i += 1 + 2 * n + 1
        elif op == 0x17E:  # KeyValueIter: a variable operand (execute.rs)
            i = skip_var(words, i)
        elif op in (0x29, 0x2A):  # Call / CallStatement: variable, argc
            i = skip_var(words, i) + 1
        else:
            for k in table[op][1]:
                if k == "Variable":
                    i = skip_var(words, i)
                elif k == "Value":
                    i = skip_value(words, i)
                else:
                    i += 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dmb")
    ap.add_argument("--only", help="comma-separated opcodes: list up to 20 procs using each")
    ap.add_argument("--missing", action="store_true", help="show only opcodes without an execute.rs arm")
    args = ap.parse_args()
    table = load_opcodes()
    arms = handled_arms()

    d = open(args.dmb, "rb").read()
    u8 = lambda o: d[o]
    u16 = lambda o: struct.unpack_from("<H", d, o)[0]
    u32 = lambda o: struct.unpack_from("<I", d, o)[0]
    pos = 0
    while d[pos:pos + 1] == b"#":
        pos = d.index(b"\n", pos) + 1
    base = pos
    pos = d.index(b"\n", pos) + 1
    eol = d.index(b"\n", pos)
    flags = u32(eol + 1)
    if not flags & 0x40000000:
        raise SystemExit("narrow-id files are not supported")
    p = eol + 5 + (4 if flags & 0x80000000 else 0)
    w, h, z = struct.unpack_from("<3H", d, p)
    p += 6
    got = 0
    while got < w * h * z:
        got += u8(p + 12)
        p += 13
    p += 4
    ncls = u32(p)
    q = p + 4
    for _ in range(ncls):
        sh = 4 if u8(q + 0x19) == 0x0F else 0
        q += 88 + sh + (24 if u8(q + 0x52 + sh) else 0) + (80 if u8(q + 0x53 + sh) else 0)
    nmob = u32(q)
    q += 4
    for _ in range(nmob):
        q += 8
        sf = u8(q)
        q += 1 + (6 if sf & 0x80 else 0)
    nstr = u32(q)
    q += 4
    strs = []
    for _ in range(nstr):
        length = u16(q) ^ ((q - base) & 0xFFFF)
        q += 2
        key = (q - base) & 0xFF
        strs.append(bytes(d[q + i] ^ ((key + 9 * i) & 0xFF) for i in range(length)).decode("latin-1"))
        q += length
    q += 4
    nlist = u32(q)
    q += 4
    lists = []
    for _ in range(nlist):
        n = u16(q)
        q += 2
        lists.append(struct.unpack_from(f"<{n}I", d, q))
        q += 4 * n
    nproc = u32(q)
    q += 4
    counts = Counter()
    users = defaultdict(list)
    unwalked = 0
    for _ in range(nproc):
        path = u32(q)
        q += 16 + 2
        fb = u8(q)
        q += 1 + (5 if fb >= 0x80 else 0)
        code = u32(q)
        q += 12
        if code >= nlist:
            continue
        name = strs[path] if path < nstr else f"#{path}"
        try:
            for op, known in walk(lists[code], table):
                counts[op] += 1
                if len(users[op]) < 20 and name not in users[op]:
                    users[op].append(name)
                if not known:
                    unwalked += 1
        except IndexError:
            unwalked += 1
    print(f"procs={nproc} unwalked={unwalked}")
    if args.only:
        for op in (int(x, 16) for x in args.only.split(",")):
            print(f"0x{op:03x} {table.get(op, ('?',))[0]} count={counts[op]}")
            for name in users[op]:
                print(f"    {name}")
        return
    for op in sorted(counts):
        if args.missing and op in arms:
            continue
        mark = "" if op in arms else "  NO-ARM"
        print(f"0x{op:03x} {table.get(op, ('?',))[0]:<24} {counts[op]:>8}{mark}")


if __name__ == "__main__":
    main()
