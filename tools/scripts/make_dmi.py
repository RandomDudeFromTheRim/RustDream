"""Write a DMI from a JSON spec, for probe and live-test fixtures.

    python tools/scripts/make_dmi.py spec.json out.dmi

The spec:

    {"width": 4, "height": 4,
     "states": [{"name": "a", "dirs": 4, "frames": 2, "movement": 1, "delay": [1, 2],
                 "tiles": ["ff000080", ["ff0000ff", "00ff00ff", ...], ...]}]}

`tiles` lists one tile per frame and direction in DMI order (frame-major, then
directions S, N, E, W, SE, SW, NE, NW). A tile is one "rrggbbaa" colour for a solid
tile, or width*height colours row by row from the top. A spec file may also hold a
list of {"out": "name.dmi", ...} objects, written next to the spec (no out argument).
"""
import json
import os
import struct
import sys
import zlib


def chunk(kind, data):
    out = struct.pack(">I", len(data)) + kind + data
    return out + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


def rgba(text):
    text = text.lstrip("#")
    if len(text) == 6:
        text += "ff"
    return bytes.fromhex(text)


def dmi_bytes(spec):
    w, h = spec["width"], spec["height"]
    tiles = []
    meta = f"# BEGIN DMI\nversion = 4.0\n\twidth = {w}\n\theight = {h}\n"
    for state in spec["states"]:
        dirs, frames = state.get("dirs", 1), state.get("frames", 1)
        meta += f'state = "{state["name"]}"\n\tdirs = {dirs}\n\tframes = {frames}\n'
        if "delay" in state:
            meta += "\tdelay = " + ",".join(str(d) for d in state["delay"]) + "\n"
        if state.get("movement"):
            meta += "\tmovement = 1\n"
        if len(state["tiles"]) != dirs * frames:
            raise SystemExit(f"state {state['name']!r}: {len(state['tiles'])} tiles, want {dirs * frames}")
        for tile in state["tiles"]:
            pixels = [rgba(tile)] * (w * h) if isinstance(tile, str) else [rgba(p) for p in tile]
            if len(pixels) != w * h:
                raise SystemExit(f"state {state['name']!r}: tile has {len(pixels)} pixels")
            tiles.append(pixels)
    meta += "# END DMI\n"
    count = max(len(tiles), 1)
    columns = next(c for c in range(1, count + 1) if c * c >= count)
    rows = -(-count // columns)
    raw = bytearray()
    for y in range(rows * h):
        raw.append(0)
        for x in range(columns * w):
            index = (y // h) * columns + x // w
            raw += tiles[index][(y % h) * w + x % w] if index < len(tiles) else b"\0\0\0\0"
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", columns * w, rows * h, 8, 6, 0, 0, 0))
    png += chunk(b"zTXt", b"Description\x00\x00" + zlib.compress(meta.encode()))
    png += chunk(b"IDAT", zlib.compress(bytes(raw)))
    png += chunk(b"IEND", b"")
    return png


def main(argv):
    spec_path = argv[1]
    with open(spec_path, encoding="utf-8") as f:
        spec = json.load(f)
    if isinstance(spec, list):
        base = os.path.dirname(os.path.abspath(spec_path))
        for item in spec:
            with open(os.path.join(base, item["out"]), "wb") as out:
                out.write(dmi_bytes(item))
    else:
        with open(argv[2], "wb") as out:
            out.write(dmi_bytes(spec))


if __name__ == "__main__":
    main(sys.argv)
