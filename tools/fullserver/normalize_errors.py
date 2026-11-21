#!/usr/bin/env python3
"""Normalize full-server DreamDaemon and rustyond logs into actionable sites.

Accepted inputs:

* rustyond's one-JSON-object-per-site `ERROR-SITE {...}` lines
* DreamDaemon's classic `runtime error:` stderr reports
* TG's `[timestamp] RUNTIME: runtime error: ...` runtime.log reports
* `Runtime in code/..., line N: ...` and `Runtime in code/...,N: ...` reports
* rustyond's `[crash] ... %//%["file",line]%//%` reports

Every site is keyed as `normalized_file:line|message_template`. Numbers, quoted
strings, and absolute DM type paths become stable placeholders, so a value that
changes every tick does not create a new site.

The report also assigns each site a cause, an owner, and a concrete next action.
This is the part that turns the raw log into a work queue instead of a wall of
repeated runtime errors.
"""

from __future__ import annotations

import argparse
import csv
import json
import re
from pathlib import Path
from typing import Iterable

NUM_RE = re.compile(r"(?<![\w.])-?\d+(?:\.\d+)?(?![\w.])")
PATH_RE = re.compile(r"/[A-Za-z_][A-Za-z0-9_]*(?:/[A-Za-z0-9_]+)+")
QUOTED_RE = re.compile(r'"[^"\n]*"')
WS_RE = re.compile(r"\s+")

RUNTIME_ERROR_RE = re.compile(
    r"^(?:\[[^\]]+\]\s*)?(?:RUNTIME:\s*)?runtime error:\s*(.*)$", re.I
)
RUNTIME_IN_RE = re.compile(
    r"^(?:\[[^\]]+\]\s*)?Runtime in (?P<file>.+?),\s*(?:line\s*)?(?P<line>\d+):\s*(?P<message>.*)$",
    re.I,
)
DD_SOURCE_RE = re.compile(r"\s*(?:-\s*)?source file:\s*(.+?),\s*(\d+)\s*$", re.I)
DD_PROC_RE = re.compile(r"\s*(?:-\s*)?proc name:\s*(.+?)\s+\(([^)]+)\)\s*$", re.I)
CRASH_SITE_RE = re.compile(r'%//%\["([^"]+)",(\d+)\]%//%')
# Process-level crash markers only. DM's own CRASH() reports are runtime errors,
# not oracle crashes, so a bare "crash" word must not match.
CRASH_RE = re.compile(r"Unhandled exception|0xe06d7363|navmap_pathfinder|Panic during")
TIMING_RE = re.compile(
    r"^(?P<label>[A-Za-z][\w /-]{0,60}?)\s+in\s+(?P<sec>\d+(?:\.\d+)?)\s*s!?\s*$", re.I
)

# Ordered: the first matching rule wins. The owner column is a hint, never a
# verdict that overrides the comparison: `"context"` picks the owner from which
# engines reported the site, and `"content"` means "content, when both engines
# report it". A site only rustyond reports is rustyond's to explain, whatever
# its message looks like, and a site only dd.exe reports may be an error
# rustyond fails to raise.
CAUSE_RULES: list[tuple[re.Pattern[str], str, str, str]] = [
    (
        re.compile(r"\[rustyond\]|unimplemented|unsupported|not supported yet|not implemented", re.I),
        "rustyond gap",
        "rustyond",
        "Implement or correctly report the missing runtime feature.",
    ),
    (
        re.compile(r"undefined proc or verb /list/|bare typepath list|list method", re.I),
        "list method dispatch",
        "rustyond",
        "Check list-method dispatch without faking success on a bare typepath.",
    ),
    (
        re.compile(
            r"Cannot execute (?!null\.).*\.(?:Copy|Join|Add|Remove|RemoveAll|Find|Cut|Insert|Swap|Splice)\(\)",
            re.I,
        ),
        "bare typepath list default",
        "content",
        "Confirm dd.exe parity; keep bare typepath list procs as genuine errors.",
    ),
    (
        re.compile(
            r"Cannot execute null\.(?:Scale|Blend|Crop|Shift|ChangeOpacity|Width|Height|Insert)\(\)|"
            r"icon result is null|expected an icon with pixel data|invalid icon",
            re.I,
        ),
        "icon pipeline returned null",
        "context",
        "Trace icon creation/state lookup/overlays; do not return a fake icon.",
    ),
    (
        re.compile(r"undefined proc or verb", re.I),
        "undefined proc dispatch",
        "context",
        "Compare the receiver's real type and proc-table lookup with dd.exe.",
    ),
    (
        re.compile(r"Cannot execute \d+\.", re.I),
        "non-object method receiver",
        "context",
        "Find why a number is being used as an object/list receiver.",
    ),
    (
        re.compile(r"list index out of bounds|index out of range|Cannot read from list", re.I),
        "list bounds",
        "context",
        "Check assignment/growth semantics for indexed lists.",
    ),
    (
        re.compile(r"Division by zero|type mismatch", re.I),
        "numeric or type semantics",
        "context",
        "Check arithmetic/type coercion against dd.exe.",
    ),
    (
        re.compile(r"Cannot (?:execute|read|write|modify) null\.", re.I),
        "null receiver or field",
        "context",
        "Find the first proc that returns the unexpected null.",
    ),
    (
        re.compile(r"asset cache|invalid asset", re.I),
        "asset cache",
        "context",
        "Compare the asset declaration/insertion sequence with dd.exe.",
    ),
    (
        re.compile(r"addMachineryMember:|ashes spawned in a bad turf", re.I),
        "TG content warning",
        "content",
        "Content-owned diagnostic; no runtime change.",
    ),
    (
        re.compile(
            r"tts-voices|localhost:5002|Connection Failed|profiler(?: output)?|Warning, profiling|"
            r"spritesheets|paper_121x54|Backup Shuttle|no soundin passed|"
            r"SQL (?:query|error|connection)|signal list|old signal",
            re.I,
        ),
        "environment or content",
        "content",
        "Provide the service/file/content condition; no runtime change.",
    ),
    (
        re.compile(r"navmap_pathfinder|Unhandled exception|0xe06d7363|Panic during|\bCRASH\b", re.I),
        "oracle process crash",
        "oracle",
        "Capture a DD-only fallback oracle or isolate the crashing DLL.",
    ),
]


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
    """Keep the DM-relative tail; dd.exe prints an absolute Windows path."""
    parts = file_name.replace("\\", "/").strip("/").split("/")
    if "code" in parts:
        return "/".join(parts[parts.index("code") :])
    return parts[-1] if parts and parts[-1] else "<unknown>"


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
    if not current["proc"] and site.get("proc"):
        current["proc"] = site["proc"]


def _is_new_report(line: str) -> bool:
    return bool(RUNTIME_ERROR_RE.match(line) or RUNTIME_IN_RE.match(line))


def _looks_like_continuation(line: str) -> bool:
    stripped = line.strip()
    if not stripped:
        return True
    if stripped.startswith("-"):
        return True
    return bool(
        DD_PROC_RE.match(line)
        or DD_SOURCE_RE.match(line)
        or re.match(r"^(?:usr|src|src\.loc):", stripped, re.I)
        or stripped == "call stack:"
        or re.match(r"^.+\): .+", stripped)
    )


def _parse_report_block(lines: list[str], index: int, message: str) -> tuple[str, int, str, str, int]:
    """Collect the file/line/proc metadata that follows one runtime message."""
    file_name, line_no, proc = "<unknown>", 0, ""
    report_lines = [lines[index]]
    for lookahead in lines[index + 1 : index + 31]:
        if _is_new_report(lookahead):
            break
        if not _looks_like_continuation(lookahead):
            break
        report_lines.append(lookahead)
        source = DD_SOURCE_RE.search(lookahead)
        if source:
            file_name, line_no = source.group(1).strip(), int(source.group(2))
        proc_match = DD_PROC_RE.search(lookahead)
        if proc_match:
            proc = proc_match.group(2).strip()
    return file_name, line_no, proc, "\n".join(report_lines[:14]), len(report_lines)


def parse_text_reports(paths: Iterable[Path]) -> tuple[dict[str, dict], list[str]]:
    """Parse all non-JSON runtime/crash report formats into normalized sites."""
    sites: dict[str, dict] = {}
    crash_lines: list[str] = []
    lines: list[str] = []
    for path in paths:
        lines.extend(read_lines(path))

    index = 0
    while index < len(lines):
        line = lines[index]
        message = ""
        file_name = "<unknown>"
        line_no = 0
        consumed = 1

        match = RUNTIME_ERROR_RE.match(line)
        runtime_in = RUNTIME_IN_RE.match(line)
        if match:
            message = match.group(1).strip()
            file_name, line_no, proc, report, consumed = _parse_report_block(lines, index, message)
        elif runtime_in:
            message = runtime_in.group("message").strip()
            file_name = runtime_in.group("file").strip()
            line_no = int(runtime_in.group("line"))
            _, _, proc, report, consumed = _parse_report_block(lines, index, message)
        elif CRASH_SITE_RE.search(line):
            message = line.strip()
            crash_match = CRASH_SITE_RE.search(line)
            if crash_match:
                file_name, line_no = crash_match.group(1), int(crash_match.group(2))
            proc, report = "", message
            if CRASH_RE.search(line):
                crash_lines.append(message[:300])
        else:
            index += 1
            continue

        add_site(
            sites,
            site_key(file_name, line_no, message),
            {"count": 1, "message": message, "proc": proc, "report": report, "first_tick": 0},
        )
        index += max(1, consumed)
    return sites, crash_lines


def parse_rust(paths: Iterable[Path]) -> tuple[dict[str, dict], dict, dict[str, dict]]:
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
    raw_sites, _ = parse_text_reports(paths)
    return sites, meta, raw_sites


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


def classify(
    status: str,
    message: str,
    dd_message: str = "",
    rust_message: str = "",
    dd_observed: bool = True,
) -> tuple[str, str, str]:
    text = " ".join(part for part in (message, dd_message, rust_message) if part)
    for pattern, cause, owner, action in CAUSE_RULES:
        if not pattern.search(text):
            continue
        if owner in ("context", "content"):
            if status == "RUST_ONLY":
                owner = "rustyond" if dd_observed else "needs oracle"
            elif status == "DD_ONLY":
                owner = "needs triage"
            elif owner == "context":
                owner = "shared"
        return cause, owner, action
    if status == "DD_ONLY":
        return (
            "DD-only report",
            "needs triage",
            "Check whether rustyond misses this error or TG expects a service/fixture.",
        )
    if status == "RUST_ONLY":
        return "unknown rust-only divergence", "rustyond", "Compare the named site against dd.exe with a focused probe."
    return "shared report", "shared", "Parity site; verify DD and rustyond agree on consequence."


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
    rust_sites, rust_meta, raw_rust_sites = parse_rust(args.rust)
    # The instrumented harness emits JSON sites already. Counting the raw text
    # reports again would double-count the same errors.
    if not rust_sites:
        rust_sites = raw_rust_sites
    dd_sites, dd_crashes = parse_text_reports(args.dd)

    site_rows = []
    ordered_keys = sorted(
        set(dd_sites) | set(rust_sites),
        key=lambda k: -(dd_sites.get(k, {}).get("count", 0) + rust_sites.get(k, {}).get("count", 0)),
    )
    for key in ordered_keys:
        file_name, line_no, template = split_key(key)
        dd = dd_sites.get(key, {})
        rust = rust_sites.get(key, {})
        if dd and rust:
            status = "BOTH"
        elif dd:
            status = "DD_ONLY"
        else:
            status = "RUST_ONLY"
        message = rust.get("message") or dd.get("message") or template
        cause, owner, action = classify(
            status,
            message,
            dd.get("message", ""),
            rust.get("message", ""),
            dd_observed=bool(dd_sites),
        )
        site_rows.append(
            {
                "file": file_name,
                "line": line_no,
                "template": template,
                "status": status,
                "cause": cause,
                "owner": owner,
                "action": action,
                "dd_count": dd.get("count", 0),
                "rust_count": rust.get("count", 0),
                "dd_message": dd.get("message", ""),
                "rust_message": rust.get("message", ""),
                "dd_proc": dd.get("proc", ""),
                "rust_proc": rust.get("proc", ""),
                "rust_first_tick": rust.get("first_tick", 0),
            }
        )

    site_fields = [
        "file", "line", "template", "status", "cause", "owner", "action",
        "dd_count", "rust_count", "dd_message", "rust_message", "dd_proc", "rust_proc",
        "rust_first_tick",
    ]
    write_tsv(args.out / "error_sites.tsv", site_fields, site_rows)
    write_tsv(
        args.out / "cadence_logs.tsv",
        ["engine", "label", "value_s", "source", "line"],
        parse_cadence("dd", args.dd) + parse_cadence("rust", args.rust),
    )

    causes: dict[str, dict] = {}
    for row in site_rows:
        group = causes.setdefault(
            row["cause"],
            {"cause": row["cause"], "owners": set(), "sites": 0, "dd_errors": 0, "rust_errors": 0, "top_site": ""},
        )
        group["owners"].add(row["owner"])
        group["sites"] += 1
        group["dd_errors"] += int(row["dd_count"])
        group["rust_errors"] += int(row["rust_count"])
        if not group["top_site"]:
            group["top_site"] = f"{row['file']}:{row['line']} {row['template']}"
    cause_rows = []
    for group in sorted(causes.values(), key=lambda g: -(g["rust_errors"] + g["dd_errors"])):
        cause_rows.append(
            {
                "cause": group["cause"],
                "owner": "/".join(sorted(group["owners"])),
                "sites": group["sites"],
                "dd_errors": group["dd_errors"],
                "rust_errors": group["rust_errors"],
                "top_site": group["top_site"],
            }
        )
    write_tsv(
        args.out / "root_causes.tsv",
        ["cause", "owner", "sites", "dd_errors", "rust_errors", "top_site"],
        cause_rows,
    )

    summary = {
        "dd": {
            "sites": len(dd_sites),
            "errors": sum(site["count"] for site in dd_sites.values()),
            "crash_lines": dd_crashes,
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
        "causes": cause_rows,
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
        "## Root causes",
        "",
        "| cause | owner | sites | DD | rust | top site |",
        "|---|---|---:|---:|---:|---|",
    ]
    for row in cause_rows:
        lines.append(
            f"| {cell(row['cause'])} | {cell(row['owner'])} | {row['sites']} | {row['dd_errors']} | "
            f"{row['rust_errors']} | {cell(row['top_site'])} |"
        )
    lines.extend(
        [
            "",
            "## Top sites",
            "",
            "| file:line | template | DD | rust | status | cause | owner |",
            "|---|---|---:|---:|---|---|",
        ]
    )
    for row in top:
        lines.append(
            f"| {cell(row['file'])}:{cell(row['line'])} | {cell(row['template'])} | {row['dd_count']} | "
            f"{row['rust_count']} | {row['status']} | {cell(row['cause'])} | {cell(row['owner'])} |"
        )
    if dd_crashes:
        lines.extend(["", "## DD crash markers", ""] + [f"- `{cell(item)}`" for item in dd_crashes[:8]])
    (args.out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")

    print(f"normalized {len(site_rows)} sites / {len(cause_rows)} causes -> {args.out}")


if __name__ == "__main__":
    main()
