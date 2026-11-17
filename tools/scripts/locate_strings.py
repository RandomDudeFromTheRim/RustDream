#!/usr/bin/env python3
"""Robust DMB string-table locator: the true start parses the most strings."""
import struct
import sys

sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from dmb_read import xorjump9


def parse_from(d, base, p0, limit=4000):
    if p0 + 2 > len(d):
        return 0, None
    N = struct.unpack_from("<H", d, p0)[0]
    if not (1 <= N <= limit):
        return 0, N
    q = p0 + 2
    got = 0
    for _ in range(N):
        add = 0
        guard = 0
        while True:
            guard += 1
            if guard > 64 or q + 2 > len(d):
                return got, N
            enc = struct.unpack_from("<H", d, q)[0]
            L = enc ^ ((q - base) & 0xFFFF)
            q += 2
            if L == 0xFFFF:
                add += 0xFFFF
                continue
            add += L
            break
        if add == 0 or q + add > len(d):
            return got, N
        got += 1
        q += add
    return got, N


def find(path):
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    best = (0, None, None)
    for p0 in range(0x40, min(len(d) - 2, 0x8000)):
        got, N = parse_from(d, base, p0)
        if N and got > best[0]:
            best = (got, p0, N)
    return best


if __name__ == "__main__":
    for p in sys.argv[1:]:
        got, p0, N = find(p)
        print(f"{p}: best started=0x{p0:x} parsed={got}/{N}" if p0 is not None else f"{p}: none")
