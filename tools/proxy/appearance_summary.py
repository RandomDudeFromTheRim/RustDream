"""Summarize decoded 0x0026 frames from decode_capture.py --dump DIR."""
import argparse
import struct
from pathlib import Path


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def num(self, fmt):
        value = struct.unpack_from("<" + fmt, self.data, self.at)[0]
        self.at += struct.calcsize("<" + fmt)
        return value

    def text(self):
        end = self.data.index(0, self.at)
        value, self.at = self.data[self.at:end], end + 1
        return value


def summarize(path, wide=False):
    r = Reader(path.read_bytes())
    identity, name, suffix = r.num("I"), r.text(), r.text()
    icon, state, text, maptext = r.num("I"), r.text(), r.text(), r.text()
    box = [r.num("H") for _ in range(4)]
    direction, word = r.num("B"), r.num("I")
    for _ in range(3):
        if r.num("B") == 2:
            r.num("I")
    ref = r.num("I")
    verbs = [r.num("I" if wide else "H") for _ in range(r.num("H"))]
    overlays = [r.num("I") for _ in range(r.num("H"))]
    underlays = [r.num("I") for _ in range(r.num("H"))]
    layer, screen = r.num("f"), r.text()
    print(f"{identity}: {name!r} icon={icon} state={state!r} dir={direction} "
          f"word={word:#x} layer={layer} screen={screen!r} text={text!r} "
          f"tail={r.data[r.at:].hex()}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--wide-verbs", action="store_true")
    args = parser.parse_args()
    for path in sorted(args.directory.glob("*_s2c_0x0026.bin")):
        summarize(path, args.wide_verbs)


if __name__ == "__main__":
    main()
