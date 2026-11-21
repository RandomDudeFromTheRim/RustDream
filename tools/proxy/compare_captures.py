"""Compare two wire_relay.py captures after decrypting both.

Usage: python compare_captures.py <oracle_capture> <ours_capture> [--dump-dir DIR]

Prints per-(direction,type) counts side by side, the opcode ordering, and the
first decrypted body of every type that only one side sends.
"""

import os
import re
import struct
import sys

LINE = re.compile(r"^(c2s|s2c)(?: seq=([0-9a-f]+))? type=0x([0-9a-f]+) len=(\d+) ?(.*)$")


def decrypt_body(cipher, key):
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


def login_key(base, nonce):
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


def load(path):
    frames = []
    base = None
    key = None
    with open(path, "r", encoding="utf-8", errors="replace") as fh:
        for line in fh:
            m = LINE.match(line.strip())
            if not m:
                continue
            direction, _seq, typ_s, _len, hex_s = m.groups()
            typ = int(typ_s, 16)
            payload = bytes.fromhex(hex_s.replace(" ", ""))
            plain = None
            if direction == "c2s" and typ == 0x0001 and base is None and len(payload) >= 14:
                proto, field2, field3 = struct.unpack_from("<III", payload, 0)
                base = (field3 + (field2 << 16) + proto) & 0xFFFFFFFF
                plain = payload
            elif direction == "s2c" and typ == 0x0001 and key is None and base is not None:
                plain = decrypt_body(payload, base)
                if plain is not None and len(plain) >= 11:
                    key = login_key(base, plain[11:])
            elif key is not None:
                plain = decrypt_body(payload, key)
            frames.append((direction, typ, plain if plain is not None else payload, plain is not None))
    return frames


def counts(frames):
    out = {}
    for direction, typ, _body, _ok in frames:
        out[(direction, typ)] = out.get((direction, typ), 0) + 1
    return out


def printable(data, n=140):
    return "".join(chr(b) if 32 <= b < 127 else "." for b in data[:n])


def opcode_sequence(frames):
    return " ".join(f"{d[0]}{t:04x}" for d, t, _b, _o in frames)


def main():
    oracle_path, ours_path = sys.argv[1], sys.argv[2]
    dump_dir = None
    if "--dump-dir" in sys.argv:
        at = sys.argv.index("--dump-dir")
        dump_dir = sys.argv[at + 1]
        os.makedirs(dump_dir, exist_ok=True)

    oracle = load(oracle_path)
    ours = load(ours_path)
    co, cu = counts(oracle), counts(ours)

    print("=== per (direction, type) counts ===")
    print(f"{'dir':4} {'type':6} {'oracle':>7} {'ours':>7}  note")
    for key in sorted(set(co) | set(cu)):
        a, b = co.get(key, 0), cu.get(key, 0)
        note = "" if a == b else ("MISSING-IN-OURS" if b == 0 else ("EXTRA-IN-OURS" if a == 0 else "DIFF"))
        print(f"{key[0]:4} 0x{key[1]:04x} {a:7} {b:7}  {note}")

    print("\n=== opcode sequence (first 220 frames) ===")
    print("oracle:", opcode_sequence(oracle)[:4000])
    print()
    print("ours  :", opcode_sequence(ours)[:4000])

    only_oracle = sorted(k for k in co if k not in cu)
    only_ours = sorted(k for k in cu if k not in co)
    print("\n=== types only in oracle ===", [f"{d}0x{t:04x}" for d, t in only_oracle])
    print("=== types only in ours   ===", [f"{d}0x{t:04x}" for d, t in only_ours])

    if dump_dir:
        for direction, typ, body, ok in oracle:
            if (direction, typ) in co and (direction, typ) not in cu:
                name = f"oracle_{direction}_0x{typ:04x}{'' if ok else '_raw'}.bin"
                with open(os.path.join(dump_dir, name), "wb") as fh:
                    fh.write(body)
        for direction, typ, body, ok in ours:
            if (direction, typ) in cu and (direction, typ) not in co:
                name = f"ours_{direction}_0x{typ:04x}{'' if ok else '_raw'}.bin"
                with open(os.path.join(dump_dir, name), "wb") as fh:
                    fh.write(body)

    # First body of every type, both sides, for eyeballing.
    print("\n=== first body per type (oracle | ours) ===")
    seen = {}
    for direction, typ, body, _ok in oracle:
        seen.setdefault((direction, typ), body)
    seen_ours = {}
    for direction, typ, body, _ok in ours:
        seen_ours.setdefault((direction, typ), body)
    for key in sorted(set(seen) | set(seen_ours)):
        a = seen.get(key)
        b = seen_ours.get(key)
        print(f"{key[0]} 0x{key[1]:04x}")
        print(f"   oracle: {printable(a) if a is not None else '<none>'}")
        print(f"   ours  : {printable(b) if b is not None else '<none>'}")


if __name__ == "__main__":
    main()
