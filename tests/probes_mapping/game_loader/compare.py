"""Compare cache snapshots, tile footprints and live objects in loader traces."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path


def read_trace(path):
    maps = {}
    current = None
    done = False
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        if not line.strip():
            continue
        row = json.loads(line)
        stage = row["stage"]
        if stage == "begin":
            current = maps.setdefault(row["path"], defaultdict(list))
        elif stage == "done":
            done = True
        elif stage != "start":
            current[stage].append(row)
    if not done:
        raise ValueError(f"incomplete trace: {path}")
    return maps


def tile_key(row):
    return row["x"], row["y"], row["z"]


def compare(dd, rust):
    if dd.keys() != rust.keys():
        raise ValueError("the runtimes loaded different map inputs")
    for path, left in dd.items():
        right = rust[path]
        print(path)
        for stage in ("cache", "model", "port"):
            print(f"  {stage}: {'equal' if left[stage] == right[stage] else 'differs'}")
        for port in right["port"]:
            print(f"  port {port['type']} at {tile_key(port)}, dir {port['dir']}, "
                  f"{port['width']}x{port['height']}")
        dd_tiles, rust_tiles = ({tile_key(r): r for r in rows["tile"]} for rows in (left, right))
        tile_diff = sum(dd_tiles.get(key) != rust_tiles.get(key) for key in dd_tiles.keys() | rust_tiles.keys())
        print(f"  tile rows: DD {len(dd_tiles)}, Rust {len(rust_tiles)}, different {tile_diff}")
        if len(left["result"]) != 1 or len(right["result"]) != 1:
            raise ValueError(f"missing result row: {path}")
        a, b = left["result"][0], right["result"][0]
        print(f"  load and bounds: DD {a.get('loaded')} {a.get('bounds')}, "
              f"Rust {b.get('loaded')} {b.get('bounds')}")
        dd_objects, rust_objects = (Counter(row["objects"]) for row in (a, b))
        print(f"  object totals: DD {sum(dd_objects.values())}, Rust {sum(rust_objects.values())}")
        print(f"  extra objects under DD: {dict(dd_objects - rust_objects)}")
        print(f"  extra objects under Rust: {dict(rust_objects - dd_objects)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dreamdaemon", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    compare(read_trace(args.dreamdaemon), read_trace(args.rust))


if __name__ == "__main__":
    main()
