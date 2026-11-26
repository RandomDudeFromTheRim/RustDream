#!/usr/bin/env python3
"""Summarize runechat image frames in a wire_relay.py capture.

Usage: python runechat_summary.py <capture> [--limit N] [--grep TEXT]

Follows 0x0026 appearances to label each 0x0033 create, 0x0035 modify and
kind-0x0d 0x00f0 animate step with its maptext. This makes an old look being
replayed under a new message visible without decoding the whole capture by hand.
"""

import argparse
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from animate_summary import decode_animate, load  # noqa: E402
from appearance_summary import Reader  # noqa: E402


def appearance(body):
    """Return (name, text, maptext) from a decrypted 0x0026 body."""
    try:
        r = Reader(body)
        r.num("I")
        name = r.text()
        r.text()
        r.num("I")
        r.text()
        text = r.text()
        maptext = r.text()
    except (IndexError, struct.error, ValueError):
        return None
    def show(raw):
        return raw.decode("utf-8", "replace").replace("\n", "\\n")
    return show(name), show(text), show(maptext)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("capture")
    ap.add_argument("--limit", type=int, default=0, help="print at most N events")
    ap.add_argument("--grep", default=None, help="only events whose line mentions TEXT")
    args = ap.parse_args()

    looks = {}
    shown = 0
    needle = args.grep.casefold() if args.grep else None
    for line, direction, typ, body in load(args.capture):
        if direction != "s2c" or body is None:
            continue
        if typ == 0x0026:
            desc = appearance(body)
            if desc is not None:
                looks[struct.unpack_from("<I", body, 0)[0]] = desc
        elif typ == 0x0033 and len(body) >= 8:
            image_id, appid = struct.unpack_from("<II", body, 0)
            label = looks.get(appid, ("?", "?", "?"))
            text = f"line {line}: create image={image_id:#x} appid={appid:#x} " \
                   f"maptext={label[2]!r}"
            if needle is None or needle in text.casefold():
                print(text)
                shown += 1
        elif typ == 0x0035 and len(body) >= 8:
            image_id, appid = struct.unpack_from("<II", body, 0)
            label = looks.get(appid, ("?", "?", "?"))
            text = f"line {line}: modify image={image_id:#x} appid={appid:#x} " \
                   f"maptext={label[2]!r}"
            if needle is None or needle in text.casefold():
                print(text)
                shown += 1
        elif typ == 0x00f0:
            try:
                anim = decode_animate(body)
            except (ValueError, IndexError, struct.error):
                continue
            if anim["kind"] != 0x0d:
                continue
            for index, step in enumerate(anim["steps"]):
                from_look = looks.get(step["from_id"], ("?", "?", "?"))
                to_look = looks.get(step["to_id"], ("?", "?", "?"))
                text = f"line {line}: anim image={anim['ref']:#x} step={index} " \
                       f"from={step['from_id']:#x} to={step['to_id']:#x} " \
                       f"from_text={from_look[2]!r} to_text={to_look[2]!r}"
                if needle is None or needle in text.casefold():
                    print(text)
                    shown += 1
        if args.limit and shown >= args.limit:
            break
    print(f"shown {shown} event(s)")


if __name__ == "__main__":
    main()
