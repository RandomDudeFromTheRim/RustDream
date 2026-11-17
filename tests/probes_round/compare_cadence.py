"""Compare matching DreamDaemon and Rust queue traces after Master readiness."""

import argparse
from collections import Counter, defaultdict
import csv
from decimal import Decimal
from pathlib import Path
import sys

EVENTS = ("check_queue", "run_queue", "queue_dispatch", "fire_dispatch")


def load_trace(path, tick_lag, ticks):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = csv.reader(stream, delimiter="\t")
        events = [(Decimal(time), event, proc) for time, event, proc in filter(None, rows)]
    ready = [time for time, event, _ in events if event == "master_ready"]
    if len(ready) != 1:
        raise ValueError(f"{path}: expected one Master readiness event, got {len(ready)}")
    origin = ready[0]
    if max(time for time, _, _ in events) < origin + ticks * tick_lag:
        raise ValueError(f"{path}: trace ends before {ticks} awake ticks")
    buckets = defaultdict(Counter)
    subsystems = defaultdict(Counter)
    for time, event, proc in events:
        offset = (time - origin) / tick_lag
        if 0 < offset <= ticks:
            if offset != offset.to_integral_value():
                raise ValueError(f"{path}: time {time} is off the {tick_lag} tick grid")
            tick = int(offset)
            buckets[tick][event] += 1
            if event == "fire_dispatch":
                subsystems[tick][proc] += 1
    return origin, buckets, subsystems


def render_paths(counts):
    return "|".join(f"{path}={n}" for path, n in sorted(counts.items()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dreamdaemon", type=Path)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("--tick-lag", type=Decimal, default=Decimal("0.5"))
    parser.add_argument("--ticks", type=int, default=26)
    args = parser.parse_args()
    if args.ticks < 1 or args.tick_lag <= 0:
        parser.error("tick-lag and ticks must be positive")
    dd, rust = [load_trace(path, args.tick_lag, args.ticks)
                for path in (args.dreamdaemon, args.runtime)]
    for engine, (origin, _, subsystems) in (("DD", dd), ("Rust", rust)):
        fired_ticks = sorted(subsystems)
        if fired_ticks:
            first, last = (origin + tick * args.tick_lag for tick in (fired_ticks[0], fired_ticks[-1]))
            print(f"{engine} fire dispatch world.time {first} through {last}", file=sys.stderr)
        else:
            print(f"{engine} no fire dispatch in the comparison window", file=sys.stderr)
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(["post_init_tick", "dd_time", "rust_time",
                     *(f"{engine}_{event}" for event in EVENTS for engine in ("dd", "rust")),
                     "dd_fired_paths", "rust_fired_paths"])
    for tick in range(1, args.ticks + 1):
        writer.writerow([tick, dd[0] + tick * args.tick_lag, rust[0] + tick * args.tick_lag,
                         *(trace[1][tick][event] for event in EVENTS for trace in (dd, rust)),
                         render_paths(dd[2][tick]), render_paths(rust[2][tick])])


if __name__ == "__main__":
    main()
