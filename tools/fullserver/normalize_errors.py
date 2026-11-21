#!/usr/bin/env python3
"""Normalize full-server DreamDaemon and rustyond logs into comparable sites.

rustyond prints one JSON object per site (`ERROR-SITE {...}`). dd.exe prints the
classic multi-line runtime report. Both are keyed here as:

    normalized_file:line|message_template

Numbers, quoted strings, and absolute DM type paths are replaced with stable
placeholders so a value-specific error does not create one site per tick.
"""

from __future__ import annotations

import argparse
import csv
import json
import re
from collections import defaultdict
from pathlib import Path
from typing import Iterable

NUM_RE = re.compile(r"(?<![\w.])-?\d+(?:\.\d+)?(?![\w.])")
PATH_RE = re.compile(r"/[A-Za-z_][A-Za-z0-9_]*(?:/[A-Za-z0-9_]+)+")
QUOTED_RE = re.compile(r'"[^"\n]*"')
WS_RE = re.compile(r"\s+")
DD_SOURCE_RE = re.compile(r"source file:\s*(.+?),\s*(\d+)\s*$")
DD_PROC_RE = re.compile(r"proc name:\s*(.+?)\s+\(([^)]+)\)\s*$")
TIMING_RE = re.compile(r"^(?P<label>[A-Za-z][\w /-]{0,60}?)\s+in\s+(?P<sec>\d+(?:\.\d+)?)\s*s!?\s*$", re.I)
CRASH_RE = re.compile(r"Unhandled exception|0xe06d7363|navmap_pathfinder|CRASH|Panic during", re.I)


def read_lines(path: Path) -> list[str]:
    try:
        with path.open("r", encoding="utf-8", errors="replace") as handle:
            return handle.read().splitlines()
    except OSError:
        return []


def message_template(message: str) -> str:
    text = QUOTED_RE.sub("<S>", message)
    text = PATH_RE.sub("<P>", text)
    text = NUM_RE.sub("<N>", text)
    return WS_RE.sub(" ", text).strip()


def normalize_file(file_name: str) -> str:
    """dd.exe prints an absolute path; rustyond prints the DM-relative name."""
    return file_name.replace("\\", "/").rstrip("/").rsplit("/", 1)[-1] or "<unknown>"


def site_key(file_name: str, line: int, message: str) -> str:
    return f"{normalize_file(file_name)}:{line}|{message_template(message)}"


def split_key(key: str) -> tuple[str, str, str]:
    location, _, template = key.partition("|")
    file_name, _, line = location.rpartition(":")
    return file_name or "<unknown>", line or "0", template


def new_site(message: str, proc: str, report: str = "", first_tick: int = 0) -> dict:
    return {
        "count": 0,
        "message": message,
        "proc": proc,
        "report": report,
        "first_tick": first_tick,
    }


def add_site(sites: dict[str, dict], key: str, site: dict) -> None:
    current = sites.setdefault(key, new_site(site["message"], site["proc"]))
    current["count"] += site["count"]
    if not current["report"] and site.get("report"):
        current["report"] = site["report"]
    if not current["first_tick"] and site.get("first_tick"):
        current["first_tick"] = site["first_tick"]
    if not current["message"] and site.get("message"):
        current["message"] = site["message"]


def parse_rust(paths: Iterable[Path]) -> tuple[dict[str, dict], dict]:
    sites: dict[str, dict] = {}
    meta: dict = {"totals_line": None, "reported_total": None, "reported_distinct": None}
    for path in paths:
        for line in read_lines(path):
            stripped = line.strip()
            if stripped.startswith("ERROR-SITES "):
                meta["totals_line"] = stripped
                nums = re.findall(r"\d+", stripped)
                if len(nums) >= 2:
                    meta["reported_total"] = int(nums[0])
                    meta["reported_distinct"] = int(nums[1])
                continue
            if not stripped.startswith("ERROR-SITE "):
                continue
            try:
                row = json.loads(stripped[len("ERROR-SITE ") :])
            except json.JSONDecodeError:
                continue
            message = str(row.get("message", ""))
            file_name = str(row.get("file") or row.get("proc") or "<unknown>")
            line_no = int(row.get("line") or 0)
            add_site(
                sites,
                site_key(file_name, line_no, message),
                {
                    "count": int(row.get("count") or 0),
                    "message": message,
                    "proc": str(row.get("proc", "")),
                    "report": str(row.get("report", "")),
                    "first_tick": int(row.get("first_tick") or 0),
                },
            )
    return sites, meta


def parse_dd(paths: Iterable[Path]) -> tuple[dict[str, dict], list[str]]:
    sites: dict[str, dict] = {}
    crash_lines: list[str] = []
    lines: list[str] = []
    for path in paths:
        lines.extend(read_lines(path))

    for index, line in enumerate(lines):
        if CRASH_RE.search(line):
            crash_lines.append(line.strip()[:300])
        if not line.startswith("runtime error: "):
            continue
        message = line[len("runtime error: ") :].strip()
        file_name, line_no, proc = "<unknown>", 0, ""
        for lookahead in lines[index + 1 : index + 13]:
            source = DD_SOURCE_RE.search(lookahead)
            if source:
                file_name, line_no = source.group(1).strip(), int(source.group(2))
            proc_match = DD_PROC_RE.search(lookahead)
            if proc_match:
                proc = proc_match.group(2).strip()
            if lookahead.strip().startswith("runtime error:"):
                break
        report = "\n".join(lines[index : index + 12])
        add_site(
            sites,
            site_key(file_name, line_no, message),
            {"count": 1, "message": message, "proc": proc, "report": report, "first_tick": 0},
        )
    return sites, crash_lines


def parse_cadence(engine: str, paths: Iterable[Path]) -> list[dict]:
    rows: list[dict] = []
    for path in paths:
        for line in read_lines(path):
            match = TIMING_RE.match(line.strip())
            if match:
                rows.append(
                    {
                        "engine": engine,
                        "label": match.group("label").strip(),
                        "value_s": match.group("sec"),
                        "source": path.name,
                        "line": line.strip()[:240],
                    }
                )
    return rows


def cell(value: object) -> str:
    return str(value).replace("\t", " ").replace("\r", " ").replace("\n", " / ")


def write_tsv(path: Path, fieldnames: list[str], rows: Iterable[dict]) -> None:
    with path.open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=fieldnames, delimiter="\t", extrasaction="ignore")
        writer.writeheader()
        for row in rows:
            writer.writerow({name: cell(row.get(name, "")) for name in fieldnames})


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rust", nargs="*", default=[], type=Path, help="rustyond stdout/stderr/logs")
    parser.add_argument("--dd", nargs="*", default=[], type=Path, help="dd.exe stdout/stderr/logs")
    parser.add_argument("--out", required=True, type=Path, help="report directory")
    args = parser.parse_args()

    args.out.mkdir(parents=True, exist_ok=True)
    rust_sites, rust_meta = parse_rust(args.rust)
    dd_sites, crash_lines = parse_dd(args.dd)

    site_rows = []
    for key in sorted(set(dd_sites) | set(rust_sites), key=lambda k: -(dd_sites.get(k, {}).get("count", 0) + rust_sites.get(k, {}).get("count", 0))):
        file_name, line_no, template = split_key(key)
        dd = dd_sites.get(key, {})
        rust = rust_sites.get(key, {})
        if dd and rust:
            status = "BOTH"
        elif dd:
            status = "DD_ONLY"
        else:
            status = "RUST_ONLY"
        site_rows.append(
            {
                "file": file_name,
                "line": line_no,
                "template": template,
                "status": status,
                "dd_count": dd.get("count", 0),
                "rust_count": rust.get("count", 0),
                "dd_message": dd.get("message", ""),
                "rust_message": rust.get("message", ""),
                "dd_proc": dd.get("proc", ""),
                "rust_proc": rust.get("proc", ""),
                "rust_first_tick": rust.get("first_tick", 0),
            }
        )

    write_tsv(
        args.out / "error_sites.tsv",
        ["file", "line", "template", "status", "dd_count", "rust_count", "dd_message", "rust_message", "dd_proc", "rust_proc", "rust_first_tick"],
        site_rows,
    )
    write_tsv(
        args.out / "cadence_logs.tsv",
        ["engine", "label", "value_s", "source", "line"],
        parse_cadence("dd", args.dd) + parse_cadence("rust", args.rust),
    )

    summary = {
        "dd": {
            "sites": len(dd_sites),
            "errors": sum(site["count"] for site in dd_sites.values()),
            "crash_lines": crash_lines,
        },
        "rust": {
            "sites": len(rust_sites),
            "errors": sum(site["count"] for site in rust_sites.values()),
            **rust_meta,
        },
        "comparison": {
            "both": sum(row["status"] == "BOTH" for row in site_rows),
            "dd_only": sum(row["status"] == "DD_ONLY" for row in site_rows),
            "rust_only": sum(row["status"] == "RUST_ONLY" for row in site_rows),
        },
    }
    (args.out / "error_summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    top = site_rows[:12]
    lines = [
        "# Full-server error comparison",
        "",
        f"- DD: {summary['dd']['errors']} errors at {summary['dd']['sites']} normalized sites",
        f"- rustyond: {summary['rust']['errors']} errors at {summary['rust']['sites']} normalized sites",
        f"- Shared sites: {summary['comparison']['both']}; DD-only: {summary['comparison']['dd_only']}; rust-only: {summary['comparison']['rust_only']}",
        "",
        "| file:line | template | DD | rust | status |",
        "|---|---|---:|---:|---|",
    ]
    for row in top:
        lines.append(
            f"| {cell(row['file'])}:{cell(row['line'])} | {cell(row['template'])} | {row['dd_count']} | {row['rust_count']} | {row['status']} |"
        )
    if crash_lines:
        lines.extend(["", "## DD crash markers", ""] + [f"- `{cell(item)}`" for item in crash_lines[:8]])
    (args.out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")

    print(f"normalized {len(site_rows)} sites -> {args.out}")


if __name__ == "__main__":
    main()
