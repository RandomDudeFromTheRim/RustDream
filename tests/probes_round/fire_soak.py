"""Run or validate the full-game 12,000-tick idle fire regression."""

import argparse
import json
from pathlib import Path
import re
import subprocess

FIRE_PREFIX = "AUDIT-FIRE "
ERROR_PREFIX = "AUDIT-ERROR "
SOAK_TICKS = 12000
IGNITE = "/datum/controller/subsystem/proc/ignite"


def check(log, min_fire):
    start = end = None
    buckets = {}
    boot_audit_seen = False
    forbidden = 0
    with log.open(encoding="utf-8-sig") as stream:
        for line in stream:
            if match := re.match(r"^ROUND playing tick=(\d+)", line):
                start = int(match[1])
            elif match := re.match(r"^ROUND simulated_ticks=(\d+) final_tick=(\d+)", line):
                completed, end = map(int, match.groups())
                if completed != SOAK_TICKS:
                    raise ValueError(f"expected {SOAK_TICKS} simulation ticks, found {completed}")
            elif line.startswith("AUDIT total="):
                boot_audit_seen = True
            elif line.startswith(FIRE_PREFIX):
                data = json.loads(line[len(FIRE_PREFIX):])
                calls = data["calls"] or {}
                entries = sum(n for path, n in calls.items()
                              if path.startswith("/datum/controller/subsystem/") and path.endswith("/fire"))
                buckets[data["tick"]] = entries, calls.get(IGNITE, 0)
            elif line.startswith(ERROR_PREFIX):
                error = json.loads(line[len(ERROR_PREFIX):])
                message = error["message"].lower()
                if "invalid reagent" in message or "two signs share" in message:
                    forbidden += error["count"]

    if start is None or end is None or end - start != SOAK_TICKS:
        raise ValueError("missing the completed playing and soak window")
    if not boot_audit_seen:
        raise ValueError("missing the boot audit summary")
    if forbidden:
        raise ValueError(f"{forbidden} reagent or duplicate sign errors")
    entries = sum(count for tick, (count, _) in buckets.items() if start < tick <= end)
    if entries <= min_fire:
        raise ValueError(f"only {entries} fire entries, expected more than {min_fire}")
    if not buckets.get(end, (0, 0))[1]:
        raise ValueError(f"no subsystem dispatch at final tick {end}")
    print(f"Playing at tick {start}, {entries} fire entries through tick {end}, "
          f"{buckets[end][1]} final-tick dispatches, zero reagent/sign errors")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("--runtime", type=Path)
    parser.add_argument("--dmb", type=Path)
    parser.add_argument("--min-fire", type=int, default=100000)
    parser.add_argument("--timeout", type=int, default=1800)
    args = parser.parse_args()
    if (args.runtime is None) != (args.dmb is None):
        parser.error("provide --runtime and --dmb together to launch a soak")
    if args.runtime is not None:
        dmb = args.dmb.resolve(strict=True)
        command = [str(args.runtime.resolve(strict=True)), dmb.name, "--auto", "--quiet",
                   "--boot", "--until-mc", "300", "--serve", "4", "--boot-audit",
                   "--headless-round", "300", "--round-sim", str(SOAK_TICKS)]
        with args.log.open("xb") as output:
            subprocess.run(command, cwd=dmb.parent, stdout=output,
                           stderr=subprocess.STDOUT, timeout=args.timeout, check=True)
    try:
        check(args.log, args.min_fire)
    except ValueError as error:
        raise SystemExit(str(error)) from error


if __name__ == "__main__":
    main()
