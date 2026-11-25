"""Summarize s2c 0x0007 worldstate frames in a wire_relay capture.

Usage: python tools/proxy/worldstate_summary.py <capture.hex> [--self-ref 5 --self-key 0x98c4]

Prints one line per 0x0007 with its flags, x/y tile, the explicit-eye
descriptor (kind 0 tag and typed value), the nonempty object-array counts,
and where a chosen self ref/key appears. Useful for checking client.eye sends:
a bare `new` is the one-time retract when `client.mob` enters a container, not
an eye-record refresh; an explicit eye keeps its own `0x0008` record.
"""

import argparse
import struct
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tests" / "live"))
sys.path.insert(0, str(REPO / "tools" / "proxy"))
from check_vision import s2c_frames  # noqa: E402

# docs/NETWORK-PROTOCOL.md: ten counted arrays, each record starting [id, key].
ARRAYS = [
    ("new", 0), ("pos", 6), ("bind", 4), ("dir", 1), ("app", 4),
    ("pixel", 8), ("bounds", 8), ("step", 8),
]


def u32(data, at):
    return struct.unpack_from("<I", data, at)[0]


def u16(data, at):
    return struct.unpack_from("<H", data, at)[0]


def parse_arrays(data, at, target):
    """Walk the counted object arrays after the vision prologue."""
    counts = []
    hits = []
    records = []
    for name, payload in ARRAYS:
        if at >= len(data):
            break
        count = data[at]
        at += 1
        if count:
            counts.append(f"{name}:{count}")
        for _ in range(count):
            ref, key = u32(data, at), u16(data, at + 4)
            extra = ""
            if name == "app":
                extra = f"#{u32(data, at + 6)}"
            records.append(f"{name}={ref}/{key:x}{extra}")
            at += 6 + payload
            if target == (ref, key):
                hits.append(name)
    # Array 9/10 are per-record visContents/particles; their counts are almost
    # always zero in these captures. Stop rather than guess at a particle body.
    if at < len(data) and data[at] == 0:
        at += 1
    if at < len(data) and data[at] == 0:
        at += 1
    return ",".join(counts) or "-", hits, records, at


def parse(body, target=None, refs=False):
    r = 0
    flags = body[r]
    r += 1
    out = {"flags": f"0x{flags:02x}"}
    if flags & 0x02:
        out["x"], out["eye_x"] = struct.unpack_from("<HH", body, r)
        r += 4
    if flags & 0x04:
        out["y"], out["eye_y"] = struct.unpack_from("<HH", body, r)
        r += 4
    if flags & 0x06:
        kind = body[r]
        r += 1
        if kind == 0:
            tag = body[r]
            value = u32(body, r + 1)
            out["eye"] = f"kind0 tag=#{tag:x} value={value}"
            r += 5
        else:
            out["eye"] = f"kind{kind}"
        r += 21  # view mode, appid flags, pad, glide, tile width, x, y
    if flags & 0x08:
        out["view_ox"] = u16(body, r)
        r += 2
    if flags & 0x10:
        out["view_oy"] = u16(body, r)
        r += 2
    if flags & 0x20:
        out["sight"] = body[r]
        r += 1
    if flags & 0x40:
        if body[r] != 4:
            out["dm_value"] = "unparsed"
            return out
        r += 9
    if flags & 0x80:
        sub = body[r]
        r += 1
        out["sub"] = f"0x{sub:02x}"
        if sub & 1:
            out["dark"] = body[r]
            r += 1
        if sub & 2:
            out["invis"] = body[r]
            r += 1
        if sub & 4:
            out["sight32"] = u32(body, r)
            r += 4
        for bit, n, name in ((8, 4, "rect"), (0x10, 2, "origin"),
                             (0x20, 4, "screen"), (0x40, 4, "bounds")):
            if sub & bit:
                r += 2 * n

    tail = body[r:]
    array0 = "empty"
    if tail:
        count = tail[0]
        if count == 1 and len(tail) >= 7:
            array0 = f"bare ref={u32(tail, 1)} key={u16(tail, 5):#x}"
        elif count == 0 and len(tail) > 1 and tail[1] == 1:
            appid = u32(tail, 40) if len(tail) >= 44 else None
            array0 = f"full ref={u32(tail, 2)} appid={appid}"
        else:
            array0 = f"count={count}"
    out["array0"] = array0
    arrays, hits, records, _ = parse_arrays(body, r, target)
    out["arrays"] = arrays
    if refs and records:
        out["records"] = " ".join(records)
    if target is not None:
        out["self"] = ",".join(hits) if hits else "absent"
    else:
        out["self"] = array0
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("capture")
    ap.add_argument("--self-ref", type=lambda v: int(v, 0))
    ap.add_argument("--self-key", type=lambda v: int(v, 0))
    ap.add_argument("--refs", action="store_true", help="print every array record id/key")
    args = ap.parse_args()
    target = None
    if args.self_ref is not None or args.self_key is not None:
        target = (args.self_ref or 0, args.self_key or 0)
    index = 0
    for typ, body in s2c_frames(args.capture):
        if typ != 0x0007 or not body:
            continue
        index += 1
        state = parse(body, target, args.refs)
        fields = " ".join(f"{k}={v}" for k, v in state.items())
        print(f"{index:05d} {fields}")


if __name__ == "__main__":
    main()
