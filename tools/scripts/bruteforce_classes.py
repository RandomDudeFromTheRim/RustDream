#!/usr/bin/env python3
"""Brute-force class-table start offset and per-entry extra bytes (GEN 516).

Eden layout with RHS>=509 = 50 bytes. Score candidates by how many class
names resolve to slash-prefixed type paths and by parent validity.
"""
import struct
import sys

sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from dmb_read import xorjump9


def load(path):
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    best = None
    for p0 in range(0x40, min(len(d) - 2, 0x4000)):
        N = struct.unpack_from("<H", d, p0)[0]
        if not (1 <= N <= 4000):
            continue
        q = p0 + 2
        strs = []
        ok = True
        for _ in range(N):
            add = 0
            for _ in range(64):
                if q + 2 > len(d):
                    ok = False
                    break
                enc = struct.unpack_from("<H", d, q)[0]
                L = enc ^ ((q - base) & 0xFFFF)
                q += 2
                if L == 0xFFFF:
                    add += 0xFFFF
                    continue
                add += L
                break
            if not ok or add == 0 or q + add > len(d):
                ok = False
                break
            strs.append(xorjump9(d[q:q + add], (q - base) & 0xFF).decode("latin1"))
            q += add
        if ok and (best is None or len(strs) > best[0]):
            best = (len(strs), p0, N, strs)
    if best is None:
        raise SystemExit("no string table candidate")
    got, cp, N, strings = best
    return d, base, strings, cp


def try_parse(d, strings, start, size, ncls):
    """Parse ncls entries of `size` bytes, reading the Eden prefix."""
    out = []
    p = start
    for _ in range(ncls):
        if p + 16 > len(d):
            return None
        name, parent, objn, desc, icon, icst = struct.unpack_from("<6H", d, p)
        direction = d[p + 12]
        dmif = d[p + 13]
        q = p + 14
        if dmif == 0x0F:
            if q + 4 > len(d):
                return None
            q += 4
        text = struct.unpack_from("<H", d, q)[0]
        out.append((p, name, parent, objn, direction, dmif, text))
        p += size
    return out, p


def main():
    path = sys.argv[1]
    d, base, strings, cp = load(path)
    nstr = len(strings)
    slash = {i for i, s in enumerate(strings) if s.startswith("/")}
    print(f"{path}: strings={nstr} slash={len(slash)} table@{cp:#x}")

    results = []
    for start in range(0x30, 0x120):
        for size in range(38, 80):
            r = try_parse(d, strings, start, size, 24)
            if not r:
                continue
            entries, end = r
            score = 0
            for (p, name, parent, objn, direction, dmif, text) in entries:
                if name in slash:
                    score += 10
                elif 0 < name < nstr:
                    score += 1
                if parent == 0xFFFF or 0 <= parent < 24:
                    score += 1
            # end should be near the string table
            gap = cp - end
            results.append((score, start, size, end, gap, entries[:3]))
    results.sort(key=lambda x: (-x[0], abs(x[4])))
    for r in results[:8]:
        print(f"score={r[0]} start=0x{r[1]:x} size={r[2]} end=0x{r[3]:x} gap_to_strings={r[4]}")
        for e in r[5]:
            print(f"    @0x{e[0]:x} name={e[1]} ({strings[e[1]][:20] if 0 <= e[1] < nstr else '?'}) parent={e[2]} objn={e[3]} dir={e[4]}")


if __name__ == "__main__":
    main()
