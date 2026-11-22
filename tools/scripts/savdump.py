"""Dump a BYOND savefile (.sav) block by block, decoded.

    python tools/scripts/savdump.py FILE [--raw]

The layout (docs/savefile-format.md): a run of blocks, each `u32 size, u8 used`
followed by `size` payload bytes. The first used block is the 16-byte header;
every other used block is one node: `u32 id, u32 parent, u8 name_len,
name (XOR-scrambled), u32 data_len, data (XOR-scrambled)`. Prints every block,
the node tree and each node's decoded value bytes.
"""

import struct
import sys


def unscramble(b, seed):
    out = bytearray()
    k = seed
    for c in b:
        out.append(c ^ k)
        k = (k + 9) & 0xFF
    return bytes(out)


def main():
    path = sys.argv[1]
    raw = "--raw" in sys.argv
    data = open(path, "rb").read()
    pos = 0
    nodes = {}
    first = True
    while pos + 5 <= len(data):
        size, used = struct.unpack_from("<IB", data, pos)
        payload = data[pos + 5:pos + 5 + size]
        print(f"block @{pos:#x} size={size} used={used}")
        pos += 5 + size
        if not used:
            continue
        if first:
            first = False
            if size == 16:
                print("  header", struct.unpack("<IIII", payload))
                continue
        nid, parent, nlen = struct.unpack_from("<IIB", payload, 0)
        name = unscramble(payload[9:9 + nlen], 0x53)
        (dlen,) = struct.unpack_from("<I", payload, 9 + nlen)
        dat = unscramble(payload[13 + nlen:13 + nlen + dlen], 0x3A)
        nodes[nid] = (parent, name, dat)
        print(f"  node id={nid} parent={parent if parent != 0xFFFFFFFF else -1} name={name!r} data[{dlen}]={dat.hex(' ')}")
        if raw:
            print("  raw", payload.hex(" "))
    if pos != len(data):
        print(f"trailing {len(data) - pos} bytes")


if __name__ == "__main__":
    main()
