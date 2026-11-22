"""Check raw BYOND appearance names in visualgraph DD and rustyond captures."""
import argparse
import importlib.util
import struct
from pathlib import Path


def appearance_names(path):
    source = Path(__file__).resolve().parents[2] / "tools/proxy/decode_capture.py"
    spec = importlib.util.spec_from_file_location("wire_decoder", source)
    decoder = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(decoder)
    base = key = None
    names = set()
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        match = decoder.LINE.match(line.strip())
        if not match:
            continue
        direction, _, kind, _, text = match.groups()
        kind = int(kind, 16)
        body = bytes.fromhex(text)
        if direction == "c2s" and kind == 1 and base is None:
            proto, field2, field3 = struct.unpack_from("<III", body)
            base = (field3 + (field2 << 16) + proto) & 0xffffffff
        elif direction == "s2c" and kind == 1 and base is not None:
            plain = decoder.decrypt_body(body, base)
            if plain is not None:
                key = decoder.login_key(base, plain[11:])
        elif direction == "s2c" and kind == 0x26 and key is not None:
            plain = decoder.decrypt_body(body, key)
            if plain is None:
                raise AssertionError(f"invalid appearance checksum: {path}")
            names.add(plain[4:].split(b"\0", 1)[0])
    return names


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", nargs="+")
    args = parser.parse_args()
    required = {b"\xff\x15Mothman", b"\xff\x16Mothman",
                b"\xff\x15" + "Мотылёк".encode(), "�\x16Mothman".encode()}
    for capture in args.captures:
        missing = required - appearance_names(capture)
        if missing:
            raise AssertionError(f"{capture}: missing raw names {sorted(missing)!r}")
        print(f"{capture}: appearance name bytes PASS (4 cases)")


if __name__ == "__main__":
    main()
