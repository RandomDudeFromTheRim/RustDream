"""Encode the game's cached static Copy operand in the compiled Copy probe."""

import argparse
from pathlib import Path
import re
import struct
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    info = subprocess.check_output(
        [str(args.runtime.resolve()), str(args.input), "--auto"],
        text=True, encoding="utf-8",
    )
    if not re.search(r"^gen=516 .* large=false\b", info, re.MULTILINE):
        raise SystemExit("Expected a small BYOND 516 probe DMB")
    offset = int(re.search(r"^\s*lists@0x([0-9a-f]+)$", info, re.MULTILINE)[1], 16)
    code = int(re.search(r"path=/obj/copy_user/proc/initialize_tile .*? code=(\d+)", info)[1])
    copy_proc = int(re.search(r"proc\[(\d+)\] path=/obj/copy_other/proc/Copy", info)[1])
    data = bytearray(args.input.read_bytes())
    count = struct.unpack_from("<H", data, offset)[0]
    if code >= count:
        raise SystemExit("Missing probe bytecode list")

    cursor = offset + 2
    for _ in range(code):
        size = struct.unpack_from("<H", data, cursor)[0]
        cursor += 2 + size * 2
    size = struct.unpack_from("<H", data, cursor)[0]
    cursor += 2
    words = struct.unpack_from(f"<{size}H", data, cursor)
    calls = [i for i in range(size - 5)
             if words[i:i + 4] == (0x142, 0x143, 0x29, 0xffdd) and words[i + 5] == 0]
    if len(calls) != 1:
        raise SystemExit("Expected one zero-argument call on an explicit cached receiver")
    struct.pack_into("<HH", data, cursor + (calls[0] + 3) * 2, 0xffdf, copy_proc)
    with args.output.open("xb") as output:
        output.write(data)


if __name__ == "__main__":
    main()
