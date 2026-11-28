"""Collect suite failures and coverage exclusions; this does not run either suite."""
import argparse
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path

from winproc import run


ROOT = Path(__file__).resolve().parents[2]


def suite_report(name, path, key, status, executable):
    lines = [f"## {name}", ""]
    if not path.is_file():
        return lines + [f"Missing results: `{path}`. Run this suite before drawing conclusions.", ""]
    # Harness TSV cells are unquoted and may contain bare CR from native error
    # messages. Only LF separates rows; CSV/universal-newline readers split CR too.
    text = path.read_bytes().decode("utf-8-sig")
    lines_in = text.split("\n")
    header = lines_in[0].rstrip("\r").split("\t")
    if key not in header or status not in header:
        raise ValueError(f"{path}: missing {key}/{status} columns")
    rows = []
    for number, line in enumerate(lines_in[1:], 2):
        if not line.rstrip("\r"):
            continue
        row = dict(zip(header, line.rstrip("\r").split("\t", len(header) - 1)))
        if not row.get(key) or not row.get(status):
            raise ValueError(f"{path}:{number}: missing check or verdict")
        rows.append(row)
    if not rows:
        raise ValueError(f"{path}: empty results")
    timestamp = datetime.fromtimestamp(path.stat().st_mtime, timezone.utc).isoformat()
    lines += [f"Input: `{path}`, written {timestamp}.", "",
              "Counts: " + ", ".join(f"{k}={v}" for k, v in sorted(Counter(row[status] for row in rows).items())), ""]
    if executable.is_file() and path.stat().st_mtime < executable.stat().st_mtime:
        lines += ["**STALE:** results predate the current executable; rerun the suite.", ""]
    failures = [row for row in rows if row[status] not in ("PASS", "PASS_NUM", "DRIVER")
                and not row[status].startswith(("N-A", "NA_", "SKIP_", "ORACLE"))]
    if failures:
        lines += ["| Check | Verdict |", "|---|---|"]
        for row in failures:
            label = row[key] + (" " + row["Check"] if "Check" in row else "")
            lines.append(f"| {label.replace('|', '&#124;')} | {row[status]} |")
        lines += [""]
    else:
        lines += ["No failures in these results.", ""]
    lines += ["N/A and skips are coverage exclusions, not passing semantic checks. "
              "A result file may cover only a selected subset; its timestamp does not establish build provenance.", ""]
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--diff-results", type=Path, default=ROOT / "tests/probes_diff/results.tsv")
    parser.add_argument("--od-results", type=Path, default=ROOT / "tests/opendream/results.tsv")
    parser.add_argument("--out", type=Path, default=ROOT / "logs/parity/inventory.md")
    args = parser.parse_args()
    revision = run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    dirty = run(["git", "status", "--porcelain"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    executable = ROOT / "target/release/byond-dmb.exe"
    lines = ["# Parity test inventory", "",
             f"Generated {datetime.now(timezone.utc).isoformat()} at checkout `{revision}`; dirty={bool(dirty)}.", "",
             "This report inventories known test outcomes, not all remaining engine differences. "
             "Source-confirmed gaps and triage rules live in `docs/PARITY-GAPS.md`.", ""]
    sources = list((ROOT / "src").rglob("*.rs"))
    if not executable.is_file():
        lines += ["**Missing release executable.** Build before rerunning the suites.", ""]
    elif any(source.stat().st_mtime > executable.stat().st_mtime for source in sources):
        lines += ["**Source is newer than the release executable.** Rebuild before treating results as current.", ""]
    lines += suite_report("Differential suite", args.diff_results.resolve(), "Probe", "Status", executable)
    lines += suite_report("OpenDream corpus against DD", args.od_results.resolve(), "test", "verdict", executable)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text("\n".join(lines), encoding="utf-8")
    print(f"Wrote {args.out.resolve()}")


if __name__ == "__main__":
    main()
