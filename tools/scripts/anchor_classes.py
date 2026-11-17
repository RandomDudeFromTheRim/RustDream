#!/usr/bin/env python3
"""Decode the DMB string table and use class-name StringIDs as anchors."""
import re
import struct
import sys

sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from dmb_read import xorjump9

NAME_RE = re.compile(r"^[a-z][a-z0-9_]{1,40}$")


def locate(d, base):
    for pos in range(0x40, len(d) - 8):
        if xorjump9(d[pos:pos + 6], (pos - base) & 0xFF) == b"script":
            # pos is the data start; length field is pos-2, count is pos-4
            return pos - 4
    return None


def parse_strings(d, base, count_pos):
    N = struct.unpack_from("<H", d, count_pos)[0]
    q = count_pos + 2
    out = []
    for i in range(N):
        add = 0
        while True:
            enc = struct.unpack_from("<H", d, q)[0]
            L = enc ^ ((q - base) & 0xFFFF)
            q += 2
            if L == 0xFFFF:
                add += 0xFFFF
                continue
            add += L
            break
        out.append(xorjump9(d[q:q + add], (q - base) & 0xFF).decode("latin1"))
        q += add
    return out, q


def main():
    path = sys.argv[1]
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    cp = locate(d, base)
    strings, end = parse_strings(d, base, cp)
    print(f"strings@{cp:#x} N={len(strings)} table_end={end:#x}")
    print("class-name-like strings:")
    for i, s in enumerate(strings):
        if NAME_RE.match(s):
            print(f"  [{i}] {s}")
    # scan the pre-table region for StringIDs that decode to class-like names
    print("\nclass-block anchors:")
    for off in range(0x41, cp - 1, 2):
        v = struct.unpack_from("<H", d, off)[0]
        if 0 < v < len(strings):
            s = strings[v]
            if NAME_RE.match(s) and len(s) >= 3:
                print(f"  0x{off:04x} -> [{v}] {s}")


if __name__ == "__main__":
    main()
