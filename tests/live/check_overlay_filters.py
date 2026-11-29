"""Check the named nested alpha-mask underlay in check_layers.ps1 wire captures."""
import argparse
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools/proxy'))
sys.path.insert(0, str(Path(__file__).resolve().parent))
from appearance_summary import Reader
from check_vision import s2c_frames


def mask(r):
    first = r.num('B')
    return (first & ~0x80) | (r.num('B') << 8) | (r.num('B') << 16) | (r.num('B') << 24) if first & 0x80 else first


def records(path):
    found = []
    for kind, body in s2c_frames(path):
        if kind != 0x26:
            continue
        r = Reader(body)
        r.num('I')
        name = r.text()
        if name != b'masked fill':
            continue
        r.text(); r.num('I')
        for _ in range(3): r.text()
        for _ in range(4): r.num('H')
        r.num('B'); r.num('I')
        for _ in range(3):
            if r.num('B') == 2: r.num('I')
        r.num('I')
        for width in ('H', 'I', 'I'):
            for _ in range(r.num('H')): r.num(width)
        r.num('f'); r.text()
        bits = mask(r)
        for bit, size in [(1,1),(2,1),(4,1),(8,8),(16,4),(32,24),(64,4),(256,1),(512,2),(1024,80)]:
            if bits & bit: r.at += size
        if not bits & 0x800:
            found.append(None)
            continue
        assert r.num('B') == 1, 'expected one filter on the isolated gas underlay'
        filter_kind, tag, identity = r.num('B'), r.num('B'), r.num('I')
        params = mask(r)
        assert filter_kind == 7 and params == 0x32c, (filter_kind, params)
        x, y, flags, icon, source = r.num('f'), r.num('f'), r.num('H'), r.num('I'), r.text()
        found.append((filter_kind, x, y, flags, icon != 0xffff, source))
    assert found, f'no named masked underlay published in {path}'
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('oracle', type=Path)
    parser.add_argument('candidate', type=Path)
    args = parser.parse_args()
    native, ours = records(args.oracle), records(args.candidate)
    wanted = (7, 0.0, 0.0, 0, True, b'')
    assert wanted in native, native
    assert wanted in ours and all(item == wanted for item in ours), ours
    print('PASS: nested underlay retains native alpha filter and a declared mask icon')


if __name__ == '__main__':
    main()
