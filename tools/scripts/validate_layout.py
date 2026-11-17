#!/usr/bin/env python3
"""Validate class entry size by requiring the full tail to parse.

24 classes of S bytes -> mobtype count + entries -> string count + entries,
with sum(len+1) == totalSizeOfAllStrings.
"""
import struct
import sys

sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from dmb_read import xorjump9


def main():
    path = sys.argv[1]
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    # header -> flags -> grid -> totalStr -> class count
    p = 0x2A
    flags = struct.unpack_from("<I", d, p)[0]
    p += 4
    if flags & 0x80000000:
        p += 4
    w, h, z = struct.unpack_from("<3H", d, p)
    p += 6
    cells = w * h * z
    got = 0
    while got < cells:
        p += 6  # 3 ids (16-bit)
        got += d[p]
        p += 1
    total = struct.unpack_from("<I", d, p)[0]
    p += 4
    ncls = struct.unpack_from("<H", d, p)[0]
    cls_start = p + 2
    print(f"grid {w}x{h}x{z} total_str={total} ncls={ncls} classes@{cls_start:#x}")

    for S in range(6, 200):
        try:
            q = cls_start + ncls * S
            if q + 2 > len(d):
                continue
            M = struct.unpack_from("<H", d, q)[0]
            if not (0 <= M <= 300):
                continue
            q += 2
            ok = True
            for _ in range(M):
                if q + 5 > len(d):
                    ok = False
                    break
                q += 4
                sf = d[q]
                q += 1
                if sf >= 0x80:
                    q += 6
            if not ok or q + 2 > len(d):
                continue
            N = struct.unpack_from("<H", d, q)[0]
            if not (1 <= N <= 5000):
                continue
            q += 2
            acc = 0
            full = True
            for _ in range(N):
                add = 0
                guard = 0
                while True:
                    guard += 1
                    if guard > 64 or q + 2 > len(d):
                        full = False
                        break
                    enc = struct.unpack_from("<H", d, q)[0]
                    L = enc ^ ((q - base) & 0xFFFF)
                    q += 2
                    if L == 0xFFFF:
                        add += 0xFFFF
                        continue
                    add += L
                    break
                if not full or add == 0 or q + add > len(d):
                    full = False
                    break
                q += add
                acc += add + 1
                if acc > total + 64:
                    full = False
                    break
            if full and abs(acc - total) <= 8:
                print(f"*** S={S} ncls={ncls} mob={M} strings={N} acc={acc} total={total} end={q:#x}")
        except Exception:
            continue
    print("done")


if __name__ == "__main__":
    main()
