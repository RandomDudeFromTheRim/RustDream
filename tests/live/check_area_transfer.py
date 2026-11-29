"""Check new and changed area bindings and turf ownership in the live fixture."""
import argparse
from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_vision import s2c_frames


def rle(body, at, count):
    values, current = [], 0xffff
    while len(values) < count:
        value = struct.unpack_from('<I', body, at)[0]
        at += 4
        if value == 0xffffffff:
            repeat = body[at] + (1 if values else 2)
            at += 1
            values.extend([current] * repeat)
        else:
            current = value
            values.append(value)
    assert len(values) == count, 'RLE exceeds its cell count'
    return values, at


def check(path):
    names, areas, cells, published = {}, {}, {}, []
    for kind, body in s2c_frames(path):
        if kind == 0x26:
            names[struct.unpack_from('<I', body)[0]] = body[4:].split(b'\0', 1)[0].decode('utf-8')
        elif kind == 0xf1:
            count = struct.unpack_from('<H', body)[0]
            ids = struct.unpack_from(f'<{count}I', body, 2)
            _, at = rle(body, 2 + count * 4, count)
            area_ids, at = rle(body, at, count)
            cells.update(zip(ids, area_ids))
            if at == len(body):
                continue
            bindings = struct.unpack_from('<H', body, at)[0]
            at += 2
            for _ in range(bindings):
                area, appid = struct.unpack_from('<II', body, at)
                at += 8
                assert appid in names, 'area referenced before its appearance definition'
                areas[area] = names[appid]
                published.append(names[appid])
            assert at == len(body), f'unread cell-refresh bytes: {len(body) - at}'
    required = ['transfer area A', 'transfer area A updated',
                'transfer area B', 'transfer area after growth']
    assert all(name in published for name in required), f'missing area publication: {published}'
    assert published.index(required[0]) < published.index(required[1]), published
    expected = {159: required[2], 161: required[2], 179: required[1], 162: required[3]}
    actual = {cell: areas.get(cells.get(cell)) for cell in expected}
    assert actual == expected, f'turf-area ownership: {actual}'
    return actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('oracle', type=Path)
    parser.add_argument('candidate', type=Path)
    args = parser.parse_args()
    assert check(args.oracle) == check(args.candidate)
    print('PASS: native area publication, live turf transfers and post-growth bindings')


if __name__ == '__main__':
    main()
