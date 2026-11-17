#!/usr/bin/env python3
"""Find class-entry boundaries in a DMB by validating the documented header shape.

Class header (GEN>=306, no large IDs):
  name, parent, objName, description, icon, iconState (u16 each)
  direction (u8), dmInterface (u8, +u32 if 0x0F), text (u16)
"""
import struct
import sys

DEFAULT_NSTR = 300


def hdr_ok(d, p, nstr, ncls):
    if p + 15 > len(d):
        return None
    name, parent, objn, desc, icon, icst = struct.unpack_from("<6H", d, p)
    direction = d[p + 12]
    dmif = d[p + 13]
    q = p + 14
    if dmif == 0x0F:
        if q + 4 > len(d):
            return None
        dmif = struct.unpack_from("<I", d, q)[0]
        q += 4
    if q + 2 > len(d):
        return None
    text = struct.unpack_from("<H", d, q)[0]
    q += 2
    ok = (
        0 < name < nstr
        and (parent < ncls or parent == 0xFFFF)
        and (objn < nstr or objn == 0xFFFF)
        and (desc < nstr or desc == 0xFFFF)
        and (icst < nstr or icst == 0xFFFF)
        and direction <= 8
        and (text < nstr or text == 0xFFFF)
    )
    return q if ok else None


def main():
    path = sys.argv[1]
    nstr = int(sys.argv[2]) if len(sys.argv) > 2 else DEFAULT_NSTR
    d = open(path, "rb").read()
    base = d.find(b"world bin")
    # locate string table by "script" decryption
    from dmb_read import xorjump9
    tbl = None
    for pos in range(0x40, len(d) - 8):
        if xorjump9(d[pos:pos + 6], (pos - base) & 0xFF) == b"script":
            tbl = pos - 2
            break
    if tbl is None:
        raise SystemExit("no string table")
    count_pos = tbl
    nstrings = struct.unpack_from("<H", d, count_pos)[0] if False else None
    # count is 2 bytes before the first length field (tbl is the length field pos)
    nstrings = struct.unpack_from("<H", d, tbl - 2)[0]
    print(f"string table len-field@0x{tbl:x} count@0x{tbl-2:x} N={nstrings}")

    # classes start after grid + total_str
    r = 0x2A
    flags = struct.unpack_from("<I", d, r)[0]
    r += 4
    if flags & 0x80000000:
        r += 4
    w, h, z = struct.unpack_from("<3H", d, r)
    r += 6
    cells = w * h * z
    got = 0
    while got < cells:
        r += 6
        got += d[r]
        r += 1
    total_str = struct.unpack_from("<I", d, r)[0]
    r += 4
    cls_count_pos = r
    ncls = struct.unpack_from("<H", d, r)[0]
    r += 2
    print(f"grid {w}x{h}x{z} flags=0x{flags:x} classes@{r-2} count={ncls}")

    starts = []
    p = r
    for i in range(ncls):
        starts.append(p)
        nxt = None
        for cand in range(p + 38, min(p + 200, len(d) - 16)):
            q = hdr_ok(d, cand, nstrings, ncls)
            if q:
                nxt = cand
                break
        if nxt is None:
            print(f"  class {i} @0x{p:x}: no next boundary found")
            break
        p = nxt
    print(f"found {len(starts)} class starts; last ends ~0x{p:x}")
    for i, s in enumerate(starts):
        size = (starts[i + 1] - s) if i + 1 < len(starts) else None
        name, parent = struct.unpack_from("<2H", d, s)
        print(f"  [{i:2d}] 0x{s:04x} size={size} name={name} parent={parent}")


if __name__ == "__main__":
    main()
