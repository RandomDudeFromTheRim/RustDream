#!/usr/bin/env python3
"""Create a differential probe: tests/probes_diff/<name>/<name>.dme and .dm.

    python tools/scripts/new_probe.py matrixmath "matrix() forms against dd.exe"
    python tools/scripts/new_probe.py worldmap --map 5x5x1 "turf placement"

The .dme defines PROBE and includes tests/probes_diff/_shared/oracle.dm, which
writes the oracle from every /proc/tN on dd.exe, so a check is added by adding
a `tN` proc. Then run:

    powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Probe <name>
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "tests" / "probes_diff"


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("name", help="probe name (lowercase letters, digits, underscores)")
    ap.add_argument("about", help="one line: what the probe checks")
    ap.add_argument("--map", help="WxHxZ world size, if the checks need turfs")
    args = ap.parse_args()
    if not re.fullmatch(r"[a-z][a-z0-9_]*", args.name):
        raise SystemExit("name must be lowercase letters, digits and underscores")
    folder = ROOT / args.name
    if folder.exists():
        raise SystemExit(f"{folder} already exists")
    world = [f"/world", f'\tname = "{args.name} probe"', "\ttick_lag = 1"]
    if args.map:
        w, h, z = args.map.lower().split("x")
        world += [f"\tmaxx = {w}", f"\tmaxy = {h}", f"\tmaxz = {z}"]
    dm = "\n".join([
        f"// {args.about}",
        "// Each /proc/tN is one check; its return value is compared with dd.exe's.",
        "",
        *world,
        "",
        "/proc/t1()",
        '\treturn "todo"',
        "",
    ])
    dme = f'#define PROBE "{args.name}"\n#include "{args.name}.dm"\n#include "../_shared/oracle.dm"\n'
    folder.mkdir(parents=True)
    # LF only: .gitattributes stores text as LF.
    (folder / f"{args.name}.dm").write_bytes(dm.encode())
    (folder / f"{args.name}.dme").write_bytes(dme.encode())
    print(f"created {folder}")


if __name__ == "__main__":
    main()
