#!/usr/bin/env python3
"""Validate XORJUMP9 string decryption on a DMB.

Scans candidate string positions: encrypted u16 length at p-2, data at p.
Key for both = file position - base_pointer (base = offset of 'w' in "world bin").
"""
import sys


def xorjump9(buf, key):
    out = bytearray(len(buf))
    k = key & 0xFF
    for i, b in enumerate(buf):
        out[i] = b ^ k
        k = (k + 9) & 0xFF
    return bytes(out)


def main():
    path = sys.argv[1]
    needle = (sys.argv[2] if len(sys.argv) > 2 else "PROBE").encode()
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    if base < 0:
        raise SystemExit("no 'world bin' header")
    print(f"base pointer = 0x{base:x}")
    found = 0
    for p in range(base + 3, len(d) - 4):
        lp = p - 2
        if lp < 0:
            continue
        enc = int.from_bytes(d[lp:lp + 2], "little")
        # variant A: key from the length field position
        for keypos, label in ((lp, "lenpos"), (p, "strpos")):
            key16 = (keypos - base) & 0xFFFF
            L = enc ^ key16
            if not (3 <= L <= 300):
                continue
            raw = d[p:p + L - 1]
            if len(raw) < L - 1:
                continue
            dec = xorjump9(raw, (p - base) & 0xFF)
            if needle in dec:
                print(f"HIT p=0x{p:x} len={L} variant={label} -> {dec[:120]!r}")
                found += 1
    print(f"hits: {found}")


if __name__ == "__main__":
    main()
