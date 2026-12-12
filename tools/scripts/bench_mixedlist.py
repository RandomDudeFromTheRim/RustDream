"""Time the mixed associative-list workload in two release binaries."""

import argparse
import os
from pathlib import Path
import re
import shutil
import statistics
import tempfile

from bench_deletion_epoch import measure
from winproc import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    root = Path(__file__).resolve().parents[2]
    tests = root / "tests/probes_diff"
    binaries = [args.baseline.resolve(), args.candidate.resolve()]
    samples = [[], []]
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    env = {name: value for name, value in os.environ.items()
           if not name.startswith(("RUSTYOND_", "DM_TRACE"))}
    with tempfile.TemporaryDirectory(prefix="rustdream-mixedlist-") as directory:
        work = Path(directory)
        shutil.copytree(tests / "mixedlist", work / "mixedlist", ignore=shutil.ignore_patterns(
            "*.dmb", "*.rsc", "*.txt", "*.key", "*.tsv"))
        (work / "_shared").mkdir()
        shutil.copyfile(tests / "_shared/oracle.dm", work / "_shared/oracle.dm")
        dme = work / "mixedlist/mixedlist.dme"
        result = run([str(byond / "dm.exe"), str(dme)], capture_output=True, text=True, env=env)
        if result.returncode:
            raise RuntimeError(result.stdout[-2000:] + result.stderr[-2000:])
        dmb = dme.with_suffix(".dmb")
        listing = run([str(binaries[1]), str(dmb), "--auto"], capture_output=True,
                      text=True, env=env, check=True)
        procs = {name: int(index) for index, name in re.findall(
            r"proc\[(\d+)\] path=/proc/(bench_\w+) ", listing.stdout)}
        for iteration in range(args.runs + 1):
            for index in (iteration % 2, 1 - iteration % 2):
                elapsed = measure(binaries[index], dmb, procs["bench_seed"], procs["bench_mixed"], 0, env)
                if iteration:
                    samples[index].append(elapsed)
    for label, times in zip(("baseline", "candidate"), samples):
        readings = ", ".join(f"{time * 1000:.2f}" for time in times)
        print(f"{label} median {statistics.median(times) * 1000:.2f} ms, runs [{readings}]")


if __name__ == "__main__":
    main()
