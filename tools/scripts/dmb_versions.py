#!/usr/bin/env python3
"""Run the differential suite on worlds rewritten to older DMB versions.

Each spec rewrites every compiled probe world with tools/scripts/dmb_rewrite.py (as if
dm.exe 514/515 had built it), then dd.exe and rustyond both run the result. The default
specs cover each version gate between GEN 500 and 516 that changes the file layout:

    515 514 468   GEN 515: class compat is LHS (514), layout as compiled
    514 514 514   GEN 514: class compat is RHS, here 514 (same layout)
    514 514 513   class compat 513: no high flags word, no extra id
    514 514 508   class compat 508: no colour-matrix flag
    514 514 507   class compat 507: no second maptext u16 pair
    514 514 499   class compat 499: no transform flag
    514 514 468   class compat 468: no maptext id or u16 pair

GEN 511 and older drop the vars trailer, which dm.exe 516 always fills with a list id,
so dmb_rewrite.py refuses them (`--spec "511 511 511"` shows it). Those gates are covered
by the unit tests and by the real GEN 495 worlds the corpus test walks.

    python tools/scripts/dmb_versions.py -Probe classrecord,arith
    python tools/scripts/dmb_versions.py --spec "514 514 468" -Probe classrecord

Arguments other than --spec are passed to run_diff.ps1 (default: -Build fast -Quiet
-ReuseOracle). Exit 1 when any spec has a FAIL line.
"""
import os
import re
import subprocess
import sys

SPECS = ["515 514 468", "514 514 514", "514 514 513", "514 514 508", "514 514 507",
         "514 514 499", "514 514 468"]


def main():
    args = sys.argv[1:]
    specs = []
    while "--spec" in args:
        i = args.index("--spec")
        specs.append(args[i + 1])
        del args[i:i + 2]
    specs = specs or SPECS
    extra = list(args)
    if not any(a.lower() == "-build" for a in extra):
        extra += ["-Build", "fast"]
    for flag in ("-Quiet", "-ReuseOracle"):
        if flag.lower() not in (a.lower() for a in extra):
            extra.append(flag)
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    harness = os.path.join(root, "tests", "probes_diff", "run_diff.ps1")
    bad = 0
    for spec in specs:
        cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", harness,
               "-DmbRewrite", spec] + extra
        out = subprocess.run(cmd, capture_output=True, text=True, errors="replace",
                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)).stdout
        summary = next((l for l in out.splitlines() if l.startswith("SUMMARY:")), "no summary")
        skips = []
        try:
            with open(os.path.join(root, "tests", "probes_diff", "results.tsv"), encoding="utf-8-sig") as f:
                skips = [l.split("\t") for l in f if "\tREWRITE_SKIP\t" in l]
        except OSError:
            pass
        print(f"[{spec}] {summary} rewrite-skipped probes={len(skips)}", flush=True)
        if os.environ.get("DMB_VERSIONS_SHOW_SKIPS"):
            for row in skips:
                print(f"    skip {row[0]}: {row[-1].strip()}")
        fails = [l for l in out.splitlines() if re.search(r"\b(FAIL|COMPILE_ERR|OURS_\w+)\b", l) and not l.startswith("SUMMARY")]
        for l in fails:
            print("    " + l.strip())
        if "FAIL=0" not in summary:
            bad += 1
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
