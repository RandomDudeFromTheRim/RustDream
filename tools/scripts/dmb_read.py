#!/usr/bin/env python3
"""DMB reader: header -> flags -> grid -> classes -> mobtypes -> string table.

Implements the 20kdc byond-data-docs layout, validated against BYOND 516.1688
compiler output. Strings use XORJUMP9 with a file-position-derived key.
"""
import struct
import sys


class Reader:
    def __init__(self, data, base=0):
        self.d = data
        self.p = 0
        self.base = base

    def u8(self):
        v = self.d[self.p]
        self.p += 1
        return v

    def u16(self):
        v = struct.unpack_from("<H", self.d, self.p)[0]
        self.p += 2
        return v

    def u32(self):
        v = struct.unpack_from("<I", self.d, self.p)[0]
        self.p += 4
        return v

    def f32(self):
        v = struct.unpack_from("<f", self.d, self.p)[0]
        self.p += 4
        return v

    def ids(self, large):
        return self.u32() if large else self.u16()

    def peek(self, n=4):
        return self.d[self.p:self.p + n]


def xorjump9(buf, key):
    out = bytearray(len(buf))
    k = key & 0xFF
    for i, b in enumerate(buf):
        out[i] = b ^ k
        k = (k + 9) & 0xFF
    return bytes(out)


class DMB:
    def __init__(self, data):
        self.d = data
        self.base = data.find(b"world bin")
        if self.base < 0:
            raise ValueError("no world bin header")
        self.gen = self.lhs = self.rhs = 0
        self.flags = 0
        self.large = False
        self.strings = []
        self.classes = []
        self.mobtypes = []

    def parse_header(self):
        d = self.d
        # walk lines from the start; skip '#' comments
        pos = 0
        while pos < len(d):
            eol = d.find(b"\n", pos)
            if eol < 0:
                raise ValueError("unterminated header")
            line = d[pos:eol].decode("latin1")
            if not line.startswith("#"):
                break
            pos = eol + 1
        # "world bin vNNN" at pos
        if not d[pos:].startswith(b"world bin v"):
            raise ValueError(f"bad first line at {pos}: {d[pos:pos+30]!r}")
        self.base = pos
        eol = d.find(b"\n", pos)
        line = d[pos:eol].decode("latin1")
        self.gen = int(line.split("v")[1])
        pos = eol + 1
        # "min compatibility vLHS RHS"  or  "min compatibility vLHS"
        eol = d.find(b"\n", pos)
        line = d[pos:eol].decode("latin1")
        parts = line.replace("min compatibility v", "").split()
        self.lhs = int(parts[0])
        self.rhs = int(parts[1]) if len(parts) > 1 else self.lhs
        self.r = Reader(d, self.base)
        self.r.p = eol + 1
        return self

    def parse_body(self):
        r = self.r
        self.flags = r.u32()
        self.large = bool(self.flags & 0x40000000)
        if self.flags & 0x80000000:
            self.flags2 = r.u32()
        # Sub-Block 0: grid
        self.width = r.u16()
        self.height = r.u16()
        self.zlevels = r.u16()
        cells = self.width * self.height * self.zlevels
        self.grid = []
        got = 0
        while got < cells:
            turf = r.ids(self.large)
            area = r.ids(self.large)
            extra = r.ids(self.large)
            count = r.u8()
            if count == 0:
                raise ValueError(f"zero grid run at 0x{r.p:x}")
            self.grid.append((turf, area, extra, count))
            got += count
        # total size of all strings
        self.grid_end = r.p
        self.total_str_bytes = r.u32()
        self.after_strsize = r.p
        self._parse_classes()
        self.after_classes = r.p
        self._parse_mobtypes()
        self.after_mobtypes = r.p
        self._parse_strings()
        return self

    def _parse_classes(self):
        r = self.r
        n = r.ids(self.large)
        g, lhs, rhs = self.gen, self.lhs, self.rhs
        for _ in range(n):
            c = {}
            c["name"] = r.ids(self.large)
            c["parent"] = r.ids(self.large)
            c["objName"] = r.ids(self.large)
            c["description"] = r.ids(self.large)
            c["icon"] = r.ids(self.large)
            c["icon_state"] = r.ids(self.large)
            c["direction"] = r.u8()
            c["dmInterface_long"] = False
            if g >= 307:
                v = r.u8()
                if v == 0x0F:
                    v = r.u32()
                    c["dmInterface_long"] = True
                c["dmInterface"] = v
                # an arg is present in the original when long; we consumed u32 above
            c["text"] = r.ids(self.large)
            if rhs >= 494:
                c["maptext"] = r.ids(self.large)
                c["maptextWidth"] = r.u16()
                c["maptextHeight"] = r.u16()
            if rhs >= 508:
                c["maptextX"] = r.u16()
                c["maptextY"] = r.u16()
            c["suffix"] = r.ids(self.large)
            c["cflags"] = r.u32() if g >= 306 else r.u8()
            c["verbList"] = r.ids(self.large)
            c["procList"] = r.ids(self.large)
            c["initializer"] = r.ids(self.large)
            c["initializedVars"] = r.ids(self.large)
            c["definingVars"] = r.ids(self.large)
            if g >= 267:
                c["layer"] = r.f32()
            if rhs >= 500:
                c["hasTransform"] = r.u8()
                if c["hasTransform"]:
                    c["transform"] = [r.f32() for _ in range(6)]
            if rhs >= 509:
                c["hasColourMatrix"] = r.u8()
                if c["hasColourMatrix"]:
                    c["colourMatrix"] = [r.f32() for _ in range(20)]
            if g >= 306:
                c["overridingVars"] = r.ids(self.large)
            self.classes.append(c)

    def _parse_mobtypes(self):
        r = self.r
        n = r.ids(self.large)
        for _ in range(n):
            m = {}
            m["clazz"] = r.ids(self.large)
            m["key"] = r.ids(self.large)
            sf = r.u8()
            m["sightFlags"] = sf
            if sf >= 0x80:
                m["sightFlagsEx"] = r.u32()
                m["seeInDark"] = r.u8()
                m["seeInvisible"] = r.u8()
            self.mobtypes.append(m)

    def _parse_strings(self):
        r = self.r
        n = r.ids(self.large)
        self.string_table_offset = r.p
        self.string_meta = []
        for i in range(n):
            start = r.p
            # encrypted u16 length at this position
            acc = 0
            parts = []
            while True:
                lp = r.p
                enc = r.u16()
                L = enc ^ ((lp - self.base) & 0xFFFF)
                if L == 0xFFFF:
                    parts.append(0xFFFF)
                    acc += 0xFFFF
                    continue
                acc += L
                break
            data_pos = r.p
            raw = r.d[data_pos:data_pos + acc]
            if len(raw) < acc:
                raise ValueError(f"truncated string at 0x{data_pos:x}")
            dec = xorjump9(raw, (data_pos - self.base) & 0xFF)
            # acc includes the (absent) null terminator
            self.strings.append(dec[:max(acc - 1, 0)].decode("latin1"))
            self.string_meta.append((start, data_pos, acc))
            r.p = data_pos + acc
        if self.gen >= 468:
            self.string_hash = r.u32()
            self.string_hash_offset = r.p - 4
        return self

    def dump(self):
        print(f"gen={self.gen} lhs={self.lhs} rhs={self.rhs} flags=0x{self.flags:08x} large={self.large}")
        print(f"grid {self.width}x{self.height}x{self.zlevels} runs={len(self.grid)} end=0x{getattr(self,'grid_end',0):x}")
        print(f"total_str_bytes={self.total_str_bytes} at 0x{getattr(self,'after_strsize',0):x}")
        print(f"classes={len(self.classes)} end=0x{getattr(self,'after_classes',0):x}")
        print(f"mobtypes={len(self.mobtypes)} end=0x{getattr(self,'after_mobtypes',0):x}")
        print(f"strings={len(self.strings)} table@0x{self.string_table_offset:x} end@0x{self.r.p:x}")
        print("--- first 25 strings ---")
        for i, s in enumerate(self.strings[:25]):
            print(f"[{i}] {s!r}")
        print("--- classes ---")
        for i, c in enumerate(self.classes[:12]):
            nm = self.strings[c["name"]] if c["name"] < len(self.strings) else f"#{c['name']}"
            print(f"  {i}: name={nm} parent={c['parent']} dir={c['direction']} dmif={c.get('dmInterface')} cflags=0x{c['cflags']:x}")


def main():
    path = sys.argv[1]
    data = open(path, "rb").read()
    dmb = DMB(data).parse_header().parse_body()
    dmb.dump()


if __name__ == "__main__":
    main()
