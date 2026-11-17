#!/usr/bin/env python3
"""Find the class-entry size that makes the string table parse exactly.

Validates by requiring the sum of decoded string lengths (incl. null) to equal
the 'total size of all strings' u32 stored after the grid.
"""
import struct
import sys

from dmb_read import DMB, Reader, xorjump9


def main():
    path = sys.argv[1]
    data = open(path, "rb").read()
    m = DMB(data).parse_header()
    r = m.r
    m.flags = r.u32()
    large = bool(m.flags & 0x40000000)
    if m.flags & 0x80000000:
        r.u32()
    w = r.u16(); h = r.u16(); z = r.u16()
    cells = w * h * z
    got = 0
    while got < cells:
        r.ids(large); r.ids(large); r.ids(large)
        got += r.u8()
    total = r.u32()
    cls_start = r.p
    idsz = 4 if large else 2
    print(f"grid {w}x{h}x{z} total_str={total} classes_start=0x{cls_start:x}")

    for S in range(20, 160):
        try:
            p = cls_start
            ncls = struct.unpack_from("<H", data, p)[0]
            p += idsz
            p += ncls * S
            nmob = struct.unpack_from("<H", data, p)[0]
            p += idsz
            if nmob != 0:
                # skip mob entries heuristically: 6 bytes (class,key)+1 flags
                for _ in range(nmob):
                    p += 5
                    if data[p - 1] >= 0x80:
                        p += 6
            nstr = struct.unpack_from("<H", data, p)[0]
            p += idsz
            acc = 0
            first = []
            ok = True
            for i in range(nstr):
                q = p
                add = 0
                while True:
                    enc = struct.unpack_from("<H", data, q)[0]
                    L = enc ^ ((q - m.base) & 0xFFFF)
                    q += 2
                    if L == 0xFFFF:
                        add += 0xFFFF
                        continue
                    add += L
                    break
                raw = data[q:q + add]
                if len(raw) < add:
                    ok = False
                    break
                dec = xorjump9(raw, (q - m.base) & 0xFF)
                s = dec[:max(add - 1, 0)].decode("latin1")
                if i < 6:
                    first.append(s)
                p = q + add
                acc += add
            if not ok:
                continue
            if acc == total:
                print(f"*** MATCH class_size={S} classes={ncls} mobtypes={nmob} strings={nstr}")
                print(f"    string table 0x{cls_start + idsz + ncls*S + idsz + (0 if nmob==0 else 0):x} .. 0x{p:x}")
                for i, s in enumerate(first):
                    print(f"    [{i}] {s!r}")
                return
        except Exception:
            continue
    print("no match found")


if __name__ == "__main__":
    main()
