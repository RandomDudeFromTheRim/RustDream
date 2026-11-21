#!/usr/bin/env python3
"""Rewrite a .dmb as if an older compiler had written it (another GEN / min compatibility).

dm.exe 516 is the only compiler on the machine, but DreamDaemon 516 still loads worlds
built by 514 and 515, and the DMB layout changes with the file version (GEN) and the
compatibility pair written in the header. This tool walks a world with DD's version gates
(byond-re loaders: ProtoObjLoad, LoadDMB_ReadStrings, LoadDMB_ReadGlobalVars,
WorldSettings::Read) and writes it back with the target's gates, so dd.exe and rustyond
can both be run on the result:

    python tools/scripts/dmb_rewrite.py probe.dmb --gen 514 --compat "514 468" -o old.dmb
    python tools/scripts/dmb_rewrite.py probe.dmb --gen 515 --compat "514 468"  (in place)
    python tools/scripts/dmb_rewrite.py probe.dmb --show

The rewrite is lossless or refused: a field the target layout has no room for must hold
the value DD gives it when it is absent (ProtoObjInit / WorldSettings defaults), else the
tool exits 2 naming the field. Both GENs must be >= 468 (the string-table CRC is kept as
is) and the header flags are copied unchanged.

Gates that change between GEN 468 and 516:
  classes: compat (RHS when 494 <= GEN <= 514, else LHS) >= 494 maptext id + 2 u16,
           >= 508 2 more u16, >= 514 high flags u32 and an extra id, >= 500 transform,
           >= 509 colour matrix
  vars:    trailing u32 when GEN >= 512 and LHS >= 512
  world:   two u16 when LHS >= 515, icon_size/map_format when LHS >= 455,
           client script as a u16-counted id list when GEN >= 507 (else one id)
"""
import argparse
import struct
import sys


class Rd:
    def __init__(self, d, p, large):
        self.d, self.p, self.large = d, p, large

    def take(self, n):
        if self.p + n > len(self.d):
            raise SystemExit(f"truncated at 0x{self.p:x}")
        b = self.d[self.p:self.p + n]
        self.p += n
        return b

    def u8(self):
        return self.take(1)[0]

    def u16(self):
        return struct.unpack("<H", self.take(2))[0]

    def u32(self):
        return struct.unpack("<I", self.take(4))[0]

    def id(self):
        return self.u32() if self.large else self.u16()


class Wr:
    def __init__(self, large):
        self.b, self.large = bytearray(), large

    def u8(self, v):
        self.b.append(v & 0xFF)

    def u16(self, v):
        self.b += struct.pack("<H", v & 0xFFFF)

    def u32(self, v):
        self.b += struct.pack("<I", v & 0xFFFFFFFF)

    def id(self, v):
        (self.u32 if self.large else self.u16)(v)

    def raw(self, b):
        self.b += b


class Ver:
    def __init__(self, gen, lhs, rhs, large):
        self.gen, self.lhs, self.rhs, self.large = gen, lhs, rhs, large

    @property
    def compat(self):
        return self.rhs if 494 <= self.gen <= 514 else self.lhs


def refuse(what):
    print(f"dmb_rewrite: cannot rewrite losslessly: {what}", file=sys.stderr)
    sys.exit(2)


def parse_header(d):
    pos = 0
    while d[pos:pos + 1] == b"#":
        pos = d.index(b"\n", pos) + 1
    base = pos
    eol = d.index(b"\n", pos)
    line = d[pos:eol]
    if not line.startswith(b"world bin v"):
        raise SystemExit("not a world file")
    gen = int(line[11:])
    pos = eol + 1
    eol = d.index(b"\n", pos)
    nums = [int(x) for x in d[pos:eol].decode().replace("min compatibility v", "").split()]
    lhs = nums[0]
    rhs = nums[1] if len(nums) > 1 else lhs
    flags = struct.unpack_from("<I", d, eol + 1)[0]
    body = eol + 1 + (8 if flags & 0x80000000 else 4)
    return base, gen, lhs, rhs, flags, d[eol + 1:body], body, d[base:eol + 1]


CLASS_DEFAULTS = {
    # Values a field may hold when the target layout drops it. Ids are 0xFFFF (none).
    # The u16 pairs are maptext_width/height and maptext_x/y as dm.exe writes their
    # defaults; ProtoObjInit leaves raw 0xFFFF words when they are absent, so whether
    # DD treats that as the default is what running dd.exe on the result shows.
    "maptext": 0xFFFF, "pair1": (32, 32), "pair2": (0, 0),
    "flags_hi": 0, "extra": 0xFFFF, "transform": None, "colour": None,
}


def read_class(r, v):
    c = {}
    c["ids"] = [r.id() for _ in range(6)]  # name parent obj_name desc icon icon_state
    c["dir"] = r.u8()
    if v.gen >= 307:
        s = r.u8()
        c["special"] = r.u32() if s == 0x0F else s
    else:
        c["special"] = 1
    c["text"] = r.id()
    c.update(maptext=CLASS_DEFAULTS["maptext"], pair1=CLASS_DEFAULTS["pair1"], pair2=CLASS_DEFAULTS["pair2"])
    if v.compat >= 494:
        c["maptext"] = r.id()
        c["pair1"] = (r.u16(), r.u16())
        if v.compat >= 508:
            c["pair2"] = (r.u16(), r.u16())
    c["suffix"] = r.id()
    if v.gen < 306:
        raise SystemExit("GEN < 306 class records are not supported")
    c["flags"] = r.u32()
    c["flags_hi"] = r.u32() if v.compat >= 514 else 0
    c["tables"] = [r.id() for _ in range(5)]  # verbs procs init init_vars var_table
    c["extra"] = r.id() if v.compat >= 514 else 0xFFFF
    c["layer"] = r.take(4)
    c["transform"] = r.take(24) if v.compat >= 500 and r.u8() else None
    c["colour"] = r.take(80) if v.compat >= 509 and r.u8() else None
    c["overrides"] = r.id()
    return c


def write_class(w, v, c, i):
    def need(field, present):
        if not present and c[field] != CLASS_DEFAULTS[field]:
            refuse(f"class {i} {field}={c[field]!r} needs compat beyond {v.compat}")

    for x in c["ids"]:
        w.id(x)
    w.u8(c["dir"])
    if c["special"] < 0x0F:
        w.u8(c["special"])
    else:
        w.u8(0x0F)
        w.u32(c["special"])
    w.id(c["text"])
    need("maptext", v.compat >= 494)
    need("pair1", v.compat >= 494)
    need("pair2", v.compat >= 508)
    if v.compat >= 494:
        w.id(c["maptext"])
        w.u16(c["pair1"][0]); w.u16(c["pair1"][1])
        if v.compat >= 508:
            w.u16(c["pair2"][0]); w.u16(c["pair2"][1])
    w.id(c["suffix"])
    w.u32(c["flags"])
    need("flags_hi", v.compat >= 514)
    if v.compat >= 514:
        w.u32(c["flags_hi"])
    for x in c["tables"]:
        w.id(x)
    need("extra", v.compat >= 514)
    if v.compat >= 514:
        w.id(c["extra"])
    w.raw(c["layer"])
    need("transform", v.compat >= 500)
    if v.compat >= 500:
        w.u8(1 if c["transform"] else 0)
        if c["transform"]:
            w.raw(c["transform"])
    need("colour", v.compat >= 509)
    if v.compat >= 509:
        w.u8(1 if c["colour"] else 0)
        if c["colour"]:
            w.raw(c["colour"])
    w.id(c["overrides"])


def read_world(r, v):
    """WorldSettings::Read as a list of (name, value) in file order."""
    f = []
    for name in ("mob", "turf", "area", "procs", "init", "domain", "name"):
        f.append((name, r.id()))
    if not v.large and v.gen < 0x170:
        raise SystemExit("GEN < 368 world blocks are not supported")
    f.append(("tick", r.u32()))
    f.append(("client_type", r.id()))
    f.append(("image_type", r.id()))
    f.append(("pair", (r.u16(), r.u16()) if v.lhs >= 0x203 else (v.lhs & 0xFFFF, 0)))
    f.append(("b48", r.u8()))
    f.append(("b49", r.u8()))
    f.append(("w4c", r.u16()))
    f.append(("b4a", r.u8()))
    f.append(("script", r.id()))
    if v.gen < 0x1FB:
        x = r.id()
        f.append(("script_list", [] if x == 0xFFFF else [x]))
    else:
        f.append(("script_list", [r.id() for _ in range(r.u16())]))
    f.append(("view", r.u16()))
    if v.large:
        f.append(("tail", r.take(4 * 4 + 2 + 5 * 4)))
    else:
        f.append(("tail", r.take(2 + (2 + 4 + 4) + 6 + 2 + 2 + 2)))
    f.append(("icon", (r.u16(), r.u16(), r.u16()) if v.lhs >= 0x1C7 else (32, 32, 0x8000)))
    return f


def write_world(w, v, f, src):
    for name, val in f:
        if name == "pair":
            if v.lhs >= 0x203:
                w.u16(val[0]); w.u16(val[1])
            elif val != (v.lhs & 0xFFFF, 0):
                refuse(f"world block pair {val} needs LHS >= 515")
        elif name == "script_list":
            if v.gen < 0x1FB:
                if len(val) > 1:
                    refuse(f"{len(val)} client script ids need GEN >= 507")
                w.id(val[0] if val else 0xFFFF)
            else:
                w.u16(len(val))
                for x in val:
                    w.id(x)
        elif name == "icon":
            if v.lhs >= 0x1C7:
                for x in val:
                    w.u16(x)
            elif val != (32, 32, 0x8000):
                refuse(f"icon_size/map_format {val} need LHS >= 455")
        elif name == "tail":
            w.raw(val)
        elif name in ("tick",):
            w.u32(val)
        elif name in ("b48", "b49", "b4a"):
            w.u8(val)
        elif name in ("w4c", "view"):
            w.u16(val)
        else:
            w.id(val)


def rewrite(d, gen, compat, show=False):
    """`compat` is the header's number list: [LHS] or [LHS, RHS] (RHS defaults to LHS)."""
    lhs, rhs = compat[0], compat[-1]
    base, sgen, slhs, srhs, flags, flagbytes, body, _ = parse_header(d)
    large = bool(flags & 0x40000000)
    src = Ver(sgen, slhs, srhs, large)
    dst = Ver(gen, lhs, rhs, large)
    if show:
        print(f"GEN {sgen} compat {slhs} {srhs} large={large} class compat {src.compat}")
    if min(sgen, gen) < 468:
        raise SystemExit("both GENs must be >= 468")
    r = Rd(d, body, large)
    # grid
    w_, h_, z_ = r.u16(), r.u16(), r.u16()
    total, got = w_ * h_ * z_, 0
    while got < total:
        r.id(); r.id(); r.id()
        got += r.u8()
    r.u32()  # total string bytes
    grid = d[body:r.p]
    classes = [read_class(r, src) for _ in range(r.id())]
    mob_start = r.p
    for _ in range(r.id()):
        r.id(); r.id()
        if r.u8() & 0x80:
            r.take(6)
    mobs = d[mob_start:r.p]
    strings = []
    for _ in range(r.id()):
        n = 0
        while True:
            k = (r.p - base) & 0xFFFF
            ln = r.u16() ^ k
            n += ln
            if ln != 0xFFFF:
                break
        key = (r.p - base) & 0xFF
        raw = r.take(n)
        strings.append(bytes(b ^ ((key + 9 * i) & 0xFF) for i, b in enumerate(raw)))
    crc = r.take(4)
    mid_start = r.p
    for _ in range(r.id()):  # lists
        for _ in range(r.u16()):
            r.id()
    for _ in range(r.id()):  # procs
        r.id(); r.id(); r.id(); r.id(); r.u8(); r.u8()
        if r.u8() >= 0x80:
            r.u32(); r.u8()
        r.id(); r.id(); r.id()
    for _ in range(r.id()):  # vars
        r.u8(); r.u32(); r.id()
    mid = d[mid_start:r.p]
    trailer = r.u32() if sgen >= 512 and slhs >= 512 else 0xFFFF
    tail_start = r.p
    for _ in range(r.id()):  # sb7
        r.id()
    for _ in range(r.id()):  # instances
        r.u8(); r.u32(); r.id()
    for _ in range(r.u32()):  # map-additional
        r.u16(); r.id()
    tail = d[tail_start:r.p]
    world = read_world(r, src)
    rest = d[r.p:]
    if show:
        print(f"classes={len(classes)} strings={len(strings)} vars trailer=0x{trailer:x}")
        for name, val in world:
            print(f"  world.{name} = {val!r}")
        for i, c in enumerate(classes[:8]):
            print(f"  class {i}: " + ", ".join(f"{k}={c[k]!r}" for k in ("maptext", "pair1", "pair2", "flags_hi", "extra", "transform", "colour")))
        return None

    out = Wr(large)
    out.raw(d[:base])
    nums = " ".join(str(x) for x in compat)
    out.raw(f"world bin v{gen}\nmin compatibility v{nums}\n".encode())
    out.raw(flagbytes)
    nbase = base
    out.raw(grid)
    out.id(len(classes))
    for i, c in enumerate(classes):
        write_class(out, dst, c, i)
    out.raw(mobs)
    out.id(len(strings))
    for s in strings:
        n = len(s)
        while True:
            chunk = min(n, 0xFFFF)
            out.u16(chunk ^ ((len(out.b) - nbase) & 0xFFFF))
            n -= chunk
            if chunk != 0xFFFF:
                break
        key = (len(out.b) - nbase) & 0xFF
        out.raw(bytes(b ^ ((key + 9 * i) & 0xFF) for i, b in enumerate(s)))
    out.raw(crc)
    out.raw(mid)
    if gen >= 512 and lhs >= 512:
        out.u32(trailer)
    elif trailer != 0xFFFF:
        refuse(f"vars trailer 0x{trailer:x} needs GEN >= 512 and LHS >= 512")
    out.raw(tail)
    write_world(out, dst, world, src)
    out.raw(rest)
    return bytes(out.b)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dmb")
    ap.add_argument("--gen", type=int)
    ap.add_argument("--compat", help='"LHS RHS" or "LHS"')
    ap.add_argument("-o", "--out", help="output file (default: rewrite in place)")
    ap.add_argument("--show", action="store_true", help="print the version-gated fields and exit")
    a = ap.parse_args()
    d = open(a.dmb, "rb").read()
    if a.show:
        rewrite(d, 516, [516], show=True)
        return
    if a.gen is None or not a.compat:
        ap.error("--gen and --compat are required")
    nums = [int(x) for x in a.compat.split()]
    out = rewrite(d, a.gen, nums)
    # Round trip: rewriting back must reproduce the input byte for byte.
    _, sgen, slhs, srhs, _, _, _, head = parse_header(d)
    src_nums = [int(x) for x in head.split(b"\n")[1].decode().replace("min compatibility v", "").split()]
    if rewrite(out, sgen, src_nums) != d:
        raise SystemExit("dmb_rewrite: round trip mismatch (tool bug)")
    open(a.out or a.dmb, "wb").write(out)
    print(f"dmb_rewrite: GEN {sgen} {slhs} {srhs} -> GEN {a.gen} {nums[0]} {nums[-1]} ({len(d)} -> {len(out)} bytes)")


if __name__ == "__main__":
    main()
