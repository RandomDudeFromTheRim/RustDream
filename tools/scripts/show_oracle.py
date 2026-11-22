#!/usr/bin/env python3
"""Print a probe's dd.exe oracle (and rustyond's value) one check at a time, readable.

    python tools/scripts/show_oracle.py viewrules            # every check
    python tools/scripts/show_oracle.py viewrules T5 T12     # some checks
    python tools/scripts/show_oracle.py viewrules --fail     # only failing checks, ours beside dd
    python tools/scripts/show_oracle.py builtins --fail --words  # only the differing words

Values are split on "|"; a part with three or more "/" is drawn as a grid, one row per
"/"-separated piece (the probe helpers in viewrules* write map grids that way). With
--fail the oracle and rustyond grids are printed side by side, from results.tsv.
With --words each "|" part is split on spaces and only the words that differ are
printed (for long `name=value name=value` lines).
"""

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "tests" / "probes_diff"


def parts(value):
    return value.split("|")


def is_grid(part):
    return part.count("/") >= 3


def show_words(label, dd, ours):
    print(f"== {label}")
    dd_parts = parts(dd)
    our_parts = parts(ours) + [""] * max(0, len(dd_parts) - len(parts(ours)))
    for i, d in enumerate(dd_parts):
        dw, ow = d.split(), our_parts[i].split()
        ow += [""] * max(0, len(dw) - len(ow))
        diffs = [(a, b) for a, b in zip(dw, ow) if a != b] + [("", b) for b in ow[len(dw):] if b]
        if diffs:
            print(f"part {i}:")
            for a, b in diffs:
                print(f"  dd {a:<40} ours {b}")


def show(label, dd, ours=None):
    print(f"== {label}")
    dd_parts = parts(dd)
    our_parts = parts(ours) if ours is not None else [None] * len(dd_parts)
    our_parts += [None] * (len(dd_parts) - len(our_parts))
    for i, d in enumerate(dd_parts):
        o = our_parts[i]
        if is_grid(d):
            drows = d.split("/")
            orows = o.split("/") if o else []
            width = max((len(r) for r in drows), default=0)
            for j, row in enumerate(drows):
                other = orows[j] if j < len(orows) else ""
                mark = "" if o is None else ("   " if other == row else " * ")
                print(row.ljust(width) + ("" if o is None else mark + other))
            print("--")
        else:
            if o is None or o == d:
                print(d)
            else:
                print(f"dd:   {d}\nours: {o}")


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("probe")
    ap.add_argument("checks", nargs="*")
    ap.add_argument("--fail", action="store_true", help="only failing checks, with rustyond's value")
    ap.add_argument("--words", action="store_true", help="with --fail: print only the differing words")
    args = ap.parse_args()
    oracle = ROOT / args.probe / f"oracle_{args.probe}.txt"
    rows = {}
    for line in oracle.read_text(encoding="utf-8", errors="replace").splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            rows[k] = v
    ours = {}
    status = {}
    results = ROOT / "results.tsv"
    if args.fail and results.exists():
        for line in results.read_text(encoding="utf-8", errors="replace").splitlines():
            cols = line.split("\t")
            if len(cols) >= 5 and cols[0] == args.probe:
                status[cols[1]] = cols[2]
                ours[cols[1]] = cols[4]
    for k, v in rows.items():
        if args.checks and k not in args.checks:
            continue
        if args.fail:
            if status.get(k) != "FAIL":
                continue
            if args.words:
                show_words(k, v, ours.get(k, ""))
            else:
                show(k, v, ours.get(k, ""))
        else:
            show(k, v)


if __name__ == "__main__":
    main()
