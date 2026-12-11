"""Verify native execution and interpreter exits for the compiled numeric DMB fixture."""

import argparse
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "tools" / "scripts"))
import winproc


def run(command, env):
    result = winproc.run(command, env=env, capture_output=True, text=True, errors="replace", timeout=30)
    if result.returncode:
        raise SystemExit("\n".join((result.stdout + result.stderr).splitlines()[-40:]))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--library", required=True, type=Path)
    parser.add_argument("--dmb", type=Path, default=ROOT / "tests/probes_diff/chaplain_numeric/chaplain_numeric.dmb")
    args = parser.parse_args()
    command = [args.runtime.resolve(strict=True), args.dmb.resolve(strict=True), "--auto"]
    baseline = os.environ.copy()
    baseline.pop("RUSTYOND_CHAPLAIN", None)
    baseline.pop("RUSTYOND_CHAPLAIN_STATS", None)
    proc_list = run(command, baseline).stdout
    procedures = dict(re.findall(r"^proc\[(\d+)\] path=/proc/(t\d+)\b", proc_list, re.MULTILINE))
    indices = sorted(procedures, key=lambda index: int(procedures[index][1:]))
    if len(indices) != 8:
        raise SystemExit(f"Expected eight numeric fixture checks, found {len(indices)}")
    command += ["--quiet", "--exec-seq", ",".join(indices)]

    interpreted = run(command, baseline)
    enabled = baseline | {
        "RUSTYOND_CHAPLAIN": str(args.library.resolve(strict=True)),
        "RUSTYOND_CHAPLAIN_STATS": "1",
    }
    native = run(command, enabled)
    lines = re.findall(r"^SEQ proc\[.*$", native.stdout, re.MULTILINE)
    if len(lines) != 8 or lines != re.findall(r"^SEQ proc\[.*$", interpreted.stdout, re.MULTILINE):
        raise SystemExit(f"Native and interpreter results differ\n{interpreted.stdout[-1600:]}\n{native.stdout[-1600:]}")
    stats = re.search(r"^\[chaplain\] compiled=(\d+) rejected=(\d+) entered=(\d+) guards=(\d+) exits=(\d+)$",
                      native.stderr, re.MULTILINE)
    if stats is None:
        raise SystemExit(f"Chaplain did not report execution statistics\n{native.stderr[-1600:]}")
    compiled, _, entered, guards, exits = map(int, stats.groups())
    # The fixture exercises five numeric callees, a text input and three different side exits.
    if compiled < 5 or entered < 8 or guards < 1 or exits < 3:
        raise SystemExit(f"The fixture did not exercise the intended native paths\n{native.stderr[-1600:]}")
    print("\n".join(lines))
    print(stats.group())


if __name__ == "__main__":
    main()
