"""Write a tiny solid-colour DMI for the live client test world."""
import struct
import sys
import zlib

W = H = 32
STATES = [
    ("floor", (90, 90, 90, 255)),
    ("wall", (30, 30, 40, 255)),
    ("player", (220, 40, 40, 255)),
    ("box", (40, 90, 220, 255)),
    ("npc", (40, 200, 60, 255)),
    ("blank", (0, 0, 0, 0)),
]


def chunk(kind, data):
    out = struct.pack(">I", len(data)) + kind + data
    return out + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


def main(path):
    count = len(STATES)
    sheet_w = W * count
    rows = []
    for y in range(H):
        row = bytearray([0])
        for _, rgba in STATES:
            for x in range(W):
                # 1-px darker border so tiles are distinguishable in screenshots
                edge = x == 0 or y == 0 or x == W - 1 or y == H - 1
                r, g, b, a = rgba
                if edge:
                    r, g, b = r // 2, g // 2, b // 2
                row += bytes((r, g, b, a))
        rows.append(bytes(row))
    raw = b"".join(rows)
    meta = "# BEGIN DMI\nversion = 4.0\n\twidth = 32\n\theight = 32\n"
    for name, _ in STATES:
        meta += f'state = "{name}"\n\tdirs = 1\n\tframes = 1\n'
    meta += "# END DMI\n"
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", sheet_w, H, 8, 6, 0, 0, 0))
    png += chunk(b"zTXt", b"Description\x00\x00" + zlib.compress(meta.encode()))
    png += chunk(b"IDAT", zlib.compress(raw))
    png += chunk(b"IEND", b"")
    open(path, "wb").write(png)


if __name__ == "__main__":
    main(sys.argv[1])
