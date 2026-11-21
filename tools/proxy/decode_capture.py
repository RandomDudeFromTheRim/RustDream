"""Offline decoder for wire_relay.py captures (BYOND 516).

Usage: python decode_capture.py <capture> [--hex N] [--dump DIR]
(--hex N prints the first N body bytes in hex.)

Derives the base key from the unencrypted 0x0001 handshake, decrypts the
0x0001 reply under it to recover the nonce, then decrypts every later frame
body under K_login.
"""

import re
import struct
import sys


def decrypt_body(cipher: bytes, key: int):
    if not cipher:
        return None
    n = len(cipher) - 1
    out = bytearray()
    total = 0
    for c in cipher[:n]:
        p = (c - total - ((key >> (total & 31)) & 0xFF)) & 0xFF
        out.append(p)
        total = (total + p) & 0xFF
    if cipher[n] != total:
        return None
    return bytes(out)


def login_key(base: int, nonce: bytes) -> int:
    n = len(nonce) // 4
    i = 0
    while i < n:
        w = struct.unpack_from("<I", nonce, i * 4)[0]
        if (((w + 0x71BD632F) & 0xFFFFFFFF) >> 1) & 0x02004000 == 0:
            break
        i += 1
    j = i + 1
    if j >= n:
        return base
    return (base + struct.unpack_from("<I", nonce, j * 4)[0]) & 0xFFFFFFFF


LINE = re.compile(r"^(c2s|s2c)(?: seq=([0-9a-f]+))? type=0x([0-9a-f]+) len=(\d+) ?(.*)$")


def printable(data: bytes) -> str:
    text = "".join(chr(b) if 32 <= b < 127 else "." for b in data[:120])
    return text


def main(path, dump_dir=None, hex_bytes=0):
    import os

    if dump_dir:
        os.makedirs(dump_dir, exist_ok=True)
    base = None
    key = None
    counts = {}
    index = 0
    with open(path, "r", encoding="utf-8") as fh:
        for line in fh:
            m = LINE.match(line.strip())
            if not m:
                continue
            direction, _seq, typ_s, _len, hex_s = m.groups()
            typ = int(typ_s, 16)
            payload = bytes.fromhex(hex_s.replace(" ", ""))
            plain = None
            note = ""
            if direction == "c2s" and typ == 0x0001 and base is None and len(payload) >= 14:
                proto, field2, field3 = struct.unpack_from("<III", payload, 0)
                base = (field3 + (field2 << 16) + proto) & 0xFFFFFFFF
                plain = payload
                note = f" handshake proto={proto} f2={field2} base=0x{base:08x}"
            elif direction == "s2c" and typ == 0x0001 and key is None and base is not None:
                plain = decrypt_body(payload, base)
                if plain is not None and len(plain) >= 11:
                    nonce = plain[11:]
                    key = login_key(base, nonce)
                    note = f" reply major={struct.unpack_from('<I', plain, 0)[0]} key=0x{key:08x}"
                else:
                    note = " reply decrypt FAILED"
            else:
                if key is not None:
                    plain = decrypt_body(payload, key)
                note = "" if plain is not None else " decrypt-failed"
            counts[typ] = counts.get(typ, 0) + 1
            body = plain if plain is not None else payload
            if dump_dir:
                index += 1
                name = f"{index:05d}_{direction}_0x{typ:04x}{'' if plain is not None else '_raw'}.bin"
                with open(os.path.join(dump_dir, name), "wb") as out:
                    out.write(body)
            hexed = f" [{body[:hex_bytes].hex(' ')}]" if hex_bytes else ""
            print(f"{direction} 0x{typ:04x} len={len(body)}{note}{hexed} | {printable(body)}")
    print("\n=== type counts ===")
    for typ, count in sorted(counts.items()):
        print(f"0x{typ:04x} {count}")


if __name__ == "__main__":
    dump = None
    if "--dump" in sys.argv:
        at = sys.argv.index("--dump")
        dump = sys.argv[at + 1]
        del sys.argv[at : at + 2]
    hex_bytes = 0
    if "--hex" in sys.argv:
        at = sys.argv.index("--hex")
        hex_bytes = int(sys.argv[at + 1])
        del sys.argv[at : at + 2]
    main(sys.argv[1], dump, hex_bytes)
