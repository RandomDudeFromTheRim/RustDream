#!/usr/bin/env python3
"""Inspect a BYOND .dmb: header lines, then structural hex/ASCII dump.

Usage: python dmb_inspect.py <file.dmb> [dump_bytes]
"""
import sys


def main():
    path = sys.argv[1]
    dump = int(sys.argv[2]) if len(sys.argv) > 2 else 512
    data = open(path, "rb").read()
    print(f"# {path}  size={len(data)}")

    # Header is newline-terminated ASCII lines until a non-printable byte.
    pos = 0
    lines = []
    while True:
        end = data.find(b"\n", pos)
        if end < 0 or end - pos > 200:
            break
        raw = data[pos:end]
        try:
            txt = raw.decode("ascii")
        except UnicodeDecodeError:
            break
        if not txt or any(ord(c) < 32 and c != "\t" for c in txt):
            break
        lines.append(txt)
        pos = end + 1
        if len(lines) >= 8:
            break

    print(f"# header lines={len(lines)} binary_start=0x{pos:x} ({pos})")
    for i, ln in enumerate(lines):
        print(f"H{i}: {ln!r}")

    print(f"\n# first {dump} bytes from 0x{pos:x}")
    blob = data[pos:pos + dump]
    for off in range(0, len(blob), 16):
        chunk = blob[off:off + 16]
        hx = " ".join(f"{b:02x}" for b in chunk)
        asc = "".join(chr(b) if 32 <= b < 127 else "." for b in chunk)
        print(f"{pos + off:08x}  {hx:<47}  {asc}")

    # ASCII runs anywhere in the file (>=4 chars)
    print("\n# ascii runs (>=4 chars, first 60)")
    i = 0
    found = 0
    while i < len(data) and found < 60:
        b = data[i]
        if 32 <= b < 127:
            j = i
            while j < len(data) and 32 <= data[j] < 127:
                j += 1
            if j - i >= 4:
                print(f"0x{i:08x}  {data[i:j][:80]!r}")
                found += 1
            i = j
        else:
            i += 1

    # 32-bit little-endian ascending run detection: look for the u32 0/1 pattern
    print("\n# first 40 u32 values after header")
    for k in range(0, min(160, len(data) - pos), 4):
        if pos + k + 4 > len(data):
            break
        v = int.from_bytes(data[pos + k:pos + k + 4], "little")
        print(f"+0x{k:03x}  {v:10d}  0x{v:08x}")


if __name__ == "__main__":
    main()
