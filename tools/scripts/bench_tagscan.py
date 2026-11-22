"""Compare release executables on a fixture's explicit /proc/bench workload."""
import argparse
import json
import re
import statistics
import time
from pathlib import Path

from winproc import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--dmb", type=Path, help="alternate fixture with /proc/bench returning 100")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    dmb = args.dmb.resolve() if args.dmb else root / "tests/probes_diff/tagscan/tagscan.dmb"
    if not dmb.is_file():
        raise SystemExit(f"compile the fixture with run_diff.ps1 -Build release -Probe {dmb.stem} first")
    candidate = args.candidate.resolve()
    listing = run([str(candidate), str(dmb), "--auto"], capture_output=True, text=True, timeout=30)
    listing.check_returncode()
    match = re.search(r"proc\[(\d+)\] path=/proc/bench ", listing.stdout)
    if not match:
        raise SystemExit(f"no /proc/bench in {dmb}")
    times = {"before": [], "after": []}
    for i in range(args.runs):
        for label, exe in [("before", args.baseline.resolve()), ("after", candidate)]:
            started = time.perf_counter()
            result = run([str(exe), str(dmb), "--auto", "--quiet", "--exec", match[1]],
                         capture_output=True, text=True, timeout=60)
            elapsed = time.perf_counter() - started
            result.check_returncode()
            if "EXEC ok result=100 (tag 0x2a)" not in result.stdout:
                raise AssertionError(f"{label}: unexpected result: {result.stdout[-500:]}")
            times[label].append(elapsed)
            print(f"{label} run={i + 1} seconds={elapsed:.6f}", flush=True)
    print(json.dumps({"seconds": times, "medians": {
        label: statistics.median(values) for label, values in times.items()
    }}))


if __name__ == "__main__":
    main()
