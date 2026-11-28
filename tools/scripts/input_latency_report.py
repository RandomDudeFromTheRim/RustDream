"""Summarize an active or completed RUSTYOND_INPUT_LOG text file."""
import argparse
import csv
from collections import Counter, defaultdict
from pathlib import Path


def percentile(values, percent):
    values = sorted(values)
    return values[(len(values) - 1) * percent // 100] if values else 0


def report(path, top=20):
    raw = path.read_text(encoding="utf-8")
    lines = raw.splitlines(keepends=True)
    partial = bool(lines and not lines[-1].endswith("\n"))
    if partial:
        lines.pop()
    dropped = sum(int(line.partition("=")[2]) for line in lines if line.startswith("# dropped_events="))
    capped = any(line.startswith("# byte limit reached") for line in lines)
    reader = csv.DictReader((line for line in lines if not line.startswith("#")), delimiter="\t")
    if not reader.fieldnames or not {"id", "phase", "age_us", "span_us", "proc"}.issubset(reader.fieldnames):
        raise ValueError(f"{path}: missing input trace header")
    commands = defaultdict(dict)
    for row in reader:
        if row.get("phase") is None or row.get("age_us") is None:
            raise ValueError(f"{path}: malformed event row")
        commands[row["id"]][row["phase"]] = row
    groups = defaultdict(lambda: defaultdict(list))
    worst = []
    counts = Counter()
    for identity, events in commands.items():
        counts["commands"] += 1
        counts["dropped_commands"] += "dropped" in events
        counts["completed_flush_boundary"] += "flush_boundary" in events
        start = events.get("dispatch_start", {})
        end = events.get("dispatch_end", {})
        label = start.get("proc") or next(iter(events.values()))["kind"]
        for phase, column, metric in [("dequeued", "span_us", "queue"),
                                       ("dispatch_start", "age_us", "read_to_dispatch"),
                                       ("dispatch_end", "span_us", "dispatch_slice"),
                                       ("flush_boundary", "age_us", "read_to_flush_boundary"),
                                       ("received", "input_gap_us", "inter_input_gap")]:
            value = events.get(phase, {}).get(column)
            if value:
                groups[label][metric].append(int(value))
        if start:
            worst.append((int(start["age_us"]), identity, start, end))
    out = [f"Input latency report: {path.resolve()}",
           "Socket-read observation, not physical keypress/network RTT; dispatch is the first DM slice.",
           "Flush boundary means a server flush attempt, not an acknowledged or rendered effect.",
           f"{dict(counts)}; lost_events={dropped}; capped={capped}; partial_tail={partial}", ""]
    if dropped or capped:
        out.append("WARNING: trace is incomplete; timing distributions can be biased by missing events.")
    for label, metrics in sorted(groups.items()):
        out.append(label)
        for name, values in sorted(metrics.items()):
            out.append(f"  {name}: n={len(values)} p50={percentile(values, 50)/1000:.3f}ms "
                       f"p95={percentile(values, 95)/1000:.3f}ms p99={percentile(values, 99)/1000:.3f}ms "
                       f"max={max(values)/1000:.3f}ms")
    out += ["", f"Worst {top} read-to-dispatch delays:"]
    for delay, identity, start, end in sorted(worst, key=lambda item: item[0], reverse=True)[:top]:
        out.append(f"  id={identity} connection={start['connection']} tick={start['tick']} "
                   f"kind={start['kind']} code={start['code']} delay={delay/1000:.3f}ms "
                   f"slice_us={end.get('span_us', 'pending')} proc={start['proc']}")
    return "\n".join(out) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--top", type=int, default=20)
    args = parser.parse_args()
    text = report(args.trace, args.top)
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text, encoding="utf-8")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
