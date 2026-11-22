#!/usr/bin/env python3
"""Check docs/dmb-format.md against a real large-id 516 .dmb, independently of the Rust parser.

Walks header, grid, classes, mobtypes, strings, lists, procs, vars, sb7, instances,
map-additional data and the world block, asserts each section ends where the next
starts, and prints the numbers the doc's reference section quotes. Optionally also
runs the Rust parser (`--exe`) and compares its section offsets with these.

    python tools/scripts/dmb_check.py ..\\tgstation\\tgstation.dmb
    python tools/scripts/dmb_check.py game.dmb --exe target/release/byond-dmb.exe
    python tools/scripts/dmb_check.py game.dmb --class /obj/structure/window

From Git Bash set MSYS_NO_PATHCONV=1 so a --class path like /obj/x is not rewritten.

Only the large-id profile is walked (header flags bit 30); the narrow profile's mobtype
layout is not fully known. Exit code 1 means a doc claim failed.
"""
import argparse
import os
import struct
import sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import winproc  # noqa: E402

failures = []


def check(ok, what):
    print(("ok   " if ok else "FAIL ") + what)
    if not ok:
        failures.append(what)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dmb")
    ap.add_argument("--exe", help="byond-dmb.exe; cross-check its DM_DEBUG_LAYOUT offsets")
    ap.add_argument("--class", dest="cls", action="append", default=[],
                    help="dump the decoded fields of this class path (repeatable)")
    ap.add_argument("--string", dest="strings", action="append", default=[], type=lambda v: int(v, 0),
                    help="print the string table entry with this id (repeatable, 0x.. allowed)")
    args = ap.parse_args()

    d = open(args.dmb, "rb").read()
    u8 = lambda o: d[o]
    u16 = lambda o: struct.unpack_from("<H", d, o)[0]
    u32 = lambda o: struct.unpack_from("<I", d, o)[0]
    f32 = lambda o: struct.unpack_from("<f", d, o)[0]

    # header: skip '#' lines, "world bin v<GEN>", "min compatibility v<LHS>[ <RHS>]", u32 flags
    pos = 0
    while d[pos:pos + 1] == b"#":
        pos = d.index(b"\n", pos) + 1
    base = pos
    eol = d.index(b"\n", pos)
    gen = int(d[pos + 11:eol])
    pos = eol + 1
    eol = d.index(b"\n", pos)
    compat = d[pos:eol].decode().replace("min compatibility v", "").split()
    lhs, rhs = int(compat[0]), int(compat[-1])
    flags = u32(eol + 1)
    large = bool(flags & 0x40000000)
    print(f"gen={gen} lhs={lhs} rhs={rhs} flags={flags:#x} large={large} base={base}")
    if not large:
        sys.exit("narrow-id files are not supported by this checker")
    p = eol + 5
    if flags & 0x80000000:
        p += 4

    # grid
    w, h, z = struct.unpack_from("<3H", d, p)
    p += 6
    got = 0
    while got < w * h * z:
        got += u8(p + 12)
        p += 13
    total_str = u32(p)
    p += 4
    print(f"grid {w}x{h}x{z}, total_string_bytes={total_str} @{p - 4:#x}")

    # strings are needed to name classes, so locate them after walking classes
    class_start = p
    ncls = u32(p)
    q = p + 4
    ents = []
    sizes = Counter()
    for _ in range(ncls):
        sh = 4 if u8(q + 0x19) == 0x0F else 0
        # transform flag (+6 f32), then colour-matrix flag (+20 f32), then the
        # overriding-vars id (built-in var overrides keyed by string id)
        tpos = q + 0x52 + sh
        cpos = tpos + 1 + (24 if u8(tpos) else 0)
        size = cpos + 1 + (80 if u8(cpos) else 0) + 4 - q
        ents.append((q, sh, q + size - 4))
        sizes[size] += 1
        q += size
    print(f"classes {ncls} @{class_start:#x}, entry sizes {dict(sizes)}, end {q:#x}")

    # mobtypes
    mob_start = q
    nmob = u32(q)
    q += 4
    for _ in range(nmob):
        q += 8
        sf = u8(q)
        q += 1
        if sf & 0x80:
            q += 6
    print(f"mobtypes {nmob} @{mob_start:#x}, end {q:#x}")

    # strings (XORJUMP9)
    str_start = q
    nstr = u32(q)
    q += 4
    strs = []
    total = 0
    for _ in range(nstr):
        length = u16(q) ^ ((q - base) & 0xFFFF)
        q += 2
        assert length != 0xFFFF, "chained string length not handled"
        key = (q - base) & 0xFF
        strs.append(bytes(d[q + i] ^ ((key + 9 * i) & 0xFF) for i in range(length)))
        q += length
        total += length + 1
    check(total == total_str, f"sum(len+1) {total} == total_string_bytes {total_str}")
    print(f"strings {nstr} @{str_start:#x}, end {q:#x}, NQCRC word {u32(q):#x}")
    q += 4

    def string(i):
        return strs[i] if i < nstr else b"?"

    for i in args.strings:
        print(f"string {i:#x} = {string(i)!r}")

    # lists
    list_start = q
    nlist = u32(q)
    q += 4
    lists = []
    for _ in range(nlist):
        n = u16(q)
        q += 2
        lists.append([u32(q + 4 * i) for i in range(n)])
        q += 4 * n
    print(f"lists {nlist} @{list_start:#x}")

    # procs
    proc_start = q
    nproc = u32(q)
    q += 4
    null_names = 0
    bad_lists = 0
    for _ in range(nproc):
        q += 4  # unused id
        name = u32(q)
        q += 12  # name, desc, verb category
        q += 2  # a, b
        flags_b = u8(q)
        q += 1
        if flags_b >= 0x80:
            q += 5
        for v in (u32(q), u32(q + 4), u32(q + 8)):  # code, locals, args
            if v not in (0xFFFF, 0xFFFFFFFF) and v >= nlist:
                bad_lists += 1
        q += 12
        null_names += name in (0xFFFF, 0xFFFFFFFF)
    check(bad_lists == 0, "every proc code/locals/args id is a valid list index")
    print(f"procs {nproc} @{proc_start:#x} ({null_names} with a null name)")

    # vars
    var_start = q
    nvar = u32(q)
    q += 4 + 9 * nvar
    trailer = u32(q)
    q += 4
    modes = Counter(lists[trailer][1::2]) if trailer < nlist else {}
    print(f"vars {nvar} @{var_start:#x}, trailer list {trailer} ({len(lists[trailer]) // 2} pairs, modes {dict(modes)})")

    # sb7, instances
    sb7_start = q
    nsb7 = u32(q)
    q += 4 + 4 * nsb7
    print(f"sb7 {nsb7} @{sb7_start:#x}")
    inst_start = q
    ninst = u32(q)
    q += 4 + 9 * ninst
    print(f"instances {ninst} @{inst_start:#x}, end {q:#x}")

    # map additional data
    nadd = u32(q)
    q += 4 + 6 * nadd
    print(f"map additional {nadd} entries, end {q:#x}")

    # world block, in DD's fixed order for a large-id file
    ids = [u32(q + 4 * i) for i in range(7)]
    print(f"world: mob={ids[0]} turf={ids[1]} area={ids[2]} global_init_proc={ids[4]} name={string(ids[6])!r}")
    q += 28
    tick = u32(q)
    q += 12  # tick_millis, client type, image type
    if lhs >= 0x203:
        q += 4
    q += 5  # u8, u8, u16, u8
    script = u32(q)
    q += 4
    q += 2 + 4 * u16(q)
    view = u16(q)
    q += 2
    vw, vh = (2 * view + 1,) * 2 if view < 0x100 else (view >> 8, view & 0xFF)
    if flags & 0x200 and w < 22 and h < 22:
        vw, vh = w, h
    q += 4 * 4 + 2 + 4 * 5
    if lhs >= 0x1C7:
        icon_w, icon_h, map_format = struct.unpack_from("<3H", d, q)
        q += 6
    else:
        icon_w, icon_h, map_format = 32, 32, 0x8000
    print(f"world: tick_millis={tick} client_script={script} view={vw}x{vh} icon_size={icon_w}x{icon_h} "
          f"map_format={map_format:#x}")
    ncache = u32(q)
    check(q + 4 + 5 * ncache == len(d), f"cache-file table ({ncache} entries @{q:#x}) ends at EOF")

    # class sanity: names are slash paths, parents are valid, flag bytes sit where the doc says
    bad = [i for i, (e, _, _) in enumerate(ents)
           if not string(u32(e)).startswith(b"/") or (u32(e + 4) not in (0xFFFF, 0xFFFFFFFF) and u32(e + 4) >= ncls)]
    check(not bad, f"all {ncls} class names are paths and parents are valid class ids")
    bad_lists = sum(1 for e, sh, _ in ents for off in (0x42, 0x46)
                    if u32(e + off + sh) not in (0xFFFF, 0xFFFFFFFF) and u32(e + off + sh) >= nlist)
    check(bad_lists == 0, "every class overrides/var_list id is a valid list index")

    by_name = {string(u32(e)).decode("latin-1"): (e, sh, bo) for e, sh, bo in ents}
    for path in args.cls:
        if path not in by_name:
            check(False, f"class {path} exists")
            continue
        e, sh, bo_at = by_name[path]
        ov, vl = u32(e + 0x42 + sh), u32(e + 0x46 + sh)
        parent = u32(e + 4)
        parent = string(u32(ents[parent][0])).decode('latin-1') if parent < ncls else None
        print(f"{path}: parent={parent} desc={string(u32(e + 0xC))!r} "
              f"icon_state={string(u32(e + 0x14))!r} dir={u8(e + 0x18)} special={u8(e + 0x19):#x} "
              f"atom_flags={u8(e + 0x2E + sh):#x} layer={f32(e + 0x4E + sh)} initializer={u32(e + 0x3E + sh):#x}")
        print(f"  overrides list {ov:#x}: {lists[ov][:12] if ov < nlist else None}")
        print(f"  var_list   list {vl:#x}: {lists[vl][:12] if vl < nlist else None}")
        bo = u32(bo_at)
        if bo < nlist:
            words, k, named = lists[bo], 0, []
            while k < len(words):
                # key (string id), then a value: tag word, data word, and a low half for numbers
                key, tag = words[k], words[k + 1] & 0xFF if k + 1 < len(words) else 0
                step = 4 if tag == 0x2A else 3
                named.append(f"{string(key).decode('latin-1')}:{words[k + 1:k + step]}")
                k += step
            print(f"  builtin_overrides list {bo:#x}: {named}")

    if args.exe:
        env = dict(os.environ, DM_DEBUG_LAYOUT="1")
        out = winproc.run([os.path.abspath(args.exe), args.dmb, "--auto", "--quiet"], env=env,
                          capture_output=True, text=True, errors="replace")
        text = out.stdout + out.stderr
        want = {f"classes@{class_start:#x}/{ncls}", f"mobtypes@{mob_start:#x}/{nmob}",
                f"strings@{str_start:#x}/{nstr}", f"lists@{list_start:#x}", f"procs@{proc_start:#x}",
                f"vars@{var_start:#x}", f"sb7@{sb7_start:#x}", f"instances@{inst_start:#x}"}
        for item in sorted(want):
            check(item in text, f"byond-dmb reports {item}")

    print(f"\n{len(failures)} failure(s)")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
