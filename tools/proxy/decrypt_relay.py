import re, struct, sys

path = sys.argv[1]
lines = open(path, encoding="utf-8", errors="replace").read().splitlines()

def dec(cipher, key):
    if not cipher:
        return b"", False
    out = bytearray(); s = 0
    for x in cipher[:-1]:
        p = (x - s - ((key >> (s & 31)) & 0xFF)) & 0xFF
        out.append(p); s = (s + p) & 0xFF
    return bytes(out), cipher[-1] == s

def login_key(base, nonce):
    n = len(nonce)//4; i = 0
    while i < n:
        w = struct.unpack_from("<I", nonce, i*4)[0]
        if ((((w + 0x71BD632F) & 0xFFFFFFFF) >> 1) & 0x02004000) == 0:
            break
        i += 1
    j = i+1
    return base if j >= n else (base + struct.unpack_from("<I", nonce, j*4)[0]) & 0xFFFFFFFF

key = None
for line in lines:
    m = re.match(r"c2s type=0x0001 len=\d+ ([0-9a-f ]+)$", line)
    if not m:
        continue
    body = bytes.fromhex(m.group(1).replace(" ", ""))
    proto, field2, field3 = struct.unpack_from("<III", body, 0)
    base = (field3 + (field2 << 16) + proto) & 0xFFFFFFFF
    print("HANDSHAKE base", hex(base), flush=True)
    break

for line in lines:
    m = re.match(r"s2c type=0x0001 len=\d+ ([0-9a-f ]+)$", line)
    if not m:
        continue
    cipher = bytes.fromhex(m.group(1).replace(" ", ""))
    plain, ok = dec(cipher, base)
    print("REPLY ok", ok, "plain", plain.hex(" "), flush=True)
    key = login_key(base, plain[11:])
    print("K_login", hex(key), flush=True)
    break

if key is None:
    sys.exit("no key")

for line in lines:
    m = re.match(r"(c2s|s2c)(?: seq=([0-9a-f]+))? type=0x([0-9a-f]+) len=\d+ ([0-9a-f ]*)$", line)
    if not m:
        continue
    dir, seq, typ_s, hexs = m.groups()
    typ = int(typ_s, 16)
    if typ == 1:
        continue
    cipher = bytes.fromhex(hexs.replace(" ", ""))
    plain, ok = dec(cipher, key)
    tag = f"seq={seq} " if seq else ""
    print(f"{dir} {tag}0x{typ:04x} ok={ok} {plain.hex(' ')} {repr(plain) if len(plain) <= 80 else ''}", flush=True)
