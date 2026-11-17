#!/usr/bin/env python3
"""Locate the DMB string table by validation (contains turf/area/mob, printable)."""
import struct
import sys

sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from dmb_read import xorjump9


def find_table(path, quiet=False):
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    results = []
    for p0 in range(0x30, min(len(d) - 2, 0x8000)):
        if p0 + 2 > len(d):
            break
        N = struct.unpack_from("<H", d, p0)[0]
        if not (1 <= N <= 4000):
            continue
        q = p0 + 2
        strs = []
        ok = True
        for i in range(N):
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
            strs.append(xorjump9(d[q:q + add], (q - base) & 0xFF))
            q += add
        if not ok:
            continue
        joined = b"\x00".join(strs)
        printable = sum(1 for b in joined if 32 <= b < 127 or b == 0)
        ratio = printable / max(1, len(joined))
        if b"turf" in joined and b"area" in joined and b"mob" in joined and ratio > 0.9:
            results.append((p0, N, q))
    if not results:
        if not quiet:
            print(f"{path}: NO TABLE")
        return None
    # prefer the largest N (most complete)
    results.sort(key=lambda r: -r[1])
    p0, N, end = results[0]
    if not quiet:
        print(f"{path}: table@0x{p0:x} N={N} end=0x{end:x} candidates={len(results)}")
    return p0, N, end


if __name__ == "__main__":
    for p in sys.argv[1:]:
        find_table(p)
