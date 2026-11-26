#!/usr/bin/env python3
"""Summarize decrypted 0x00f0 animate frames from a wire_relay.py capture.

Usage: python animate_summary.py <capture> [--kind 0d] [--limit N] [--stats]

Prints the header and every step of each matching frame, following the 516.1667
layout in src/net/animate.rs. With --kind 0d it also reads the 0x0033 image
creates and reports whether each step's from/to appid names the image's own
appearance.
"""

import argparse
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from decode_capture import LINE, decrypt_body, login_key  # noqa: E402


def load(path):
    """Yield (line number, direction, type, decrypted body) for a capture."""
    base = None
    key = None
    with open(path, "r", encoding="utf-8", errors="replace") as fh:
        for line_no, line in enumerate(fh, 1):
            m = LINE.match(line.strip())
            if not m:
                continue
            direction, _seq, typ_s, _len_s, hex_s = m.groups()
            typ = int(typ_s, 16)
            payload = bytes.fromhex(hex_s.replace(" ", ""))
            if direction == "c2s" and typ == 0x0001 and base is None and len(payload) >= 14:
                proto, field2, field3 = struct.unpack_from("<III", payload, 0)
                base = (field3 + (field2 << 16) + proto) & 0xFFFFFFFF
                body = payload
            elif direction == "s2c" and typ == 0x0001 and key is None and base is not None:
                body = decrypt_body(payload, base)
                if body is not None and len(body) >= 11:
                    key = login_key(base, body[11:])
            elif key is not None:
                body = decrypt_body(payload, key)
            else:
                body = None
            yield line_no, direction, typ, body if body is not None else payload


def decode_animate(body):
    at = 0

    def take(n):
        nonlocal at
        chunk = body[at:at + n]
        if len(chunk) != n:
            raise ValueError(f"short frame at byte {at}: wanted {n}")
        at += n
        return chunk

    def u8():
        return take(1)[0]

    def u16():
        return struct.unpack("<H", take(2))[0]

    def u32():
        return struct.unpack("<I", take(4))[0]

    def f32():
        return struct.unpack("<f", take(4))[0]

    kind = u8()
    ref = u32()
    ver = u16()
    delay = f32()
    # 516.1667: no version-gated u16 tag between delay and chain (build >= 1562).
    chain = u8()
    count = u16()
    steps = []
    prev_ext = False
    want_base = chain != 0
    for _ in range(count):
        from_id = u32()
        to_id = u32()
        time = f32()
        loops = struct.unpack("<i", take(4))[0]
        easing = u8()
        low = u8()
        flags = low
        if low & 0x80:
            flags |= u16() << 16
        head = flags & 0x4000_0004 != 0
        step_delay = f32() if head or prev_ext else None
        seq = u16()
        if head:
            want_base = True
        tag = u32() if want_base else None
        want_base = False
        command = ""
        if flags & 0x1000_0000:
            chars = []
            while True:
                ch = u8()
                if ch == 0:
                    break
                chars.append(chr(ch))
            command = "".join(chars)
        ext = f32() if flags & 0x8 else None
        prev_ext = flags & 0x8 != 0
        steps.append(dict(from_id=from_id, to_id=to_id, time=time, loops=loops,
                          easing=easing, flags=flags, delay=step_delay, seq=seq,
                          tag=tag, command=command, ext=ext))
    if at != len(body):
        raise ValueError(f"trailing bytes: consumed {at} of {len(body)}")
    return dict(kind=kind, ref=ref, ver=ver, delay=delay, chain=chain,
                count=count, steps=steps)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("capture")
    ap.add_argument("--kind", type=lambda v: int(v, 16), help="only this ref kind (e.g. 0d or 0x0d)")
    ap.add_argument("--limit", type=int, default=0, help="print at most N frames (0 = all)")
    ap.add_argument("--line", type=int, default=0, help="only the capture line with this number")
    ap.add_argument("--stats", action="store_true",
                    help="aggregate chain/count and delays instead of printing frames")
    args = ap.parse_args()

    frames = list(load(args.capture))
    stats = {"undecodable": 0, "frames": 0, "chain": {}, "count": {}, "delay": {},
             "step_delay": {}, "refs": {}}
    shown = 0
    # Keep the appid from the most recent 0x0033 for each image, in wire order.
    images = {}
    for line, direction, typ, body in frames:
        if direction == "s2c" and typ == 0x0033 and body is not None and len(body) >= 8:
            image_id, appid = struct.unpack_from("<II", body, 0)
            images[image_id] = appid
        if direction != "s2c" or typ != 0x00f0 or body is None:
            continue
        try:
            anim = decode_animate(body)
        except (ValueError, IndexError, struct.error) as exc:
            stats["undecodable"] += 1
            if not args.stats:
                print(f"line {line}: undecodable 0x00f0: {exc}")
            continue
        if args.kind is not None and anim["kind"] != args.kind:
            continue
        if args.stats:
            stats["frames"] += 1
            for name, key in (("chain", anim["chain"]), ("count", anim["count"]),
                              ("delay", round(anim["delay"], 3))):
                stats[name][key] = stats[name].get(key, 0) + 1
            stats["refs"][anim["ref"]] = stats["refs"].get(anim["ref"], 0) + 1
            for step in anim["steps"]:
                key = round(step["delay"], 3) if step["delay"] is not None else None
                stats["step_delay"][key] = stats["step_delay"].get(key, 0) + 1
            continue
        appid = images.get(anim["ref"]) if args.kind == 0x0d else None
        match = "" if appid is None else (
            f" from0={'ok' if anim['steps'] and anim['steps'][0]['from_id'] == appid else 'DIFF'}"
            f"[{appid:#x}]")
        print(f"line {line}: kind={anim['kind']:#04x} ref={anim['ref']:#x} ver={anim['ver']} "
              f"delay={anim['delay']:.3f} chain={anim['chain']:#04x} count={anim['count']}{match}")
        for i, step in enumerate(anim["steps"]):
            print(f"  step {i}: from={step['from_id']:#x} to={step['to_id']:#x} "
                  f"time={step['time']:.3f} loops={step['loops']} easing={step['easing']:#x} "
                  f"flags={step['flags']:#010x} delay={step['delay']} seq={step['seq']:#x} "
                  f"tag={step['tag'] if step['tag'] is None else hex(step['tag'])}"
                  f" ext={step['ext']} cmd={step['command']!r}")
        shown += 1
        if args.limit and shown >= args.limit:
            break
    if args.stats:
        print(f"frames={stats['frames']} undecodable={stats['undecodable']} refs={len(stats['refs'])}")
        for name in ("chain", "count", "delay", "step_delay"):
            values = ", ".join(f"{key}:{value}" for key, value in sorted(
                stats[name].items(), key=lambda item: (item[0] is None, item[0])))
            print(f"{name}: {values}")
        top = sorted(stats["refs"].items(), key=lambda item: -item[1])[:10]
        print("top refs: " + ", ".join(f"{key:#x}:{value}" for key, value in top))
    else:
        print(f"shown {shown} frame(s)")


if __name__ == "__main__":
    main()
